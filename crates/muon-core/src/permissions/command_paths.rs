//! Where a command's path arguments lead. A known read-only command only
//! runs without asking while everything it could read stays inside the
//! agent's worktree and artifacts folder (the file tools' `Roots`), and no
//! command an "Always allow" rule matches reads a secret store unasked.
//!
//! The check sees words, not what each program makes of them, so it treats
//! every argument as a possible path and asks when in doubt: an absolute
//! grep pattern asks too.

use std::path::{Component, Path, PathBuf};

use super::{Flag, Word};
use crate::tools::protected::{SECRET_STORES, SHELL_STARTUP};
use crate::tools::{Roots, confine_path, resolve_symlinks};

/// Most directory entries looked at to see where a glob could lead; past
/// this the command asks.
const MAX_GLOB_ENTRIES: usize = 10_000;

/// Flags that give grep or rg its pattern, so the first operand is a path.
const PATTERN_FLAGS: &[Flag] = &[
    Flag::Short('e'),
    Flag::Short('f'),
    Flag::Long("regexp"),
    Flag::Long("file"),
];

/// What a read-only command does with its operands.
#[derive(Clone, Copy)]
pub(super) enum Operands {
    /// Prints them (`echo`, `which`): nothing is read.
    Ignored,
    /// Reads them as files or folders.
    Paths,
    /// The first is a pattern (`grep`, `rg`), unless a flag gives one.
    PatternThenPaths,
}

pub(super) struct PathScope<'a> {
    roots: &'a Roots,
    home: Option<PathBuf>,
}

impl<'a> PathScope<'a> {
    pub fn new(roots: &'a Roots) -> Self {
        Self::with_home(roots, dirs::home_dir())
    }

    fn with_home(roots: &'a Roots, home: Option<PathBuf>) -> Self {
        let home = home.map(|home| resolve_symlinks(&home).unwrap_or(home));
        Self { roots, home }
    }

    /// Whether everything `args` could make a read-only command read stays
    /// inside the roots and out of secret stores.
    pub fn allows(&self, args: &[Word], operands: Operands) -> bool {
        let mut skip_pattern = match operands {
            Operands::Ignored => return true,
            Operands::Paths => false,
            Operands::PatternThenPaths => !args.iter().any(|arg| {
                arg.text == "--" || PATTERN_FLAGS.iter().any(|flag| flag.matches(&arg.text))
            }),
        };
        let mut operands_only = false;
        args.iter().all(|arg| {
            let text = arg.text.as_str();
            if expands_home(text) {
                return false;
            }
            if !operands_only && text == "--" {
                operands_only = true;
                return true;
            }
            if !operands_only && text.starts_with('-') {
                // `--file=x` reads x; `-f/etc/x` hides a path we can't split off.
                let value_ok = match text.split_once('=') {
                    Some((_, value)) => self.reaches_only_roots(value, arg.pattern),
                    None => !text.contains('/'),
                };
                // A file can be named like a flag (`cat -- -x` or a symlink `-n`).
                return value_ok && self.reaches_only_roots(text, arg.pattern);
            }
            if std::mem::take(&mut skip_pattern) {
                return true;
            }
            self.reaches_only_roots(text, arg.pattern)
        })
    }

    /// Whether the path-like values of `name=value` words (`--target-dir=…`,
    /// `CC=…`) stay inside the roots. Checked for commands an "Always allow"
    /// rule matches, whose other arguments aren't, so an option can't point
    /// a build or its output somewhere else.
    pub fn values_stay_inside(&self, words: &[Word]) -> bool {
        words.iter().all(|word| {
            let Some((_, value)) = word.text.split_once('=') else {
                return true;
            };
            let path_like = value.contains('/') || value.starts_with(['.', '~']);
            !path_like || (!expands_home(value) && self.reaches_only_roots(value, word.pattern))
        })
    }

    /// Whether any word of `command` names a secret store. Checked for
    /// commands an "Always allow" rule matches: the rule covers the command,
    /// not reading credentials with it.
    pub fn names_secret(&self, words: &[Word]) -> bool {
        words.iter().any(|word| {
            let value = word.text.split_once('=').map(|(_, value)| value);
            [Some(word.text.as_str()), value]
                .into_iter()
                .flatten()
                .any(|text| self.may_name_secret(text, word.pattern))
        })
    }

