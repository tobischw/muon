//! Reading a project's branches and history for the Git panel. Everything
//! here only reads, from what's already fetched, except [`fetch`]. Nothing
//! checks anything out or takes git's optional locks, so browsing never
//! competes with the user's own git.

use std::path::Path;

use anyhow::{Context, Result, bail};

use super::{changes_between, git, rev_parse, show};
use crate::protocol::{
    FileVersions, GitBranchKind, GitCheckout, GitCommit, GitCommitFiles, GitComparison, GitLog,
};

/// Separates fields in git's formatted output; subjects can't contain it.
const FIELD: char = '\u{1f}';
/// `--format` fields of a commit, in [`parse_commit`]'s order.
const COMMIT_FORMAT: &str = "%H%x1f%s%x1f%an%x1f%ct";
/// The remote Muon shows and shares with.
pub const ORIGIN: &str = "origin";
/// Past this many branches, an old git without `%(ahead-behind)` counts no more.
const MAX_COUNTED_ONE_BY_ONE: usize = 200;

/// A branch as git has it, before the engine finds its thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRef {
    pub name: String,
    pub kind: GitBranchKind,
    pub head: GitCommit,
    pub upstream: Option<String>,
    /// Against the default branch: (ahead, behind).
    pub ahead_behind: Option<(u32, u32)>,
}

/// Local branches, then remote ones, each compared with `base` (a branch
/// name from [`default_branch`]) when given. `muon/` branches are threads'.
pub async fn branches(repo: &Path, base: Option<&str>) -> Result<Vec<BranchRef>> {
    let base_ref = base.map(qualified);
    let fields = "%(refname)%1f%(objectname)%1f%(contents:subject)%1f%(authorname)%1f%(committerdate:unix)%1f%(upstream:short)%1f%(symref)";
    let list = |counted: bool| {
        let mut format = format!("--format={fields}");
        if let (true, Some(base)) = (counted, &base_ref) {
            format.push_str(&format!("%1f%(ahead-behind:{base})"));
        }
        async move {
            git(
                repo,
                &["for-each-ref", &format, "refs/heads", "refs/remotes"],
            )
            .await
        }
    };
    // `%(ahead-behind)` counts every branch in one walk, but only since git 2.41.
    let (out, counted) = match list(true).await {
        Ok(out) => (out, true),
        Err(_) if base_ref.is_some() => (list(false).await?, false),
        Err(e) => return Err(e),
    };
    let mut refs: Vec<BranchRef> = out.lines().filter_map(parse_branch).collect();
    if let (false, Some(base)) = (counted, &base_ref) {
        for branch in refs.iter_mut().take(MAX_COUNTED_ONE_BY_ONE) {
            branch.ahead_behind = ahead_behind(repo, base, &qualified_ref(branch)).await.ok();
        }
    }
    // The default branch has nothing to say against itself.
    if let Some(base) = base {
        refs.iter_mut()
            .filter(|b| b.name == base)
            .for_each(|b| b.ahead_behind = None);
    }
    Ok(refs)
}

/// `name` as a full ref: remote branches start with a remote's name.
fn qualified(name: &str) -> String {
    if name.starts_with(&format!("{ORIGIN}/")) {
        format!("refs/remotes/{name}")
    } else {
        format!("refs/heads/{name}")
    }
}

fn qualified_ref(branch: &BranchRef) -> String {
    match branch.kind {
        GitBranchKind::Remote => format!("refs/remotes/{}", branch.name),
        _ => format!("refs/heads/{}", branch.name),
    }
}

fn parse_branch(line: &str) -> Option<BranchRef> {
    let mut fields = line.split(FIELD);
    let refname = fields.next()?;
    let sha = fields.next()?;
    let subject = fields.next()?;
    let author = fields.next()?;
    let at = fields.next()?;
    let upstream = fields.next()?;
    let symref = fields.next()?;
    // `origin/HEAD` only points at another branch.
    if !symref.is_empty() {
        return None;
    }
    let (name, kind) = if let Some(name) = refname.strip_prefix("refs/heads/") {
        let kind = if name.starts_with("muon/") {
            GitBranchKind::Thread
        } else {
            GitBranchKind::Local
        };
        (name, kind)
    } else {
        (
            refname.strip_prefix("refs/remotes/")?,
            GitBranchKind::Remote,
        )
    };
    let ahead_behind = fields.next().and_then(|counts| {
        let (ahead, behind) = counts.split_once(' ')?;
        Some((ahead.parse().ok()?, behind.parse().ok()?))
    });
    Some(BranchRef {
        name: name.to_owned(),
        kind,
        head: GitCommit {
            sha: sha.to_owned(),
            subject: subject.to_owned(),
            author: author.to_owned(),
            at: at.parse::<u64>().unwrap_or(0) * 1000,
        },
        upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
        ahead_behind,
    })
}

