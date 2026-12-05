//! Thread titles. A cheap model names a thread from its first message, in
//! the background, and now and then checks whether the name still fits as
//! the thread goes on; it changes only when the subject clearly has. A
//! title the user gave by hand is never replaced. Off with `threads.autoTitle`.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::agent::{Agent, UserMessage};
use super::{Engine, Inner};
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentKind, Effort, Usage};
use crate::provider::ModelRequest;
use crate::tools::truncate_middle;

/// The system prompt of every title call. Tests recognize title calls by it.
pub(crate) const SYSTEM: &str = "You name threads in a coding app so people can tell them apart \
at a glance. A title is 2 to 6 words in sentence case that names the subject, like \"Mermaid \
theme for dark mode\" or \"Fix flaky checkout test\". No quotes, emoji or trailing punctuation, \
and no filler such as \"Help with\" or \"Question about\". Keep names and code identifiers as \
written. Reply with only what is asked for.";

/// Room for a short reasoning pass on models that always reason; a title is a dozen tokens.
const MAX_TOKENS: u32 = 1024;
/// A title call that takes longer than this is dropped.
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_WORDS: usize = 8;
const MAX_CHARS: usize = 60;
/// How much of the first message the model sees.
const FIRST_MESSAGE_CHARS: usize = 2_000;
const RECENT_USER_MESSAGES: usize = 4;
const RECENT_MESSAGE_CHARS: usize = 400;
const REPLY_CHARS: usize = 800;
const MAX_TASKS: usize = 12;

impl Engine {
    /// Rename a thread by hand. It is never named automatically again.
    pub async fn rename_thread(&self, agent_id: &str, title: &str) -> Result<()> {
        let thread = self.inner.agent(agent_id)?;
        if thread.inbox().is_none() {
            bail!("Only threads can be renamed");
        }
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            bail!("The name is empty");
        }
        thread.conversation.lock().await.title_locked = true;
        self.inner.apply_title(&thread, title, false).await;
        Ok(())
    }
}

impl Inner {
    /// Name a new thread from its first message, in the background.
    pub(super) fn title_from_first_message(
        self: &Arc<Self>,
        agent: &Arc<Agent>,
        message: &UserMessage,
    ) {
        if agent.info.kind != AgentKind::Thread || !self.prefs().bool(keys::AUTO_TITLE) {
            return;
        }
        let prompt = first_message_prompt(message);
        let (inner, agent) = (Arc::clone(self), Arc::clone(agent));
        tokio::spawn(async move {
            let Some(reply) = inner.ask_title_model(&agent, prompt).await else {
                return;
            };
            match clean_title(&reply) {
                Some(title) if inner.may_retitle(&agent).await => {
                    inner.apply_title(&agent, title, true).await
                }
                Some(_) => {}
                None => tracing::info!("unusable title for {}: {reply:?}", agent.info.id),
            }
        });
    }

    /// After a thread's turn `turn` ends, at a low cadence: ask whether its
    /// title still fits, and rename it if the subject has changed.
    pub(super) fn review_title(self: &Arc<Self>, agent: &Arc<Agent>, turn: u32) {
        let threadlike = matches!(agent.info.kind, AgentKind::Thread | AgentKind::Fork);
        if !threadlike || !review_due(turn) || !self.prefs().bool(keys::AUTO_TITLE) {
            return;
        }
        let (inner, agent) = (Arc::clone(self), Arc::clone(agent));
        tokio::spawn(async move {
            if !inner.may_retitle(&agent).await {
                return;
            }
            let current = agent.title();
            let prompt = inner.review_prompt(&agent, &current).await;
            let Some(reply) = inner.ask_title_model(&agent, prompt).await else {
                return;
            };
            match parse_verdict(&reply, &current) {
                Some(Verdict::Rename(title)) if inner.may_retitle(&agent).await => {
                    inner.apply_title(&agent, title, true).await
                }
                Some(_) => {}
                None => tracing::info!("unusable title review for {}: {reply:?}", agent.info.id),
            }
        });
    }

    /// Automatic titles are on, the user hasn't renamed the thread, and it still exists.
    async fn may_retitle(&self, agent: &Agent) -> bool {
        self.prefs().bool(keys::AUTO_TITLE)
            && !agent.conversation.lock().await.title_locked
            && self.is_registered(&agent.info.id)
    }