    fn may_name_secret(&self, text: &str, pattern: bool) -> bool {
        let Some(home) = &self.home else {
            return false;
        };
        let raw = match text.strip_prefix('~') {
            None => self.roots.cwd.join(text),
            Some("") => home.clone(),
            Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
            // `~user/…`: someone else's home.
            Some(_) => return true,
        };
        if pattern {
            // A glob reaches a secret if one lies below its literal part.
            let base = literal_base(&raw);
            let base = resolve_symlinks(&base).unwrap_or(base);
            return self.secret_stores().any(|secret| secret.starts_with(&base));
        }
        resolve_symlinks(&raw).is_ok_and(|path| self.is_secret(&path))
    }

    /// Credentials, and shell startup files, which a command could write to
    /// run code later. Never read or written unasked, even when a root
    /// contains them (a project opened at `~`).
    fn secret_stores(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.home.iter().flat_map(|home| {
            SECRET_STORES
                .iter()
                .chain(SHELL_STARTUP)
                .map(|store| home.join(store))
        })
    }

    fn is_secret(&self, path: &Path) -> bool {
        let path = path.to_string_lossy();
        self.secret_stores()
            .any(|secret| path.starts_with(secret.to_string_lossy().as_ref()))
    }

    /// Whether `raw` (and, for a glob, whatever it can expand to) stays inside the roots.
    fn reaches_only_roots(&self, raw: &str, pattern: bool) -> bool {
        if raw.is_empty() {
            return true;
        }
        if pattern {
            self.glob_stays_inside(raw)
        } else {
            self.inside(raw)
        }
    }

    /// Resolved like the file tools resolve paths: the worktree, or an
    /// absolute path into the artifacts folder.
    fn inside(&self, raw: &str) -> bool {
        let resolved = confine_path(&self.roots.cwd, raw).or_else(|e| {
            if Path::new(raw).is_absolute() {
                confine_path(&self.roots.artifacts, raw)
            } else {
                Err(e)
            }
        });
        resolved.is_ok_and(|path| !self.is_secret(&path))
    }

    /// The literal folder before the first glob must be inside, and no
    /// symlink the glob could pass through may lead out.
    fn glob_stays_inside(&self, raw: &str) -> bool {
        let components: Vec<Component> = Path::new(raw).components().collect();
        let Some(first_glob) = components.iter().position(|c| has_glob(c.as_os_str())) else {
            return self.inside(raw);
        };
        let (literal, rest) = components.split_at(first_glob);
        // `src/*/../..` climbs out after expanding.
        if rest.iter().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        let base: PathBuf = literal.iter().collect();
        let Some(base_text) = base.to_str() else {
            return false;
        };
        if !self.inside(if base_text.is_empty() { "." } else { base_text }) {
            return false;
        }
        let recursive = rest
            .iter()
            .any(|c| c.as_os_str().to_string_lossy().contains("**"));
        let depth = if recursive { usize::MAX } else { rest.len() };
        let mut budget = MAX_GLOB_ENTRIES;
        self.links_stay_inside(&self.roots.cwd.join(&base), depth, &mut budget)
    }

    fn links_stay_inside(&self, dir: &Path, depth: usize, budget: &mut usize) -> bool {
        if depth == 0 {
            return true;
        }
        // Nothing there: the glob expands to nothing (or stays literal).
        let Ok(entries) = std::fs::read_dir(dir) else {
            return true;
        };
        for entry in entries {
            let Some(remaining) = budget.checked_sub(1) else {
                return false;
            };
            *budget = remaining;
            let Ok(entry) = entry else {
                return false;
            };
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                return false;
            };
            if kind.is_symlink() && !path.to_str().is_some_and(|p| self.inside(p)) {
                return false;
            }
            let descends = kind.is_dir() || (kind.is_symlink() && path.is_dir());
            if descends && !self.links_stay_inside(&path, depth - 1, budget) {
                return false;
            }
        }
        true
    }
}

/// The shell expands a leading `~`, and zsh also one after `=` or `:`.
fn expands_home(text: &str) -> bool {
    text.starts_with('~') || text.contains("=~") || text.contains(":~")
}

fn has_glob(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().contains(['*', '?', '[', ']', '^'])
}

