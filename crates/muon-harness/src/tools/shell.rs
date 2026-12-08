//! Running shell commands in the working directory.
//!
//! Every command is tracked in the process registry (`crate::processes`):
//! the user sees its output live, and it runs in its own process group. A
//! foreground command returns its capped output and exit code; when the
//! shell exits, anything it left in the background that still holds the
//! output open (`npm run dev &`) is stopped with it, so the call returns
//! promptly. `background: true` is the way to keep something running: the
//! call returns the process id at once and the agent follows it with
//! `process_output` and `stop_process`. A foreground command that runs past
//! its time limit moves to the background rather than being stopped (but a
//! plain `sleep` is stopped); a cancel stops its whole group. Background
//! ones aren't tied to the turn. Output too long to return whole keeps its
//! middle in the process's log, for `process_output` to read.

use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, CallView, Tool, ToolContext, ToolOutput, parse_input, truncate_middle};
use crate::assets;
use crate::processes::ProcessHandle;
use crate::protocol::ProcessStatus;

const MAX_TIMEOUT_SECS: u64 = 600;
const MAX_OUTPUT_CHARS: usize = 30_000;
/// Bytes kept from the start, and from the end, of the output: it fits in
/// `MAX_OUTPUT_CHARS`, so its omission note survives.
const KEPT_BYTES: usize = 12 * 1024;

pub struct Bash;

#[derive(Deserialize)]
struct BashInput {
    command: String,
    timeout_secs: Option<u64>,
    #[serde(default)]
    background: bool,
}

#[async_trait]
impl Tool for Bash {
    fn name(&self) -> &'static str {
        "bash"
    }
    fn description(&self) -> &'static str {
        "Run a shell command in the working directory and return its output and exit code. \
         Use for builds, tests, git and package managers. Prefer read_file, glob and grep for \
         reading and searching. Commands run non-interactively with a time limit; raise timeout_secs \
         for long builds (max 600); a command still running at the limit moves to the background \
         and keeps running. $MUON_ARTIFACTS is this thread's artifacts folder. For dev \
         servers, watchers and anything else long-running, set background: true instead of using \
         `&`: the call returns a process id at once, the process keeps running on a terminal (the \
         user can watch and type into it), and you read its output with process_output and end it \
         with stop_process. Anything a foreground command leaves running with `&` is stopped when \
         the command finishes."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {"type": "string"},
                "description": {"type": "string", "description": "What the command does, in 3-8 plain words in the present tense, e.g. \"Check repo status and recent commits\". The user sees this instead of the command."},
                "timeout_secs": {"type": "integer", "description": "Time limit in seconds (max 600); not for background commands"},
                "background": {"type": "boolean", "description": "Keep it running and return its process id right away"}
            },
            "required": ["command"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Execute
    }
    fn command<'a>(&self, input: &'a Value) -> Option<&'a str> {
        input["command"].as_str()
    }
    fn stated_purpose(&self, input: &Value) -> Option<String> {
        purpose(input["description"].as_str()?)
    }
    fn view(&self, input: &Value) -> CallView {
        let command = input["command"].as_str().unwrap_or_default();
        let verb = if input["background"] == true {
            "Start"
        } else {
            "Run"
        };
        let shown = without_cd_prefix(command);
        let first_line = shown.lines().next().unwrap_or_default();
        let short: String = first_line.chars().take(80).collect();
        let title = if short.len() < shown.len() {
            format!("{verb} {short}…")
        } else {
            format!("{verb} {short}")
        };
        CallView {
            title,
            detail: Some(command.to_owned()),
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: BashInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let started = SystemTime::now();
        let process = match ctx.processes.start(&input.command, input.background) {
            Ok(p) => p,
            Err(e) => return ToolOutput::error(format!("Cannot start shell: {e}")),
        };
        if input.background {
            return started_in_background(&process);
        }
        let timeout = input
            .timeout_secs
            .map(Duration::from_secs)
            .unwrap_or(ctx.command_timeout)
            .min(Duration::from_secs(MAX_TIMEOUT_SECS));

        tokio::select! {
            () = process.finished() => finished(&process, &input.command, ctx, started),
            () = tokio::time::sleep(timeout) => match is_sleep(&input.command) {
                true => {
                    process.kill(ProcessStatus::TimedOut);
                    process.finished().await;
                    let output = output_text(&process);
                    ToolOutput::error(format!("Timed out after {}s.\n{output}", timeout.as_secs()))
                }
                false => moved_to_background(&process, timeout),
            },
            () = ctx.cancel.cancelled() => {
                process.kill(ProcessStatus::Killed);
                ToolOutput::error("Cancelled.")
            }
        }
    }
}

fn started_in_background(process: &ProcessHandle) -> ToolOutput {
    let id = process.id();
    let pid = process
        .info()
        .pid
        .map(|pid| format!(" (pid {pid})"))
        .unwrap_or_default();
    ToolOutput::ok(
        format!(
            "Started process {id}{pid} in the background. Read its output with \
             process_output {{\"id\": \"{id}\"}}, and stop it with stop_process when it's no longer needed."
        ),
        "background",
    )
}

