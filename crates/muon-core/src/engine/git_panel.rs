//! The Git panel's engine side: a project's branches and history, read from
//! what's already fetched, and sharing a thread's work as a named branch
//! (`git/share.rs` has the rules). Everything works on the project's own
//! repository on this machine.

use std::path::PathBuf;

use anyhow::{Result, anyhow, bail};

use super::{Engine, NewThread};
use crate::git::{self, browse};
use crate::protocol::{
    AgentId, AgentKind, CreateBranch, CreateBranchOutcome, FileVersions, GitBranch, GitBranchKind,
    GitBranches, GitCommitFiles, GitComparison, GitLog,
};

/// The most commits one page of history holds.
const MAX_PAGE: usize = 200;

impl Engine {
    /// The project's branches, threads' among them, each against the default branch.
    pub async fn git_branches(&self, project_id: &str) -> Result<GitBranches> {
        let repo = self.repo(project_id).await?;
        let default_branch = browse::default_branch(&repo).await;
        let refs = browse::branches(&repo, default_branch.as_deref()).await?;
        let threads = self.inner.emitter.thread_branches(project_id);
        let branches = refs
            .into_iter()
            .map(|b| GitBranch {
                thread_id: match b.kind {
                    GitBranchKind::Thread => threads.get(&b.name).cloned(),
                    _ => None,
                },
                name: b.name,
                kind: b.kind,
                head: b.head,
                ahead: b.ahead_behind.map(|(ahead, _)| ahead),
                behind: b.ahead_behind.map(|(_, behind)| behind),
                upstream: b.upstream,
            })
            .collect();
        Ok(GitBranches {
            default_branch,
            checkout: browse::checkout(&repo).await?,
            branches,
        })
    }

    /// Up to `limit` commits of `rev`'s history after the first `skip`, newest first.
    pub async fn git_log(
        &self,
        project_id: &str,
        rev: &str,
        skip: usize,
        limit: usize,
    ) -> Result<GitLog> {
        let repo = self.repo(project_id).await?;
        browse::log(&repo, rev, skip, limit.clamp(1, MAX_PAGE)).await
    }

    pub async fn git_commit_files(&self, project_id: &str, rev: &str) -> Result<GitCommitFiles> {
        browse::commit_files(&self.repo(project_id).await?, rev).await
    }

    /// `head` against `base`, as a pull request from one into the other.
    pub async fn git_compare(
        &self,
        project_id: &str,
        base: &str,
        head: &str,
    ) -> Result<GitComparison> {
        browse::compare(&self.repo(project_id).await?, base, head).await
    }

    /// A file at two commits; without `from`, it's new in `to`.
    pub async fn git_file_versions(
        &self,
        project_id: &str,
        from: Option<&str>,
        to: &str,
        path: &str,
    ) -> Result<FileVersions> {
        browse::file_versions(&self.repo(project_id).await?, from, to, path).await
    }

    /// `git fetch` for the project: its remotes' branches, nothing else.
    pub async fn git_fetch(&self, project_id: &str) -> Result<()> {
        browse::fetch(&self.repo(project_id).await?).await
    }

    /// Name the thread's current commit, on `origin`, locally or both,
    /// without checking anything out. See `git/share.rs` for what it refuses.
    pub async fn create_branch(
        &self,
        thread_id: &str,
        request: &CreateBranch,
    ) -> Result<CreateBranchOutcome> {
        let info = self
            .inner
            .emitter
            .info_of(thread_id)
            .filter(|info| info.kind == AgentKind::Thread)
            .ok_or_else(|| anyhow!("There's no thread {thread_id}"))?;
        if info.runner.is_some() {
            bail!("This thread runs on another machine. Merge it here first.");
        }
        let branch = info
            .branch
            .ok_or_else(|| anyhow!("This thread isn't on its own branch"))?;
        let repo = self.repo(&info.project_id).await?;
        git::share::create_branch(&repo, &branch, request).await
    }

    /// Start a thread whose worktree begins at `base`, any branch or commit.
    pub async fn create_thread_from(&self, new: NewThread, base: &str) -> Result<AgentId> {
        let repo = self.repo(&new.project_id).await?;
        let sha = browse::resolve(&repo, base).await?;
        self.create_thread_at(new, Some(&sha)).await
    }

    /// The project's folder, if it's a git repository.
    async fn repo(&self, project_id: &str) -> Result<PathBuf> {
        let project = self.inner.project(project_id)?;
        let path = PathBuf::from(&project.path);
        if !git::is_repo(&path).await {
            bail!("{} isn't a git repository", project.name);
        }
        Ok(path)
    }
}
