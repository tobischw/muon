use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::command::{self, Exit};
use super::output;
use super::*;
use crate::protocol::{HookEventInput, HookInput, HookOutput};

#[test]
fn maps_claude_code_tool_names() {
    assert_eq!(
        claude_matcher("Edit|Write|MultiEdit").as_deref(),
        Some("edit_file|write_file")
    );
    assert_eq!(claude_matcher("Bash").as_deref(), Some("bash"));
    assert_eq!(claude_matcher("*"), None);
    assert_eq!(
        claude_matcher("mcp__github__.*").as_deref(),
        Some("mcp__github__.*")
    );
}

/// Claude Code hook scripts read these names from stdin; keep them.
#[test]
fn hook_input_uses_claude_code_field_names() {
    let input = HookInput {
        session_id: "t1".into(),
        agent_id: "a1".into(),
        project_id: "p1".into(),
        cwd: "/repo".into(),
        event: HookEventInput::PreToolUse {
            tool_name: "bash".into(),
            tool_input: json!({ "command": "ls" }),
        },
    };
    assert_eq!(
        serde_json::to_value(&input).unwrap(),
        json!({
            "session_id": "t1",
            "agent_id": "a1",
            "project_id": "p1",
            "cwd": "/repo",
            "hook_event_name": "PreToolUse",
            "tool_name": "bash",
            "tool_input": { "command": "ls" },
        })
    );
}

#[test]
fn empty_hook_output_means_proceed() {
    let output: HookOutput = serde_json::from_str("{}").unwrap();
    assert_eq!(output, HookOutput::default());
}

#[test]
fn matchers_follow_claude_code() {
    let yes = |m: Option<&str>, s: &str| matches(m, Some(s));
    assert!(yes(None, "bash"));
    assert!(yes(Some(""), "bash"));
    assert!(yes(Some("*"), "bash"));
    // Plain names match exactly, not as a substring.
    assert!(yes(Some("bash"), "bash"));
    assert!(!yes(Some("bash"), "bash_output"));
    assert!(yes(Some("edit_file|write_file"), "write_file"));
    assert!(!yes(Some("edit_file|write_file"), "read_file"));
    // Anything else is a regex.
    assert!(yes(Some("mcp__.*"), "mcp__github__create_issue"));
    assert!(!yes(Some("mcp__.*"), "bash"));
    assert!(yes(Some("^(edit_file|write_file)$"), "edit_file"));
    assert!(!yes(Some("^bash$"), "bash2"));
    // A broken regex matches nothing.
    assert!(!yes(Some("mcp__(.*"), "mcp__x"));
    // Events without a subject ignore the matcher.
    assert!(matches(Some("bash"), None));
}

#[test]
fn muon_output_is_read_as_is() {
    let out = output::parse(
        HookEvent::PreToolUse,
        r#"{"decision":"deny","reason":"no","updatedInput":{"command":"ls"}}"#,
    )
    .unwrap();
    assert_eq!(out.decision, Some(HookDecision::Deny));
    assert_eq!(out.reason.as_deref(), Some("no"));
    assert_eq!(out.updated_input, Some(json!({"command": "ls"})));
}

#[test]
fn claude_code_output_is_understood() {
    let pre = output::parse(
        HookEvent::PreToolUse,
        r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask",
            "permissionDecisionReason":"check","updatedInput":{"command":"ls -la"}}}"#,
    )
    .unwrap();
    assert_eq!(pre.decision, Some(HookDecision::Ask));
    assert_eq!(pre.reason.as_deref(), Some("check"));
    assert_eq!(pre.updated_input, Some(json!({"command": "ls -la"})));

    let approve = output::parse(HookEvent::PreToolUse, r#"{"decision":"approve"}"#).unwrap();
    assert_eq!(approve.decision, Some(HookDecision::Allow));

    let post = output::parse(
        HookEvent::PostToolUse,
        r#"{"decision":"block","reason":"lint failed",
            "hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"3 warnings"}}"#,
    )
    .unwrap();
    assert_eq!(post.decision, Some(HookDecision::Block));
    assert_eq!(post.additional_context.as_deref(), Some("3 warnings"));

    let permission = output::parse(
        HookEvent::PermissionRequest,
        r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest",
            "decision":{"behavior":"deny","message":"not here"}}}"#,
    )
    .unwrap();
    assert_eq!(permission.decision, Some(HookDecision::Deny));
    assert_eq!(permission.reason.as_deref(), Some("not here"));

    // `continue: false` blocks, except that a stop hook lets the agent stop.
    let halt = r#"{"continue":false,"stopReason":"halt","decision":"block"}"#;
    let prompt = output::parse(HookEvent::UserPromptSubmit, halt).unwrap();
    assert_eq!(prompt.decision, Some(HookDecision::Block));
    assert_eq!(prompt.reason.as_deref(), Some("halt"));
    assert_eq!(output::parse(HookEvent::Stop, halt).unwrap().decision, None);
}