    pub(super) async fn apply_title(&self, agent: &Agent, title: String, automatic: bool) {
        agent.set_title(&title);
        agent.emit(&self.emitter, AgentEvent::Retitled { title, automatic });
        self.save(agent).await;
    }

    /// Ask the title model. If it fails or gives no text, ask the thread's
    /// own model once: a provider can retire its cheap model at any time.
    async fn ask_title_model(&self, agent: &Agent, prompt: String) -> Option<String> {
        let model = self.title_model(agent);
        if let Some(reply) = self.ask_model(agent, &model, &prompt).await {
            return Some(reply);
        }
        let own = agent.options().model;
        if own == model {
            return None;
        }
        self.ask_model(agent, &own, &prompt).await
    }

    /// One small call to `model`; its tokens count toward the thread's
    /// usage. Failures are logged and give `None`.
    async fn ask_model(&self, agent: &Agent, model: &str, prompt: &str) -> Option<String> {
        let (provider, local) = match self.providers().route(model) {
            Ok(route) => route,
            Err(e) => {
                tracing::info!("no title model {model} for {}: {e}", agent.info.id);
                return None;
            }
        };
        let request = ModelRequest {
            model: local,
            system: SYSTEM.into(),
            messages: vec![
                json!({ "role": "user", "content": [{ "type": "text", "text": prompt }] }),
            ],
            tools: Vec::new(),
            effort: Effort::Low,
            compact_at_tokens: None,
            long_cache: false,
            cache_key: None,
            max_tokens: Some(MAX_TOKENS),
        };
        let cancel = CancellationToken::new();
        let mut ignore_stream = |_| {};
        let call = provider.stream(&request, &mut ignore_stream, &cancel);
        let response = match tokio::time::timeout(TIMEOUT, call).await {
            Ok(Ok(response)) => response,
            Ok(Err(e)) => {
                tracing::info!("title call to {model} for {} failed: {e}", agent.info.id);
                return None;
            }
            Err(_) => {
                tracing::info!("title call to {model} for {} timed out", agent.info.id);
                return None;
            }
        };
        if has_tokens(&response.usage) {
            agent.add_usage(&self.emitter, &response.usage);
        }
        let text: Vec<&str> = response
            .content
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        Some(text.join("\n")).filter(|t| !t.trim().is_empty())
    }

    /// The `threads.titleModel` setting, else a cheap model of the thread's
    /// provider, else the thread's own model.
    pub(super) fn title_model(&self, agent: &Agent) -> String {
        let chosen = self.prefs().str(keys::TITLE_MODEL).trim().to_owned();
        if !chosen.is_empty() {
            return chosen;
        }
        let own = agent.options().model;
        self.providers().title_model(&own).unwrap_or(own)
    }

    /// What the reviewer sees: the title, the user's recent messages, the
    /// latest reply and the task list, each shortened.
    async fn review_prompt(&self, agent: &Agent, current: &str) -> String {
        let recent: Vec<String> = self.emitter.read(|events| {
            let mut texts: Vec<String> = events
                .iter()
                .rev()
                .filter(|e| e.agent_id == agent.info.id)
                .filter_map(|e| match &e.event {
                    AgentEvent::UserMessage { text, .. } if !text.trim().is_empty() => {
                        Some(one_line(text, RECENT_MESSAGE_CHARS))
                    }
                    _ => None,
                })
                .take(RECENT_USER_MESSAGES)
                .collect();
            texts.reverse();
            texts
        });
        let reply = agent.conversation.lock().await.last_reply();
        let tasks: Vec<String> = self
            .tasks
            .get(&self.emitter, &agent.info.id)
            .into_iter()
            .take(MAX_TASKS)
            .map(|t| t.title)
            .collect();
        review_prompt(current, &recent, &reply, &tasks)
    }
}

/// Whether to review the title after turn `turn`: after turns 2, 4 and 8, then every 8th.
pub(crate) fn review_due(turn: u32) -> bool {
    matches!(turn, 2 | 4 | 8) || (turn >= 16 && turn.is_multiple_of(8))
}

fn first_message_prompt(message: &UserMessage) -> String {
    let mut prompt = String::from("Name the thread that starts with this message.\n\n");
    let text = message.text.trim();
    if !text.is_empty() {
        prompt.push_str(&format!(
            "<message>\n{}\n</message>\n",
            truncate_middle(text, FIRST_MESSAGE_CHARS)
        ));
    }
    let names: Vec<&str> = message
        .attached
        .attachments
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    if !names.is_empty() {
        prompt.push_str(&format!("Attached files: {}\n", names.join(", ")));
    }
    prompt.push_str("\nReply with the title alone.");
    prompt
}

