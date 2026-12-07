//! The shell agent commands run in.
//!
//! The permission check (`permissions::parse_pipeline`) reads a command with
//! POSIX quoting, so the shell that runs it must read it the same way. The
//! user's `$SHELL` is used when it's one that does (sh, bash, dash, zsh);
//! anything else (fish, nushell, tcsh quote differently) gets zsh, or
//! `/bin/sh` where there's no zsh. Startup files are skipped too, since they
//! can change how a line is read (zsh's `RC_QUOTES`, aliases in `.zshenv`).
//!
//! What that leaves out of the user's setup: `-c` shells were never
//! interactive, so `.zshrc`, `.bashrc` and `config.fish` aliases and
//! functions never applied, and PATH comes from the login shell, adopted
//! once at launch (src-tauri `shell_env`). Variables exported only from
//! `.zshenv` or `config.fish` other than PATH no longer reach commands.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tokio::process::Command;

const ZSH: &str = "/bin/zsh";
const SH: &str = "/bin/sh";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Shell {
    program: PathBuf,
    /// Before `-c`: `-f` keeps zsh from reading startup files.
    flags: &'static [&'static str],
}

impl Shell {
    /// The shell for this machine and user.
    pub fn for_commands() -> Self {
        choose(
            std::env::var_os("SHELL").as_deref(),
            Path::new(ZSH).exists(),
        )
    }

    /// A command that runs `line` in this shell. bash and sh read the file
    /// named by `BASH_ENV` or `ENV` even with `-c`, so those are dropped.
    pub fn command(&self, line: &str) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(self.flags)
            .arg("-c")
            .arg(line)
            .env_remove("BASH_ENV")
            .env_remove("ENV");
        command
    }
}

/// The user's own shell for a terminal they open, and its path to show:
/// `$SHELL` as a login shell, startup files and all, since they type into it
/// themselves. Agents' commands never run in it; the quoting concerns above
/// are about lines Muon checks, and nothing here is checked.
pub(super) fn login_shell() -> (Command, String) {
    let user = std::env::var_os("SHELL").map(PathBuf::from);
    let program = user
        .filter(|path| path.is_absolute() && path.exists())
        .unwrap_or_else(|| PathBuf::from(if Path::new(ZSH).exists() { ZSH } else { SH }));
    let mut command = Command::new(&program);
    command.arg("-l");
    (command, program.to_string_lossy().into_owned())
}

fn choose(user_shell: Option<&OsStr>, zsh_available: bool) -> Shell {
    let user = user_shell.map(Path::new).filter(|path| path.is_absolute());
    let name = user.and_then(Path::file_name).and_then(OsStr::to_str);
    match (user, name) {
        (Some(path), Some("zsh")) => zsh(path),
        (Some(path), Some("bash" | "sh" | "dash")) => Shell {
            program: path.to_path_buf(),
            flags: &[],
        },
        _ if zsh_available => zsh(Path::new(ZSH)),
        _ => Shell {
            program: SH.into(),
            flags: &[],
        },
    }
}

fn zsh(path: &Path) -> Shell {
    Shell {
        program: path.to_path_buf(),
        flags: &["-f"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shells_that_quote_differently_are_replaced() {
        let shell = |user: &str, zsh_available| choose(Some(OsStr::new(user)), zsh_available);
        assert_eq!(shell("/opt/homebrew/bin/fish", true), zsh(Path::new(ZSH)));
        assert_eq!(shell("/usr/local/bin/nu", false).program, Path::new(SH));
        assert_eq!(shell("fish", true), zsh(Path::new(ZSH)));
        assert_eq!(choose(None, false).program, Path::new(SH));
        assert_eq!(
            shell("/opt/homebrew/bin/zsh", true),
            zsh(Path::new("/opt/homebrew/bin/zsh"))
        );
        let bash = shell("/bin/bash", true);
        assert_eq!(
            (bash.program.as_path(), bash.flags),
            (Path::new("/bin/bash"), &[][..])
        );
    }

    #[tokio::test]
    async fn a_line_fish_would_split_runs_as_one_echo() {
        let dir = tempfile::tempdir().unwrap();
        let output = Shell::for_commands()
            .command(r"echo 'a\' '; touch PWNED #'")
            .current_dir(dir.path())
            .output()
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "a\\ ; touch PWNED #\n"
        );
        assert!(!dir.path().join("PWNED").exists());
    }
}