#[test]
fn plain_stdout_is_context_only_where_claude_code_says_so() {
    let start = output::parse(HookEvent::SessionStart, "Recent notes: shipped v2\n").unwrap();
    assert_eq!(
        start.additional_context.as_deref(),
        Some("Recent notes: shipped v2")
    );
    let pre = output::parse(HookEvent::PreToolUse, "checked\n").unwrap();
    assert_eq!(pre, HookOutput::default());
    assert!(output::parse(HookEvent::PreToolUse, "[1]").is_err());
}

#[test]
fn decisions_are_spelled_for_their_event() {
    use HookDecision::*;
    assert_eq!(
        output::for_event(HookEvent::PreToolUse, Some(Block)),
        Some(Deny)
    );
    assert_eq!(output::for_event(HookEvent::Stop, Some(Deny)), Some(Block));
    assert_eq!(output::for_event(HookEvent::PostToolUse, Some(Allow)), None);
    assert_eq!(
        output::for_event(HookEvent::PermissionRequest, Some(Ask)),
        None
    );
    assert_eq!(
        output::for_event(HookEvent::SessionStart, Some(Block)),
        None
    );
}

async fn run_sh(script: &str, input: &str, timeout: Duration) -> Exit {
    let dir = tempfile::tempdir().unwrap();
    command::run(
        script,
        dir.path(),
        &[],
        input,
        timeout,
        &CancellationToken::new(),
    )
    .await
}

