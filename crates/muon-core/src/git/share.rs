//! Sharing a thread's work under a name people choose, for a pull request or
//! a colleague: a branch pushed to `origin` and, when asked, a local one.
//!
//! Nothing here checks anything out or touches the user's branches. A branch
//! of the chosen name that already exists is only ever moved when it was made
//! from the same thread and the user confirmed it. What a thread made is
//! recorded in its own `muon/` branch's config section, which git deletes
//! with the branch: the remote branch it tracks (`branch.<muon>.merge`, as
//! `git push -u` would set it, so `git push` and `gh` find it) and the local
//! branches made from it (`branch.<muon>.muonLocalBranch`).

use std::path::Path;

use anyhow::{Result, bail};

use super::browse::ORIGIN;
use super::{git, rev_parse};
use crate::protocol::{CreateBranch, CreateBranchOutcome};

/// Lists the local branches made from a thread, in its branch's config section.
const LOCAL_BRANCHES_KEY: &str = "muonLocalBranch";

/// A branch of the chosen name, where it was looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Existing {
    Missing,
    /// Made from this thread, at this commit.
    Ours(String),
    /// Someone else's, or checked out somewhere: never moved.
    Theirs,
}

impl Existing {
    fn exists(&self) -> bool {
        *self != Existing::Missing
    }
}

/// Make `request.name` point at the tip of `thread_branch` (a `muon/`
/// branch), on `origin`, locally, or both.
pub async fn create_branch(
    repo: &Path,
    thread_branch: &str,
    request: &CreateBranch,
) -> Result<CreateBranchOutcome> {
    if !thread_branch.starts_with("muon/") {
        bail!("Only a thread's own branch can be shared this way");
    }
    if !request.push && !request.local {
        bail!("Choose where to make the branch: on origin, on this Mac, or both");
    }
    let name = check_name(repo, &request.name).await?;
    let sha = rev_parse(repo, &format!("refs/heads/{thread_branch}")).await?;

    let remote = match request.push {
        true => remote_branch(repo, thread_branch, &name).await?,
        false => Existing::Missing,
    };
    let local = match request.local {
        true => local_branch(repo, thread_branch, &name).await?,
        false => Existing::Missing,
    };
    let taken = [&remote, &local];
    if taken.iter().any(|e| e.exists()) {
        let movable = !taken.contains(&&Existing::Theirs);
        if !movable || !request.move_existing {
            return Ok(CreateBranchOutcome::Exists {
                local: local.exists(),
                remote: remote.exists(),
                movable,
            });
        }
    }

    // The network is what fails most, so the remote goes first.
    if request.push {
        push(repo, thread_branch, &name, &sha, &remote).await?;
    }
    if request.local {
        let old = match &local {
            Existing::Ours(old) => old.as_str(),
            // Empty: the branch must not exist yet.
            _ => "",
        };
        let target = format!("refs/heads/{name}");
        let message = format!("muon: branch from {thread_branch}");
        git(repo, &["update-ref", "-m", &message, &target, &sha, old]).await?;
        if local == Existing::Missing {
            let key = format!("branch.{thread_branch}.{LOCAL_BRANCHES_KEY}");
            git(repo, &["config", "--add", &key, &name]).await?;
        }
    }
    Ok(CreateBranchOutcome::Created {
        name,
        sha,
        pushed_to: request.push.then(|| ORIGIN.to_owned()),
        local: request.local,
    })
}

/// The name, trimmed, if git takes it as a branch name and it isn't Muon's.
async fn check_name(repo: &Path, name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Name the branch");
    }
    if name.starts_with('-') || name == "HEAD" {
        bail!("{name} can't be a branch name");
    }
    if name.starts_with("muon/") {
        bail!("Branches under muon/ are Muon's own. Pick another name.");
    }
    if git(repo, &["check-ref-format", "--branch", name])
        .await
        .is_err()
    {
        bail!("{name} can't be a branch name");
    }
    Ok(name.to_owned())
}

