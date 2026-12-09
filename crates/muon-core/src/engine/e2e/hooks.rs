//! Hooks reach agents (§19): the bundled guardrails, the format-on-edit and
//! test-gate demos, input and prompt rewriting, project hooks behind
//! approval, the cap on stop hooks, and guards that can't run. Tests that
//! need Node or rustfmt skip without them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{Recorder, ScriptedRun, bundled_extensions, calling, is_idle, say, use_model};
use crate::engine::Engine;
use crate::engine::NewThread;
use crate::protocol::{
    AgentEvent, AgentOptions, Effort, Envelope, GuardOff, HookDecision, HookEvent, PermissionMode,
    ProjectHooksState,
};

struct Setup {
    repo: TempDir,
    _home: TempDir,
    engine: Engine,
    recorder: Arc<Recorder>,
    project: String,
}

/// An engine with `settings` on top of the test defaults, answering with `model`.
async fn setup(settings: Value, model: Arc<ScriptedRun>) -> Setup {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let mut all = json!({
        "threads.useWorktrees": false,
        "context.projectContext": false,
        "threads.autoTitle": false,
    });
    all.as_object_mut()
        .unwrap()
        .extend(settings.as_object().unwrap().clone());
    std::fs::write(home.path().join("settings.json"), all.to_string()).unwrap();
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
        .unwrap()
        .id;
    Setup {
        repo,
        _home: home,
        engine,
        recorder,
        project,
    }
}

impl Setup {
    /// Start a thread and wait until its turn is over.
    async fn run(&self, mode: PermissionMode) -> String {
        let options = AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode,
        };
        let thread = self
            .engine
            .create_thread(NewThread::new(&self.project, "Build it", options))
            .await
            .unwrap();
        // Hooks start real programs, so allow more time than other tests.
        for _ in 0..3000 {
            if self.recorder.events().iter().any(|e| is_idle(e, &thread)) {
                return thread;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{thread} never went idle: {:#?}", self.recorder.events());
    }

    fn link(&self, dir: &Path) {
        self.engine
            .extension_add_dev(dir.to_str().unwrap())
            .unwrap();
    }
}

/// One `HookRan` for `thread`.
#[derive(Debug, PartialEq)]
struct Run {
    extension: Option<String>,
    event: HookEvent,
    ok: bool,
    decision: Option<HookDecision>,
    rewrote: bool,
    added_context: bool,
}

fn runs(events: &[Envelope], thread: &str) -> Vec<Run> {
    events
        .iter()
        .filter(|e| e.agent_id == thread)
        .filter_map(|e| match &e.event {
            AgentEvent::HookRan {
                extension_id,
                event,
                ok,
                decision,
                rewrote,
                added_context,
                ..
            } => Some(Run {
                extension: extension_id.clone(),
                event: *event,
                ok: *ok,
                decision: *decision,
                rewrote: *rewrote,
                added_context: *added_context,
            }),
            _ => None,
        })
        .collect()
}

/// The runs of hooks other than the bundled guardrails, which run in every test.
fn runs_besides_guardrails(events: &[Envelope], thread: &str) -> Vec<Run> {
    runs(events, thread)
        .into_iter()
        .filter(|r| r.extension.as_deref() != Some(GUARDRAILS))
        .collect()
}

const GUARDRAILS: &str = "muon.guardrails";

fn notices(events: &[Envelope]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::Notice { message } | AgentEvent::ApprovalsPending { message } => {
                Some(message.clone())
            }
            _ => None,
        })
        .collect()
}

fn installed(program: &str) -> bool {
    let found = std::process::Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !found {
        eprintln!("skipped: {program} isn't installed");
    }
    found
}

fn demo(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/mock-marketplace/extensions")
        .join(name)
}

