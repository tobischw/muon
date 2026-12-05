//! Automatic thread grouping into sidebar folders.
//!
//! Two ways to organize threads:
//! 1. On demand (`Engine::auto_group_threads`): asks a cheap model to group a
//!    project's active unlocked threads into existing or new folders.
//! 2. In the background (`Inner::group_from_first_message`): when
//!    `threads.autoGroup` is on, files each new thread from its first message.
//!
//! A thread the user moves by hand has `folder_locked = true` and is never
//! moved automatically again.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::agent::{Agent, UserMessage};
use super::titles::has_tokens;
use super::{Engine, Inner};
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentId, AgentKind, AutoGroupResult, Effort, ThreadFolder};
use crate::provider::ModelRequest;
use crate::tools::truncate_middle;

/// The system prompt of every auto-group call. Tests recognize auto-group calls by it.
pub(crate) const SYSTEM: &str = "You organize threads in a coding app into sidebar folders. \
Folder names are 1 to 3 words in sentence case, like \"UI\", \"Extensions\", \"Tests\" or \"Git\". \
Reuse existing folders when a thread fits. Create a new folder when a clear topic needs one, \
and prefer a few broad folders over many tiny ones. No quotes, emoji or trailing punctuation. \
Reply with only what is asked for.";

const SINGLE_MAX_TOKENS: u32 = 1024;
const BATCH_MAX_TOKENS: u32 = 2048;
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_BATCH: usize = 60;
const MAX_DEPTH: usize = 2;
const MAX_SEGMENT_WORDS: usize = 4;
const MAX_SEGMENT_CHARS: usize = 32;
const FIRST_MESSAGE_CHARS: usize = 1_500;
const BATCH_MESSAGE_CHARS: usize = 220;
const EXAMPLES_PER_FOLDER: usize = 4;
const UNFILED_EXAMPLES: usize = 8;

struct EligibleThread {
    agent: Arc<Agent>,
    title: String,
    current_folder: Option<String>,
    branch: Option<String>,
    first_message: Option<String>,
}

impl Engine {
    /// Group a project's active, unlocked threads into folders using a cheap model.
    /// Existing folders are reused when they fit; new folders are created as needed.
    /// Threads the user moved by hand stay where they are.
    pub async fn auto_group_threads(&self, project_id: &str) -> Result<AutoGroupResult> {
        let project = self.inner.project(project_id)?;
        let folders = self.inner.store.folders(&project.id);
        let paths = folder_path_map(&folders);

        let all_agents: Vec<Arc<Agent>> = self
            .inner
            .agents
            .lock()
            .expect("agents lock")
            .values()
            .cloned()
            .collect();
        let existing_ids: HashSet<&str> = all_agents.iter().map(|a| a.info.id.as_str()).collect();

        let mut locked_examples: HashMap<String, Vec<String>> = HashMap::new();
        let mut candidates: Vec<(u64, EligibleThread)> = Vec::new();

        for agent in &all_agents {
            if agent.info.project_id != project.id || agent.inbox().is_none() {
                continue;
            }
            if agent.info.kind == AgentKind::Context {
                continue;
            }
            let is_top_level = match agent.info.parent_id.as_deref() {
                None => true,
                Some(parent) => !existing_ids.contains(parent),
            };
            if !is_top_level {
                continue;
            }
            let (archived, pinned, folder_id, folder_locked) = {
                let c = agent.conversation.lock().await;
                (c.archived, c.pinned, c.folder_id.clone(), c.folder_locked)
            };
            if archived || pinned {
                continue;
            }
            if folder_locked {
                if let Some(fid) = folder_id
                    && let Some(path) = paths.get(&fid)
                {
                    let list = locked_examples.entry(path.clone()).or_default();
                    if list.len() < EXAMPLES_PER_FOLDER {
                        list.push(agent.title());
                    }
                }
                continue;
            }
            let current_folder = folder_id.and_then(|fid| paths.get(&fid).cloned());
            let first_message = self.inner.first_user_message(&agent.info.id);
            candidates.push((
                agent.info.created_at,
                EligibleThread {
                    agent: Arc::clone(agent),
                    title: agent.title(),
                    current_folder,
                    branch: agent.info.branch.clone(),
                    first_message,
                },
            ));
        }

        if candidates.is_empty() {
            return Ok(AutoGroupResult::default());
        }

        candidates.sort_by_key(|b| std::cmp::Reverse(b.0));
        let eligible: Vec<EligibleThread> = candidates
            .into_iter()
            .take(MAX_BATCH)
            .map(|(_, item)| item)
            .collect();

        let folder_list = ordered_folder_paths(&folders, &paths);
        let prompt = batch_prompt(&folder_list, &locked_examples, &eligible);
        let model = self.inner.batch_group_model(&project, &eligible);
        let reply = self
            .inner
            .ask_group_model(&model, prompt, BATCH_MAX_TOKENS, None)
            .await?;

        let assignments = parse_batch_assignments(&reply, eligible.len())
            .ok_or_else(|| anyhow!("Could not read the grouping plan from the model"))?;

        let mut moved = 0usize;
        let mut folders_created = 0usize;

        for (index, target_path) in assignments {
            let Some(item) = eligible.get(index) else {
                continue;
            };
            if !self.inner.is_registered(&item.agent.info.id) {
                continue;
            }
            if item.agent.conversation.lock().await.folder_locked {
                continue;
            }
            let target_id = match target_path {
                Some(segments) => {
                    let (id, created) = self.inner.ensure_folder_path(&project.id, &segments)?;
                    folders_created += created;
                    Some(id)
                }
                None => None,
            };
            if self.inner.apply_folder(&item.agent, target_id, false).await {
                moved += 1;
            }
        }

        Ok(AutoGroupResult {
            moved,
            folders_created,
        })
    }
}

