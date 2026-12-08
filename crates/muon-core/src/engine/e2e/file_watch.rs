//! Files changed on disk reach the views that show them (`watch_files`):
//! a burst in a watched worktree is one `FilesChanged`, git's own churn and
//! ignored folders say nothing, a branch moving in the project's checkout
//! does, unwatching ends it, each window keeps its own, and a folder
//! deleted under its watch harms nothing. On a host that shares, people looking at a thread hear of its
//! changes, and nobody else does.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::chamber::{self, Client};
use super::{PATIENCE, ScriptedRun, bundled_extensions, git, is_idle, say, use_model};
use crate::engine::{Engine, EventSink, NewThread};
use crate::protocol::{
    AgentEvent, AgentId, AgentOptions, Effort, EngineEvent, Envelope, PermissionMode, Project, Role,
};

/// Long enough for a burst to be reported had there been one.
const QUIET: Duration = Duration::from_millis(1200);

/// FSEvents takes a moment to start delivering a new watch's events.
const WATCH_STARTS: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq)]
struct Change {
    thread: Option<AgentId>,
    project: Option<String>,
    paths: Option<Vec<String>>,
}

#[derive(Default)]
struct Heard {
    events: Mutex<Vec<Envelope>>,
    changes: Mutex<Vec<Change>>,
}

impl EventSink for Heard {
    fn emit(&self, envelope: &Envelope) {
        self.events.lock().unwrap().push(envelope.clone());
    }

    fn engine_event(&self, event: &EngineEvent) {
        if let EngineEvent::FilesChanged {
            thread_id,
            project_id,
            paths,
        } = event
        {
            self.changes.lock().unwrap().push(Change {
                thread: thread_id.clone(),
                project: project_id.clone(),
                paths: paths.clone(),
            });
        }
    }
}

impl Heard {
    fn changes(&self) -> Vec<Change> {
        self.changes.lock().unwrap().clone()
    }

