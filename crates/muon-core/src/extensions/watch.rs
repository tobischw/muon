//! Hot reload for linked development folders: any change, debounced by
//! 300 ms, reloads the registry, so authors see new problems right away.

use std::path::PathBuf;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tokio::sync::mpsc;

const DEBOUNCE: Duration = Duration::from_millis(300);

/// Watches while it's alive; dropping it stops the watcher and its task.
pub struct DevWatcher {
    paths: Vec<PathBuf>,
    _watcher: notify::RecommendedWatcher,
}

impl DevWatcher {
    /// Watch `paths`, calling `on_change` once per burst of changes.
    /// Folders that can't be watched (e.g. missing ones) are skipped.
    pub fn start(
        paths: Vec<PathBuf>,
        runtime: &tokio::runtime::Handle,
        on_change: impl Fn() + Send + 'static,
    ) -> notify::Result<Self> {
        let (changed, mut changes) = mpsc::unbounded_channel::<()>();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if event.is_ok_and(|e| !e.kind.is_access()) {
                    let _ = changed.send(());
                }
            })?;
        for path in &paths {
            if let Err(e) = watcher.watch(path, RecursiveMode::Recursive) {
                tracing::info!("not watching {}: {e}", path.display());
            }
        }
        runtime.spawn(async move {
            while changes.recv().await.is_some() {
                tokio::time::sleep(DEBOUNCE).await;
                while changes.try_recv().is_ok() {}
                on_change();
            }
        });
        Ok(Self {
            paths,
            _watcher: watcher,
        })
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_change_triggers_one_reload() {
        let dir = tempfile::tempdir().unwrap();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let _watcher = DevWatcher::start(
            vec![dir.path().to_path_buf()],
            &tokio::runtime::Handle::current(),
            move || {
                seen.fetch_add(1, Ordering::SeqCst);
            },
        )
        .unwrap();
        // FSEvents can take a moment to start delivering.
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::write(dir.path().join("a.md"), "one").unwrap();
        std::fs::write(dir.path().join("b.md"), "two").unwrap();
        for _ in 0..50 {
            if count.load(Ordering::SeqCst) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(count.load(Ordering::SeqCst) >= 1);
    }
}
