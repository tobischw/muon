//! Conversations about one file. The message that starts one names the file for
//! the model ("Focus file: …") instead of carrying its contents, since the agent
//! can read it. The file's starting point is kept so the UI can show what changed
//! and the user can discard it: the base commit for a thread in its own worktree,
//! otherwise a copy of the file taken when the conversation started.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::agent::{Agent, UserMessage};
use super::{Engine, Inner};
use crate::git;
use crate::protocol::{ARTIFACT_PREFIX, AgentEvent};
use crate::tools::Roots;

/// A file as a conversation about it found it, for threads without a base commit.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct FocusStart {
    /// None when the file didn't exist yet.
    pub text: Option<String>,
}

impl Inner {
    /// Names `path` in `message` for the model and, for a thread without a base
    /// commit, keeps the file as it is now (unless an earlier conversation did).
    pub(super) fn focus_message(
        &self,
        thread: &str,
        roots: &Roots,
        has_base: bool,
        path: &str,
        message: &mut UserMessage,
    ) -> Result<()> {
        if path.starts_with(ARTIFACT_PREFIX) {
            bail!("Only project files can be the subject of a conversation");
        }
        let full = roots.resolve(path).map_err(|e| anyhow!(e))?;
        if !has_base {
            self.keep_focus_start(thread, path, &full)?;
        }
        message
            .attached
            .blocks
            .push(json!({ "type": "text", "text": format!("Focus file: {path}") }));
        Ok(())
    }

    fn keep_focus_start(&self, thread: &str, path: &str, full: &Path) -> Result<()> {
        let saved = self
            .store
            .focus_dir(&thread.to_owned())
            .join(snapshot_name(path));
        if saved.exists() {
            return Ok(());
        }
        let start = FocusStart {
            text: std::fs::read_to_string(full).ok(),
        };
        std::fs::create_dir_all(saved.parent().expect("focus dir"))
            .context("Couldn't create the thread's focus folder")?;
        std::fs::write(&saved, serde_json::to_vec(&start)?)
            .with_context(|| format!("Couldn't keep a copy of {path}"))
    }

    /// The file as the thread's first conversation about it found it, if a copy was kept.
    pub(super) fn focus_start(&self, thread: &str, path: &str) -> Option<FocusStart> {
        let saved = self
            .store
            .focus_dir(&thread.to_owned())
            .join(snapshot_name(path));
        serde_json::from_slice(&std::fs::read(saved).ok()?).ok()
    }

    pub(super) fn announce_focus(&self, agent: &Agent, path: &str) {
        let path = path.to_owned();
        agent.emit(&self.emitter, AgentEvent::FileFocused { path });
    }
}

impl Engine {
    /// Restores a file to where its thread started: the base commit in a
    /// worktree, else the copy kept when a conversation about it began.
    pub async fn discard_file_changes(&self, agent_id: &str, path: &str) -> Result<()> {
        let thread = self.inner.thread_of(agent_id)?;
        if path.starts_with(ARTIFACT_PREFIX) {
            bail!("Artifacts have no earlier version to restore");
        }
        let full = self
            .inner
            .roots(&thread)
            .resolve_for_write(path)
            .map_err(|e| anyhow!(e))?;
        let base = thread.conversation.lock().await.base_sha.clone();
        match base {
            Some(base) => git::restore_path(&thread.cwd(), &base, path).await?,
            None => {
                let start = self
                    .inner
                    .focus_start(&thread.info.id, path)
                    .ok_or_else(|| anyhow!("Muon has no earlier copy of {path} to restore"))?;
                restore(&full, start.text.as_deref())
                    .with_context(|| format!("Couldn't restore {path}"))?;
            }
        }
        let path = path.to_owned();
        thread.emit(&self.inner.emitter, AgentEvent::FileDiscarded { path });
        Ok(())
    }
}

fn restore(full: &Path, text: Option<&str>) -> std::io::Result<()> {
    match text {
        Some(text) => {
            if let Some(dir) = full.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(full, text)
        }
        None => match std::fs::remove_file(full) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// One flat, reversible file name per worktree path.
fn snapshot_name(path: &str) -> String {
    let escaped = path.replace('%', "%25").replace('/', "%2F");
    format!("{escaped}.json")
}

/// A thread about a file is named after it.
pub(super) fn file_title(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_names_are_flat_and_distinct() {
        assert_eq!(snapshot_name("src/a.rs"), "src%2Fa.rs.json");
        assert_ne!(snapshot_name("a%2Fb"), snapshot_name("a/b"));
    }

    #[test]
    fn titles_are_the_file_name() {
        assert_eq!(file_title("src/lib/api.ts"), "api.ts");
        assert_eq!(file_title("README.md"), "README.md");
    }

    #[test]
    fn restoring_writes_or_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("deep/a.txt");
        restore(&file, Some("hi\n")).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "hi\n");
        restore(&file, None).unwrap();
        assert!(!file.exists());
        restore(&file, None).unwrap();
    }
}
