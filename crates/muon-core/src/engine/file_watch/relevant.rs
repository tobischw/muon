//! Which changes in a watched folder views care about: not git's internals
//! (except HEAD and refs, which move branches), not dependency or build
//! folders, and nothing the folder's ignore files exclude, as `git ls-files
//! --exclude-standard` (the Files panel's list) would leave it out.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};

/// Folders that are never worth a refresh, ignored or not.
const NEVER: [&str; 2] = ["node_modules", "target"];

/// Ignore rules for one watched folder, read as they're needed.
pub(super) struct PathFilter {
    root: PathBuf,
    /// The repository's `info/exclude`, then the user's global excludes.
    base: [Gitignore; 2],
    /// Each folder's own `.gitignore` (relative to the root), once read.
    folders: HashMap<PathBuf, Option<Gitignore>>,
}

impl PathFilter {
    pub fn new(root: &Path) -> Self {
        let mut exclude = GitignoreBuilder::new(root);
        // A missing file just adds nothing.
        exclude.add(root.join(".git").join("info").join("exclude"));
        let exclude = exclude.build().unwrap_or_else(|_| Gitignore::empty());
        let (global, _) = GitignoreBuilder::new(root).build_global();
        Self {
            root: root.to_owned(),
            base: [exclude, global],
            folders: HashMap::new(),
        }
    }

    /// Whether a change to `path` (relative to the root) should reach views.
    pub fn relevant(&mut self, path: &Path) -> bool {
        if let Ok(inside) = path.strip_prefix(".git") {
            return moves_branches(inside);
        }
        let names: Vec<&str> = path
            .components()
            .filter_map(|c| match c {
                Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect();
        // A nested repository's internals (a submodule's) are as quiet as ours.
        if names.iter().any(|n| NEVER.contains(n) || *n == ".git") {
            return false;
        }
        if path.file_name().is_some_and(|n| n == ".gitignore")
            && let Some(folder) = path.parent()
        {
            self.folders.remove(folder);
        }
        !self.ignored(path)
    }

    /// The deepest `.gitignore` with a say decides, then the base rules.
    fn ignored(&mut self, path: &Path) -> bool {
        let is_dir = self.root.join(path).is_dir();
        for folder in path.ancestors().skip(1) {
            let Some(rules) = self.folder_rules(folder) else {
                continue;
            };
            let below = path.strip_prefix(folder).unwrap_or(path);
            match rules.matched_path_or_any_parents(below, is_dir) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => {}
            }
        }
        self.base
            .iter()
            .any(|rules| rules.matched_path_or_any_parents(path, is_dir).is_ignore())
    }

    fn folder_rules(&mut self, folder: &Path) -> Option<&Gitignore> {
        let root = &self.root;
        self.folders
            .entry(folder.to_owned())
            .or_insert_with(|| {
                let dir = root.join(folder);
                let file = dir.join(".gitignore");
                if !file.is_file() {
                    return None;
                }
                let mut rules = GitignoreBuilder::new(&dir);
                rules.add(file);
                rules.build().ok().filter(|r| !r.is_empty())
            })
            .as_ref()
    }
}

/// A change inside `.git` that moves a branch: HEAD, a branch or tag, the
/// packed refs. Not objects, the index, logs or locks, which churn on every
/// git command, nor Muon's own checkpoint refs and threads' worktree folders.
fn moves_branches(inside: &Path) -> bool {
    let name = inside.to_string_lossy();
    if name.ends_with(".lock") {
        return false;
    }
    name == "HEAD"
        || name == "packed-refs"
        || (inside.starts_with("refs") && !inside.starts_with("refs/muon"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(files: &[(&str, &str)]) -> (tempfile::TempDir, PathFilter) {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        let filter = PathFilter::new(dir.path());
        (dir, filter)
    }

    fn relevant(filter: &mut PathFilter, path: &str) -> bool {
        filter.relevant(Path::new(path))
    }

    #[test]
    fn git_internals_count_only_when_branches_move() {
        let (_dir, mut f) = filter(&[]);
        for moved in [".git/HEAD", ".git/refs/heads/main", ".git/packed-refs"] {
            assert!(relevant(&mut f, moved), "{moved}");
        }
        for churn in [
            ".git/objects/ab/cdef",
            ".git/index",
            ".git/logs/HEAD",
            ".git/HEAD.lock",
            ".git/refs/heads/main.lock",
            ".git/refs/muon/t1/3",
            ".git/worktrees/fix-ab12/HEAD",
        ] {
            assert!(!relevant(&mut f, churn), "{churn}");
        }
    }

    #[test]
    fn dependency_and_build_folders_never_count() {
        let (_dir, mut f) = filter(&[]);
        assert!(!relevant(&mut f, "node_modules/react/index.js"));
        assert!(!relevant(&mut f, "web/node_modules/x.js"));
        assert!(!relevant(&mut f, "target/debug/muon"));
        assert!(!relevant(&mut f, "vendor/lib/.git/HEAD"));
        assert!(relevant(&mut f, "src/targets.rs"));
    }

    #[test]
    fn ignore_files_are_followed_at_every_level() {
        let (dir, mut f) = filter(&[
            (".gitignore", "dist/\n*.log\n!keep.log\n"),
            ("web/.gitignore", ".cache\n"),
            ("web/app.ts", ""),
        ]);
        assert!(!relevant(&mut f, "dist/app.js"));
        assert!(!relevant(&mut f, "server.log"));
        assert!(relevant(&mut f, "keep.log"));
        assert!(!relevant(&mut f, "web/.cache/x"));
        assert!(relevant(&mut f, "web/app.ts"));
        assert!(relevant(&mut f, ".cache/elsewhere"));

        // An edited ignore file applies from its next change on.
        std::fs::write(dir.path().join("web/.gitignore"), "*.ts\n").unwrap();
        assert!(relevant(&mut f, "web/.gitignore"));
        assert!(!relevant(&mut f, "web/app.ts"));
    }

    #[test]
    fn info_exclude_counts_like_an_ignore_file() {
        let (_dir, mut f) = filter(&[(".git/info/exclude", "scratch/\n")]);
        assert!(!relevant(&mut f, "scratch/notes.md"));
        assert!(relevant(&mut f, "notes.md"));
    }
}