/// `name` on `origin`: ours when it's the remote branch the thread tracks.
async fn remote_branch(repo: &Path, thread_branch: &str, name: &str) -> Result<Existing> {
    let remotes = git(repo, &["remote"]).await?;
    if !remotes.lines().any(|r| r == ORIGIN) {
        bail!("This project has no remote named {ORIGIN}");
    }
    let target = format!("refs/heads/{name}");
    let listed = git(repo, &["ls-remote", "--heads", ORIGIN, &target]).await?;
    let Some(sha) = listed
        .lines()
        .find_map(|l| l.split_once('\t').filter(|(_, r)| *r == target))
        .map(|(sha, _)| sha.to_owned())
    else {
        return Ok(Existing::Missing);
    };
    let tracked = config(repo, &format!("branch.{thread_branch}.remote")).await;
    let merge = config(repo, &format!("branch.{thread_branch}.merge")).await;
    let ours = tracked.as_deref() == Some(ORIGIN) && merge.as_deref() == Some(target.as_str());
    Ok(if ours {
        Existing::Ours(sha)
    } else {
        Existing::Theirs
    })
}

/// `name` here: ours when it was made from this thread and isn't checked out.
async fn local_branch(repo: &Path, thread_branch: &str, name: &str) -> Result<Existing> {
    let target = format!("refs/heads/{name}");
    let Ok(sha) = rev_parse(repo, &target).await else {
        return Ok(Existing::Missing);
    };
    let key = format!("branch.{thread_branch}.{LOCAL_BRANCHES_KEY}");
    let made = git(repo, &["config", "--get-all", &key])
        .await
        .unwrap_or_default();
    let ours = made.lines().any(|l| l == name);
    Ok(if ours && !checked_out(repo, &target).await? {
        Existing::Ours(sha)
    } else {
        Existing::Theirs
    })
}

/// Whether some worktree, the user's checkout included, has `full_ref` checked out.
async fn checked_out(repo: &Path, full_ref: &str) -> Result<bool> {
    let list = git(repo, &["worktree", "list", "--porcelain"]).await?;
    Ok(list
        .lines()
        .any(|l| l.strip_prefix("branch ") == Some(full_ref)))
}

async fn config(repo: &Path, key: &str) -> Option<String> {
    let value = git(repo, &["config", "--get", key]).await.ok()?;
    Some(value.trim().to_owned())
}