/// Commits `head` has that `base` doesn't, and the reverse.
async fn ahead_behind(repo: &Path, base: &str, head: &str) -> Result<(u32, u32)> {
    let range = format!("{base}...{head}");
    let out = git(repo, &["rev-list", "--left-right", "--count", &range]).await?;
    let (behind, ahead) = out
        .trim()
        .split_once('\t')
        .context("unexpected rev-list output")?;
    Ok((ahead.parse()?, behind.parse()?))
}

/// The branch others are compared with: the remote's default (`origin/HEAD`)
/// or else `main` or `master`, as a local branch when there is one.
pub async fn default_branch(repo: &Path) -> Option<String> {
    let exists = |name: String| async move {
        rev_parse(repo, &qualified(&name))
            .await
            .is_ok()
            .then_some(name)
    };
    let remote_head = git(
        repo,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            &format!("refs/remotes/{ORIGIN}/HEAD"),
        ],
    )
    .await
    .ok()
    .map(|s| s.trim().to_owned());
    let named = remote_head
        .as_deref()
        .and_then(|h| h.strip_prefix(&format!("{ORIGIN}/")))
        .map(str::to_owned);
    let candidates = match named {
        Some(name) => vec![name],
        None => vec!["main".to_owned(), "master".to_owned()],
    };
    for name in &candidates {
        if let Some(found) = exists(name.clone()).await {
            return Some(found);
        }
    }
    for name in &candidates {
        if let Some(found) = exists(format!("{ORIGIN}/{name}")).await {
            return Some(found);
        }
    }
    None
}

/// The branch the user's checkout is on and how many files have uncommitted changes.
pub async fn checkout(repo: &Path) -> Result<GitCheckout> {
    let status = git(repo, &["--no-optional-locks", "status", "--porcelain"]).await?;
    Ok(GitCheckout {
        branch: super::current_branch(repo).await,
        changed: status.lines().filter(|l| !l.is_empty()).count() as u32,
    })
}

/// The commit `rev` names. Refuses anything git could read as an option.
pub async fn resolve(repo: &Path, rev: &str) -> Result<String> {
    if rev.is_empty() || rev.starts_with('-') {
        bail!("{rev:?} isn't a branch or commit");
    }
    rev_parse(repo, rev)
        .await
        .map_err(|_| anyhow::anyhow!("There's no branch or commit {rev}"))
}

/// Up to `limit` commits of `rev`'s history after skipping `skip`, newest first.
pub async fn log(repo: &Path, rev: &str, skip: usize, limit: usize) -> Result<GitLog> {
    let sha = resolve(repo, rev).await?;
    let format = format!("--format={COMMIT_FORMAT}");
    let skip = format!("--skip={skip}");
    // One more than asked says whether there are more.
    let max = format!("--max-count={}", limit + 1);
    let out = git(repo, &["log", &format, &skip, &max, &sha, "--"]).await?;
    let mut commits: Vec<GitCommit> = out.lines().filter_map(parse_commit).collect();
    let more = commits.len() > limit;
    commits.truncate(limit);
    Ok(GitLog { commits, more })
}

fn parse_commit(line: &str) -> Option<GitCommit> {
    let mut fields = line.split(FIELD);
    Some(GitCommit {
        sha: fields.next()?.to_owned(),
        subject: fields.next()?.to_owned(),
        author: fields.next()?.to_owned(),
        at: fields.next()?.parse::<u64>().ok()? * 1000,
    })
}

/// One commit and the files it changed against its first parent.
pub async fn commit_files(repo: &Path, rev: &str) -> Result<GitCommitFiles> {
    let sha = resolve(repo, rev).await?;
    let format = format!("--format={COMMIT_FORMAT}");
    let out = git(repo, &["log", "-1", &format, &sha, "--"]).await?;
    let commit = out
        .lines()
        .next()
        .and_then(parse_commit)
        .context("unexpected log output")?;
    let parent = rev_parse(repo, &format!("{sha}^")).await.ok();
    let from = match &parent {
        Some(parent) => parent.clone(),
        None => empty_tree(repo).await?,
    };
    let files = changes_between(repo, &from, &sha).await?;
    Ok(GitCommitFiles {
        commit,
        parent,
        files,
    })
}