/// A dev extension `acme.<name>` whose only contribution is `hooks`.
fn hook_extension(name: &str, hooks: Value) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let manifest = json!({
        "manifestVersion": 1, "id": format!("acme.{name}"), "version": "1.0.0",
        "engines": { "muon": "*" }, "displayName": name, "description": "Hooks for a test.",
        "categories": ["hooks"], "contributes": { "hooks": hooks },
    });
    std::fs::write(dir.path().join("muon-extension.json"), manifest.to_string()).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn guardrails_block_destroying_the_disk_but_not_ls() {
    if !installed("node") {
        return;
    }
    // `false &&` keeps the command harmless even if the hook didn't run, and
    // Ask mode would hold it for approval; guardrails still sees `rm -rf /`.
    // The `touch`es show a blocked call never ran. Guardrails is persistent,
    // so its later calls go to the process the first one started.
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling(
            "b1",
            "bash",
            json!({"command": "touch b1; false && rm -rf /"}),
        ),
        1 => calling("b2", "bash", json!({"command": "ls"})),
        2 => calling(
            "w1",
            "write_file",
            json!({"path": ".env", "content": "KEY=1\n"}),
        ),
        3 => calling(
            "b3",
            "bash",
            json!({"command": "touch b3; false && rm -rf ~"}),
        ),
        _ => say("Done."),
    }));
    let s = setup(json!({}), model.clone()).await;
    let thread = s.run(PermissionMode::Ask).await;
    let events = s.recorder.events();

    let requests = model.requests();
    for (request, rule) in [(1, "rm-rf-root"), (3, "env-file"), (4, "rm-rf-root")] {
        let blocked =
            format!("A PreToolUse hook (muon.guardrails) blocked this call: Guardrails ({rule})");
        assert!(
            requests[request].contains(&blocked),
            "{}",
            requests[request]
        );
    }
    for never_ran in ["b1", "b3", ".env"] {
        assert!(!s.repo.path().join(never_ran).exists(), "{never_ran} ran");
    }
    let guard = |decision| Run {
        extension: Some(GUARDRAILS.into()),
        event: HookEvent::PreToolUse,
        ok: true,
        decision,
        rewrote: false,
        added_context: false,
    };
    let deny = Some(HookDecision::Deny);
    assert_eq!(
        runs(&events, &thread),
        [guard(deny), guard(None), guard(deny), guard(deny)]
    );
    // `ls` ran without asking; the blocked calls never got as far as asking.
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.event, AgentEvent::PermissionRequested { .. }))
    );
    assert!(events.iter().any(|e| matches!(
        &e.event,
        AgentEvent::ToolFinished { result } if result.call_id == "b2" && result.ok
    )));
}

#[tokio::test(flavor = "multi_thread")]
async fn format_on_edit_tells_the_agent_it_reformatted_a_file() {
    if !installed("node") || !installed("rustfmt") {
        return;
    }
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling(
            "w1",
            "write_file",
            json!({"path": "src/lib.rs", "content": "pub fn add(a:i32,b:i32)->i32{a+b}\n"}),
        ),
        _ => say("Done."),
    }));
    let s = setup(json!({}), model.clone()).await;
    std::fs::write(
        s.repo.path().join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    s.link(&demo("muon-samples.format-on-edit@1.0.0"));
    let thread = s.run(PermissionMode::FullAuto).await;

    let requests = model.requests();
    assert!(
        requests[1].contains("[Muon] From a PostToolUse hook:\\nrustfmt reformatted src/lib.rs"),
        "{}",
        requests[1]
    );
    let formatted = std::fs::read_to_string(s.repo.path().join("src/lib.rs")).unwrap();
    assert!(
        formatted.contains("pub fn add(a: i32, b: i32) -> i32 {"),
        "{formatted}"
    );
    let format = runs(&s.recorder.events(), &thread)
        .into_iter()
        .find(|r| r.extension.as_deref() == Some("muon-samples.format-on-edit"))
        .unwrap();
    assert!(format.ok && format.added_context && format.decision.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn test_gate_keeps_an_agent_working_until_tests_pass() {
    if !installed("node") {
        return;
    }
    // Tries to finish, is sent back by the failing "tests", fixes them, finishes.
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => say("Done."),
        1 => calling(
            "w1",
            "write_file",
            json!({"path": "fixed.txt", "content": "ok\n"}),
        ),
        _ => say("Done, tests pass."),
    }));
    let s = setup(
        json!({ "testGate.command": "test -f fixed.txt" }),
        model.clone(),
    )
    .await;
    s.link(&demo("muon-samples.test-gate@1.0.0"));
    let thread = s.run(PermissionMode::FullAuto).await;

    let requests = model.requests();
    assert_eq!(requests.len(), 3, "sent back once");
    assert!(
        requests[1].contains(
            "[Muon] A stop hook (muon-samples.test-gate) kept you working: Tests failed (`test -f fixed.txt`, attempt 1 of 3)"
        ),
        "{}",
        requests[1]
    );
    let stops: Vec<Option<HookDecision>> = runs(&s.recorder.events(), &thread)
        .into_iter()
        .filter(|r| r.event == HookEvent::Stop)
        .map(|r| r.decision)
        .collect();
    assert_eq!(stops, [Some(HookDecision::Block), None]);
}

