//! Next steps after a thread's turn: up to two short follow-up requests a
//! cheap model suggests from the last exchange, and the project's test
//! command when it has an obvious one. They're recorded as one display-only
//! event (`NextStepsSuggested`), which the UI offers as pills; nothing here
//! ever reaches the model's history. The model call is off with
//! `threads.suggestNextSteps`; the test command needs no call.

use std::path::Path;
use std::sync::Arc;

use super::Inner;
use super::agent::Agent;
use super::short_answer::{NoAnswer, ShortQuestion, one_line};
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentKind};

/// The system prompt of every next-steps call. Tests recognize these calls by it.
pub(crate) const SYSTEM: &str = "You suggest what a person might ask a coding agent to do next, \
right after it finished their request. Suggest at most 2 next steps, each a short request in the \
person's own voice, 2 to 6 words, specific to this work, like \"Add tests for the parser\" or \
\"Deploy to staging\". Suggest only steps that clearly follow from it. Leave out generic steps \
(review, commit, merge or explain the changes) and anything the agent already did or offered not \
to do. Reply with one step per line and nothing else, or with NONE when nothing obvious follows.";

/// Room for a short reasoning pass on models that always reason; the answer is a few words.
const MAX_TOKENS: u32 = 1024;
const MAX_STEPS: usize = 2;
const MAX_WORDS: usize = 8;
const MAX_CHARS: usize = 60;
/// How much of the user's last message the model sees.
const MESSAGE_CHARS: usize = 600;
/// How much of the end of the final reply the model sees: where it says what's done and what's left.
const REPLY_CHARS: usize = 1_500;

impl Inner {
    /// After a thread's turn `turn` ended well, in the background: suggest
    /// next steps. `may_call`: this engine ran the turn, so a model call
    /// runs on its keys (in a shared project, the host's, as titles do).
    pub(super) fn suggest_next_steps(
        self: &Arc<Self>,
        agent: &Arc<Agent>,
        turn: u32,
        may_call: bool,
    ) {
        if !matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork) {
            return;
        }
        let call = may_call && self.prefs().bool(keys::SUGGEST_NEXT_STEPS);
        let (inner, agent) = (Arc::clone(self), Arc::clone(agent));
        tokio::spawn(async move {
            let test_command = test_command(&agent.cwd());
            // A message waiting to start the next turn makes suggestions moot.
            let prompts = if call && !agent.is_busy() {
                inner.ask_next_steps(&agent).await
            } else {
                Vec::new()
            };
            let moved_on = agent.is_busy() || !inner.is_registered(&agent.info.id);
            if moved_on || (prompts.is_empty() && test_command.is_none()) {
                return;
            }
            let event = AgentEvent::NextStepsSuggested {
                turn,
                prompts,
                test_command,
            };
            agent.emit(&inner.emitter, event);
        });
    }

    /// One small call to the title model with the last exchange. Failures
    /// and unusable answers give no steps: they're a nicety.
    async fn ask_next_steps(&self, agent: &Agent) -> Vec<String> {
        let reply = agent.conversation.lock().await.last_reply();
        if reply.trim().is_empty() {
            return Vec::new();
        }
        let message = self.last_user_message(&agent.info.id);
        let prompt = steps_prompt(&message, &reply);
        let model = self.title_model(agent);
        let question = ShortQuestion {
            model: &model,
            system: SYSTEM,
            prompt: &prompt,
            max_tokens: MAX_TOKENS,
            charge_to: Some(agent),
        };
        match self.ask_short(question).await {
            Ok(answer) => parse_steps(&answer),
            Err(NoAnswer::Empty) => Vec::new(),
            Err(e) => {
                tracing::info!("next steps call to {model} for {}: {e}", agent.info.id);
                Vec::new()
            }
        }
    }

    fn last_user_message(&self, agent_id: &str) -> String {
        self.emitter.read(|events| {
            events
                .iter()
                .rev()
                .filter(|e| e.agent_id == agent_id)
                .find_map(|e| match &e.event {
                    AgentEvent::UserMessage { text, .. } if !text.trim().is_empty() => {
                        Some(one_line(text, MESSAGE_CHARS))
                    }
                    _ => None,
                })
                .unwrap_or_default()
        })
    }
}

fn steps_prompt(message: &str, reply: &str) -> String {
    let mut prompt = String::new();
    if !message.is_empty() {
        prompt.push_str(&format!(
            "The person asked:\n<message>\n{message}\n</message>\n\n"
        ));
    }
    prompt.push_str(&format!(
        "The agent's final reply ended:\n<reply>\n{}\n</reply>\n\nWhat might they ask next?",
        tail(reply.trim(), REPLY_CHARS)
    ));
    prompt
}

/// The last `max` characters of `text`, from a word boundary, marked as cut.
fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let rest: String = text.chars().skip(count - max).collect();
    let from_word = rest
        .split_once(char::is_whitespace)
        .map_or(rest.as_str(), |(_, r)| r);
    format!("…{from_word}")
}