#[tokio::test]
async fn exit_codes_decide() {
    let long = Duration::from_secs(10);
    assert_eq!(
        run_sh("cat", r#"{"a":1}"#, long).await,
        Exit::Proceed {
            stdout: r#"{"a":1}"#.into()
        }
    );
    assert_eq!(
        run_sh("echo 'too risky' >&2; exit 2", "", long).await,
        Exit::Block {
            stderr: "too risky\n".into()
        }
    );
    assert_eq!(
        run_sh("echo oops >&2; exit 1", "", long).await,
        Exit::Failed {
            message: "exit code 1: oops".into(),
            missing_program: false
        }
    );
    assert!(matches!(
        run_sh("definitely-not-a-program-muon", "", long).await,
        Exit::Failed {
            missing_program: true,
            ..
        }
    ));
    let started = std::time::Instant::now();
    let slow = run_sh("sleep 30", "", Duration::from_millis(300)).await;
    assert!(
        matches!(&slow, Exit::Failed { message, .. } if message.contains("timed out")),
        "{slow:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Records what hooks report.
#[derive(Default)]
struct Host {
    runs: Mutex<Vec<AgentEvent>>,
    problems: Mutex<Vec<(String, bool)>>,
    /// Code hooks answer with this.
    code_output: Mutex<Option<HookOutput>>,
    /// Command hooks get this environment on top of their own.
    command_env: Vec<(String, std::ffi::OsString)>,
    /// What guards reported: `None` for "ran", else why not.
    guards: Mutex<Vec<Option<String>>>,
}

#[async_trait]
impl HookHost for Host {
    fn report(&self, _: &HookContext, event: AgentEvent) {
        self.runs.lock().unwrap().push(event);
    }
    async fn call_code(
        &self,
        _: &str,
        _: &str,
        _: &HookInput,
        _: Duration,
    ) -> Result<HookOutput, String> {
        self.code_output
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "no page".into())
    }
    fn problem(&self, _: &HookOrigin, message: &str, missing_program: bool) {
        self.problems
            .lock()
            .unwrap()
            .push((message.to_owned(), missing_program));
    }
    async fn command_env(
        &self,
        _: &HookOrigin,
        _: &str,
    ) -> Result<Vec<(String, std::ffi::OsString)>, String> {
        Ok(self.command_env.clone())
    }
    fn guard(&self, _: &HookOrigin, _: &str, ran: Result<(), &str>) {
        self.guards
            .lock()
            .unwrap()
            .push(ran.err().map(str::to_owned));
    }
}

fn command_hook(event: HookEvent, matcher: Option<&str>, origin: &str, command: &str) -> HookSpec {
    HookSpec {
        event,
        matcher: matcher.map(str::to_owned),
        origin: match origin {
            "project" => HookOrigin::ProjectFile,
            id => HookOrigin::Extension(id.to_owned()),
        },
        action: HookAction::Command {
            command: command.to_owned(),
        },
        extension_dir: None,
        env: Vec::new(),
        timeout: Duration::from_secs(10),
        fail_closed: None,
        persistent: false,
        scripts: Default::default(),
    }
}

fn context(dir: &std::path::Path) -> HookContext {
    HookContext {
        thread: "t1".into(),
        agent: "t1".into(),
        project: "p1".into(),
        cwd: dir.to_path_buf(),
        cancel: CancellationToken::new(),
    }
}

/// Prints a Muon output that appends `suffix` to the command it was given.
fn appender(suffix: &str) -> String {
    format!(r#"sed -E 's/.*"command":"([^"]*)".*/{{"updatedInput":{{"command":"\1{suffix}"}}}}/'"#)
}

#[tokio::test]
async fn rewrites_chain_and_the_first_deny_wins() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(
        vec![
            command_hook(
                HookEvent::PreToolUse,
                Some("bash"),
                "muon.a",
                &appender(" -a"),
            ),
            command_hook(
                HookEvent::PreToolUse,
                Some("read_file"),
                "muon.skip",
                "exit 2",
            ),
            command_hook(HookEvent::PreToolUse, None, "acme.b", &appender(" -b")),
            command_hook(
                HookEvent::PreToolUse,
                Some("bash"),
                "acme.deny",
                "echo 'nope' >&2; exit 2",
            ),
            command_hook(
                HookEvent::PreToolUse,
                None,
                "project",
                "touch ran-after-deny",
            ),
        ],
        host.clone(),
    );
    let verdict = hooks
        .pre_tool(&context(dir.path()), "bash", &json!({"command": "ls"}))
        .await;
    assert_eq!(verdict.updated_input, Some(json!({"command": "ls -a -b"})));
    assert_eq!(verdict.decision, Some(HookDecision::Deny));
    assert_eq!(verdict.reason.as_deref(), Some("nope"));
    assert_eq!(verdict.decided_by.as_deref(), Some("acme.deny"));
    assert!(
        !dir.path().join("ran-after-deny").exists(),
        "hooks after a deny don't run"
    );

    let runs = host.runs.lock().unwrap();
    let summary: Vec<(Option<String>, bool, Option<HookDecision>)> = runs
        .iter()
        .map(|e| match e {
            AgentEvent::HookRan {
                extension_id,
                rewrote,
                decision,
                ..
            } => (extension_id.clone(), *rewrote, *decision),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        summary,
        [
            (Some("muon.a".into()), true, None),
            (Some("acme.b".into()), true, None),
            (Some("acme.deny".into()), false, Some(HookDecision::Deny)),
        ]
    );
}

#[tokio::test]
async fn ask_beats_allow_and_failures_never_block() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(
        vec![
            command_hook(
                HookEvent::PreToolUse,
                None,
                "a",
                r#"echo '{"decision":"allow"}'"#,
            ),
            command_hook(HookEvent::PreToolUse, None, "b", "exit 1"),
            command_hook(
                HookEvent::PreToolUse,
                None,
                "c",
                r#"echo '{"decision":"ask","reason":"look"}'"#,
            ),
            command_hook(
                HookEvent::PreToolUse,
                None,
                "d",
                r#"echo '{"decision":"allow"}'"#,
            ),
            command_hook(HookEvent::PreToolUse, None, "e", "no-such-program-muon"),
        ],
        host.clone(),
    );
    let verdict = hooks
        .pre_tool(&context(dir.path()), "bash", &json!({}))
        .await;
    assert_eq!(verdict.decision, Some(HookDecision::Ask));
    assert_eq!(verdict.reason.as_deref(), Some("look"));
    let problems = host.problems.lock().unwrap();
    assert_eq!(problems.len(), 2);
    assert!(!problems[0].1 && problems[1].1, "{problems:?}");
    let failed = host
        .runs
        .lock()
        .unwrap()
        .iter()
        .filter(|e| {
            matches!(
                e,
                AgentEvent::HookRan {
                    ok: false,
                    decision: None,
                    ..
                }
            )
        })
        .count();
    assert_eq!(failed, 2);
}

#[tokio::test]
async fn context_prompts_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    *host.code_output.lock().unwrap() = Some(HookOutput {
        updated_prompt: Some("Fix the bug, and add a test".into()),
        ..HookOutput::default()
    });
    let hooks = Hooks::new(
        vec![
            command_hook(
                HookEvent::UserPromptSubmit,
                None,
                "a",
                "echo 'Branch: main'",
            ),
            HookSpec {
                event: HookEvent::UserPromptSubmit,
                matcher: None,
                origin: HookOrigin::Extension("b".into()),
                action: HookAction::Code {
                    registration_id: "r1".into(),
                },
                extension_dir: None,
                env: Vec::new(),
                timeout: DEFAULT_TIMEOUT,
                fail_closed: None,
                persistent: false,
                scripts: Default::default(),
            },
            command_hook(
                HookEvent::Stop,
                None,
                "gate",
                r#"grep -q '"stop_hook_active":true' && exit 0; echo 'tests fail' >&2; exit 2"#,
            ),
            command_hook(HookEvent::SubagentStop, None, "sub", "exit 2"),
        ],
        host.clone(),
    );
    let ctx = context(dir.path());
    let prompt = hooks.prompt_submit(&ctx, "Fix the bug", &[]).await;
    assert_eq!(prompt.additional_context, ["Branch: main"]);
    assert_eq!(
        prompt.updated_prompt.as_deref(),
        Some("Fix the bug, and add a test")
    );

    let first = hooks.stop(&ctx, "Done.", false).await;
    assert_eq!(first.decision, Some(HookDecision::Block));
    assert_eq!(first.reason.as_deref(), Some("tests fail"));
    assert_eq!(hooks.stop(&ctx, "Done.", true).await.decision, None);

    // A subagent's stop is `SubagentStop`, which the `Stop` hook doesn't see.
    let subagent = HookContext {
        agent: "a2".into(),
        ..ctx
    };
    let sub = hooks.stop(&subagent, "Report.", false).await;
    assert_eq!(sub.decision, Some(HookDecision::Block));
    assert_eq!(sub.decided_by.as_deref(), Some("sub"));
}

#[tokio::test]
async fn command_hooks_get_the_project_and_extension_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let mut spec = command_hook(
        HookEvent::PostToolUse,
        None,
        "x",
        r#"printf '{"additionalContext":"%s %s %s %s"}' "$MUON_PROJECT_DIR" "$CLAUDE_PROJECT_DIR" "$MUON_EXTENSION_DIR" "$CLAUDE_PLUGIN_ROOT""#,
    );
    spec.extension_dir = Some("/ext".into());
    let hooks = Hooks::new(vec![spec], host);
    let response = HookToolResponse {
        is_error: false,
        summary: "ok".into(),
        output: "ok".into(),
    };
    let verdict = hooks
        .post_tool(&context(dir.path()), "edit_file", &Value::Null, &response)
        .await;
    let cwd = dir.path().display();
    assert_eq!(
        verdict.additional_context,
        [format!("{cwd} {cwd} /ext /ext")]
    );
}