fn review_prompt(current: &str, recent: &[String], reply: &str, tasks: &[String]) -> String {
    let mut prompt = format!("The thread is titled \"{current}\".\n\n");
    if !recent.is_empty() {
        prompt.push_str("The user's latest messages, oldest first:\n");
        for text in recent {
            prompt.push_str(&format!("- {text}\n"));
        }
        prompt.push('\n');
    }
    let reply = reply.trim();
    if !reply.is_empty() {
        prompt.push_str(&format!(
            "The agent's latest reply:\n{}\n\n",
            truncate_middle(reply, REPLY_CHARS)
        ));
    }
    if !tasks.is_empty() {
        prompt.push_str(&format!("Its tasks: {}\n\n", tasks.join("; ")));
    }
    prompt.push_str(
        "Does the title still name what this thread is about? Keep it unless the subject has \
         clearly changed: a next step, a detail or a follow-up on the same subject is not a \
         change. Reply with exactly KEEP, or with a new title alone.",
    );
    prompt
}

/// `text` on one line, shortened.
fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_middle(&joined, max)
}

pub(super) fn has_tokens(usage: &Usage) -> bool {
    usage.input_tokens + usage.output_tokens + usage.cache_read_tokens + usage.cache_write_tokens
        > 0
}

#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    Keep,
    Rename(String),
}

/// Read a review reply: KEEP, or a new title. A new title that's the
/// current one, apart from case, is a keep; anything unusable is `None`.
pub(crate) fn parse_verdict(reply: &str, current: &str) -> Option<Verdict> {
    let line = first_line(reply)?;
    let word: String = line
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .trim()
        .to_lowercase();
    if word == "keep" || word.starts_with("keep ") {
        return Some(Verdict::Keep);
    }
    let title = clean_title(line)?;
    if title.eq_ignore_ascii_case(current.trim()) {
        return Some(Verdict::Keep);
    }
    Some(Verdict::Rename(title))
}

/// A model's title made consistent: one line, no label, quotes, emoji or
/// trailing punctuation, sentence case. `None` when empty or too long.
pub(crate) fn clean_title(raw: &str) -> Option<String> {
    let mut line = first_line(raw)?;
    for label in ["new title:", "title:"] {
        if line
            .get(..label.len())
            .is_some_and(|l| l.eq_ignore_ascii_case(label))
        {
            line = &line[label.len()..];
        }
    }
    let kept: String = line
        .chars()
        .filter(|c| !is_emoji(*c) && !matches!(c, '"' | '“' | '”' | '`' | '*'))
        .collect();
    let edges: &[char] = &[
        '\'', '‘', '’', '#', '-', '–', '—', '>', '.', ',', ';', ':', '!', '?', '…',
    ];
    let quotes: &[char] = &['\'', '‘', '’'];
    let words: Vec<&str> = kept
        .trim_matches(|c: char| c.is_whitespace() || edges.contains(&c))
        .split_whitespace()
        .map(|w| w.trim_matches(quotes))
        // Lone dashes and other punctuation between words.
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .collect();
    let title = sentence_case(&words);
    let too_long = words.len() > MAX_WORDS || title.chars().count() > MAX_CHARS;
    (!title.is_empty() && !too_long).then_some(title)
}

fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|l| !l.is_empty())
}

/// Capitalize the first word. A Title Cased or ALL CAPS title is lowered
/// first, keeping words with inner capitals (API, GitHub, useEffect).
fn sentence_case(words: &[&str]) -> String {
    let all_caps = words
        .iter()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .all(|w| !w.chars().any(char::is_lowercase))
        && words.len() > 1;
    let long_rest: Vec<&&str> = words
        .iter()
        .skip(1)
        .filter(|w| w.chars().count() >= 4)
        .collect();
    let title_cased = long_rest.len() >= 2 && long_rest.iter().all(|w| starts_upper(w));
    let lowered: Vec<String> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if all_caps || (title_cased && i > 0 && is_capitalized(w)) {
                w.to_lowercase()
            } else {
                (*w).to_owned()
            }
        })
        .collect();
    let mut title = lowered.join(" ");
    if let Some(first) = title.chars().next()
        && first.is_lowercase()
        && lowered[0].chars().all(char::is_alphabetic)
    {
        title = first.to_uppercase().chain(title.chars().skip(1)).collect();
    }
    title
}

