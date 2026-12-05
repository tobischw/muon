//! The code an agent works on: diffs, files, search, artifacts, commit, merge.
//!
//! Every query accepts any agent id and works on that agent's thread, so
//! subagents share their thread's worktree, base commit and artifacts.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use regex::RegexBuilder;

use super::Engine;
use super::agent::Conversation;
use crate::protocol::{
    ARTIFACT_PREFIX, AgentEvent, ArtifactFile, ChangedFile, FileVersions, SearchHit, SearchOptions,
};
use crate::tools::search_contents;
use crate::{assets, git};

/// Most results a code search returns.
const MAX_SEARCH_HITS: usize = 500;
/// Most files listed for a non-git folder.
const MAX_LISTED_FILES: usize = 20_000;

impl Engine {
    pub async fn changes(&self, agent_id: &str) -> Result<Vec<ChangedFile>> {
        let thread = self.inner.thread_of(agent_id)?;
        let base = thread.conversation.lock().await.base_sha.clone();
        match base {
            Some(base) => git::changes(&thread.cwd(), &base).await,
            None => Ok(Vec::new()),
        }
    }

    /// A file at the thread's base commit and now. Artifacts have no base; a
    /// thread without a base commit compares against the copy kept when a
    /// conversation about the file began, if there is one.
    pub async fn file_versions(&self, agent_id: &str, path: &str) -> Result<FileVersions> {
        let thread = self.inner.thread_of(agent_id)?;
        let full = self
            .inner
            .roots(&thread)
            .resolve(path)
            .map_err(|e| anyhow!(e))?;
        let base = thread.conversation.lock().await.base_sha.clone();
        let original = match base {
            _ if path.starts_with(ARTIFACT_PREFIX) => String::new(),
            Some(base) => git::show(&thread.cwd(), &base, path).await,
            None => self
                .inner
                .focus_start(&thread.info.id, path)
                .and_then(|start| start.text)
                .unwrap_or_default(),
        };
        let modified = tokio::fs::read_to_string(&full).await.unwrap_or_default();
        Ok(FileVersions {
            path: path.to_owned(),
            original,
            modified,
        })
    }

    /// The files one turn changed: between the checkpoint before it (or the
    /// base commit) and its own.
    pub async fn turn_changes(&self, agent_id: &str, turn: u32) -> Result<Vec<ChangedFile>> {
        let thread = self.inner.thread_of(agent_id)?;
        let (from, to) = turn_range(&*thread.conversation.lock().await, turn)?;
        git::changes_between(&thread.cwd(), &from, &to).await
    }

    /// A file before and after one turn.
    pub async fn turn_file_versions(
        &self,
        agent_id: &str,
        turn: u32,
        path: &str,
    ) -> Result<FileVersions> {
        let thread = self.inner.thread_of(agent_id)?;
        let (from, to) = turn_range(&*thread.conversation.lock().await, turn)?;
        let cwd = thread.cwd();
        Ok(FileVersions {
            path: path.to_owned(),
            original: git::show(&cwd, &from, path).await,
            modified: git::show(&cwd, &to, path).await,
        })
    }

    pub async fn list_files(&self, agent_id: &str) -> Result<Vec<String>> {
        let cwd = self.inner.thread_of(agent_id)?.cwd();
        if git::is_repo(&cwd).await {
            return git::list_files(&cwd).await;
        }
        Ok(tokio::task::spawn_blocking(move || {
            files_under(&cwd, true)
                .filter_map(|path| {
                    path.strip_prefix(&cwd)
                        .ok()
                        .map(|p| p.to_string_lossy().into_owned())
                })
                .take(MAX_LISTED_FILES)
                .collect()
        })
        .await?)
    }

    pub async fn read_file(&self, agent_id: &str, path: &str) -> Result<String> {
        let thread = self.inner.thread_of(agent_id)?;
        let full = self
            .inner
            .roots(&thread)
            .resolve(path)
            .map_err(|e| anyhow!(e))?;
        tokio::fs::read_to_string(&full)
            .await
            .with_context(|| format!("Cannot read {path}"))
    }

    /// An image (worktree or artifact) as a `data:` URL, for previews.
    pub async fn read_asset(&self, agent_id: &str, path: &str) -> Result<String> {
        let thread = self.inner.thread_of(agent_id)?;
        let full = self
            .inner
            .roots(&thread)
            .resolve(path)
            .map_err(|e| anyhow!(e))?;
        assets::data_url(&full)
            .await
            .ok_or_else(|| anyhow!("{path} isn't a previewable image"))
    }