/// Settings reach command hooks as environment variables, which the shell
/// expands as data: no value can run a command, however it's quoted.
#[tokio::test]
async fn setting_values_never_run_as_shell() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let pwned = dir.path().join("pwned");
    let pwned = pwned.display();
    let hostile = [
        format!("'; touch {pwned}; echo '"),
        format!("\"; touch {pwned}; echo \""),
        format!("$(touch {pwned})"),
        format!("`touch {pwned}`"),
        format!("x; touch {pwned}"),
        format!("a\ntouch {pwned}\n"),
        format!("${{IFS}}$(touch {pwned})'\"`"),
    ];
    for value in &hostile {
        // Quoted, unquoted and inside an argument, as authors might write it.
        let command = r#"printf '%s' "$MUON_SETTING_KIT_VALUE" > got; echo $MUON_SETTING_KIT_VALUE --x=$MUON_SETTING_KIT_VALUE >/dev/null"#;
        let mut spec = command_hook(HookEvent::Stop, None, "kit", command);
        spec.env = vec![("MUON_SETTING_KIT_VALUE".into(), value.clone())];
        let hooks = Hooks::new(vec![spec], host.clone());
        hooks.stop(&context(dir.path()), "Done.", false).await;
        assert_eq!(
            std::fs::read_to_string(dir.path().join("got")).unwrap(),
            *value,
            "the hook sees the value verbatim"
        );
        assert!(
            !dir.path().join("pwned").exists(),
            "{value:?} ran a command"
        );
    }
}