/// The tree with nothing in it, which a first commit is compared with.
async fn empty_tree(repo: &Path) -> Result<String> {
    // Hashing nothing as a tree gives its id in the repository's hash.
    let id = git(repo, &["hash-object", "-t", "tree", "--stdin"]).await?;
    Ok(id.trim().to_owned())
}

/// `head` against `base`, as a pull request from `head` into `base` shows it.
pub async fn compare(repo: &Path, base: &str, head: &str) -> Result<GitComparison> {
    let base = resolve(repo, base).await?;
    let head = resolve(repo, head).await?;
    let merge_base = git(repo, &["merge-base", &base, &head])
        .await
        .ok()
        .map(|s| s.trim().to_owned());
    let (ahead, behind) = ahead_behind(repo, &base, &head).await?;
    let files = changes_between(repo, merge_base.as_deref().unwrap_or(&base), &head).await?;
    Ok(GitComparison {
        base,
        head,
        merge_base,
        ahead,
        behind,
        files,
    })
}

/// A file at two commits; without `from`, it's new in `to`.
pub async fn file_versions(
    repo: &Path,
    from: Option<&str>,
    to: &str,
    path: &str,
) -> Result<FileVersions> {
    let to = resolve(repo, to).await?;
    let original = match from {
        Some(from) => show(repo, &resolve(repo, from).await?, path).await,
        None => String::new(),
    };
    Ok(FileVersions {
        path: path.to_owned(),
        original,
        modified: show(repo, &to, path).await,
    })
}

