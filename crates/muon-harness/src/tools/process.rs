//! Following the processes an agent started in the background: reading what
//! they printed since it last looked, and stopping them. Only the agent's own
//! thread's processes are visible, and of the user's terminals only those
//! they shared, which agents read but never stop.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, CallView, Tool, ToolContext, ToolOutput, parse_input};
use crate::processes::{log_path, plain, read_log, read_log_at};
use crate::protocol::{ProcessInfo, ProcessStatus};

/// Most output returned per read: the latest part.
const MAX_READ_BYTES: usize = 20 * 1024;

pub struct ProcessOutput;

#[derive(Deserialize)]
struct OutputInput {
    id: String,
    since: Option<u64>,
}

#[async_trait]
impl Tool for ProcessOutput {
    fn name(&self) -> &'static str {
        "process_output"
    }
    fn description(&self) -> &'static str {
        "Read what a process printed since you last read it (the latest 20 KB at most), with its \
         status and the local ports it announced: one started with `bash` background: true, or a \
         terminal the user shared with you. Pass `since` (a byte offset from an earlier read, or \
         one a cut `bash` output gave) to read forward from there, 20 KB at a time."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "The process id bash returned, or the shared terminal's"},
                "since": {"type": "integer", "description": "Byte offset to read from"}
            },
            "required": ["id"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Read
    }
    fn view(&self, input: &Value) -> CallView {
        CallView {
            title: "Read process output".into(),
            detail: input["id"].as_str().map(str::to_owned),
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: OutputInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let Some(process) = ctx.processes.get(&input.id) else {
            return from_log(&input.id, input.since, ctx);
        };
        let (text, next) = match input.since {
            Some(since) => {
                let (bytes, end) = process.read_forward(since, MAX_READ_BYTES);
                forward_page(&bytes, since, end)
            }
            None => {
                let (output, end) = process.read_new(None, MAX_READ_BYTES);
                (output.into_text(), format!("(next read from since={end})"))
            }
        };
        let text = if text.trim().is_empty() {
            "(no new output)".to_owned()
        } else {
            text
        };
        ToolOutput::ok(
            format!("{}\n{}\n{next}", describe(&process.info()), text.trim_end()),
            status_word(&process.info().status),
        )
    }
}

/// A page read forward from `since`, as plain text, and where the next
/// one starts, given the output so far ends at `end`.
fn forward_page(bytes: &[u8], since: u64, end: u64) -> (String, String) {
    let next = since + bytes.len() as u64;
    let text = plain(&String::from_utf8_lossy(bytes));
    let note = match end.saturating_sub(next) {
        0 => format!("(next read from since={next})"),
        left => format!("({left} more bytes; next read from since={next})"),
    };
    (text, note)
}

/// A process this session no longer keeps in memory, e.g. from before a restart.
fn from_log(id: &str, since: Option<u64>, ctx: &ToolContext) -> ToolOutput {
    let path = log_path(&ctx.processes.log_dir, id);
    let log = read_log(&path);
    if log.end == 0 {
        return ToolOutput::error(unknown(id, ctx));
    }
    if let Some(since) = since {
        let bytes = read_log_at(&path, since, MAX_READ_BYTES);
        let (text, next) = forward_page(&bytes, since, log.end);
        return ToolOutput::ok(
            format!("Process {id} has ended.\n{}\n{next}", text.trim_end()),
            "ended",
        );
    }
    let all = plain(&format!("{}{}", log.head, log.tail));
    let start = all.len().saturating_sub(MAX_READ_BYTES);
    let start = (start..all.len())
        .find(|i| all.is_char_boundary(*i))
        .unwrap_or(0);
    ToolOutput::ok(
        format!(
            "Process {id} has ended. The latest of its output:\n{}",
            all[start..].trim_end()
        ),
        "ended",
    )
}

pub struct StopProcess;

#[derive(Deserialize)]
struct StopInput {
    id: String,
}