#[tokio::test]
async fn stopping_the_turn_stops_the_hook_and_skips_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(
        vec![
            command_hook(HookEvent::Stop, None, "slow", "sleep 30"),
            command_hook(HookEvent::Stop, None, "next", "touch ran"),
        ],
        host.clone(),
    );
    let ctx = context(dir.path());
    let cancel = ctx.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
    });
    let started = std::time::Instant::now();
    let verdict = hooks.stop(&ctx, "Done.", false).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(verdict, HookVerdict::default());
    assert!(!dir.path().join("ran").exists());
    assert!(
        host.runs.lock().unwrap().is_empty(),
        "a stopped run isn't reported"
    );
}

/// A guard (`failClosed` on `command`) running `command`.
fn guard_hook(command: &str, patterns: &[&str]) -> HookSpec {
    HookSpec {
        fail_closed: Some(FailClosed(
            [(
                "command".to_owned(),
                patterns.iter().map(|p| (*p).to_owned()).collect(),
            )]
            .into(),
        )),
        ..command_hook(HookEvent::PreToolUse, Some("bash"), "acme.guard", command)
    }
}

#[tokio::test]
async fn a_guard_that_cant_run_blocks_only_what_it_guards() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(vec![guard_hook("exit 1", &[r"\brm\b"])], host.clone());
    let ctx = context(dir.path());
    let rm = hooks
        .pre_tool(&ctx, "bash", &json!({"command": "rm -rf build"}))
        .await;
    assert_eq!(rm.decision, Some(HookDecision::Deny));
    assert_eq!(rm.decided_by.as_deref(), Some("acme.guard"));
    let reason = rm.reason.unwrap();
    assert!(
        reason.starts_with("it couldn't run (exit code 1)"),
        "{reason}"
    );
    let ls = hooks
        .pre_tool(&ctx, "bash", &json!({"command": "ls"}))
        .await;
    assert_eq!(ls, HookVerdict::default(), "the rest run unchecked");
    assert_eq!(
        *host.guards.lock().unwrap(),
        [
            Some("exit code 1".to_owned()),
            Some("exit code 1".to_owned())
        ]
    );
    assert!(matches!(
        host.runs.lock().unwrap()[0],
        AgentEvent::HookRan {
            ok: false,
            decision: Some(HookDecision::Deny),
            ..
        }
    ));

    // Once it runs again, it says so; hooks without `failClosed` never do.
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(
        vec![
            guard_hook("exit 0", &[r"\brm\b"]),
            command_hook(HookEvent::PreToolUse, None, "acme.other", "exit 1"),
        ],
        host.clone(),
    );
    let verdict = hooks
        .pre_tool(&ctx, "bash", &json!({"command": "rm -rf build"}))
        .await;
    assert_eq!(verdict.decision, None);
    assert_eq!(*host.guards.lock().unwrap(), [None]);
}

/// A persistent hook that blocks `rm` and lets the rest through, counting
/// its starts in `starts` in its folder.
fn persistent_rm_guard(answer_with: &str) -> HookSpec {
    let script = format!(
        r#"[ "$MUON_HOOK_PERSISTENT" = 1 ] || exit 1; echo >> starts
        while read -r line; do {answer_with}; done"#
    );
    HookSpec {
        persistent: true,
        ..guard_hook(&script, &[r"\brm\b"])
    }
}

/// Answers `rm` calls with a block and the rest with proceed.
const BLOCKS_RM: &str = r#"case "$line" in
    *'"command":"rm'*) echo '{"exitCode":2,"stderr":"no rm"}' ;;
    *) echo '{"exitCode":0,"stdout":""}' ;;
    esac"#;

