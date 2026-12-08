//! Skills end to end: a skill made in the Skills panel is scaffolded into
//! the project's checkout and parses; a running thread hears about new and
//! turned-off skills at its next step, its system prompt unchanged, also
//! when a folder changes on disk; `/name` gives the agent that skill's
//! instructions with the message; an extension's skills go with it;
//! turned-off skills don't reach new threads; and a shared project's agents
//! get nobody's personal skills.

use super::*;
use crate::chamber::Roster;
use crate::protocol::{MemberInfo, MessageMode, ProjectPolicy, Role, SkillDisabled, SkillOrigin};
use crate::skills::{CHANGES_NOTE, parse_skill_md};

/// Answers every request with "ok" and keeps what it was asked.
#[derive(Default)]
struct Listener {
    seen: Mutex<Vec<(String, String)>>,
}

impl Listener {
    /// The system prompt and messages of every request whose first message says `first`.
    fn seen_by(&self, first: &str) -> Vec<(String, String)> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, messages)| messages.contains(first))
            .cloned()
            .collect()
    }

    async fn wait_for(&self, first: &str, count: usize) -> (String, String) {
        for _ in 0..1000 {
            if let Some(seen) = self.seen_by(first).get(count - 1) {
                return seen.clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{first} never sent request {count}");
    }
}

#[async_trait]
impl Provider for Listener {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let messages = serde_json::to_string(&request.messages).unwrap();
        self.seen
            .lock()
            .unwrap()
            .push((request.system.clone(), messages));
        let ok = json!({ "type": "text", "text": "ok" });
        Ok(reply(vec![ok], StopReason::EndTurn))
    }
}

const OPEN: &str = "Look around";

fn options() -> AgentOptions {
    AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    }
}

fn write_skill(dir: &std::path::Path, name: &str, description: &str, body: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\n{body}\n"),
    )
    .unwrap();
}

/// A git repository with one committed project skill, `review`, and an
/// engine on it whose model is `model`.
async fn setup(
    model: Arc<Listener>,
) -> (
    Engine,
    Arc<Recorder>,
    String,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    write_skill(
        &repo.path().join(".muon/skills/review"),
        "review",
        "Review a diff",
        "Read the diff and list bugs.",
    );
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false, "threads.autoTitle": false, "threads.autoGroup": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(&engine, model);
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    (engine, recorder, project.id, repo, home)
}