impl Inner {
    /// File a new thread into a folder from its first message, in the background,
    /// when `threads.autoGroup` is on.
    pub(super) fn group_from_first_message(
        self: &Arc<Self>,
        agent: &Arc<Agent>,
        message: &UserMessage,
        focus: Option<&str>,
    ) {
        if agent.info.kind != AgentKind::Thread || !self.prefs().bool(keys::AUTO_GROUP) {
            return;
        }
        let first_text = message.text.clone();
        let attachment_names: Vec<String> = message
            .attached
            .attachments
            .iter()
            .map(|a| a.name.clone())
            .collect();
        let focus = focus.map(str::to_owned);
        let (inner, agent) = (Arc::clone(self), Arc::clone(agent));
        tokio::spawn(async move {
            if !inner.may_auto_group(&agent).await {
                return;
            }
            let (folder_list, examples, unfiled) = inner
                .folder_context(&agent.info.project_id, &agent.info.id)
                .await;
            let prompt = single_thread_prompt(
                &folder_list,
                &examples,
                &unfiled,
                &first_text,
                &attachment_names,
                focus.as_deref(),
            );
            let model = inner.title_model(&agent);
            let reply = match inner
                .ask_group_model(&model, prompt, SINGLE_MAX_TOKENS, Some(&agent))
                .await
            {
                Ok(reply) => reply,
                Err(e) => {
                    tracing::info!("auto-group call for {} failed: {e}", agent.info.id);
                    return;
                }
            };
            let Some(segments) = parse_single_folder(&reply) else {
                return;
            };
            if !inner.may_auto_group(&agent).await {
                return;
            }
            match inner.ensure_folder_path(&agent.info.project_id, &segments) {
                Ok((folder_id, _)) => {
                    inner.apply_folder(&agent, Some(folder_id), false).await;
                }
                Err(e) => tracing::info!("auto-group folder for {} failed: {e}", agent.info.id),
            }
        });
    }

    async fn may_auto_group(&self, agent: &Agent) -> bool {
        self.prefs().bool(keys::AUTO_GROUP)
            && !agent.conversation.lock().await.folder_locked
            && self.is_registered(&agent.info.id)
    }