#[async_trait]
impl Tool for StopProcess {
    fn name(&self) -> &'static str {
        "stop_process"
    }
    fn description(&self) -> &'static str {
        "Stop a process started with `bash` background: true, and everything it started."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"id": {"type": "string", "description": "The process id bash returned"}},
            "required": ["id"]
        })
    }
    /// It only ends the thread's own processes, like pressing Ctrl-C, so it never asks.
    fn access(&self, _input: &Value) -> Access {
        Access::Read
    }
    fn view(&self, input: &Value) -> CallView {
        CallView {
            title: "Stop process".into(),
            detail: input["id"].as_str().map(str::to_owned),
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: StopInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let Some(process) = ctx.processes.get(&input.id) else {
            return ToolOutput::error(unknown(&input.id, ctx));
        };
        if process.info().terminal {
            return ToolOutput::error(format!(
                "{} is the user's own terminal; only they can close it.",
                input.id
            ));
        }
        match ctx.processes.processes.stop(&input.id).await {
            Ok(()) => ToolOutput::ok(format!("Stopped process {}.", input.id), "stopped"),
            Err(message) => ToolOutput::error(message),
        }
    }
}

/// An unknown id, with the ids that would work.
pub(super) fn unknown(id: &str, ctx: &ToolContext) -> String {
    let running = ctx.processes.running();
    if running.is_empty() {
        return format!("There's no process {id} in this thread, and none is running.");
    }
    let listed: Vec<String> = running
        .iter()
        .map(|p| match p.terminal {
            true => format!("{} (the user's terminal)", p.id),
            false => format!("{} (`{}`)", p.id, p.command),
        })
        .collect();
    format!(
        "There's no process {id} in this thread. Running: {}.",
        listed.join(", ")
    )
}

fn describe(info: &ProcessInfo) -> String {
    let what = match info.terminal {
        true => "The user's terminal",
        false => "Process",
    };
    let mut line = format!("{what} {}: {}", info.id, status_text(&info.status));
    if let (ProcessStatus::Running, Some(pid)) = (info.status, info.pid) {
        line.push_str(&format!(" (pid {pid})"));
    }
    if let Some(program) = &info.foreground {
        line.push_str(&format!(", `{program}` in the foreground"));
    }
    if !info.ports.is_empty() {
        let ports: Vec<String> = info
            .ports
            .iter()
            .map(|p| format!("localhost:{p}"))
            .collect();
        line.push_str(&format!(", listening on {}", ports.join(", ")));
    }
    line
}

fn status_text(status: &ProcessStatus) -> String {
    match status {
        ProcessStatus::Running => "running".into(),
        ProcessStatus::Exited { code } => format!("exited with code {code}"),
        ProcessStatus::Killed => "stopped".into(),
        ProcessStatus::TimedOut => "timed out".into(),
    }
}

fn status_word(status: &ProcessStatus) -> String {
    match status {
        ProcessStatus::Exited { code } => format!("exit {code}"),
        other => status_text(other),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::tools::shell::Bash;

    async fn start(ctx: &ToolContext, command: &str) -> String {
        let out = Bash
            .run(json!({"command": command, "background": true}), ctx)
            .await;
        assert!(out.ok, "{}", out.content);
        ctx.processes.running().last().unwrap().id.clone()
    }

    #[tokio::test]
    async fn reads_new_output_then_stops() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let id = start(&ctx, "echo 'Local: http://localhost:4321/'; sleep 30").await;
        tokio::time::sleep(Duration::from_millis(300)).await;

        let first = ProcessOutput.run(json!({"id": id}), &ctx).await;
        assert!(first.ok, "{}", first.content);
        assert!(first.content.contains("running"), "{}", first.content);
        assert!(first.content.contains("listening on localhost:4321"));
        assert!(first.content.contains("Local: http://localhost:4321/"));
        let again = ProcessOutput.run(json!({"id": id}), &ctx).await;
        assert!(
            again.content.contains("(no new output)"),
            "{}",
            again.content
        );

        let stopped = StopProcess.run(json!({"id": id}), &ctx).await;
        assert!(stopped.ok, "{}", stopped.content);
        let after = ProcessOutput.run(json!({"id": id}), &ctx).await;
        assert!(after.content.contains("stopped"), "{}", after.content);
        assert!(!StopProcess.run(json!({"id": id}), &ctx).await.ok);
    }

    #[tokio::test]
    async fn unknown_ids_list_what_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let missing = ProcessOutput.run(json!({"id": "pr_nope"}), &ctx).await;
        assert!(missing.content.contains("none is running"));
        let id = start(&ctx, "sleep 30").await;
        let missing = StopProcess.run(json!({"id": "../etc"}), &ctx).await;
        assert!(missing.content.contains(&id), "{}", missing.content);
        ctx.processes.processes.stop(&id).await.unwrap();
    }
}
