//! Code sync with runners that don't share this disk (docs/remote-runners.md
//! §7). The desktop sends a project's HEAD as a bundle and brings back each
//! thread's branch and checkpoints. Locally it writes only
//! `refs/heads/muon/*` and `refs/muon/<thread>/*`, never the user's checkout.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use tokio::sync::Mutex;

use super::transport::{LinkError, Transport};
use crate::git::{self, bundle};
use crate::protocol::{AgentId, ProjectId};

/// Send `repo`'s HEAD to the runner, building on `sent` (the last commit it
/// got) when it can. Returns HEAD's commit.
pub(super) async fn push_head(
    transport: &dyn Transport,
    repo: &Path,
    project: &ProjectId,
    name: &str,
    sent: Option<&str>,
) -> Result<String> {
    let head = git::head(repo).await?;
    if sent == Some(head.as_str()) {
        return Ok(head);
    }
    let refs = ["HEAD".to_owned()];
    let incremental: Vec<String> = sent.into_iter().map(str::to_owned).collect();
    if let Some(bytes) = bundle::create(repo, &refs, &incremental).await? {
        match transport.push_bundle(project, name, bytes).await {
            Ok(_) => return Ok(head),
            Err(e) if is_missing_prerequisites(&e) => {}
            Err(e) => return Err(e),
        }
    }
    // The runner lost what it had (or HEAD went back to a commit it had):
    // send everything.
    let Some(bytes) = bundle::create(repo, &refs, &[]).await? else {
        bail!("Nothing to send from {}", repo.display());
    };
    transport.push_bundle(project, name, bytes).await?;
    Ok(head)
}

fn is_missing_prerequisites(e: &anyhow::Error) -> bool {
    matches!(
        e.downcast_ref::<LinkError>(),
        Some(LinkError::MissingPrerequisites)
    )
}

/// What a pull did, for the thread to be told when it matters.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Pulled {
    Nothing,
    Updated,
    /// The local branch moved on its own or is checked out, so the runner's
    /// tip is at `refs/muon/<thread>/remote` instead.
    Diverged,
}

/// Bring a thread's branch and checkpoints home into `repo`.
pub(super) async fn pull_thread(
    transport: &dyn Transport,
    repo: &Path,
    thread: &AgentId,
    branch: Option<&str>,
) -> Result<Pulled> {
    if !thread
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        bail!("Unexpected thread id {thread}");
    }
    let branch = match branch {
        Some(b) if b.starts_with("muon/") && bundle::is_valid_branch(repo, b).await => Some(b),
        Some(b) => bail!("The runner named a branch Muon doesn't write: {b}"),
        None => None,
    };
    let checkpoints = format!("refs/muon/{thread}/");
    let mut have: Vec<String> = bundle::refs_under(repo, &checkpoints)
        .await?
        .into_iter()
        .map(|(_, sha)| sha)
        .collect();
    if let Some(branch) = branch
        && let Ok(sha) = git::rev_parse(repo, &format!("refs/heads/{branch}")).await
    {
        have.push(sha);
    }
    let Some(bytes) = transport.pull_bundle(thread, have).await? else {
        return Ok(Pulled::Nothing);
    };
    let file = bundle::BundleFile::write(&bytes)?;
    if !bundle::verify(repo, &file).await? {
        bail!("The runner's bundle builds on commits this repository doesn't have");
    }
    let heads = bundle::heads(repo, &file).await?;
    let carries = |name: &str| heads.iter().any(|(n, _)| n == name);
    let wanted_checkpoints: Vec<String> = heads
        .iter()
        .filter(|(name, _)| name.starts_with(&checkpoints))
        .map(|(name, _)| format!("+{name}:{name}"))
        .collect();
    if !wanted_checkpoints.is_empty() {
        bundle::fetch(repo, &file, &wanted_checkpoints).await?;
    }
    let Some(branch) = branch.filter(|b| carries(&format!("refs/heads/{b}"))) else {
        return Ok(Pulled::Updated);
    };
    let name = format!("refs/heads/{branch}");
    // Not forced: git refuses to rewind the branch or move it under a checkout.
    if bundle::fetch(repo, &file, &[format!("{name}:{name}")])
        .await
        .is_ok()
    {
        return Ok(Pulled::Updated);
    }
    let aside = format!("+{name}:refs/muon/{thread}/remote");
    bundle::fetch(repo, &file, &[aside]).await?;
    Ok(Pulled::Diverged)
}

/// Remove what a pull wrote for a deleted thread: its checkpoints, and its
/// branch unless it's checked out somewhere.
pub(super) async fn forget_thread(repo: &Path, thread: &AgentId, branch: Option<&str>) {
    if let Err(e) = git::delete_refs(repo, &format!("refs/muon/{thread}/")).await {
        tracing::warn!("couldn't remove the checkpoints of {thread}: {e:#}");
    }
    if let Some(branch) = branch.filter(|b| b.starts_with("muon/"))
        && git::delete_branch(repo, branch).await.is_err()
    {
        tracing::info!("kept branch {branch}: it's checked out or already gone");
    }
}

/// The runner's side: one repository per desktop project, in `<data>/repos`.
pub struct RunnerRepos {
    dir: PathBuf,
    /// Held from moving a project's HEAD until the thread starting from it
    /// has its worktree.
    lock: Mutex<()>,
}

impl RunnerRepos {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self, project: &ProjectId) -> Result<PathBuf> {
        if project.is_empty()
            || !project
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            bail!("Unexpected project id {project}");
        }
        Ok(self.dir.join(project))
    }

    /// Take in a bundle of a desktop's HEAD. Returns its commit.
    pub async fn import(&self, project: &ProjectId, bytes: &[u8]) -> Result<String> {
        let repo = self.path(project)?;
        if !repo.join(".git").exists() {
            bundle::init(&repo).await?;
        }
        let file = bundle::BundleFile::write(bytes)?;
        if !bundle::verify(&repo, &file).await? {
            return Err(LinkError::MissingPrerequisites.into());
        }
        let Some((_, head)) = bundle::heads(&repo, &file)
            .await?
            .into_iter()
            .find(|(name, _)| name == "HEAD")
        else {
            bail!("The bundle has no HEAD");
        };
        // A ref keeps what the desktop sent from being collected.
        bundle::fetch(&repo, &file, &["+HEAD:refs/muon-desktop/head".to_owned()]).await?;
        Ok(head)
    }

    /// Run `start` (creating a thread) with the project's HEAD at `base`,
    /// so its worktree starts there.
    pub async fn starting_from<T>(
        &self,
        project: &ProjectId,
        base: Option<&str>,
        start: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let Some(base) = base else {
            return start.await;
        };
        let _held = self.lock.lock().await;
        bundle::detach_head(&self.path(project)?, base).await?;
        start.await
    }

    /// A bundle of a thread's branch and checkpoints without what `have` has.
    pub async fn export(
        &self,
        repo: &Path,
        thread: &AgentId,
        branch: Option<&str>,
        have: &[String],
    ) -> Result<Option<Vec<u8>>> {
        let mut refs: Vec<String> = bundle::refs_under(repo, &format!("refs/muon/{thread}/"))
            .await?
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        refs.extend(branch.map(|b| format!("refs/heads/{b}")));
        if refs.is_empty() {
            return Ok(None);
        }
        let mut known = Vec::new();
        for sha in have {
            if sha.chars().all(|c| c.is_ascii_hexdigit()) && bundle::has_commit(repo, sha).await {
                known.push(sha.clone());
            }
        }
        bundle::create(repo, &refs, &known).await
    }
}