/// Bring every remote's branches up to date. The only call here that uses
/// the network; it runs no hooks and never prompts.
pub async fn fetch(repo: &Path) -> Result<()> {
    git(repo, &["fetch", "--all", "--quiet"]).await?;
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub async fn run(dir: &Path, args: &[&str]) -> String {
        git(dir, args).await.unwrap()
    }

    pub async fn commit(dir: &Path, file: &str, text: &str, message: &str) -> String {
        std::fs::write(dir.join(file), text).unwrap();
        run(dir, &["add", "-A"]).await;
        run(dir, &["commit", "-qm", message]).await;
        run(dir, &["rev-parse", "HEAD"]).await.trim().to_owned()
    }

    /// A clone of a bare `origin` with `main` (two commits) and `feature`
    /// (one more) pushed, a local `topic` and a thread branch.
    pub struct Repos {
        pub _dir: tempfile::TempDir,
        pub origin: std::path::PathBuf,
        pub clone: std::path::PathBuf,
    }

    pub async fn repos() -> Repos {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin.git");
        let clone = dir.path().join("clone");
        run(
            dir.path(),
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        )
        .await;
        run(dir.path(), &["clone", "-q", "origin.git", "clone"]).await;
        run(&clone, &["config", "user.email", "t@example.com"]).await;
        run(&clone, &["config", "user.name", "Tess"]).await;
        commit(&clone, "a.txt", "one\n", "First").await;
        commit(&clone, "a.txt", "two\n", "Second").await;
        run(&clone, &["push", "-q", "origin", "main"]).await;
        run(&clone, &["checkout", "-qb", "feature"]).await;
        commit(&clone, "b.txt", "b\n", "Add b").await;
        run(&clone, &["push", "-qu", "origin", "feature"]).await;
        run(&clone, &["checkout", "-q", "main"]).await;
        run(&clone, &["branch", "topic", "HEAD~1"]).await;
        run(&clone, &["branch", "muon/fix-it-ab12", "feature"]).await;
        // What `git clone` would have set up from a remote with a default branch.
        run(&clone, &["remote", "set-head", "origin", "main"]).await;
        Repos {
            _dir: dir,
            origin,
            clone,
        }
    }

    /// A branch's name, group and (ahead, behind).
    type Summary<'a> = (&'a str, GitBranchKind, Option<(u32, u32)>);

    fn summary(refs: &[BranchRef]) -> Vec<Summary<'_>> {
        refs.iter()
            .map(|b| (b.name.as_str(), b.kind, b.ahead_behind))
            .collect()
    }

    #[tokio::test]
    async fn branches_are_grouped_and_counted_against_the_default() {
        let r = repos().await;
        let base = default_branch(&r.clone).await;
        assert_eq!(base.as_deref(), Some("main"));
        let refs = branches(&r.clone, base.as_deref()).await.unwrap();
        assert_eq!(
            summary(&refs),
            [
                ("feature", GitBranchKind::Local, Some((1, 0))),
                ("main", GitBranchKind::Local, None),
                ("muon/fix-it-ab12", GitBranchKind::Thread, Some((1, 0))),
                ("topic", GitBranchKind::Local, Some((0, 1))),
                ("origin/feature", GitBranchKind::Remote, Some((1, 0))),
                ("origin/main", GitBranchKind::Remote, Some((0, 0))),
            ]
        );
        let feature = &refs[0];
        assert_eq!(feature.head.subject, "Add b");
        assert_eq!(feature.head.author, "Tess");
        assert!(feature.head.at > 0);
        assert_eq!(feature.upstream.as_deref(), Some("origin/feature"));

        let checkout = checkout(&r.clone).await.unwrap();
        assert_eq!(
            (checkout.branch.as_deref(), checkout.changed),
            (Some("main"), 0)
        );
        std::fs::write(r.clone.join("new.txt"), "x").unwrap();
        assert_eq!(super::checkout(&r.clone).await.unwrap().changed, 1);
    }

    #[tokio::test]
    async fn the_default_falls_back_to_the_remotes_branch() {
        let r = repos().await;
        run(&r.clone, &["checkout", "-q", "--detach"]).await;
        run(&r.clone, &["branch", "-D", "main"]).await;
        assert_eq!(
            default_branch(&r.clone).await.as_deref(),
            Some("origin/main")
        );
        assert_eq!(checkout(&r.clone).await.unwrap().branch, None);
    }

    #[tokio::test]
    async fn history_comes_in_pages() {
        let r = repos().await;
        let first = log(&r.clone, "feature", 0, 2).await.unwrap();
        let subjects: Vec<_> = first.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!((subjects, first.more), (vec!["Add b", "Second"], true));
        let rest = log(&r.clone, "feature", 2, 2).await.unwrap();
        let subjects: Vec<_> = rest.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!((subjects, rest.more), (vec!["First"], false));
        assert!(log(&r.clone, "--all", 0, 2).await.is_err());
        assert!(log(&r.clone, "nope", 0, 2).await.is_err());
    }

    #[tokio::test]
    async fn a_commit_lists_its_files_and_their_versions() {
        let r = repos().await;
        let second = commit_files(&r.clone, "main").await.unwrap();
        assert_eq!(second.commit.subject, "Second");
        let parent = second.parent.clone().unwrap();
        let files: Vec<_> = second.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(files, ["a.txt"]);
        let versions = file_versions(&r.clone, Some(&parent), "main", "a.txt")
            .await
            .unwrap();
        assert_eq!(
            (versions.original.as_str(), versions.modified.as_str()),
            ("one\n", "two\n")
        );

        let first = commit_files(&r.clone, &parent).await.unwrap();
        assert_eq!(first.parent, None);
        assert_eq!(first.files.len(), 1);
    }

    #[tokio::test]
    async fn compare_shows_what_the_head_changed_since_it_left_the_base() {
        let r = repos().await;
        commit(&r.clone, "a.txt", "three\n", "Third on main").await;
        let compared = compare(&r.clone, "main", "feature").await.unwrap();
        assert_eq!((compared.ahead, compared.behind), (1, 1));
        let files: Vec<_> = compared.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(files, ["b.txt"], "main's own change isn't the feature's");
        assert!(compared.merge_base.is_some());
    }

    #[tokio::test]
    async fn fetching_brings_in_new_remote_branches() {
        let r = repos().await;
        let other = r.origin.parent().unwrap().join("other");
        run(
            r.origin.parent().unwrap(),
            &["clone", "-q", "origin.git", "other"],
        )
        .await;
        run(&other, &["config", "user.email", "o@example.com"]).await;
        run(&other, &["config", "user.name", "o"]).await;
        run(&other, &["checkout", "-qb", "theirs"]).await;
        commit(&other, "c.txt", "c\n", "Theirs").await;
        run(&other, &["push", "-q", "origin", "theirs"]).await;

        let before = branches(&r.clone, None).await.unwrap();
        assert!(!before.iter().any(|b| b.name == "origin/theirs"));
        fetch(&r.clone).await.unwrap();
        let after = branches(&r.clone, None).await.unwrap();
        assert!(after.iter().any(|b| b.name == "origin/theirs"));
        assert_eq!(current(&r.clone).await, "main", "nothing switched");
    }

    pub async fn current(dir: &Path) -> String {
        run(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .trim()
            .to_owned()
    }
}