    /// Existing folders, sample thread titles inside each, and recent unfiled titles.
    async fn folder_context(
        &self,
        project_id: &crate::protocol::ProjectId,
        exclude_id: &str,
    ) -> (Vec<String>, HashMap<String, Vec<String>>, Vec<String>) {
        let folders = self.store.folders(project_id);
        let paths = folder_path_map(&folders);
        let folder_list = ordered_folder_paths(&folders, &paths);
        let agents: Vec<Arc<Agent>> = self
            .agents
            .lock()
            .expect("agents lock")
            .values()
            .filter(|a| {
                &a.info.project_id == project_id
                    && a.info.id != exclude_id
                    && a.inbox().is_some()
                    && a.info.kind != AgentKind::Context
            })
            .cloned()
            .collect();

        let mut examples: HashMap<String, Vec<String>> = HashMap::new();
        let mut unfiled: Vec<(u64, String)> = Vec::new();
        for agent in agents {
            let (archived, folder_id) = {
                let c = agent.conversation.lock().await;
                (c.archived, c.folder_id.clone())
            };
            if archived {
                continue;
            }
            match folder_id.and_then(|fid| paths.get(&fid).cloned()) {
                Some(path) => {
                    let list = examples.entry(path).or_default();
                    if list.len() < EXAMPLES_PER_FOLDER {
                        list.push(agent.title());
                    }
                }
                None => unfiled.push((agent.info.created_at, agent.title())),
            }
        }
        unfiled.sort_by_key(|b| std::cmp::Reverse(b.0));
        let unfiled_titles = unfiled
            .into_iter()
            .take(UNFILED_EXAMPLES)
            .map(|(_, t)| t)
            .collect();
        (folder_list, examples, unfiled_titles)
    }

    fn first_user_message(&self, agent_id: &AgentId) -> Option<String> {
        self.emitter.read(|events| {
            events.iter().find_map(|e| {
                if &e.agent_id != agent_id {
                    return None;
                }
                match &e.event {
                    AgentEvent::UserMessage { text, .. } if !text.trim().is_empty() => {
                        Some(one_line(text, BATCH_MESSAGE_CHARS))
                    }
                    _ => None,
                }
            })
        })
    }

    /// Model for a project-wide batch grouping call.
    fn batch_group_model(
        &self,
        project: &crate::protocol::Project,
        eligible: &[EligibleThread],
    ) -> String {
        let chosen = self.prefs().str(keys::TITLE_MODEL).trim().to_owned();
        if !chosen.is_empty() {
            return chosen;
        }
        let own = {
            let project_model = self.project_options(project).model;
            if !project_model.is_empty() {
                project_model
            } else {
                eligible
                    .first()
                    .map(|e| e.agent.options().model)
                    .unwrap_or_default()
            }
        };
        self.providers().title_model(&own).unwrap_or(own)
    }

    async fn ask_group_model(
        &self,
        model: &str,
        prompt: String,
        max_tokens: u32,
        charge_to: Option<&Agent>,
    ) -> Result<String> {
        let (provider, local) = self.providers().route(model)?;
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
            max_tokens: Some(max_tokens),
        };
        let cancel = CancellationToken::new();
        let mut ignore_stream = |_| {};
        let response = tokio::time::timeout(
            TIMEOUT,
            provider.stream(&request, &mut ignore_stream, &cancel),
        )
        .await
        .map_err(|_| anyhow!("Auto-group timed out"))??;

        if let Some(agent) = charge_to
            && has_tokens(&response.usage)
        {
            agent.add_usage(&self.emitter, &response.usage);
        }
        let text: Vec<&str> = response
            .content
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect();
        let joined = text.join("\n");
        if joined.trim().is_empty() {
            return Err(anyhow!("The model returned an empty grouping reply"));
        }
        Ok(joined)
    }
}

/// Full display path ("Parent / Child") for every folder id.
fn folder_path_map(folders: &[ThreadFolder]) -> HashMap<String, String> {
    let by_id: HashMap<&str, &ThreadFolder> = folders.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut out = HashMap::with_capacity(folders.len());
    for folder in folders {
        let mut parts = vec![folder.name.as_str()];
        let mut current = folder.parent_id.as_deref();
        for _ in 0..folders.len() {
            let Some(pid) = current else { break };
            let Some(parent) = by_id.get(pid) else { break };
            if pid == folder.id {
                break;
            }
            parts.push(parent.name.as_str());
            current = parent.parent_id.as_deref();
        }
        parts.reverse();
        out.insert(folder.id.clone(), parts.join(" / "));
    }
    out
}

fn ordered_folder_paths(folders: &[ThreadFolder], paths: &HashMap<String, String>) -> Vec<String> {
    let mut sorted: Vec<&ThreadFolder> = folders.iter().collect();
    sorted.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
    sorted
        .into_iter()
        .filter_map(|f| paths.get(&f.id).cloned())
        .collect()
}

