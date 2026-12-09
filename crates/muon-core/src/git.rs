//! Git operations via the `git` CLI.
//!
//! Each thread works in its own worktree on its own branch. Checkpoints are
//! commits built from a throwaway index, so they capture the full working tree
//! (untracked files included) without touching the branch or the user's index.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use crate::protocol::{ChangedFile, FileStatus};

pub mod browse;
pub mod bundle;
pub mod merging;
pub mod share;

/// Long enough for a checkpoint of a large tree; a git that takes longer is
/// stuck (a held lock, a hung credential helper) and is killed.
const TIMEOUT: Duration = Duration::from_secs(120);
/// A commit the user asked for runs their hooks, which may run a test suite.
const HOOKS_TIMEOUT: Duration = Duration::from_secs(600);

/// Whether a git call runs the repository's hooks and fsmonitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hooks {
    /// Muon's own bookkeeping (checkpoints, worktrees, status, diffs, syncing
    /// runners): no hooks, no fsmonitor. Those are programs the repository
    /// names, and an agent's worktree, or a runner's branch, can change what
    /// they run; nobody asked for them to run here.
    Off,
    /// A commit or merge the user asked for, which runs their hooks as git does.
    User,
}

/// Turns off every hook (`post-checkout`, `reference-transaction`,
/// `post-commit`, …) and the fsmonitor daemon for one call.
const NO_HOOKS: [&str; 4] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
];

async fn git(dir: &Path, args: &[&str]) -> Result<String> {
    run(dir, args, None, Hooks::Off, TIMEOUT).await
}

async fn git_with_index(dir: &Path, args: &[&str], index: Option<&Path>) -> Result<String> {
    run(dir, args, index, Hooks::Off, TIMEOUT).await
}

/// Run git in its own process group, killed with everything it started
/// (hooks, helpers) when it outlives `timeout` or the caller stops waiting.
/// It gets Muon's environment without provider keys, like every child.
async fn run(
    dir: &Path,
    args: &[&str],
    index: Option<&Path>,
    hooks: Hooks,
    timeout: Duration,
) -> Result<String> {
    let output = output(dir, args, index, hooks, timeout).await?;
    if !output.status.success() {
        bail!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// [`run`] without hooks, for a command whose exit status is an answer
/// (`merge-tree` says 1 for conflicts) rather than only success or failure.
async fn git_output(dir: &Path, args: &[&str]) -> Result<std::process::Output> {
    output(dir, args, None, Hooks::Off, TIMEOUT).await
}

/// What git printed and how it exited; [`run`] has the details.
async fn output(
    dir: &Path,
    args: &[&str],
    index: Option<&Path>,
    hooks: Hooks,
    timeout: Duration,
) -> Result<std::process::Output> {
    let mut command = Command::new("git");
    crate::child_env::scrub(command.as_std_mut());
    if hooks == Hooks::Off {
        command.args(NO_HOOKS);
    }
    command
        .arg("-C")
        .arg(dir)
        .args(args)
        // Nobody is there to answer a prompt.
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let child = command.spawn().context("failed to run git")?;
    let group = GroupGuard(child.id());
    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(output) => output.context("failed to run git")?,
        Err(_) => bail!(
            "git {} timed out after {}s",
            args.join(" "),
            timeout.as_secs()
        ),
    };
    group.disarm();
    Ok(output)
}

/// Kills a git process group unless disarmed once git has exited.
/// `kill_on_drop` alone would reach git but not the hooks it started.
struct GroupGuard(Option<u32>);

impl GroupGuard {
    fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        crate::processes::signal_group(self.0, libc::SIGKILL);
    }
}

pub async fn is_repo(dir: &Path) -> bool {
    git(dir, &["rev-parse", "--is-inside-work-tree"])
        .await
        .is_ok()
}

pub async fn head(dir: &Path) -> Result<String> {
    Ok(git(dir, &["rev-parse", "HEAD"]).await?.trim().to_owned())
}

/// The commit `rev` (a branch, tag or sha) points at.
pub async fn rev_parse(dir: &Path, rev: &str) -> Result<String> {
    let spec = format!("{rev}^{{commit}}");
    Ok(git(dir, &["rev-parse", "--verify", "--quiet", &spec])
        .await?
        .trim()
        .to_owned())
}