/// The model's steps, one per line, made consistent: no list markers,
/// quotes or trailing punctuation, a capital first letter, 2 to 8 words.
/// Labels ("Next steps:"), NONE and anything long are dropped.
pub(crate) fn parse_steps(answer: &str) -> Vec<String> {
    let mut steps: Vec<String> = Vec::new();
    for line in answer.lines() {
        let line = without_marker(line.trim());
        if line.ends_with(':') {
            continue;
        }
        let quotes: &[char] = &['"', '“', '”', '\'', '‘', '’', '`', '*'];
        let step = line
            .trim_matches(|c: char| c.is_whitespace() || quotes.contains(&c))
            .trim_end_matches(['.', '!', ',', ';'])
            .trim();
        let words = step.split_whitespace().count();
        if !(2..=MAX_WORDS).contains(&words) || step.chars().count() > MAX_CHARS {
            continue;
        }
        let step = capitalized(&step.split_whitespace().collect::<Vec<_>>().join(" "));
        if !steps.iter().any(|s| s.eq_ignore_ascii_case(&step)) {
            steps.push(step);
        }
        if steps.len() == MAX_STEPS {
            break;
        }
    }
    steps
}

/// "- x", "* x", "• x", "1. x", "2) x" → "x".
fn without_marker(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix(['-', '*', '•']) {
        return rest.trim_start();
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    match line[digits..].strip_prefix(['.', ')']) {
        Some(rest) if digits > 0 => rest.trim_start(),
        _ => line,
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The command that runs the project's tests in `dir`, when it has an
/// obvious one: a `test` script in package.json (run with the package
/// manager its lockfile names), Cargo, Go, pytest, or a Makefile `test`
/// target. `None` when nothing is that clear.
pub(crate) fn test_command(dir: &Path) -> Option<String> {
    let has = |name: &str| dir.join(name).is_file();
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    if let Some(package) = read("package.json")
        && let Ok(package) = serde_json::from_str::<serde_json::Value>(&package)
        && let Some(script) = package["scripts"]["test"].as_str()
        // npm init's placeholder only fails.
        && !script.contains("no test specified")
    {
        let runner = if has("pnpm-lock.yaml") {
            "pnpm test"
        } else if has("yarn.lock") {
            "yarn test"
        } else if has("bun.lockb") || has("bun.lock") {
            "bun run test"
        } else {
            "npm test"
        };
        return Some(runner.into());
    }
    if has("Cargo.toml") {
        return Some("cargo test".into());
    }
    if has("go.mod") {
        return Some("go test ./...".into());
    }
    let pytest = has("pytest.ini")
        || read("pyproject.toml").is_some_and(|text| text.contains("[tool.pytest"));
    if pytest {
        return Some("pytest".into());
    }
    let make_test =
        read("Makefile").is_some_and(|text| text.lines().any(|l| l.starts_with("test:")));
    make_test.then(|| "make test".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_cleaned_and_capped() {
        assert_eq!(
            parse_steps("- add tests for the parser.\n2) \"Deploy to staging\"\nUpdate the docs"),
            ["Add tests for the parser", "Deploy to staging"]
        );
        assert_eq!(
            parse_steps("Next steps:\n* Wire up the CLI flag"),
            ["Wire up the CLI flag"]
        );
        assert!(parse_steps("NONE").is_empty());
        assert!(parse_steps("None.").is_empty());
        assert!(
            parse_steps("You could consider adding many more tests around the edge cases of it")
                .is_empty(),
            "rambling is not a step"
        );
        assert_eq!(
            parse_steps("Add retries\nadd retries"),
            ["Add retries"],
            "no repeats"
        );
        assert_eq!(parse_steps("2FA for admins"), ["2FA for admins"]);
    }

    #[test]
    fn the_prompt_carries_the_message_and_the_end_of_the_reply() {
        let reply = format!(
            "{}The parser handles nested lists now.",
            "word ".repeat(1_000)
        );
        let prompt = steps_prompt("Fix the parser", &reply);
        assert!(prompt.contains("<message>\nFix the parser\n</message>"));
        assert!(prompt.contains("nested lists now."));
        assert!(
            prompt.chars().count() < REPLY_CHARS + 300,
            "the reply is capped"
        );
    }

    #[test]
    fn test_commands_come_from_the_obvious_places() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        assert_eq!(test_command(path), None);

        std::fs::write(path.join("Makefile"), "build:\n\tcc a.c\ntest:\n\t./t\n").unwrap();
        assert_eq!(test_command(path).as_deref(), Some("make test"));
        std::fs::write(path.join("Cargo.toml"), "[package]\n").unwrap();
        assert_eq!(test_command(path).as_deref(), Some("cargo test"));

        let placeholder = r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#;
        std::fs::write(path.join("package.json"), placeholder).unwrap();
        assert_eq!(test_command(path).as_deref(), Some("cargo test"));
        std::fs::write(
            path.join("package.json"),
            r#"{"scripts":{"test":"vitest run"}}"#,
        )
        .unwrap();
        assert_eq!(test_command(path).as_deref(), Some("npm test"));
        std::fs::write(path.join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(test_command(path).as_deref(), Some("pnpm test"));
    }
}