/// Push `sha` as `name` to `origin`, only if the branch there is still what
/// was seen (missing, or the thread's own at that commit), then make it the
/// thread branch's upstream.
async fn push(
    repo: &Path,
    thread_branch: &str,
    name: &str,
    sha: &str,
    seen: &Existing,
) -> Result<()> {
    let target = format!("refs/heads/{name}");
    let expected = match seen {
        Existing::Ours(old) => old.as_str(),
        // Empty: the branch must not exist yet.
        _ => "",
    };
    let lease = format!("--force-with-lease={target}:{expected}");
    let refspec = format!("{sha}:{target}");
    git(repo, &["push", "--quiet", &lease, ORIGIN, &refspec]).await?;
    git(
        repo,
        &["config", &format!("branch.{thread_branch}.remote"), ORIGIN],
    )
    .await?;
    git(
        repo,
        &["config", &format!("branch.{thread_branch}.merge"), &target],
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::browse::tests::{Repos, commit, current, repos, run};
    use super::*;

    const THREAD: &str = "muon/fix-it-ab12";

    fn request(name: &str, push: bool, local: bool) -> CreateBranch {
        CreateBranch {
            name: name.into(),
            push,
            local,
            move_existing: false,
        }
    }

    async fn sha(dir: &Path, rev: &str) -> String {
        run(dir, &["rev-parse", rev]).await.trim().to_owned()
    }

    async fn remote_sha(r: &Repos, name: &str) -> Option<String> {
        let out = run(
            &r.origin,
            &[
                "for-each-ref",
                "--format=%(objectname)",
                &format!("refs/heads/{name}"),
            ],
        )
        .await;
        let out = out.trim();
        (!out.is_empty()).then(|| out.to_owned())
    }

    #[tokio::test]
    async fn pushing_makes_no_local_branch_and_switches_nothing() {
        let r = repos().await;
        let thread_tip = sha(&r.clone, THREAD).await;
        let branches_before = run(&r.clone, &["for-each-ref", "refs/heads"]).await;

        let outcome = create_branch(&r.clone, THREAD, &request("share/fix-up", true, false))
            .await
            .unwrap();
        assert_eq!(
            outcome,
            CreateBranchOutcome::Created {
                name: "share/fix-up".into(),
                sha: thread_tip.clone(),
                pushed_to: Some("origin".into()),
                local: false,
            }
        );
        assert_eq!(remote_sha(&r, "share/fix-up").await, Some(thread_tip));
        assert_eq!(
            run(&r.clone, &["for-each-ref", "refs/heads"]).await,
            branches_before,
            "no local branch made or moved"
        );
        assert_eq!(current(&r.clone).await, "main");
        assert_eq!(
            run(
                &r.clone,
                &["rev-parse", "--abbrev-ref", &format!("{THREAD}@{{u}}")]
            )
            .await
            .trim(),
            "origin/share/fix-up",
            "the thread's branch tracks it"
        );
    }

    #[tokio::test]
    async fn someone_elses_branch_is_never_moved() {
        let r = repos().await;
        let main = sha(&r.clone, "main").await;
        let feature = remote_sha(&r, "feature").await;
        for (name, push, local) in [
            ("feature", true, false),
            ("main", false, true),
            ("topic", true, true),
        ] {
            let mut ask = request(name, push, local);
            ask.move_existing = true;
            let outcome = create_branch(&r.clone, THREAD, &ask).await.unwrap();
            let CreateBranchOutcome::Exists { movable, .. } = outcome else {
                panic!("{name}: {outcome:?}");
            };
            assert!(!movable, "{name}");
        }
        assert_eq!(sha(&r.clone, "main").await, main);
        assert_eq!(remote_sha(&r, "feature").await, feature);
    }

    #[tokio::test]
    async fn an_existing_name_is_refused_until_moving_it_is_confirmed() {
        let r = repos().await;
        let first = request("share/fix-it", true, true);
        create_branch(&r.clone, THREAD, &first).await.unwrap();

        // The thread moves on.
        run(&r.clone, &["checkout", "-q", THREAD]).await;
        let newer = commit(&r.clone, "c.txt", "c\n", "More").await;
        run(&r.clone, &["checkout", "-q", "main"]).await;

        let again = create_branch(&r.clone, THREAD, &first).await.unwrap();
        assert_eq!(
            again,
            CreateBranchOutcome::Exists {
                local: true,
                remote: true,
                movable: true
            }
        );
        assert_ne!(sha(&r.clone, "share/fix-it").await, newer, "not moved yet");

        let confirmed = CreateBranch {
            move_existing: true,
            ..first
        };
        create_branch(&r.clone, THREAD, &confirmed).await.unwrap();
        assert_eq!(sha(&r.clone, "share/fix-it").await, newer);
        assert_eq!(remote_sha(&r, "share/fix-it").await, Some(newer));
    }

    #[tokio::test]
    async fn another_threads_branch_or_a_checked_out_one_is_not_ours() {
        let r = repos().await;
        run(&r.clone, &["branch", "muon/other-cd34", "main"]).await;
        create_branch(&r.clone, "muon/other-cd34", &request("shared", false, true))
            .await
            .unwrap();
        let mut ask = request("shared", false, true);
        ask.move_existing = true;
        assert!(matches!(
            create_branch(&r.clone, THREAD, &ask).await.unwrap(),
            CreateBranchOutcome::Exists { movable: false, .. }
        ));

        // The user checked out the branch a thread made: it's theirs now.
        create_branch(&r.clone, THREAD, &request("mine", false, true))
            .await
            .unwrap();
        run(&r.clone, &["checkout", "-q", "mine"]).await;
        let mut ask = request("mine", false, true);
        ask.move_existing = true;
        assert!(matches!(
            create_branch(&r.clone, THREAD, &ask).await.unwrap(),
            CreateBranchOutcome::Exists { movable: false, .. }
        ));
    }

    #[tokio::test]
    async fn bad_names_are_refused() {
        let r = repos().await;
        for name in [
            "",
            "  ",
            "-f",
            "muon/x",
            "HEAD",
            "has space",
            "a..b",
            "x.lock",
        ] {
            assert!(
                create_branch(&r.clone, THREAD, &request(name, false, true))
                    .await
                    .is_err(),
                "{name:?}"
            );
        }
        assert!(
            create_branch(&r.clone, "main", &request("x", false, true))
                .await
                .is_err(),
            "only a thread's branch"
        );
        assert!(
            create_branch(&r.clone, THREAD, &request("x", false, false))
                .await
                .is_err(),
            "somewhere to make it"
        );
    }
}