/// Move the branch checked out at `dir`, and its files, to `rev`. Only for
/// a worktree with nothing of its own yet (a scheduled thread that hasn't started).
pub async fn reset_hard(dir: &Path, rev: &str) -> Result<()> {
    git(dir, &["reset", "--hard", "--quiet", rev]).await?;
    Ok(())
}

/// The branch checked out at `dir`; `None` on a detached HEAD.
pub async fn current_branch(dir: &Path) -> Option<String> {
    let name = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .ok()?;
    let name = name.trim();
    (name != "HEAD" && !name.is_empty()).then(|| name.to_owned())
}

/// The newest commit on HEAD made at or before `at_ms` (milliseconds since the epoch).
pub async fn commit_at(dir: &Path, at_ms: u64) -> Option<String> {
    let before = format!("--before=@{}", at_ms / 1000);
    let sha = git(dir, &["rev-list", "-1", &before, "HEAD"]).await.ok()?;
    let sha = sha.trim();
    (!sha.is_empty()).then(|| sha.to_owned())
}

/// How many commits `to` has that `from` doesn't. Fails if either is unknown.
pub async fn commit_count(dir: &Path, from: &str, to: &str) -> Result<usize> {
    let range = format!("{from}..{to}");
    let out = git(dir, &["rev-list", "--count", &range]).await?;
    out.trim().parse().context("unexpected rev-list output")
}

/// Paths that differ between two commits.
pub async fn changed_paths(dir: &Path, from: &str, to: &str) -> Result<Vec<String>> {
    let out = git(dir, &["diff", "--name-only", "-z", from, to]).await?;
    Ok(nul_separated(&out))
}

/// The folders at the top of a commit's tree.
pub async fn top_level_dirs(dir: &Path, rev: &str) -> Result<Vec<String>> {
    let out = git(dir, &["ls-tree", "-d", "--name-only", "-z", rev]).await?;
    Ok(nul_separated(&out))
}

/// `git log --stat` from `from` (exclusive) to `to`, newest first, at most `max` commits.
pub async fn log_stat(dir: &Path, from: &str, to: &str, max: usize) -> Result<String> {
    let range = format!("{from}..{to}");
    let max = format!("--max-count={max}");
    git(
        dir,
        &[
            "log",
            "--no-color",
            "--stat=100",
            "--format=%h %s (%an, %ar)",
            &max,
            &range,
        ],
    )
    .await
}

/// One line per changed file, marking new and deleted ones, then the totals.
pub async fn diff_summary(dir: &Path, from: &str, to: &str) -> Result<String> {
    git(
        dir,
        &[
            "diff",
            "--no-color",
            "--stat=100",
            "--compact-summary",
            from,
            to,
        ],
    )
    .await
}

/// `git init` on `main` with an empty first commit, so worktrees and checkpoints have a base.
pub async fn init_with_commit(dir: &Path) -> Result<String> {
    git(dir, &["init", "-q", "-b", "main"]).await?;
    git(
        dir,
        &["commit", "-q", "--allow-empty", "-m", "Initial commit"],
    )
    .await?;
    head(dir).await
}

/// Remove a worktree folder; its branch stays. Fails if it has uncommitted changes.
pub async fn remove_worktree(repo: &Path, path: &Path) -> Result<()> {
    git(repo, &["worktree", "remove", &path.to_string_lossy()]).await?;
    Ok(())
}

/// Remove a worktree folder even if it has uncommitted changes (they're lost).
pub async fn force_remove_worktree(repo: &Path, path: &Path) -> Result<()> {
    git(
        repo,
        &["worktree", "remove", "--force", &path.to_string_lossy()],
    )
    .await?;
    Ok(())
}

pub async fn delete_branch(repo: &Path, branch: &str) -> Result<()> {
    git(repo, &["branch", "-D", branch]).await?;
    Ok(())
}

/// Delete every ref under `prefix` (e.g. a thread's checkpoints).
pub async fn delete_refs(repo: &Path, prefix: &str) -> Result<()> {
    let refs = git(repo, &["for-each-ref", "--format=%(refname)", prefix]).await?;
    for name in refs.lines().filter(|l| !l.is_empty()) {
        git(repo, &["update-ref", "-d", name]).await?;
    }
    Ok(())
}

/// Check an existing branch out into a (new) worktree folder.
pub async fn restore_worktree(repo: &Path, path: &Path, branch: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    // A folder deleted by hand leaves a stale registration behind; clear it first.
    git(repo, &["worktree", "prune"]).await?;
    git(repo, &["worktree", "add", &path.to_string_lossy(), branch]).await?;
    Ok(())
}

