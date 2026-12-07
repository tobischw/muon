//! Typing into a terminal the user shared: one line at a time, each one
//! approved by the user whatever the agent's mode, since it's their own
//! shell (see `Tool::always_asks`). Reading it goes through `process_output`.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::process::unknown;
use super::{Access, CallView, Tool, ToolContext, ToolOutput, parse_input};

pub struct TerminalInput;

#[derive(Deserialize)]
struct Input {
    id: String,
    line: String,
}

#[async_trait]
impl Tool for TerminalInput {
    fn name(&self) -> &'static str {
        "terminal_input"
    }
    fn description(&self) -> &'static str {
        "Type one line into a terminal the user shared with you and press Return, as if they typed \
         it. It's their own shell, so they approve every line. Read what it printed with \
         `process_output`."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "The shared terminal's process id"},
                "line": {"type": "string", "description": "One line, without the Return"}
            },
            "required": ["id", "line"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Execute
    }
    fn always_asks(&self) -> bool {
        true
    }
    fn view(&self, input: &Value) -> CallView {
        CallView {
            title: "Type into your terminal".into(),
            detail: input["line"].as_str().map(str::to_owned),
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: Input = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let line = input.line.trim_end_matches(['\r', '\n']);
        // What runs must be what the user approved, so nothing they can't see.
        if line.chars().any(char::is_control) {
            return ToolOutput::error("Send one line, without control characters.");
        }
        if ctx.processes.shared_terminal(&input.id).is_none() {
            let unknown = unknown(&input.id, ctx);
            return ToolOutput::error(format!("That's not a terminal shared with you. {unknown}"));
        }
        let typed = ctx
            .processes
            .processes
            .write_input(&input.id, &format!("{line}\r"))
            .await;
        match typed {
            Ok(()) => ToolOutput::ok(
                format!(
                    "Typed `{line}` into terminal {}. Read what it printed with process_output.",
                    input.id
                ),
                "typed",
            ),
            Err(message) => ToolOutput::error(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::tools::process::{ProcessOutput, StopProcess};

    async fn output_until(ctx: &ToolContext, id: &str, text: &str) -> String {
        let mut seen = String::new();
        for _ in 0..100 {
            let out = ProcessOutput.run(json!({"id": id, "since": 0}), ctx).await;
            seen = out.content;
            if seen.contains(text) {
                return seen;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{text:?} never showed: {seen}");
    }

    #[tokio::test]
    async fn types_only_into_shared_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = ToolContext::in_dir(dir.path());
        let terminal = ctx.processes.open_terminal(None).unwrap();
        let id = terminal.id().to_owned();
        let typing = json!({"id": id, "line": "echo typed-by-agent"});

        let private = TerminalInput.run(typing.clone(), &ctx).await;
        assert!(!private.ok, "{}", private.content);
        assert!(!ProcessOutput.run(json!({"id": id}), &ctx).await.ok);

        ctx.processes.processes.share(&id, true).unwrap();
        let control = json!({"id": id, "line": "ls\u{3}"});
        assert!(!TerminalInput.run(control, &ctx).await.ok);
        let typed = TerminalInput.run(typing, &ctx).await;
        assert!(typed.ok, "{}", typed.content);
        let read = output_until(&ctx, &id, "\ntyped-by-agent").await;
        assert!(read.starts_with("The user's terminal"), "{read}");
        // Shared or not, only the user closes it.
        let stop = StopProcess.run(json!({"id": id}), &ctx).await;
        assert!(
            stop.content.contains("only they can close it"),
            "{}",
            stop.content
        );

        ctx.processes.processes.stop(&id).await.unwrap();
    }
}