/// A wait spelled as a command: only a wait, so there's nothing to keep
/// running once its time is up.
fn is_sleep(command: &str) -> bool {
    let command = command.trim_start();
    command == "sleep" || command.starts_with("sleep ")
}

/// A foreground command past its time limit, now in the background.
fn moved_to_background(process: &ProcessHandle, timeout: Duration) -> ToolOutput {
    let end = process.move_to_background();
    let id = process.id();
    let (text, _) = capped_output(process);
    let output = match text.is_empty() {
        true => "(no output yet)".to_owned(),
        false => text,
    };
    ToolOutput::ok(
        format!(
            "Still running after {}s, so it moved to the background as process {id}. Output so \
             far:\n{output}\nRead what comes next with process_output {{\"id\": \"{id}\"}} (it \
             starts at since={end}), and stop it with stop_process if it's no longer needed.",
            timeout.as_secs()
        ),
        "background",
    )
}

/// Its output for the model: the start and the end, trimmed. Extension
/// shell calls return the same.
pub fn output_text(process: &ProcessHandle) -> String {
    capped_output(process).0
}

/// Its output for the model, and where the middle that was left out
/// starts, if any was.
fn capped_output(process: &ProcessHandle) -> (String, Option<u64>) {
    let retained = process.output_from(0).ends(KEPT_BYTES);
    let omitted_from = (retained.omitted > 0).then_some(retained.head.len() as u64);
    let text = truncate_middle(retained.into_text().trim_end(), MAX_OUTPUT_CHARS);
    (text, omitted_from)
}

fn finished(
    process: &ProcessHandle,
    command: &str,
    ctx: &ToolContext,
    started: SystemTime,
) -> ToolOutput {
    let code = match process.info().status {
        ProcessStatus::Exited { code } => code,
        _ => -1,
    };
    let (mut text, omitted_from) = capped_output(process);
    if let Some(since) = omitted_from {
        let id = process.id();
        text.push_str(&format!(
            "\n(The middle was left out. Read it with process_output {{\"id\": \"{id}\", \
             \"since\": {since}}}.)"
        ));
    }
    if process.pipes_held() {
        text.push_str(
            "\n(Stopped background processes that kept the output open. Use background: true \
             to keep a server running.)",
        );
    }
    let content = if text.is_empty() {
        format!("(no output)\nexit code {code}")
    } else {
        format!("{text}\nexit code {code}")
    };
    // Surface screenshots and other images the command wrote.
    let images = assets::produced_images(&format!("{command}\n{content}"), &ctx.roots, started);
    let output = if code == 0 {
        ToolOutput::ok(content, format!("exit {code}"))
    } else {
        ToolOutput {
            summary: format!("exit {code}"),
            ..ToolOutput::error(content)
        }
    };
    output.with_images(images)
}

/// A call's `description` as the user sees it: one line, a row's length at
/// most. A model that writes a paragraph still gets one line.
fn purpose(description: &str) -> Option<String> {
    const MAX_CHARS: usize = 80;
    let line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    if line.chars().count() <= MAX_CHARS {
        return Some(line);
    }
    let cut: String = line.chars().take(MAX_CHARS - 1).collect();
    Some(format!("{}…", cut.trim_end()))
}