fn starts_upper(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_uppercase)
}

/// Upper first letter and nothing else upper: "Checkout", not "API" or "GitHub".
fn is_capitalized(word: &str) -> bool {
    starts_upper(word) && !word.chars().skip(1).any(char::is_uppercase)
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D | 0x20E3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_cleaned_into_one_consistent_style() {
        let clean = |raw: &str| clean_title(raw);
        assert_eq!(
            clean("\"Mermaid theme for dark mode.\"").as_deref(),
            Some("Mermaid theme for dark mode")
        );
        assert_eq!(
            clean("Title: **Fix flaky checkout test**\nBecause…").as_deref(),
            Some("Fix flaky checkout test")
        );
        assert_eq!(
            clean("🚀 Fix Flaky Checkout Test!").as_deref(),
            Some("Fix flaky checkout test")
        );
        assert_eq!(
            clean("Speed Up GitHub API Calls").as_deref(),
            Some("Speed up GitHub API calls")
        );
        assert_eq!(clean("MIGRATE TO VITE").as_deref(), Some("Migrate to vite"));
        assert_eq!(
            clean("debounce the useEffect in Cart").as_deref(),
            Some("Debounce the useEffect in Cart"),
            "only the first letter changes in a sentence-cased title"
        );
        assert_eq!(
            clean("'Stripe checkout' — v2").as_deref(),
            Some("Stripe checkout v2")
        );
    }

    #[test]
    fn empty_or_overlong_titles_are_rejected() {
        assert_eq!(clean_title(""), None);
        assert_eq!(clean_title("  \n \"\" ..."), None);
        assert_eq!(
            clean_title("This is a very long title that goes on and on past the limit"),
            None
        );
        assert_eq!(clean_title(&"Supercalifragilistic".repeat(4)), None);
    }

    #[test]
    fn reviews_run_after_turns_2_4_8_then_every_8() {
        let due: Vec<u32> = (1..=40).filter(|t| review_due(*t)).collect();
        assert_eq!(due, [2, 4, 8, 16, 24, 32, 40]);
    }

    #[test]
    fn review_replies_keep_or_rename() {
        let current = "Fix flaky checkout test";
        for keep in [
            "KEEP",
            "keep.",
            " Keep\nThe subject is the same.",
            "\"KEEP\"",
            "Keep the title",
        ] {
            assert_eq!(
                parse_verdict(keep, current),
                Some(Verdict::Keep),
                "{keep:?}"
            );
        }
        assert_eq!(
            parse_verdict("fix flaky checkout test", current),
            Some(Verdict::Keep),
            "the same title is a keep"
        );
        assert_eq!(
            parse_verdict("New title: Payment retries in checkout", current),
            Some(Verdict::Rename("Payment retries in checkout".into()))
        );
        assert_eq!(parse_verdict("", current), None);
        assert_eq!(
            parse_verdict(
                "I think the title should probably change to something about payments now",
                current
            ),
            None,
            "rambling is not a title"
        );
    }

    #[test]
    fn prompts_carry_the_message_attachments_and_recent_context() {
        use crate::attachments::Attached;
        use crate::protocol::{Attachment, AttachmentKind};
        let message = UserMessage {
            text: "Make the diagrams readable in dark mode".into(),
            attached: Attached {
                attachments: vec![Attachment {
                    name: "dark.png".into(),
                    path: "artifact:attachments/dark.png".into(),
                    kind: AttachmentKind::Image,
                    bytes: 10,
                }],
                ..Attached::default()
            },
            ..UserMessage::default()
        };
        let prompt = first_message_prompt(&message);
        assert!(prompt.contains("readable in dark mode") && prompt.contains("dark.png"));

        let prompt = review_prompt(
            "Mermaid dark mode",
            &["Now the export button".into()],
            "Done.",
            &["Add export".into()],
        );
        assert!(prompt.contains("\"Mermaid dark mode\""));
        assert!(prompt.contains("- Now the export button"));
        assert!(prompt.contains("Its tasks: Add export"));
        assert!(prompt.ends_with("or with a new title alone."));
    }
}