pub async fn add_worktree(repo: &Path, path: &Path, branch: &str, base: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let path = path.to_string_lossy();
    git(repo, &["worktree", "add", "-b", branch, &path, base]).await?;
    Ok(())
}

/// A new owner-only folder in the system's temp folder, removed when
/// dropped. What git writes there (an index listing the worktree, a bundle of
/// its commits) keeps git's default mode, so the folder is what keeps other
/// users of the machine out. Creating it fails rather than reuse a folder
/// someone made in advance.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(prefix: &str) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .with_context(|| format!("cannot create {}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A scratch index file, deleted with its folder when dropped.
struct TempIndex {
    _dir: ScratchDir,
    path: PathBuf,
}

impl TempIndex {
    fn new() -> Result<Self> {
        let dir = ScratchDir::new("muon-index")?;
        let path = dir.0.join("index");
        Ok(Self { _dir: dir, path })
    }
}

/// Stage the whole working tree into a scratch index and return its tree id.
/// The scratch index starts as a copy of the checkout's own, whose file stats
/// let `add -A` skip unchanged files; one read from `HEAD` has none, so every
/// file is hashed again (half a second in a 20,000-file repository, at every
/// turn's checkpoint).
async fn snapshot_tree(dir: &Path, index: &TempIndex) -> Result<String> {
    let copied = match own_index(dir) {
        Some(own) => tokio::fs::copy(own, &index.path).await.is_ok(),
        None => false,
    };
    if !copied {
        git_with_index(dir, &["read-tree", "HEAD"], Some(&index.path)).await?;
    }
    git_with_index(dir, &["add", "-A"], Some(&index.path)).await?;
    Ok(git_with_index(dir, &["write-tree"], Some(&index.path))
        .await?
        .trim()
        .to_owned())
}

/// The index file of the checkout rooted at `dir`: `.git/index`, or for a
/// linked worktree the one in the folder its `.git` file points to. `None`
/// for a folder inside a checkout, or one git lays out some other way.
fn own_index(dir: &Path) -> Option<PathBuf> {
    let dot_git = dir.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git.join("index"));
    }
    let link = std::fs::read_to_string(&dot_git).ok()?;
    let git_dir = link.strip_prefix("gitdir:")?.trim();
    Some(dir.join(git_dir).join("index"))
}

/// Save the working tree as a commit on top of HEAD, kept alive by `ref_name`.
pub async fn checkpoint(dir: &Path, ref_name: &str, message: &str) -> Result<String> {
    let index = TempIndex::new()?;
    let tree = snapshot_tree(dir, &index).await?;
    let sha = git(dir, &["commit-tree", &tree, "-p", "HEAD", "-m", message])
        .await?
        .trim()
        .to_owned();
    git(dir, &["update-ref", ref_name, &sha]).await?;
    Ok(sha)
}

/// Files that differ between `base` and the working tree, untracked included.
pub async fn changes(dir: &Path, base: &str) -> Result<Vec<ChangedFile>> {
    let index = TempIndex::new()?;
    snapshot_tree(dir, &index).await?;
    let idx = Some(index.path.as_path());
    // `-z`: paths verbatim (no quoting of spaces or non-ASCII), NUL-separated.
    let diff = |format: &'static str| ["diff", "--cached", "-M", "-z", format, base];
    let statuses = git_with_index(dir, &diff("--name-status"), idx).await?;
    let numstat = git_with_index(dir, &diff("--numstat"), idx).await?;
    Ok(changed_files(&statuses, &numstat))
}

/// Files that differ between two commits, e.g. the checkpoints around a turn.
pub async fn changes_between(dir: &Path, from: &str, to: &str) -> Result<Vec<ChangedFile>> {
    let diff = |format: &'static str| ["diff", "-M", "-z", format, from, to];
    let statuses = git(dir, &diff("--name-status")).await?;
    let numstat = git(dir, &diff("--numstat")).await?;
    Ok(changed_files(&statuses, &numstat))
}

fn changed_files(statuses: &str, numstat: &str) -> Vec<ChangedFile> {
    let mut files = parse_name_status(statuses);
    for (path, additions, deletions) in parse_numstat(numstat) {
        if let Some(file) = files.iter_mut().find(|f| f.path == path) {
            file.additions = additions;
            file.deletions = deletions;
        }
    }
    files
}