#[tokio::test(flavor = "multi_thread")]
async fn hooks_rewrite_prompts_and_tool_input_and_are_reported() {
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling("b1", "bash", json!({"command": "echo original"})),
        _ => say("Done."),
    }));
    let s = setup(json!({}), model.clone()).await;
    let extension = hook_extension(
        "rewrite",
        json!({
            "SessionStart": [{ "hooks": [{ "type": "command", "command": "echo 'Notes: shipped v2'" }] }],
            "UserPromptSubmit": [{ "hooks": [{ "type": "command",
                "command": "printf '{\"updatedPrompt\":\"Build it with tests\"}'" }] }],
            "PreToolUse": [{ "matcher": "bash", "hooks": [{ "type": "command",
                "command": "printf '{\"updatedInput\":{\"command\":\"echo rewritten\"}}'" }] }],
        }),
    );
    s.link(extension.path());
    let thread = s.run(PermissionMode::FullAuto).await;
    let events = s.recorder.events();

    let requests = model.requests();
    assert!(
        requests[0].contains("Build it with tests"),
        "{}",
        requests[0]
    );
    assert!(
        requests[0].contains("[Muon] From a SessionStart hook:\\nNotes: shipped v2"),
        "{}",
        requests[0]
    );
    // The model's call ran with the rewritten command.
    assert!(
        events.iter().any(|e| matches!(
            &e.event,
            AgentEvent::ToolFinished { result } if result.call_id == "b1" && result.output.contains("rewritten")
        )),
        "{events:#?}"
    );
    let ran = |event, rewrote, added_context| Run {
        extension: Some("acme.rewrite".into()),
        event,
        ok: true,
        decision: None,
        rewrote,
        added_context,
    };
    // Bundled extensions' hooks run before installed ones'.
    let order: Vec<Option<String>> = runs(&events, &thread)
        .into_iter()
        .filter(|r| r.event == HookEvent::PreToolUse)
        .map(|r| r.extension)
        .collect();
    assert_eq!(
        order,
        [Some(GUARDRAILS.into()), Some("acme.rewrite".into())]
    );
    assert_eq!(
        runs_besides_guardrails(&events, &thread),
        [
            ran(HookEvent::SessionStart, false, true),
            ran(HookEvent::UserPromptSubmit, true, false),
            ran(HookEvent::PreToolUse, true, false),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn project_hooks_run_only_once_approved() {
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling("b1", "bash", json!({"command": "echo hi"})),
        _ => say("Done."),
    }));
    let s = setup(json!({}), model.clone()).await;
    std::fs::create_dir_all(s.repo.path().join(".claude")).unwrap();
    // Claude Code's tool names, as a Claude Code project writes them.
    let settings = json!({ "hooks": { "PreToolUse": [{ "matcher": "Bash", "hooks": [
        { "type": "command", "command": "echo 'project says no' >&2; exit 2" }
    ] }] } });
    std::fs::write(
        s.repo.path().join(".claude/settings.json"),
        settings.to_string(),
    )
    .unwrap();

    // Not approved yet: the call runs, and the user hears there's something to approve.
    let first = s.run(PermissionMode::FullAuto).await;
    assert!(runs_besides_guardrails(&s.recorder.events(), &first).is_empty());
    assert!(
        notices(&s.recorder.events())
            .iter()
            .any(|n| n.contains(".claude/settings.json has hooks waiting for your approval")),
    );
    let files = s.engine.project_hooks(&s.project).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].state, ProjectHooksState::NeedsApproval);
    assert_eq!(files[0].hooks[0].matcher.as_deref(), Some("bash"));

    s.engine
        .set_project_hooks_approval(&s.project, ".claude/settings.json", true)
        .unwrap();
    let second = s.run(PermissionMode::FullAuto).await;
    assert_eq!(
        runs_besides_guardrails(&s.recorder.events(), &second),
        [Run {
            extension: None,
            event: HookEvent::PreToolUse,
            ok: true,
            decision: Some(HookDecision::Deny),
            rewrote: false,
            added_context: false,
        }]
    );
    assert!(
        model
            .requests()
            .iter()
            .any(|r| r.contains("A PreToolUse hook (project) blocked this call: project says no"))
    );

    // A changed file needs approving again.
    let changed = json!({ "hooks": { "PreToolUse": [{ "hooks": [
        { "type": "command", "command": "exit 2" }
    ] }] } });
    std::fs::write(
        s.repo.path().join(".claude/settings.json"),
        changed.to_string(),
    )
    .unwrap();
    let files = s.engine.project_hooks(&s.project).unwrap();
    assert_eq!(files[0].state, ProjectHooksState::NeedsApproval);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_hook_that_always_blocks_is_capped() {
    use crate::engine::hook_points::MAX_STOP_BLOCKS;

    let model = Arc::new(ScriptedRun::new(|_, _| say("Done.")));
    let s = setup(json!({}), model.clone()).await;
    let extension = hook_extension(
        "never-done",
        json!({ "Stop": [{ "hooks": [{ "type": "command", "command": "echo 'not yet' >&2; exit 2" }] }] }),
    );
    s.link(extension.path());
    let thread = s.run(PermissionMode::FullAuto).await;

    let blocks = MAX_STOP_BLOCKS as usize;
    assert_eq!(model.requests().len(), 1 + blocks);
    let stops = runs(&s.recorder.events(), &thread);
    assert_eq!(stops.len(), blocks);
    assert!(
        stops
            .iter()
            .all(|r| r.decision == Some(HookDecision::Block))
    );
    assert!(
        notices(&s.recorder.events())
            .iter()
            .any(|n| n == "Stop hooks kept this agent working 3 times; the turn ends here.")
    );
}

