//! Moving commits between repositories as git bundles: how code travels to
//! and from runners that don't share this disk (docs/remote-runners.md §7).

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::git;

/// A bundle written to a temporary file, deleted when dropped.
pub struct BundleFile(PathBuf);

impl BundleFile {
    pub fn write(bytes: &[u8]) -> Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "muon-bundle-{}.bundle",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::write(&path, bytes)?;
        Ok(Self(path))
    }

    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for BundleFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A bundle of `refs` without what `exclude` already has; `None` when
/// that leaves nothing to send. Only reads `repo`.
pub async fn create(repo: &Path, refs: &[String], exclude: &[String]) -> Result<Option<Vec<u8>>> {
    let file = BundleFile::write(&[])?;
    let target = file.path();
    let mut args = vec!["bundle", "create", "-q", target.as_str()];
    args.extend(refs.iter().map(String::as_str));
    if !exclude.is_empty() {
        args.push("--not");
        args.extend(exclude.iter().map(String::as_str));
    }
    match git(repo, &args).await {
        Ok(_) => Ok(Some(std::fs::read(&file.0)?)),
        Err(e) if e.to_string().contains("empty bundle") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Whether `repo` has everything `bundle` builds on.
pub async fn verify(repo: &Path, bundle: &BundleFile) -> Result<bool> {
    match git(repo, &["bundle", "verify", "-q", &bundle.path()]).await {
        Ok(_) => Ok(true),
        Err(e) if e.to_string().contains("prerequisite") => Ok(false),
        Err(e) => Err(e),
    }
}

/// The refs a bundle carries, as (name, sha).
pub async fn heads(repo: &Path, bundle: &BundleFile) -> Result<Vec<(String, String)>> {
    let out = git(repo, &["bundle", "list-heads", &bundle.path()]).await?;
    Ok(out
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(sha, name)| (name.to_owned(), sha.to_owned()))
        .collect())
}

/// Fetch `refspecs` from a verified bundle into `repo`.
pub async fn fetch(repo: &Path, bundle: &BundleFile, refspecs: &[String]) -> Result<()> {
    let source = bundle.path();
    let mut args = vec![
        "fetch",
        "-q",
        "--no-tags",
        "--no-write-fetch-head",
        source.as_str(),
    ];
    args.extend(refspecs.iter().map(String::as_str));
    git(repo, &args).await?;
    Ok(())
}

pub async fn has_commit(repo: &Path, sha: &str) -> bool {
    let spec = format!("{sha}^{{commit}}");
    git(repo, &["cat-file", "-e", &spec]).await.is_ok()
}

/// Refs under `prefix` (e.g. `refs/muon/t_1/`), as (name, sha).
pub async fn refs_under(repo: &Path, prefix: &str) -> Result<Vec<(String, String)>> {
    let out = git(
        repo,
        &["for-each-ref", "--format=%(refname) %(objectname)", prefix],
    )
    .await?;
    Ok(out
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(name, sha)| (name.to_owned(), sha.to_owned()))
        .collect())
}

/// Whether `name` is a well-formed branch name.
pub async fn is_valid_branch(repo: &Path, name: &str) -> bool {
    git(repo, &["check-ref-format", "--branch", name])
        .await
        .is_ok()
}

/// An empty repository for a runner's copy of a project.
pub async fn init(dir: &Path) -> Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    git(dir, &["init", "-q"]).await?;
    Ok(())
}

/// Point `repo`'s HEAD at `sha`, detached. Only for a runner's own copy,
/// whose HEAD is where its new threads start; nobody works in it.
pub async fn detach_head(repo: &Path, sha: &str) -> Result<()> {
    if !has_commit(repo, sha).await {
        bail!("This runner doesn't have commit {sha}");
    }
    git(repo, &["update-ref", "--no-deref", "HEAD", sha]).await?;
    Ok(())
}