/// Puts `path` in the working tree back as it was at `rev`, or deletes it if
/// it didn't exist there. The index is left alone.
pub async fn restore_path(dir: &Path, rev: &str, path: &str) -> Result<()> {
    if git(dir, &["cat-file", "-e", &format!("{rev}:{path}")])
        .await
        .is_ok()
    {
        git(
            dir,
            &[
                "--literal-pathspecs",
                "restore",
                "--source",
                rev,
                "--worktree",
                "--",
                path,
            ],
        )
        .await?;
        return Ok(());
    }
    match tokio::fs::remove_file(dir.join(path)).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(e).with_context(|| format!("Couldn't delete {path}"))
        }
        _ => Ok(()),
    }
}

/// `--name-status -z`: `code\0path\0`, or `Rnnn\0old\0new\0` for renames and copies.
fn parse_name_status(out: &str) -> Vec<ChangedFile> {
    let mut fields = out.split('\0');
    let mut files = Vec::new();
    while let Some(code) = fields.next().filter(|c| !c.is_empty()) {
        if code.starts_with(['R', 'C']) {
            fields.next(); // the old path
        }
        let Some(path) = fields.next() else { break };
        let status = match code.as_bytes()[0] {
            b'A' => FileStatus::Added,
            b'D' => FileStatus::Deleted,
            b'R' => FileStatus::Renamed,
            _ => FileStatus::Modified,
        };
        files.push(ChangedFile {
            path: path.to_owned(),
            status,
            additions: 0,
            deletions: 0,
        });
    }
    files
}

/// `--numstat -z`: `add\tdel\tpath\0`, or `add\tdel\t\0old\0new\0` for renames.
/// Binary files count `-`, read as 0.
fn parse_numstat(out: &str) -> Vec<(String, u32, u32)> {
    let mut fields = out.split('\0');
    let mut stats = Vec::new();
    while let Some(entry) = fields.next().filter(|e| !e.is_empty()) {
        let mut parts = entry.splitn(3, '\t');
        let (Some(add), Some(del), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            break;
        };
        let path = if path.is_empty() {
            fields.next(); // the old path
            fields.next()
        } else {
            Some(path)
        };
        let Some(path) = path else { break };
        stats.push((
            path.to_owned(),
            add.parse().unwrap_or(0),
            del.parse().unwrap_or(0),
        ));
    }
    stats
}

/// File contents at a revision, or empty if it doesn't exist there.
pub async fn show(dir: &Path, rev: &str, path: &str) -> String {
    git(dir, &["show", &format!("{rev}:{path}")])
        .await
        .unwrap_or_default()
}

pub async fn is_clean(dir: &Path) -> Result<bool> {
    Ok(git(dir, &["status", "--porcelain"])
        .await?
        .trim()
        .is_empty())
}

pub async fn list_files(dir: &Path) -> Result<Vec<String>> {
    let out = git(
        dir,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )
    .await?;
    Ok(nul_separated(&out))
}