fn batch_prompt(
    folders: &[String],
    locked_examples: &HashMap<String, Vec<String>>,
    eligible: &[EligibleThread],
) -> String {
    let mut prompt = String::from("Organize these threads into sidebar folders.\n\n");
    if !folders.is_empty() {
        prompt.push_str("Existing folders:\n");
        for path in folders {
            match locked_examples.get(path) {
                Some(examples) if !examples.is_empty() => {
                    prompt.push_str(&format!("- {path} (e.g. {})\n", examples.join("; ")));
                }
                _ => prompt.push_str(&format!("- {path}\n")),
            }
        }
        prompt.push('\n');
    }
    prompt.push_str("Threads to organize:\n");
    for (i, item) in eligible.iter().enumerate() {
        let num = i + 1;
        prompt.push_str(&format!("{num}. {}", item.title));
        if let Some(folder) = &item.current_folder {
            prompt.push_str(&format!(" [in: {folder}]"));
        }
        if let Some(branch) = &item.branch {
            prompt.push_str(&format!(" [branch: {branch}]"));
        }
        if let Some(msg) = &item.first_message
            && !msg.eq_ignore_ascii_case(&item.title)
        {
            prompt.push_str(&format!(" — {msg}"));
        }
        prompt.push('\n');
    }
    prompt.push_str(
        "\nRules:\n\
         - Reuse existing folders whenever a thread fits.\n\
         - Keep a thread in its current folder if it already fits.\n\
         - Create concise new folders (1 to 3 words) when needed; aim for 2 to 7 clear groups.\n\
         - You may use \"Parent / Child\" for a subfolder when helpful (at most 2 levels).\n\
         - Use null only if a thread clearly does not belong in any folder.\n\
         \n\
         Reply with only a JSON object mapping each thread number (as a string) to a folder name or null, \
         for example: {\"1\": \"UI\", \"2\": \"Tests\", \"3\": null}",
    );
    prompt
}

fn single_thread_prompt(
    folders: &[String],
    examples: &HashMap<String, Vec<String>>,
    unfiled: &[String],
    message_text: &str,
    attachments: &[String],
    focus: Option<&str>,
) -> String {
    let mut prompt = String::from("Choose a folder for this new thread.\n\n");
    if !folders.is_empty() {
        prompt.push_str("Existing folders:\n");
        for path in folders {
            match examples.get(path) {
                Some(titles) if !titles.is_empty() => {
                    prompt.push_str(&format!("- {path} (e.g. {})\n", titles.join("; ")));
                }
                _ => prompt.push_str(&format!("- {path}\n")),
            }
        }
        prompt.push('\n');
    }
    if !unfiled.is_empty() {
        prompt.push_str("Other recent threads not in a folder:\n");
        for title in unfiled {
            prompt.push_str(&format!("- {title}\n"));
        }
        prompt.push('\n');
    }
    let text = message_text.trim();
    if !text.is_empty() {
        prompt.push_str(&format!(
            "<message>\n{}\n</message>\n",
            truncate_middle(text, FIRST_MESSAGE_CHARS)
        ));
    }
    if let Some(path) = focus {
        prompt.push_str(&format!("Focused file: {path}\n"));
    }
    if !attachments.is_empty() {
        prompt.push_str(&format!("Attached files: {}\n", attachments.join(", ")));
    }
    prompt.push_str(
        "\nReply with only the folder name (or \"Parent / Child\" for a subfolder), or NONE to leave it at the top level.",
    );
    prompt
}

fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_middle(&joined, max)
}

/// Parse a single-line folder reply (`NONE` -> `None`, else cleaned path segments).
pub(crate) fn parse_single_folder(raw: &str) -> Option<Vec<String>> {
    let mut line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    for label in ["folder:", "group:", "category:"] {
        if line
            .get(..label.len())
            .is_some_and(|l| l.eq_ignore_ascii_case(label))
        {
            line = &line[label.len()..];
        }
    }
    clean_folder_path(line)
}

