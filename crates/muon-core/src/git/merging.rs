//! A thread's branch against the branch it merges into. Comparing only
//! reads: conflicts are predicted with `git merge-tree`, which merges in the
//! object database and never in a checkout.

use std::path::Path;

use anyhow::{Context, Result};

use super::{current_branch, git, git_output, head};

/// The branch a project's checkout is on, which merges go into, and its commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub branch: String,
    pub sha: String,
}

/// Where `repo`'s checkout is; `None` on a detached HEAD or before a first commit.
pub async fn target(repo: &Path) -> Option<Target> {
    let branch = current_branch(repo).await?;
    let sha = head(repo).await.ok()?;
    Some(Target { branch, sha })
}

/// `branch` against `target`: commits only it has (ahead), and commits only
/// `target` has (behind). Merge commits don't count: merging a thread into
/// `target` leaves it nothing behind, and bringing `target` in leaves it
/// only its own work ahead.
pub async fn ahead_behind(repo: &Path, target: &str, branch: &str) -> Result<(u32, u32)> {
    let range = format!("{target}...{branch}");
    let args = ["rev-list", "--left-right", "--count", "--no-merges", &range];
    let out = git(repo, &args).await?;
    let (behind, ahead) = out
        .trim()
        .split_once('\t')
        .context("unexpected rev-list output")?;
    Ok((ahead.parse()?, behind.parse()?))
}

/// How many files merging `branch` into `target` would conflict in, without
/// touching any checkout. `None` when this git can't tell (it's older than 2.38).
pub async fn predict_conflicts(repo: &Path, target: &str, branch: &str) -> Result<Option<u32>> {
    let args = [
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        "-z",
        target,
        branch,
    ];
    let out = git_output(repo, &args).await?;
    match out.status.code() {
        // The merged tree's id, then each conflicted file.
        Some(0 | 1) => {
            let fields = String::from_utf8_lossy(&out.stdout);
            let files = fields.split('\0').skip(1).filter(|f| !f.is_empty());
            Ok(Some(files.count() as u32))
        }
        _ => {
            let error = String::from_utf8_lossy(&out.stderr);
            tracing::debug!("merge-tree can't predict conflicts: {}", error.trim());
            Ok(None)
        }
    }
}

/// The newest commit both `a` and `b` have.
pub async fn merge_base(repo: &Path, a: &str, b: &str) -> Result<String> {
    Ok(git(repo, &["merge-base", a, b]).await?.trim().to_owned())
}

/// Whether `ancestor` is `of` or in its history.
pub async fn is_ancestor(repo: &Path, ancestor: &str, of: &str) -> bool {
    git(repo, &["merge-base", "--is-ancestor", ancestor, of])
        .await
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(dir: &Path, args: &[&str]) {
        git(dir, args).await.unwrap();
    }

    /// A repo on `main` with a `muon/t` branch checked out in a worktree.
    async fn repo_with_thread() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        run(&repo, &["init", "-q", "-b", "main"]).await;
        run(&repo, &["config", "user.email", "t@example.com"]).await;
        run(&repo, &["config", "user.name", "t"]).await;
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        std::fs::write(repo.join("b.txt"), "one\n").unwrap();
        run(&repo, &["add", "-A"]).await;
        run(&repo, &["commit", "-qm", "init"]).await;
        let tree = dir.path().join("tree");
        super::super::add_worktree(&repo, &tree, "muon/t", "HEAD")
            .await
            .unwrap();
        (dir, tree)
    }

    async fn commit(dir: &Path, file: &str, text: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        run(dir, &["commit", "-qam", file]).await;
    }

    #[tokio::test]
    async fn counts_and_predicts_without_touching_the_checkout() {
        let (dir, tree) = repo_with_thread().await;
        let repo = dir.path().join("repo");
        let Target { branch, sha } = target(&repo).await.unwrap();
        assert_eq!(branch, "main");

        commit(&tree, "a.txt", "thread\n").await;
        commit(&tree, "b.txt", "thread\n").await;
        assert_eq!(ahead_behind(&repo, "main", "muon/t").await.unwrap(), (2, 0));
        assert_eq!(
            predict_conflicts(&repo, "main", "muon/t").await.unwrap(),
            Some(0)
        );

        commit(&repo, "a.txt", "main\n").await;
        assert_eq!(ahead_behind(&repo, "main", "muon/t").await.unwrap(), (2, 1));
        assert_eq!(
            predict_conflicts(&repo, "main", "muon/t").await.unwrap(),
            Some(1)
        );
        // Still on main, one commit on from where it was, and clean.
        assert_ne!(head(&repo).await.unwrap(), sha);
        assert_eq!(current_branch(&repo).await.as_deref(), Some("main"));
        assert!(super::super::is_clean(&repo).await.unwrap());
    }

    #[tokio::test]
    async fn the_base_of_a_branch_and_its_ancestors() {
        let (dir, tree) = repo_with_thread().await;
        let repo = dir.path().join("repo");
        let start = head(&repo).await.unwrap();
        commit(&tree, "a.txt", "thread\n").await;
        commit(&repo, "b.txt", "main\n").await;
        assert_eq!(merge_base(&repo, "main", "muon/t").await.unwrap(), start);
        assert!(is_ancestor(&repo, &start, "main").await);
        assert!(!is_ancestor(&repo, "main", "muon/t").await);
    }
}