/// The path up to its first component with a glob.
fn literal_base(path: &Path) -> PathBuf {
    path.components()
        .take_while(|c| !has_glob(c.as_os_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str) -> Word {
        Word {
            text: text.into(),
            glob: false,
            pattern: text.contains(['*', '?', '[']),
        }
    }

    fn words(line: &str) -> Vec<Word> {
        line.split_whitespace().map(word).collect()
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        roots: Roots,
        home: PathBuf,
    }

    /// A worktree and artifacts folder inside a fake home with secrets.
    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let home = resolve_symlinks(dir.path()).unwrap();
        let roots = Roots {
            cwd: home.join("work"),
            artifacts: home.join(".muon/threads/t/artifacts"),
        };
        for folder in [&roots.cwd, &roots.artifacts, &home.join(".ssh")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(home.join(".ssh/id_ed25519"), "key").unwrap();
        std::fs::write(home.join(".muon/config.json"), "{}").unwrap();
        std::fs::write(roots.cwd.join("notes.txt"), "hi").unwrap();
        Fixture {
            _dir: dir,
            roots,
            home,
        }
    }

    #[test]
    fn operands_must_stay_inside_the_roots() {
        let f = fixture();
        let scope = PathScope::with_home(&f.roots, Some(f.home.clone()));
        let artifact = f.roots.artifacts.join("plan.md");
        for ok in [
            "notes.txt",
            "src/missing.rs",
            "-n 5 notes.txt",
            "--glob=src/*.rs",
            artifact.to_str().unwrap(),
        ] {
            assert!(scope.allows(&words(ok), Operands::Paths), "{ok}");
        }
        let config = f.home.join(".muon/config.json");
        for bad in [
            "../secret",
            "/etc/passwd",
            "~/.ssh/id_ed25519",
            "--file=../x",
            "--file=~/x",
            "-f/etc/passwd",
            config.to_str().unwrap(),
            "../*",
        ] {
            assert!(!scope.allows(&words(bad), Operands::Paths), "{bad}");
        }
    }

    #[test]
    fn symlinks_and_globs_cannot_lead_out() {
        let f = fixture();
        let link = |target: &Path, name: &str| {
            std::os::unix::fs::symlink(target, f.roots.cwd.join(name)).unwrap()
        };
        link(&f.home.join(".ssh/id_ed25519"), "innocent.txt");
        link(&f.home.join(".ssh"), "-n");
        std::fs::create_dir_all(f.roots.cwd.join("deep/er")).unwrap();
        std::os::unix::fs::symlink(f.home.join(".ssh"), f.roots.cwd.join("deep/er/out")).unwrap();
        let scope = PathScope::with_home(&f.roots, Some(f.home.clone()));
        for bad in [
            "innocent.txt",
            "inno*",
            "-- -n",
            "-n",
            "deep/*/*",
            "**/x",
            "deep/*/../../..",
        ] {
            assert!(!scope.allows(&words(bad), Operands::Paths), "{bad}");
        }
        // The glob can't reach `deep/er/out` at this depth.
        assert!(scope.allows(&words("deep/*"), Operands::Paths));
    }

    #[test]
    fn a_search_pattern_is_not_a_path() {
        let f = fixture();
        let scope = PathScope::with_home(&f.roots, Some(f.home.clone()));
        assert!(scope.allows(&words("/api/ src"), Operands::PatternThenPaths));
        assert!(!scope.allows(&words("x /etc"), Operands::PatternThenPaths));
        // With the pattern given by flag, every operand is a path.
        assert!(!scope.allows(&words("-e x /etc/passwd"), Operands::PatternThenPaths));
        assert!(!scope.allows(&words("-- -x /etc"), Operands::PatternThenPaths));
        assert!(scope.allows(&words("/etc/passwd"), Operands::Ignored));
    }

    #[test]
    fn secrets_are_named_however_they_are_spelled() {
        let f = fixture();
        let scope = PathScope::with_home(&f.roots, Some(f.home.clone()));
        std::os::unix::fs::symlink(f.home.join(".muon"), f.roots.cwd.join("m")).unwrap();
        for bad in [
            "cat ~/.ssh/id_ed25519",
            "cat ~/.ss*/id_ed25519",
            "cat m/config.json",
            "cat ../.aws/credentials",
            "cat --from=~/.muon/config.json.corrupt-1",
            "cat ~root/.ssh/x",
        ] {
            assert!(scope.names_secret(&words(bad)), "{bad}");
        }
        assert!(!scope.names_secret(&words("pnpm test src/a.test.ts")));
    }
}