/// Parse the JSON object returned by a batch grouping call.
/// Returns pairs of `(0-based index, target folder segments or None for top level)`.
pub(crate) fn parse_batch_assignments(
    raw: &str,
    count: usize,
) -> Option<Vec<(usize, Option<Vec<String>>)>> {
    let json_text = extract_json_object(raw)?;
    let Value::Object(map) = serde_json::from_str::<Value>(json_text).ok()? else {
        return None;
    };
    let mut out = Vec::new();
    for (key, value) in map {
        let Ok(num) = key.trim().parse::<usize>() else {
            continue;
        };
        if num == 0 || num > count {
            continue;
        }
        let target = match value {
            Value::Null => None,
            Value::String(s) => clean_folder_path(&s),
            _ => continue,
        };
        out.push((num - 1, target));
    }
    out.sort_by_key(|(idx, _)| *idx);
    (!out.is_empty()).then_some(out)
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    (end >= start).then_some(&raw[start..=end])
}

/// Clean a folder path like `"UI / Sidebar"` into 1..=2 clean folder names.
/// Returns `None` for `"NONE"`, `"null"`, `"top level"`, empty or overlong names.
pub(crate) fn clean_folder_path(raw: &str) -> Option<Vec<String>> {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '*' | '“' | '”' | '.' | '!' | ':'))
        .trim();
    let lower = trimmed.to_lowercase();
    if trimmed.is_empty()
        || matches!(
            lower.as_str(),
            "none" | "null" | "top level" | "top-level" | "unfiled" | "root" | "n/a"
        )
    {
        return None;
    }
    let mut segments = Vec::new();
    for part in trimmed.split('/').take(MAX_DEPTH) {
        let cleaned = clean_segment(part)?;
        segments.push(cleaned);
    }
    (!segments.is_empty()).then_some(segments)
}

fn clean_segment(raw: &str) -> Option<String> {
    let kept: String = raw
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
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .collect();
    if words.is_empty() || words.len() > MAX_SEGMENT_WORDS {
        return None;
    }
    let mut joined = words.join(" ");
    if let Some(first) = joined.chars().next()
        && first.is_lowercase()
        && words[0].chars().all(char::is_alphabetic)
    {
        joined = first.to_uppercase().chain(joined.chars().skip(1)).collect();
    }
    (joined.chars().count() <= MAX_SEGMENT_CHARS).then_some(joined)
}

fn is_emoji(c: char) -> bool {
    matches!(
        c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D | 0x20E3
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_folder_paths_and_rejects_none_values() {
        assert_eq!(clean_folder_path("ui"), Some(vec!["Ui".into()]));
        assert_eq!(clean_folder_path("UI"), Some(vec!["UI".into()]));
        assert_eq!(
            clean_folder_path("\"UI / Sidebar.\""),
            Some(vec!["UI".into(), "Sidebar".into()])
        );
        assert_eq!(
            clean_folder_path("📁 Bug fixes"),
            Some(vec!["Bug fixes".into()])
        );
        // Depth is capped at 2.
        assert_eq!(
            clean_folder_path("UI / Sidebar / Extra"),
            Some(vec!["UI".into(), "Sidebar".into()])
        );
        for empty in ["", "NONE", "none", "null", "Top level", "unfiled", "   "] {
            assert_eq!(clean_folder_path(empty), None, "{empty:?}");
        }
        assert_eq!(
            clean_folder_path("A folder name with way too many words here"),
            None
        );
    }

    #[test]
    fn parses_single_folder_replies() {
        assert_eq!(
            parse_single_folder("Folder: **Extensions**\nBecause it touches manifests."),
            Some(vec!["Extensions".into()])
        );
        assert_eq!(parse_single_folder("NONE"), None);
        assert_eq!(parse_single_folder("  none. "), None);
    }

    #[test]
    fn parses_batch_json_with_fences_and_nulls() {
        let reply = "```json\n{\"1\": \"UI\", \"2\": \"UI / Sidebar\", \"3\": null, \"99\": \"Ignored\"}\n```";
        let parsed = parse_batch_assignments(reply, 3).unwrap();
        assert_eq!(
            parsed,
            vec![
                (0, Some(vec!["UI".into()])),
                (1, Some(vec!["UI".into(), "Sidebar".into()])),
                (2, None),
            ]
        );
        assert_eq!(parse_batch_assignments("not json at all", 3), None);
    }
}