async fn send(engine: &Engine, recorder: &Recorder, thread: &str, text: &str, turns: usize) {
    engine
        .send_message(thread, NewMessage::new(text, MessageMode::Steer))
        .unwrap();
    wait_for_turns(recorder, thread, turns).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_hear_of_skill_changes_and_slash_starts_one() {
    let model = Arc::new(Listener::default());
    let (engine, recorder, project, repo, _home) = setup(model.clone()).await;

    let thread = engine
        .create_thread(NewThread::new(&project, OPEN, options()))
        .await
        .unwrap();
    wait_for_turns(&recorder, &thread, 1).await;
    let (first_system, _) = model.wait_for(OPEN, 1).await;
    assert!(first_system.contains("- review: Review a diff"));

    // Made in the Skills panel: scaffolded into the checkout's .muon/skills.
    let made = engine
        .create_skill(
            Some(&project),
            SkillOrigin::Project,
            "deploy",
            "Ship the app: to fly.io",
        )
        .unwrap();
    assert_eq!(made.folder, ".muon/skills");
    let checkout = repo.path().canonicalize().unwrap();
    let scaffold = checkout.join(".muon/skills/deploy/SKILL.md");
    assert_eq!(std::path::Path::new(&made.path), scaffold);
    let parsed = parse_skill_md(&std::fs::read_to_string(&scaffold).unwrap());
    assert_eq!(parsed.name.as_deref(), Some("deploy"));
    assert_eq!(
        parsed.description.as_deref(),
        Some("Ship the app: to fly.io")
    );
    assert!(
        engine
            .create_skill(Some(&project), SkillOrigin::Project, "deploy", "Again")
            .is_err(),
        "a skill's folder is never overwritten"
    );
    std::fs::write(
        &scaffold,
        "---\nname: deploy\ndescription: \"Ship the app: to fly.io\"\nargument-hint: \"[target]\"\n---\nDeploy to $ARGUMENTS[0] from ${CLAUDE_SKILL_DIR}.\n",
    )
    .unwrap();

    // The running thread hears of it at its next step; its prompt stays put.
    send(&engine, &recorder, &thread, "And now?", 2).await;
    let (system, messages) = model.wait_for(OPEN, 2).await;
    assert_eq!(system, first_system, "the system prompt never changes");
    assert!(messages.contains(CHANGES_NOTE), "{messages}");
    assert!(messages.contains("Added: deploy: Ship the app: to fly.io"));

    // Turned off in this project: listed as off, gone for the thread.
    let list = engine
        .set_skill_disabled(&project, "review", Some(SkillDisabled::Project))
        .unwrap();
    let review = list.skills.iter().find(|s| s.name == "review").unwrap();
    assert_eq!(review.disabled, Some(SkillDisabled::Project));
    send(&engine, &recorder, &thread, "Still there?", 3).await;
    let (_, messages) = model.wait_for(OPEN, 3).await;
    assert!(messages.contains("Removed: review"), "{messages}");

    // `/deploy` gives the agent the skill's instructions, arguments filled in.
    send(&engine, &recorder, &thread, "/deploy staging please", 4).await;
    let (_, messages) = model.wait_for(OPEN, 4).await;
    assert!(
        messages.contains("<skill name=\\\"deploy\\\""),
        "{messages}"
    );
    assert!(messages.contains("The user started this skill with /deploy."));
    assert!(messages.contains("Deploy to staging from /"));
    assert!(messages.contains("/.muon/skills/deploy."));
    let started = recorder
        .events()
        .into_iter()
        .rev()
        .find_map(|e| match e.event {
            AgentEvent::UserMessage { text, skills, .. } if e.agent_id == thread => {
                Some((text, skills))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(
        started,
        (
            "/deploy staging please".to_owned(),
            vec!["deploy".to_owned()]
        )
    );
    // A turned-off skill doesn't start.
    send(&engine, &recorder, &thread, "/review now", 5).await;
    let (_, messages) = model.wait_for(OPEN, 5).await;
    assert!(!messages.contains("<skill name=\\\"review\\\""));

    // A folder made on disk is noticed by the watcher.
    let generation = || engine.inner.skills.generation();
    let before = generation();
    write_skill(
        &repo.path().join(".muon/skills/notes"),
        "notes",
        "Keep notes",
        "Write it down.",
    );
    for _ in 0..500 {
        if generation() > before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(generation() > before, "the watcher never saw the new skill");
    send(&engine, &recorder, &thread, "Anything new?", 6).await;
    let (_, messages) = model.wait_for(OPEN, 6).await;
    assert!(messages.contains("Added: notes: Keep notes"), "{messages}");

    // An extension's skills go with it.
    engine
        .extension_set_enabled("muon.building", false, Some(&project))
        .unwrap();
    send(&engine, &recorder, &thread, "And the web kit?", 7).await;
    let (_, messages) = model.wait_for(OPEN, 7).await;
    assert!(messages.contains("Removed: web-ui"), "{messages}");

    // A new thread's prompt lists what's on, not what's off.
    let fresh = engine
        .create_thread(NewThread::new(&project, "Fresh start", options()))
        .await
        .unwrap();
    wait_for_turns(&recorder, &fresh, 1).await;
    let (system, _) = model.wait_for("Fresh start", 1).await;
    assert!(system.contains("- deploy: Ship the app: to fly.io"));
    assert!(system.contains("- notes: Keep notes"));
    assert!(!system.contains("- review:"));

    // Deleting removes the folder; extension skills can't be deleted.
    engine.delete_skill(Some(&project), &made.path).unwrap();
    assert!(!checkout.join(".muon/skills/deploy").exists());
    let list = engine.list_skills(&project).unwrap();
    let bundled = list
        .skills
        .iter()
        .find(|s| s.origin == SkillOrigin::Extension)
        .expect("a bundled extension has skills");
    assert!(engine.delete_skill(Some(&project), &bundled.path).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shared_projects_agents_get_nobodys_personal_skills() {
    let model = Arc::new(Listener::default());
    let (engine, recorder, project, _repo, home) = setup(model.clone()).await;
    let made = engine
        .create_skill(None, SkillOrigin::Personal, "my-notes", "Notes only I want")
        .unwrap();
    assert_eq!(
        std::path::Path::new(&made.path),
        home.path().join("skills/my-notes/SKILL.md")
    );

    // Not shared yet: the thread gets it.
    let mine = engine
        .create_thread(NewThread::new(&project, "Mine", options()))
        .await
        .unwrap();
    wait_for_turns(&recorder, &mine, 1).await;
    assert!(model.wait_for("Mine", 1).await.0.contains("- my-notes:"));

    let owner = "m_owner";
    let roster = Roster {
        owner: owner.into(),
        members: vec![MemberInfo {
            id: owner.into(),
            label: "Owner".into(),
            name: "Owner".into(),
            color: 0,
            role: Role::Owner,
            avatar: None,
        }],
    };
    engine
        .share_project(&project, roster, ProjectPolicy::default())
        .unwrap();
    let shared = engine
        .create_thread(NewThread::new(&project, "Ours", options()))
        .await
        .unwrap();
    wait_for_turns(&recorder, &shared, 1).await;
    let (system, _) = model.wait_for("Ours", 1).await;
    assert!(system.contains("- review: Review a diff"));
    assert!(!system.contains("- my-notes:"));

    // The panel still shows them, marked as a shared project's; members get none.
    let list = engine.list_skills(&project).unwrap();
    assert!(list.shared);
    assert!(
        list.skills
            .iter()
            .any(|s| s.name == "my-notes" && s.origin == SkillOrigin::Personal)
    );
    let members = engine.shared_skills(&project).unwrap();
    assert!(members.skills.iter().any(|s| s.name == "review"));
    assert!(
        !members
            .skills
            .iter()
            .any(|s| s.origin == SkillOrigin::Personal)
    );
}