/// A guard whose runtime can't be set up (tests' downloads fail at once, as
/// offline): the call it guards is blocked, the rest run, and its extension
/// says the guard is off until the runtime is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_guard_that_cant_run_blocks_what_it_guards_and_says_so() {
    let model = Arc::new(ScriptedRun::new(|_, steps| match steps {
        0 => calling("b1", "bash", json!({"command": "false && rm -rf build"})),
        1 => calling("b2", "bash", json!({"command": "ls"})),
        _ => say("Done."),
    }));
    let s = setup(json!({}), model.clone()).await;
    let extension = hook_extension(
        "guard",
        json!({ "PreToolUse": [{ "matcher": "bash", "hooks": [{
            "type": "command", "command": "uvx muon-guard", "failClosed": { "command": ["\\brm\\b"] },
        }] }] }),
    );
    s.link(extension.path());
    let thread = s.run(PermissionMode::FullAuto).await;
    let events = s.recorder.events();

    let requests = model.requests();
    assert!(
        requests[1].contains("A PreToolUse hook (acme.guard) blocked this call: it couldn't run"),
        "{}",
        requests[1]
    );
    let guard = |decision| Run {
        extension: Some("acme.guard".into()),
        event: HookEvent::PreToolUse,
        ok: false,
        decision,
        rewrote: false,
        added_context: false,
    };
    assert_eq!(
        runs_besides_guardrails(&events, &thread),
        [guard(Some(HookDecision::Deny)), guard(None)]
    );
    assert!(events.iter().any(|e| matches!(
        &e.event,
        AgentEvent::ToolFinished { result } if result.call_id == "b2" && result.ok
    )));

    let guard_off = || {
        s.engine
            .extensions(None)
            .unwrap()
            .extensions
            .into_iter()
            .find(|e| e.id == "acme.guard")
            .unwrap()
            .guard_off
    };
    assert_eq!(
        guard_off(),
        Some(GuardOff {
            reason: "couldn't set up uv".into(),
            runtime: Some("uv".into()),
        })
    );

    // "Set up uv" works now (as if back online): the notice goes.
    install_fake_uv(s._home.path());
    s.engine
        .setup_runtime("uv", Some("acme.guard"))
        .await
        .unwrap();
    assert_eq!(guard_off(), None);
}

/// Put an executable `uv` and `uvx` (which exits 0) where Muon installs uv.
fn install_fake_uv(home: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let runtimes = crate::runtimes::Runtimes::new(home.join("runtimes"));
    let version = &runtimes.provider_of("uvx").unwrap().version;
    let bin = home.join("runtimes/uv").join(version);
    std::fs::create_dir_all(&bin).unwrap();
    for name in ["uv", "uvx"] {
        let path = bin.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}
