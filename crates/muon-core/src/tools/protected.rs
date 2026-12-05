//! Places under the home folder that agents never read or write without
//! asking, even when one of their roots contains them (a project opened at
//! `~`). The file tools refuse them outright; shell commands ask
//! (`permissions::command_paths`).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use super::resolve_symlinks;

/// Credentials. Matched as text prefixes, so `config.json.corrupt-…` backups
/// count too.
pub(crate) const SECRET_STORES: &[&str] = &[
    ".muon/config.json",
    ".ssh",
    ".aws",
    ".gnupg",
    ".netrc",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    ".docker/config.json",
    ".kube",
    ".azure",
    ".config/gh",
    ".config/gcloud",
    ".cargo/credentials",
    "Library/Keychains",
];

/// Files every new shell runs, so writing one runs code later, outside any
/// prompt. They often export tokens too.
pub(crate) const SHELL_STARTUP: &[&str] = &[
    ".zshenv",
    ".zprofile",
    ".zshrc",
    ".zlogin",
    ".zlogout",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".profile",
    ".kshrc",
    ".cshrc",
    ".tcshrc",
    ".config/fish",
    ".config/nushell",
];

/// Muon's own data: settings, saved rules, threads and other agents' worktrees.
const MUON_DATA: &str = ".muon";

/// The home folder with symlinks resolved, as resolved paths are compared to it.
static HOME: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| dirs::home_dir().map(|home| resolve_symlinks(&home).unwrap_or(home)));

/// Whether `path` (resolved) is somewhere the file tools refuse. A root that
/// is itself inside one (a worktree or artifacts folder under `~/.muon`)
/// opens what's inside it.
pub(crate) fn is_protected(root: &Path, path: &Path) -> bool {
    let Some(home) = HOME.as_deref() else {
        return false;
    };
    protected_under(home, path) && !protected_under(home, root)
}

fn protected_under(home: &Path, path: &Path) -> bool {
    let Ok(inside) = path.strip_prefix(home) else {
        return false;
    };
    let inside = inside.to_string_lossy();
    std::iter::once(MUON_DATA)
        .chain(SECRET_STORES.iter().copied())
        .chain(SHELL_STARTUP.iter().copied())
        .any(|place| inside.starts_with(place))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_secrets_are_protected_unless_the_root_is_inside_them() {
        let home = Path::new("/Users/me");
        let at = |rest: &str| home.join(rest);
        for path in [
            ".muon/config.json",
            ".muon/config.json.corrupt-1",
            ".muon/projects.json",
            ".ssh/id_ed25519",
            ".zshenv",
            ".config/fish/config.fish",
        ] {
            assert!(protected_under(home, &at(path)), "{path}");
        }
        for path in ["work/app/src/main.rs", "notes.txt", ".config/zed"] {
            assert!(!protected_under(home, &at(path)), "{path}");
        }
        assert!(!protected_under(home, Path::new("/etc/passwd")));
    }

    #[test]
    fn the_real_home_is_checked() {
        let Some(home) = HOME.as_deref() else {
            return;
        };
        assert!(is_protected(home, &home.join(".muon/config.json")));
        assert!(is_protected(home, &home.join(".zshrc")));
        assert!(!is_protected(home, &home.join("code/app/README.md")));
        let worktree = home.join(".muon/worktrees/app-1");
        assert!(!is_protected(&worktree, &worktree.join("src/lib.rs")));
    }
}