    /// Search file contents in the thread's worktree (gitignore-aware).
    pub async fn search_code(
        &self,
        agent_id: &str,
        query: &str,
        options: SearchOptions,
    ) -> Result<Vec<SearchHit>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let thread = self.inner.thread_of(agent_id)?;
        let roots = self.inner.roots(&thread);
        let pattern = if options.regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let regex = RegexBuilder::new(&pattern)
            .case_insensitive(!options.case_sensitive)
            .build()
            .context("Invalid search pattern")?;
        let found = tokio::task::spawn_blocking(move || {
            search_contents(&roots, &roots.cwd, &regex, None, MAX_SEARCH_HITS)
        })
        .await?;
        Ok(found.hits)
    }

    /// The thread's session artifacts, newest first.
    pub async fn list_artifacts(&self, agent_id: &str) -> Result<Vec<ArtifactFile>> {
        let thread = self.inner.thread_of(agent_id)?;
        let roots = self.inner.roots(&thread);
        Ok(tokio::task::spawn_blocking(move || {
            let mut artifacts: Vec<ArtifactFile> = files_under(&roots.artifacts, false)
                .filter_map(|path| {
                    let meta = path.metadata().ok()?;
                    let modified_at = meta
                        .modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_millis();
                    Some(ArtifactFile {
                        path: roots.display(&path),
                        bytes: meta.len(),
                        modified_at: modified_at as u64,
                    })
                })
                .collect();
            artifacts.sort_by_key(|a| std::cmp::Reverse(a.modified_at));
            artifacts
        })
        .await?)
    }

    /// Delete one of the thread's artifacts. Only `artifact:` paths; worktree files are the
    /// project's and change through agents or git.
    pub async fn delete_artifact(&self, agent_id: &str, path: &str) -> Result<()> {
        if !path.starts_with(ARTIFACT_PREFIX) {
            bail!("Only artifacts can be deleted here");
        }
        let thread = self.inner.thread_of(agent_id)?;
        let file = self
            .inner
            .roots(&thread)
            .resolve(path)
            .map_err(|e| anyhow!(e))?;
        if file.is_dir() {
            bail!("{path} is a folder");
        }
        tokio::fs::remove_file(&file)
            .await
            .with_context(|| format!("Couldn't delete {path}"))?;
        thread.emit(
            &self.inner.emitter,
            AgentEvent::ArtifactDeleted {
                path: path.to_owned(),
            },
        );
        Ok(())
    }

    pub async fn commit(&self, agent_id: &str, message: &str) -> Result<String> {
        let thread = self.inner.thread_of(agent_id)?;
        if thread.info.branch.is_none() {
            bail!("This thread isn't on its own branch");
        }
        git::commit_all(&thread.cwd(), message).await
    }

    /// Merge the thread's branch into the project's current branch.
    pub async fn merge(&self, agent_id: &str) -> Result<String> {
        let thread = self.inner.thread_of(agent_id)?;
        let branch = thread
            .info
            .branch
            .as_deref()
            .ok_or_else(|| anyhow!("This thread isn't on its own branch"))?;
        if !git::is_clean(&thread.cwd()).await? {
            bail!("Commit the thread's changes before merging");
        }
        let project = self.inner.project(&thread.info.project_id)?;
        // The user's merge into their own checkout runs their hooks, as git does.
        let merged = git::merge(Path::new(&project.path), branch, git::Hooks::User).await?;
        self.inner.after_merge(&thread, branch);
        Ok(merged)
    }
}

/// Files below `dir`. With `respect_ignores`, .gitignore and hidden files are skipped.
/// The commits a turn starts and ends at: the latest checkpoint before it (or
/// the base commit), and its own checkpoint.
fn turn_range(conversation: &Conversation, turn: u32) -> Result<(String, String)> {
    let to = conversation
        .checkpoints
        .get(&turn)
        .ok_or_else(|| anyhow!("Turn {turn} has no checkpoint"))?;
    let from = conversation
        .checkpoints
        .range(..turn)
        .next_back()
        .map(|(_, sha)| sha)
        .or(conversation.base_sha.as_ref())
        .ok_or_else(|| anyhow!("Turn {turn} has nothing to compare with"))?;
    Ok((from.clone(), to.clone()))
}

fn files_under(dir: &Path, respect_ignores: bool) -> impl Iterator<Item = std::path::PathBuf> {
    ignore::WalkBuilder::new(dir)
        .standard_filters(respect_ignores)
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(ignore::DirEntry::into_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_runs_from_the_checkpoint_before_it_or_the_base() {
        let mut conversation = Conversation {
            base_sha: Some("base".into()),
            ..Conversation::default()
        };
        conversation.checkpoints.insert(1, "one".into());
        conversation.checkpoints.insert(3, "three".into());

        let range = |turn| turn_range(&conversation, turn).ok();
        assert_eq!(range(1), Some(("base".into(), "one".into())));
        // Turn 2 left no checkpoint (e.g. checkpoints were off then).
        assert_eq!(range(3), Some(("one".into(), "three".into())));
        assert_eq!(range(2), None);
    }
}