fn nul_separated(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Commit everything, running the user's commit hooks: a commit the user asked for.
pub async fn commit_all(dir: &Path, message: &str) -> Result<String> {
    git(dir, &["add", "-A"]).await?;
    run(
        dir,
        &["commit", "-m", message],
        None,
        Hooks::User,
        HOOKS_TIMEOUT,
    )
    .await?;
    head(dir).await
}

/// Commit everything with no hooks at all: Muon's own commit of what an
/// agent left at the end of a turn. Nobody is watching it: a hook that is
/// slow, asks something or rewrites files would hold up the turn's end (or
/// quietly leave the work uncommitted), and it only ever lands on the
/// thread's `muon/` branch, where hooks run when the user commits or merges.
/// (`--no-verify` alone would still run `prepare-commit-msg` and `post-commit`.)
pub async fn auto_commit_all(dir: &Path, message: &str) -> Result<String> {
    git(dir, &["add", "-A"]).await?;
    git(dir, &["commit", "-m", message]).await?;
    head(dir).await
}

/// Merge `branch` into whatever is checked out at `repo` (the user's checkout).
/// Refuses to start if tracked files have uncommitted changes, and aborts a
/// conflicting merge, so a failed merge never leaves the checkout half-merged.
/// Untracked files don't block it: git itself refuses, before changing
/// anything, if the merge would overwrite one. `hooks` says whether the
/// merge itself runs the repository's hooks.
pub async fn merge(repo: &Path, branch: &str, hooks: Hooks) -> Result<String> {
    if has_uncommitted_changes(repo).await? {
        bail!(
            "{} has uncommitted changes. Commit or stash them, then merge again.",
            repo.display()
        );
    }
    let message = format!("Merge {branch}");
    let args = ["merge", "--no-ff", branch, "-m", &message];
    let timeout = match hooks {
        Hooks::User => HOOKS_TIMEOUT,
        Hooks::Off => TIMEOUT,
    };
    if let Err(error) = run(repo, &args, None, hooks, timeout).await {
        let conflicts = conflicted_files(repo).await;
        if conflicts.is_empty() {
            return Err(error);
        }
        git(repo, &["merge", "--abort"]).await?;
        bail!(
            "Merging {branch} conflicts in {}. The merge was undone, leaving {} as it was.",
            conflicts.join(", "),
            repo.display()
        );
    }
    head(repo).await
}

async fn has_uncommitted_changes(dir: &Path) -> Result<bool> {
    let status = git(dir, &["status", "--porcelain", "--untracked-files=no"]).await?;
    Ok(!status.trim().is_empty())
}

/// Files with unresolved conflicts in a merge in progress.
async fn conflicted_files(dir: &Path) -> Vec<String> {
    git(dir, &["diff", "--name-only", "--diff-filter=U", "-z"])
        .await
        .map(|out| nul_separated(&out))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn init_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init", "-q", "-b", "main"]).await.unwrap();
        git(p, &["config", "user.email", "t@example.com"])
            .await
            .unwrap();
        git(p, &["config", "user.name", "t"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "one\n").unwrap();
        git(p, &["add", "-A"]).await.unwrap();
        git(p, &["commit", "-qm", "init"]).await.unwrap();
        dir
    }

    #[tokio::test]
    async fn changes_between_commits_and_restoring_a_path() {
        let repo = init_repo().await;
        let p = repo.path();
        let base = head(p).await.unwrap();
        std::fs::write(p.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(p.join("new.txt"), "hi\n").unwrap();
        let turn = checkpoint(p, "refs/muon/t/1", "turn 1").await.unwrap();

        let changed = changes_between(p, &base, &turn).await.unwrap();
        let summary: Vec<_> = changed
            .iter()
            .map(|f| (f.path.as_str(), f.status, f.additions))
            .collect();
        assert_eq!(
            summary,
            [
                ("a.txt", FileStatus::Modified, 1),
                ("new.txt", FileStatus::Added, 1)
            ]
        );

        restore_path(p, &base, "a.txt").await.unwrap();
        restore_path(p, &base, "new.txt").await.unwrap();
        assert_eq!(std::fs::read_to_string(p.join("a.txt")).unwrap(), "one\n");
        assert!(!p.join("new.txt").exists());
        assert!(is_clean(p).await.unwrap());
    }

    #[tokio::test]
    async fn checkpoints_and_changes_include_untracked_files() {
        let repo = init_repo().await;
        let p = repo.path();
        let base = head(p).await.unwrap();
        std::fs::write(p.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(p.join("new.txt"), "hi\n").unwrap();

        let changed = changes(p, &base).await.unwrap();
        assert_eq!(changed.len(), 2);
        let a = changed.iter().find(|f| f.path == "a.txt").unwrap();
        assert_eq!(
            (a.status, a.additions, a.deletions),
            (FileStatus::Modified, 1, 0)
        );
        assert!(
            changed
                .iter()
                .any(|f| f.path == "new.txt" && f.status == FileStatus::Added)
        );

        let sha = checkpoint(p, "refs/muon/test/1", "checkpoint")
            .await
            .unwrap();
        assert_eq!(show(p, &sha, "new.txt").await, "hi\n");
        assert_eq!(
            head(p).await.unwrap(),
            base,
            "checkpoint must not move the branch"
        );
        assert!(
            git(p, &["diff", "--cached", "--quiet"]).await.is_ok(),
            "user index untouched"
        );
    }

    #[tokio::test]
    async fn a_worktree_checkpoint_is_its_working_tree_whatever_is_staged() {
        let repo = init_repo().await;
        std::fs::write(repo.path().join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(repo.path().join("b.txt"), "bee\n").unwrap();
        git(repo.path(), &["add", "-A"]).await.unwrap();
        git(repo.path(), &["commit", "-qm", "more"]).await.unwrap();
        let parent = tempfile::tempdir().unwrap();
        let p = &parent.path().join("wt");
        let base = head(repo.path()).await.unwrap();
        add_worktree(repo.path(), p, "muon/wt", &base)
            .await
            .unwrap();
        assert!(own_index(p).is_some_and(|index| index.exists()));

        // Staged, then changed again: the checkpoint has the file as it is now.
        std::fs::write(p.join("a.txt"), "staged\n").unwrap();
        git(p, &["add", "a.txt"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "now\n").unwrap();
        std::fs::remove_file(p.join("b.txt")).unwrap();
        std::fs::write(p.join("new.txt"), "hi\n").unwrap();
        std::fs::write(p.join("build.log"), "ignored\n").unwrap();

        let sha = checkpoint(p, "refs/muon/wt/1", "checkpoint").await.unwrap();
        let files = git(p, &["ls-tree", "-r", "--name-only", &sha])
            .await
            .unwrap();
        assert_eq!(
            files.lines().collect::<Vec<_>>(),
            [".gitignore", "a.txt", "new.txt"]
        );
        assert_eq!(show(p, &sha, "a.txt").await, "now\n");
        let staged = git(p, &["diff", "--cached", "--name-only"]).await.unwrap();
        assert_eq!(
            staged.trim(),
            "a.txt",
            "the worktree's own index is left as it was"
        );
    }

    #[tokio::test]
    async fn changes_report_unusual_paths_and_renames_verbatim() {
        let repo = init_repo().await;
        let p = repo.path();
        std::fs::write(p.join("old name.txt"), "a\nb\nc\nd\n").unwrap();
        git(p, &["add", "-A"]).await.unwrap();
        git(p, &["commit", "-qm", "more"]).await.unwrap();
        let base = head(p).await.unwrap();
        std::fs::write(p.join("ünïcode \"quoted\".txt"), "x\n").unwrap();
        std::fs::rename(p.join("old name.txt"), p.join("new name.txt")).unwrap();
        std::fs::write(p.join("new name.txt"), "a\nb\nc\nd\ne\n").unwrap();

        let mut changed: Vec<(String, FileStatus, u32)> = changes(p, &base)
            .await
            .unwrap()
            .into_iter()
            .map(|f| (f.path, f.status, f.additions))
            .collect();
        changed.sort();
        assert_eq!(
            changed,
            vec![
                ("new name.txt".into(), FileStatus::Renamed, 1),
                ("ünïcode \"quoted\".txt".into(), FileStatus::Added, 1),
            ]
        );
        assert!(
            list_files(p)
                .await
                .unwrap()
                .contains(&"ünïcode \"quoted\".txt".to_owned())
        );
    }

    /// A repo whose `feature` branch and `main` both change a.txt.
    async fn diverged_repo() -> tempfile::TempDir {
        let repo = init_repo().await;
        let p = repo.path();
        git(p, &["checkout", "-qb", "feature"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "feature\n").unwrap();
        git(p, &["commit", "-qam", "feature"]).await.unwrap();
        git(p, &["checkout", "-q", "main"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "main\n").unwrap();
        git(p, &["commit", "-qam", "main"]).await.unwrap();
        repo
    }

    #[tokio::test]
    async fn a_conflicting_merge_is_undone() {
        let repo = diverged_repo().await;
        let p = repo.path();
        let before = head(p).await.unwrap();

        let error = merge(p, "feature", Hooks::User)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("conflicts in a.txt"), "{error}");
        assert_eq!(head(p).await.unwrap(), before);
        assert!(is_clean(p).await.unwrap(), "no half-merged files left");
        assert!(
            git(p, &["rev-parse", "-q", "--verify", "MERGE_HEAD"])
                .await
                .is_err(),
            "no merge in progress"
        );
    }

    #[tokio::test]
    async fn merging_into_a_dirty_checkout_is_refused() {
        let repo = init_repo().await;
        let p = repo.path();
        git(p, &["checkout", "-qb", "feature"]).await.unwrap();
        std::fs::write(p.join("b.txt"), "b\n").unwrap();
        git(p, &["add", "-A"]).await.unwrap();
        git(p, &["commit", "-qm", "feature"]).await.unwrap();
        git(p, &["checkout", "-q", "main"]).await.unwrap();
        std::fs::write(p.join("a.txt"), "edited\n").unwrap();
        let before = head(p).await.unwrap();

        let error = merge(p, "feature", Hooks::User)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("uncommitted changes"), "{error}");
        assert_eq!(head(p).await.unwrap(), before);
        assert_eq!(
            std::fs::read_to_string(p.join("a.txt")).unwrap(),
            "edited\n"
        );

        git(p, &["checkout", "--", "a.txt"]).await.unwrap();
        std::fs::write(p.join("untracked.txt"), "u\n").unwrap();
        merge(p, "feature", Hooks::User).await.unwrap();
        assert!(p.join("b.txt").exists());
    }

    fn add_hook(repo: &Path, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let hook = repo.join(".git").join("hooks").join(name);
        std::fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[tokio::test]
    async fn automatic_commits_skip_the_users_hooks() {
        let repo = init_repo().await;
        let p = repo.path();
        add_hook(p, "pre-commit", "exit 1");
        std::fs::write(p.join("b.txt"), "b\n").unwrap();
        assert!(
            commit_all(p, "by hand").await.is_err(),
            "the user's commit runs hooks"
        );
        auto_commit_all(p, "muon: leftovers").await.unwrap();
        assert!(is_clean(p).await.unwrap());
    }

    /// Every hook Muon's own calls could reach, each leaving a mark in `marks`.
    fn add_marking_hooks(repo: &Path, marks: &Path) {
        std::fs::create_dir_all(marks).unwrap();
        for name in [
            "pre-commit",
            "prepare-commit-msg",
            "commit-msg",
            "post-commit",
            "post-checkout",
            "post-merge",
            "post-index-change",
            "reference-transaction",
        ] {
            add_hook(repo, name, &format!("touch '{}/{name}'", marks.display()));
        }
    }

    fn marks(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn muons_own_git_calls_run_no_hooks() {
        let repo = init_repo().await;
        let p = repo.path();
        let marked = tempfile::tempdir().unwrap();
        let marks_dir = marked.path().join("marks");
        add_marking_hooks(p, &marks_dir);
        let base = head(p).await.unwrap();

        let tree = marked.path().join("wt");
        add_worktree(p, &tree, "muon/t", &base).await.unwrap();
        std::fs::write(tree.join("b.txt"), "b\n").unwrap();
        changes(&tree, &base).await.unwrap();
        checkpoint(&tree, "refs/muon/t/1", "turn 1").await.unwrap();
        is_clean(&tree).await.unwrap();
        auto_commit_all(&tree, "muon: leftovers").await.unwrap();
        merge(p, "muon/t", Hooks::Off).await.unwrap();
        assert_eq!(marks(&marks_dir), Vec::<String>::new());

        // What the user asks for runs their hooks, as git would.
        std::fs::write(tree.join("c.txt"), "c\n").unwrap();
        commit_all(&tree, "by hand").await.unwrap();
        assert!(marks(&marks_dir).contains(&"post-commit".to_owned()));
    }

    #[tokio::test]
    async fn a_stuck_git_is_killed_with_its_hooks() {
        let repo = init_repo().await;
        let p = repo.path();
        let pid_file = p.join("hook.pid");
        add_hook(
            p,
            "pre-commit",
            &format!("echo $$ > '{}'\nexec sleep 30", pid_file.display()),
        );
        std::fs::write(p.join("b.txt"), "b\n").unwrap();
        git(p, &["add", "-A"]).await.unwrap();
        // The timeout only bounds a hook that never starts: see below.
        let commit = run(
            p,
            &["commit", "-m", "x"],
            None,
            Hooks::User,
            Duration::from_secs(60),
        );
        tokio::pin!(commit);
        let hook_pid =
            || -> Option<i32> { std::fs::read_to_string(&pid_file).ok()?.trim().parse().ok() };
        let pid = loop {
            if let Some(pid) = hook_pid() {
                break pid;
            }
            tokio::select! {
                ended = &mut commit => panic!("git ended before its hook started: {ended:?}"),
                () = tokio::time::sleep(Duration::from_millis(20)) => {}
            }
        };
        // However long the hook took to start on a busy machine, git's time
        // runs out only now: with the clock stopped, it jumps to the timeout.
        tokio::time::pause();
        let error = commit.await.unwrap_err();
        tokio::time::resume();
        assert!(error.to_string().contains("timed out"), "{error:#}");
        let mut gone = false;
        for _ in 0..100 {
            // SAFETY: signal 0 only checks whether the process exists.
            if unsafe { libc::kill(pid, 0) } != 0 {
                gone = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(gone, "the hook git started was killed too");
    }
}