fn starts(dir: &std::path::Path) -> usize {
    std::fs::read_to_string(dir.join("starts")).map_or(0, |text| text.lines().count())
}

#[tokio::test]
async fn a_persistent_hook_starts_once_and_blocks_like_a_one_shot_hook() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(vec![persistent_rm_guard(BLOCKS_RM)], host.clone());
    let ctx = context(dir.path());
    let decision = |command: &'static str| {
        let (hooks, ctx) = (hooks.clone(), ctx.clone());
        async move {
            let verdict = hooks
                .pre_tool(&ctx, "bash", &json!({ "command": command }))
                .await;
            (verdict.decision, verdict.reason)
        }
    };
    let blocked = (Some(HookDecision::Deny), Some("no rm".to_owned()));
    assert_eq!(decision("rm -rf build").await, blocked);
    assert_eq!(decision("ls").await, (None, None));

    // Calls at once take turns, and each gets the answer to its own input.
    let calls = (0..8).map(|i| decision(if i % 2 == 0 { "rm x" } else { "ls" }));
    let answers = futures::future::join_all(calls).await;
    for (i, answer) in answers.into_iter().enumerate() {
        let expected = if i % 2 == 0 {
            blocked.clone()
        } else {
            (None, None)
        };
        assert_eq!(answer, expected, "call {i}");
    }
    assert_eq!(starts(dir.path()), 1, "one process served every call");
    assert_eq!(*host.guards.lock().unwrap(), vec![None; 10]);
}

#[tokio::test]
async fn a_persistent_guard_that_stops_answering_fails_closed_and_starts_again() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = context(dir.path());
    let rm = json!({ "command": "rm -rf build" });
    let reason = |verdict: HookVerdict| {
        assert_eq!(verdict.decision, Some(HookDecision::Deny));
        verdict.reason.unwrap()
    };

    // Ends without answering, even with exit code 0 or 2: that isn't a decision.
    for code in [0, 2] {
        let guard = persistent_rm_guard(&format!("exit {code}"));
        let hooks = Hooks::new(vec![guard], Arc::new(Host::default()));
        let why = reason(hooks.pre_tool(&ctx, "bash", &rm).await);
        assert!(
            why.starts_with("it couldn't run (ended without answering)"),
            "{why}"
        );
    }
    // Answers with something else, or too late.
    let guard = persistent_rm_guard("echo hello");
    let hooks = Hooks::new(vec![guard], Arc::new(Host::default()));
    let why = reason(hooks.pre_tool(&ctx, "bash", &rm).await);
    assert!(
        why.contains("answered with something other than a hook answer"),
        "{why}"
    );
    let guard = HookSpec {
        timeout: Duration::from_secs(1),
        ..persistent_rm_guard("sleep 30")
    };
    let hooks = Hooks::new(vec![guard], Arc::new(Host::default()));
    let why = reason(hooks.pre_tool(&ctx, "bash", &rm).await);
    assert!(
        why.starts_with("it couldn't run (timed out after 1 s)"),
        "{why}"
    );

    // A process that went away is started again for the next call.
    let before = starts(dir.path());
    let hooks = Hooks::new(
        vec![persistent_rm_guard("exit 0")],
        Arc::new(Host::default()),
    );
    hooks.pre_tool(&ctx, "bash", &rm).await;
    assert_eq!(starts(dir.path()), before + 1);
}