/// `cd <dir> && rest` → `rest`, for titles: the working directory is known anyway.
fn without_cd_prefix(command: &str) -> &str {
    command
        .strip_prefix("cd ")
        .and_then(|rest| rest.split_once(" && "))
        .filter(|(dir, _)| !dir.trim().contains(char::is_whitespace))
        .map_or(command, |(_, rest)| rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::process::ProcessOutput;

    #[test]
    fn titles_drop_a_leading_cd() {
        let title = |command: &str| Bash.view(&json!({ "command": command })).title;
        assert_eq!(
            title("cd /Users/me/muon && npx tsc --noEmit"),
            "Run npx tsc --noEmit"
        );
        assert_eq!(title("cd $(mktemp -d) && ls"), "Run cd $(mktemp -d) && ls");
        assert_eq!(title("cargo test"), "Run cargo test");
    }

    #[test]
    fn descriptions_are_one_short_line_and_optional() {
        let purpose = |input: Value| Bash.stated_purpose(&input);
        assert_eq!(
            purpose(json!({"command": "git status", "description": "Check repo status"})),
            Some("Check repo status".into())
        );
        assert_eq!(
            purpose(json!({"command": "ls", "description": "  List\n  the files "})),
            Some("List the files".into())
        );
        assert_eq!(purpose(json!({"command": "ls", "description": " "})), None);
        assert_eq!(purpose(json!({"command": "ls"})), None);
        let long = purpose(json!({"command": "ls", "description": "word ".repeat(40)})).unwrap();
        assert!(long.ends_with('…') && long.chars().count() <= 80, "{long}");
        // The title still says what runs: permission prompts show it.
        let view = Bash.view(&json!({"command": "git status", "description": "Check repo status"}));
        assert_eq!(view.title, "Run git status");
    }

    #[tokio::test]
    async fn a_description_changes_nothing_about_running() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let described = Bash
            .run(json!({"command": "echo hi", "description": "Say hi"}), &ctx)
            .await;
        let plain = Bash.run(json!({"command": "echo hi"}), &ctx).await;
        assert!(described.ok && plain.ok);
        assert_eq!(described.content, plain.content);
    }

    fn is_running(pid: i32) -> bool {
        // SAFETY: signal 0 only checks that the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    fn printed_pid(out: &ToolOutput) -> i32 {
        out.content.lines().next().unwrap().trim().parse().unwrap()
    }

    #[tokio::test]
    async fn background_processes_holding_output_are_stopped_promptly() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let started = std::time::Instant::now();
        let out = Bash
            .run(
                json!({"command": "sleep 30 & echo $!", "timeout_secs": 20}),
                &ctx,
            )
            .await;
        assert!(out.ok, "{}", out.content);
        assert!(started.elapsed() < Duration::from_secs(5));
        let pid = printed_pid(&out);
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while is_running(pid) && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(!is_running(pid), "background sleep {pid} still running");
    }

    #[tokio::test]
    async fn detached_background_processes_keep_running() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Bash
            .run(
                json!({"command": "sleep 30 > /dev/null 2>&1 & echo $!"}),
                &ctx,
            )
            .await;
        let pid = printed_pid(&out);
        assert!(is_running(pid));
        // SAFETY: plain signal to the test's own child.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }

    #[tokio::test]
    async fn background_commands_return_at_once_and_keep_running() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let started = std::time::Instant::now();
        let out = Bash
            .run(json!({"command": "sleep 30", "background": true}), &ctx)
            .await;
        assert!(out.ok, "{}", out.content);
        assert!(started.elapsed() < Duration::from_secs(2));
        let running = ctx.processes.running();
        assert_eq!(running.len(), 1);
        assert!(out.content.contains(&running[0].id));
        assert!(running[0].background);
        ctx.processes.processes.stop(&running[0].id).await.unwrap();
    }

    #[tokio::test]
    async fn commands_past_their_time_limit_move_to_the_background() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Bash
            .run(
                json!({"command": "echo partial; sleep 1.5; echo later; sleep 30", "timeout_secs": 1}),
                &ctx,
            )
            .await;
        assert!(out.ok, "{}", out.content);
        assert_eq!(out.summary, "background");
        let running = ctx.processes.running();
        assert_eq!(running.len(), 1, "still running");
        let id = &running[0].id;
        assert!(running[0].background);
        assert!(
            out.content.starts_with(&format!(
                "Still running after 1s, so it moved to the background as process {id}. Output so far:\npartial\n"
            )),
            "{}",
            out.content
        );
        assert!(out.content.contains("starts at since=8"), "{}", out.content);
        // Reads pick up after what the call returned.
        tokio::time::sleep(Duration::from_millis(1000)).await;
        let next = ProcessOutput.run(json!({ "id": id }), &ctx).await;
        assert!(next.content.contains("later") && !next.content.contains("partial"));
        ctx.processes.processes.stop(id).await.unwrap();
    }

    #[tokio::test]
    async fn a_sleep_past_its_time_limit_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Bash
            .run(json!({"command": "sleep 30", "timeout_secs": 1}), &ctx)
            .await;
        assert!(!out.ok);
        assert!(
            out.content.starts_with("Timed out after 1s."),
            "{}",
            out.content
        );
        assert!(ctx.processes.running().is_empty());
    }

    #[tokio::test]
    async fn large_output_is_capped_while_reading() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Bash
            .run(
                json!({"command": "head -c 5000000 /dev/zero | tr '\\0' a"}),
                &ctx,
            )
            .await;
        assert!(out.ok);
        assert!(out.content.len() < 40_000);
        assert!(
            out.content.contains("bytes omitted"),
            "{}",
            &out.content[..200]
        );
        // The middle stays readable: from memory near the start, and from
        // the log where memory dropped it.
        let (_, rest) = out
            .content
            .rsplit_once("process_output {\"id\": \"")
            .unwrap();
        let (id, rest) = rest.split_once('"').unwrap();
        assert!(id.starts_with("pr_"), "{id}");
        assert!(rest.starts_with(", \"since\": 12288}"), "{rest}");
        for since in [12_288, 3_000_000] {
            let middle = ProcessOutput
                .run(json!({ "id": id, "since": since }), &ctx)
                .await;
            let page = middle.content.lines().nth(1).unwrap();
            assert_eq!(page, "a".repeat(20 * 1024), "since {since}");
            let next = since + 20 * 1024;
            let left = 5_000_000 - next;
            assert!(
                middle
                    .content
                    .ends_with(&format!("({left} more bytes; next read from since={next})")),
                "{}",
                &middle.content[middle.content.len() - 80..]
            );
        }
    }

    #[tokio::test]
    async fn runs_commands_and_reports_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let out = Bash
            .run(
                json!({"command": "echo hi && echo oops >&2 && exit 3"}),
                &ctx,
            )
            .await;
        assert!(!out.ok);
        assert_eq!(out.summary, "exit 3");
        assert!(out.content.contains("hi\noops"));
    }
}