    async fn wait_until<T>(&self, what: &str, found: impl Fn(&Self) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            if let Some(found) = found(self) {
                return found;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {what}: {:#?}",
                self.changes()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn change(&self, what: &str, matches: impl Fn(&Change) -> bool) -> Change {
        self.wait_until(what, |heard| heard.changes().into_iter().find(&matches))
            .await
    }
}

struct Setup {
    _dirs: (tempfile::TempDir, tempfile::TempDir),
    repo: PathBuf,
    heard: Arc<Heard>,
    engine: Engine,
    project: Project,
}

/// A repository on `main` that ignores `dist/`, with a branch `other`
/// where the README differs; threads only say "Done.".
async fn setup() -> Setup {
    let repo_dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let repo = repo_dir.path().to_path_buf();
    git(&repo, &["init", "-q", "-b", "main"]).await;
    git(&repo, &["config", "user.email", "t@example.com"]).await;
    git(&repo, &["config", "user.name", "t"]).await;
    std::fs::write(repo.join("README.md"), "hello\n").unwrap();
    std::fs::write(repo.join(".gitignore"), "dist/\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "init"]).await;
    git(&repo, &["checkout", "-qb", "other"]).await;
    std::fs::write(repo.join("README.md"), "hello from other\n").unwrap();
    git(&repo, &["commit", "-qam", "other"]).await;
    git(&repo, &["checkout", "-q", "main"]).await;

    let settings = r#"{ "context.projectContext": false, "threads.autoTitle": false }"#;
    std::fs::write(home.path().join("settings.json"), settings).unwrap();
    let heard = Arc::new(Heard::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        heard.clone(),
    )
    .unwrap();
    use_model(&engine, Arc::new(ScriptedRun::new(|_, _| say("Done."))));
    let project = engine.add_project(repo.to_str().unwrap()).await.unwrap();
    Setup {
        _dirs: (repo_dir, home),
        repo,
        heard,
        engine,
        project,
    }
}

impl Setup {
    /// A thread done with its first turn, and its worktree.
    async fn thread(&self) -> (AgentId, PathBuf) {
        let options = AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::FullAuto,
        };
        let thread = self
            .engine
            .create_thread(NewThread::new(&self.project.id, "Hi", options))
            .await
            .unwrap();
        self.heard
            .wait_until("the thread idle", |heard| {
                let events = heard.events.lock().unwrap();
                events.iter().any(|e| is_idle(e, &thread)).then_some(())
            })
            .await;
        let worktree = self.engine.inner.agent(&thread).unwrap().cwd();
        (thread, worktree)
    }

    /// Watch these, once the watches deliver, hearing nothing from before.
    async fn watch(&self, threads: &[&AgentId], projects: &[&Project]) {
        let threads = threads.iter().map(|t| (*t).clone()).collect();
        let projects = projects.iter().map(|p| p.id.clone()).collect();
        self.engine.watch_files("main", threads, projects);
        tokio::time::sleep(WATCH_STARTS).await;
        self.heard.changes.lock().unwrap().clear();
    }

    fn watched_folders(&self) -> usize {
        self.engine.inner.file_watches.folders()
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn of_thread(thread: &str) -> impl Fn(&Change) -> bool + '_ {
    move |c| c.thread.as_deref() == Some(thread)
}

fn of_project(project: &Project) -> impl Fn(&Change) -> bool + '_ {
    move |c| c.project.as_deref() == Some(project.id.as_str())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_burst_in_a_watched_worktree_is_one_change() {
    let setup = setup().await;
    let (thread, worktree) = setup.thread().await;
    setup.watch(&[&thread], &[]).await;

    write(&worktree.join("notes.md"), "one");
    write(&worktree.join("src/new.rs"), "two");
    let change = setup
        .heard
        .change("the thread's change", of_thread(&thread))
        .await;
    tokio::time::sleep(QUIET).await;

    assert_eq!(setup.heard.changes(), vec![change.clone()], "one change");
    assert_eq!(change.project, None);
    let paths = change.paths.unwrap();
    assert!(paths.contains(&"notes.md".to_owned()), "{paths:?}");
    assert!(paths.contains(&"src/new.rs".to_owned()), "{paths:?}");

    // The idle thread's merge bar follows: it has uncommitted work now.
    setup
        .heard
        .wait_until("the thread compared again", |heard| {
            let events = heard.events.lock().unwrap();
            events
                .iter()
                .any(|e| {
                    e.agent_id == thread
                        && matches!(&e.event, AgentEvent::MergeChecked { state: Some(s) } if s.uncommitted)
                })
                .then_some(())
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn git_churn_and_ignored_folders_say_nothing() {
    let setup = setup().await;
    let repo = &setup.repo;
    setup.watch(&[], &[&setup.project]).await;

    // Objects, the index and its lock: what every git command touches.
    let outside = setup._dirs.1.path().join("blob.txt");
    std::fs::write(&outside, "a blob").unwrap();
    git(repo, &["hash-object", "-w", outside.to_str().unwrap()]).await;
    git(repo, &["status", "--porcelain"]).await;
    // Dependencies, builds and what .gitignore leaves out.
    write(&repo.join("node_modules/pkg/index.js"), "x");
    write(&repo.join("target/debug/app"), "x");
    write(&repo.join("dist/app.js"), "x");
    tokio::time::sleep(QUIET).await;
    assert_eq!(setup.heard.changes(), Vec::new());

    // The watch was live all along.
    write(&repo.join("hello.txt"), "hi");
    let change = setup
        .heard
        .change("the project's change", of_project(&setup.project))
        .await;
    assert_eq!(change.paths, Some(vec!["hello.txt".to_owned()]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkout_in_the_project_moves_its_branch() {
    let setup = setup().await;
    setup.watch(&[], &[&setup.project]).await;

    git(&setup.repo, &["checkout", "-q", "other"]).await;
    let change = setup
        .heard
        .change("the branch moving", |c| {
            of_project(&setup.project)(c)
                && c.paths
                    .as_ref()
                    .is_none_or(|paths| paths.contains(&".git/HEAD".to_owned()))
        })
        .await;
    assert_eq!(change.thread, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn unwatching_stops_the_changes() {
    let setup = setup().await;
    let (thread, worktree) = setup.thread().await;
    setup.watch(&[&thread], &[&setup.project]).await;
    assert_eq!(setup.watched_folders(), 2);

    setup.watch(&[], &[]).await;
    assert_eq!(setup.watched_folders(), 0);
    write(&worktree.join("notes.md"), "one");
    write(&setup.repo.join("notes.md"), "one");
    tokio::time::sleep(QUIET).await;
    assert_eq!(setup.heard.changes(), Vec::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn each_window_keeps_what_it_shows_watched() {
    let setup = setup().await;
    let (thread, _) = setup.thread().await;
    let engine = &setup.engine;
    engine.watch_files("main", vec![thread.clone()], Vec::new());
    engine.watch_files("popout-a", Vec::new(), vec![setup.project.id.clone()]);
    assert_eq!(setup.watched_folders(), 2);

    // A pop-out that closes leaves what the main window shows.
    engine.watch_files("popout-a", Vec::new(), Vec::new());
    assert_eq!(setup.watched_folders(), 1);
    engine.watch_files("main", Vec::new(), Vec::new());
    assert_eq!(setup.watched_folders(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_folder_harms_nothing() {
    let setup = setup().await;
    let (thread, worktree) = setup.thread().await;
    setup.watch(&[&thread], &[]).await;

    std::fs::remove_dir_all(&worktree).unwrap();
    tokio::time::sleep(QUIET).await;

    // Asked again, the missing folder is left out and the rest is watched.
    setup.watch(&[&thread], &[&setup.project]).await;
    assert_eq!(setup.watched_folders(), 1);
    write(&setup.repo.join("hello.txt"), "hi");
    setup
        .heard
        .change("the project's change", of_project(&setup.project))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn people_looking_at_a_thread_hear_of_its_changes() {
    let setup = chamber::Setup::new(Arc::new(ScriptedRun::new(|_, _| say("Done.")))).await;
    let shop = &setup.shop;
    let thread = setup.start(shop, "Hi", PermissionMode::FullAuto).await;
    setup.wait_idle(&thread).await;
    let mut ana = setup.join(shop, Role::Viewer, "Ana", chamber::ip(1)).await;
    let mut kim = setup
        .join(&setup.blog, Role::Admin, "Kim", chamber::ip(2))
        .await;
    ana.subscribe(0).await;
    kim.subscribe(0).await;

    // Ana looks at the thread; the host watches it for her.
    ana.send(json!({ "t": "presence", "view": { "kind": "thread", "thread": thread } }));
    settled(&mut ana).await;
    tokio::time::sleep(WATCH_STARTS).await;
    let worktree = setup.host.engine().inner.agent(&thread).unwrap().cwd();
    write(&worktree.join("notes.md"), "one");

    let heard = ana
        .wait_for("the thread's files changed", |m| {
            m["t"] == "engine"
                && m["event"]["type"] == "filesChanged"
                && m["event"]["threadId"] == thread.as_str()
        })
        .await;
    assert_eq!(heard["event"]["paths"], json!(["notes.md"]));

    // Kim isn't in the thread's project.
    settled(&mut kim).await;
    let kim_heard = chamber::text_of(&kim.drain());
    assert!(!kim_heard.contains("filesChanged"), "{kim_heard}");
}

/// Wait until the host has handled everything `client` sent before.
async fn settled(client: &mut Client) {
    client.send(json!({ "t": "ping", "at": 1 }));
    client.wait_for("pong", |m| m["t"] == "pong").await;
}