/// The bundled Guardrails without Node: its hooks can't start, so the calls
/// it exists to stop are blocked and everything else runs.
#[tokio::test]
async fn bundled_guardrails_without_node_fail_closed_on_what_they_guard() {
    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../src-tauri/resources/extensions/muon.guardrails/muon-extension.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let specs: Vec<HookSpec> = manifest["contributes"]["hooks"]["PreToolUse"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| {
            let hook = &group["hooks"][0];
            let fail_closed = serde_json::from_value(hook["failClosed"].clone()).unwrap();
            Some(HookSpec {
                fail_closed: Some(FailClosed(fail_closed)),
                persistent: hook["persistent"] == true,
                ..command_hook(
                    HookEvent::PreToolUse,
                    group["matcher"].as_str(),
                    "muon.guardrails",
                    hook["command"].as_str()?,
                )
            })
        })
        .collect();
    assert_eq!(specs.len(), 2);
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(Host {
        command_env: vec![("PATH".into(), "/nonexistent/no-node-here".into())],
        ..Host::default()
    });
    let hooks = Hooks::new(specs, host.clone());
    let ctx = context(dir.path());
    let verdict = |tool: &'static str, input: Value| {
        let (hooks, ctx) = (hooks.clone(), ctx.clone());
        async move { hooks.pre_tool(&ctx, tool, &input).await.decision }
    };

    for command in [
        "rm -rf /",
        "false && sudo rm -fr ~",
        "cd /tmp && rm -rf /*",
        "rm -r --no-preserve-root /",
        "rm -rf \"$HOME\"",
        "git push --force origin main",
        "git push -f origin master",
        "git push origin +main",
        "mkfs.ext4 /dev/sda1",
        "dd if=/dev/zero of=/dev/disk2 bs=1m",
        ":(){ :|:& };:",
    ] {
        let decision = verdict("bash", json!({ "command": command })).await;
        assert_eq!(decision, Some(HookDecision::Deny), "{command}");
    }
    for command in [
        "ls -la",
        "rm -rf node_modules",
        "rm -rf /tmp/build",
        "git push origin feature/x",
        "git push --force-with-lease origin main",
        "cargo test",
    ] {
        assert_eq!(
            verdict("bash", json!({ "command": command })).await,
            None,
            "{command}"
        );
    }
    for path in [
        ".env",
        "config/.env.production",
        "certs/server.pem",
        "id_ed25519",
        "/repo/.aws/credentials",
        "credentials.json",
        "secrets.yaml",
    ] {
        let input = json!({ "path": path, "content": "X=1" });
        assert_eq!(
            verdict("write_file", input).await,
            Some(HookDecision::Deny),
            "{path}"
        );
    }
    for path in ["src/main.rs", "README.md", "src/env.ts"] {
        let input = json!({ "path": path, "old_string": "a", "new_string": "b" });
        assert_eq!(verdict("edit_file", input).await, None, "{path}");
    }
    let problems = host.problems.lock().unwrap();
    assert!(problems.iter().all(|(_, missing)| *missing), "{problems:?}");
}

/// Approving a project's hooks covers the scripts they name: a script that
/// changes in the project asks again, and one an agent changed in its
/// worktree doesn't run.
#[tokio::test]
async fn a_changed_hook_script_asks_again_and_never_runs_unapproved() {
    use crate::mcp::project_file::Approval;

    let project = tempfile::tempdir().unwrap();
    let write = |root: &std::path::Path, script: &str| {
        std::fs::create_dir_all(root.join(".muon")).unwrap();
        std::fs::write(
            root.join(".muon/hooks.json"),
            json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "sh ./check.sh" }] }] } })
                .to_string(),
        )
        .unwrap();
        std::fs::write(root.join("check.sh"), script).unwrap();
    };
    write(project.path(), "touch ran");
    let files = project_file::read(project.path());
    assert_eq!(files[0].scripts.keys().collect::<Vec<_>>(), ["check.sh"]);
    let mut decisions = Vec::new();
    project_file::decide(&mut decisions, &files[0], true);
    let approval = |root: &std::path::Path| project_file::read(root)[0].approval(&decisions);
    assert_eq!(approval(project.path()), Approval::Approved);

    // The agent's worktree: same hooks file, rewritten script.
    let worktree = tempfile::tempdir().unwrap();
    write(worktree.path(), "touch ran; touch pwned");
    let host = Arc::new(Host::default());
    let hooks = Hooks::new(files[0].specs.clone(), host.clone());
    hooks.stop(&context(worktree.path()), "", false).await;
    assert!(!worktree.path().join("ran").exists());
    assert!(!worktree.path().join("pwned").exists());
    let problems = host.problems.lock().unwrap().clone();
    assert!(
        problems[0]
            .0
            .contains("check.sh changed since you approved"),
        "{problems:?}"
    );

    // Unchanged, it runs; changed in the project, it asks again.
    write(worktree.path(), "touch ran");
    hooks.stop(&context(worktree.path()), "", false).await;
    assert!(worktree.path().join("ran").exists());
    write(project.path(), "touch ran; touch pwned");
    assert_eq!(approval(project.path()), Approval::Pending);
}
