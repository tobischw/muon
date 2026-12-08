//! One watched folder: a recursive watch (cheap with FSEvents), plus a
//! linked worktree's own git folder for when its branch moves, with each
//! burst of relevant changes handed on as one.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tokio::sync::mpsc;

use super::relevant::PathFilter;

/// How long a burst may run before it's reported. Changes that keep coming
/// (a build) are reported at most this often.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// More paths than this in a burst are reported only as "changed".
const MAX_LISTED: usize = 50;

/// How a branch moving is reported, wherever git keeps the folder's HEAD.
const HEAD: &str = ".git/HEAD";

/// A change the watch let through.
enum Seen {
    Path(String),
    /// Something it can't name: the folder itself, or events FSEvents dropped.
    Everything,
}

/// Watches while it's alive; dropping it stops the watch and its reports.
pub(super) struct FolderWatch {
    _watcher: notify::RecommendedWatcher,
    reports: tokio::task::JoinHandle<()>,
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        self.reports.abort();
    }
}

impl FolderWatch {
    /// Watch `root`, calling `on_change` with each burst's paths (relative
    /// to `root`), or `None` when there were too many to list. The next
    /// burst waits until `on_change` is done. Fails for a missing folder.
    pub fn start<F, Fut>(
        root: &Path,
        runtime: &tokio::runtime::Handle,
        on_change: F,
    ) -> notify::Result<Self>
    where
        F: Fn(Option<Vec<String>>) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send,
    {
        // Events name real paths (`/private/var/…` for `/var/…`).
        let root = root.canonicalize()?;
        let git_dir = linked_git_dir(&root);
        let (seen, mut changes) = mpsc::unbounded_channel();
        let mut filter = PathFilter::new(&root);
        let watched_root = root.clone();
        let watched_git_dir = git_dir.clone();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return };
                if event.kind.is_access() {
                    return;
                }
                if event.need_rescan() {
                    let _ = seen.send(Seen::Everything);
                    return;
                }
                for path in &event.paths {
                    let found = classify(path, &watched_root, watched_git_dir.as_deref());
                    let relevant = match &found {
                        Some(Seen::Path(path)) if path != HEAD => filter.relevant(Path::new(path)),
                        Some(_) => true,
                        None => false,
                    };
                    if relevant && let Some(found) = found {
                        let _ = seen.send(found);
                    }
                }
            })?;
        watcher.watch(&root, RecursiveMode::Recursive)?;
        if let Some(git_dir) = &git_dir
            && let Err(e) = watcher.watch(git_dir, RecursiveMode::Recursive)
        {
            tracing::debug!("not watching {}: {e}", git_dir.display());
        }
        let reports = runtime.spawn(async move {
            while let Some(first) = changes.recv().await {
                tokio::time::sleep(DEBOUNCE).await;
                let mut burst = Burst::default();
                burst.add(first);
                while let Ok(more) = changes.try_recv() {
                    burst.add(more);
                }
                on_change(burst.paths()).await;
            }
        });
        Ok(Self {
            _watcher: watcher,
            reports,
        })
    }
}

/// What an event's path is to the folder: one of its files, its branch
/// moving, or the folder itself. `None` for what doesn't matter.
fn classify(path: &Path, root: &Path, git_dir: Option<&Path>) -> Option<Seen> {
    if let Some(inside) = git_dir.and_then(|dir| path.strip_prefix(dir).ok()) {
        // A linked worktree's HEAD, and its reflog, which every commit there appends to.
        let moved = inside == Path::new("HEAD") || inside == Path::new("logs/HEAD");
        return moved.then(|| Seen::Path(HEAD.to_owned()));
    }
    let inside = path.strip_prefix(root).ok()?;
    if inside.as_os_str().is_empty() {
        return Some(Seen::Everything);
    }
    // A linked worktree's `.git` is only a pointer to its git folder.
    if git_dir.is_some() && inside == Path::new(".git") {
        return None;
    }
    Some(Seen::Path(inside.to_string_lossy().into_owned()))
}

/// The git folder of a linked worktree, which lives in its repository's
/// `.git/worktrees/`: what its `.git` file points to.
fn linked_git_dir(root: &Path) -> Option<PathBuf> {
    let pointer = std::fs::read_to_string(root.join(".git")).ok()?;
    let dir = pointer.strip_prefix("gitdir:")?.trim();
    root.join(dir).canonicalize().ok()
}

/// The changes of one burst.
#[derive(Default)]
struct Burst {
    paths: BTreeSet<String>,
    everything: bool,
}

impl Burst {
    fn add(&mut self, seen: Seen) {
        match seen {
            Seen::Path(path) if !self.everything => {
                self.paths.insert(path);
                self.everything = self.paths.len() > MAX_LISTED;
            }
            Seen::Path(_) => {}
            Seen::Everything => self.everything = true,
        }
    }

    fn paths(self) -> Option<Vec<String>> {
        (!self.everything).then(|| self.paths.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_placed_in_the_folder() {
        let root = Path::new("/w/fix");
        let git_dir = Path::new("/repo/.git/worktrees/fix");
        let place = |path: &str| match classify(Path::new(path), root, Some(git_dir)) {
            Some(Seen::Path(path)) => Some(path),
            Some(Seen::Everything) => Some("*".into()),
            None => None,
        };
        assert_eq!(place("/w/fix/src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(place("/w/fix").as_deref(), Some("*"));
        assert_eq!(place("/w/fix/.git"), None);
        assert_eq!(
            place("/repo/.git/worktrees/fix/HEAD").as_deref(),
            Some(HEAD)
        );
        assert_eq!(
            place("/repo/.git/worktrees/fix/logs/HEAD").as_deref(),
            Some(HEAD)
        );
        assert_eq!(place("/repo/.git/worktrees/fix/index"), None);
        assert_eq!(place("/elsewhere/a.rs"), None);
    }

    #[test]
    fn a_long_burst_is_only_changed() {
        let mut few = Burst::default();
        few.add(Seen::Path("b".into()));
        few.add(Seen::Path("a".into()));
        few.add(Seen::Path("a".into()));
        assert_eq!(few.paths(), Some(vec!["a".to_owned(), "b".to_owned()]));

        let mut many = Burst::default();
        for n in 0..=MAX_LISTED {
            many.add(Seen::Path(format!("f{n}")));
        }
        assert_eq!(many.paths(), None);

        let mut unknown = Burst::default();
        unknown.add(Seen::Path("a".into()));
        unknown.add(Seen::Everything);
        assert_eq!(unknown.paths(), None);
    }
}
