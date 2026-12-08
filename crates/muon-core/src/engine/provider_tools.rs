//! Provider tools in agents' steps: the tools a model provider runs itself
//! (web search, web fetch) that extensions turn on with `providerTools`.
//! Which ones a request asks for, telling the agent when its provider has
//! no web search, leaving out MCP servers the provider makes unneeded, and
//! showing searches and citations in the transcript.

use std::collections::HashSet;

use super::Inner;
use super::agent::Agent;
use crate::protocol::{AgentEvent, AgentStatus, Project, ToolCall, ToolResult};
use crate::provider::{ServerToolEvent, ServerToolRequest, WEB_FETCH, WEB_SEARCH};

/// Starts every note about web search Muon leaves in the conversation, so
/// the last one says what the agent was told.
const NOTE_PREFIX: &str = "[Web search] ";
/// Where the extension page shows that web search is missing.
const CONTRIBUTION: &str = "providerTools.webSearch";

impl Inner {
    /// The provider tools `agent`'s next request asks for. Agents limited to
    /// their own tools get none.
    pub(super) fn provider_tool_requests(&self, agent: &Agent) -> Vec<ServerToolRequest> {
        if agent.own_tools_only {
            return Vec::new();
        }
        self.extensions()
            .effective(Some(&agent.info.project_id))
            .provider_tools()
            .iter()
            .map(|tool| tool.request.clone())
            .collect()
    }

    /// Whether `agent`'s model has the provider tool `name` natively.
    fn model_has(&self, agent: &Agent, name: &str) -> bool {
        self.providers()
            .model_def(&agent.options().model)
            .is_some_and(|model| model.server_tools.contains_key(name))
    }

    /// MCP servers `agent` doesn't need because its model does their job
    /// itself (Web research's `fetch`, with a model that reads pages).
    pub(super) fn servers_covered_natively(
        &self,
        agent: &Agent,
        project: &Project,
    ) -> HashSet<String> {
        let effective = self.extensions().effective(Some(&project.id));
        effective
            .mcp_servers()
            .iter()
            .filter(|server| {
                effective
                    .mcp_server_unless(&server.name)
                    .is_some_and(|tool| self.model_has(agent, tool))
            })
            .map(|server| server.name.clone())
            .collect()
    }

    /// When an extension turns on web search but the thread's provider has
    /// none, tell the agent (and say so on the extension's page and in the
    /// transcript); tell it again when a model switch brings it back. Only
    /// at the start of a step, while the last message is the user's, so
    /// nothing already sent changes.
    pub(super) async fn note_provider_tools(&self, agent: &Agent) {
        let effective = self.extensions().effective(Some(&agent.info.project_id));
        let Some(search) = effective
            .provider_tools()
            .iter()
            .find(|tool| tool.request.name == WEB_SEARCH)
        else {
            return;
        };
        if agent.own_tools_only {
            return;
        }
        let model = agent.options().model;
        let registry = self.providers();
        let provider = registry
            .provider_id(&model)
            .and_then(|id| registry.summary(&id))
            .map_or_else(|| model.clone(), |summary| summary.name);
        let available = self.model_has(agent, WEB_SEARCH);
        let mut conversation = agent.conversation.lock().await;
        if conversation
            .messages
            .last()
            .is_none_or(|m| m["role"] != "user")
        {
            return;
        }
        let told = last_note(&conversation.messages);
        let note = if available {
            // Only worth saying after being told it was missing.
            if told.is_none_or(|told| told.contains("is available")) {
                return;
            }
            format!("{NOTE_PREFIX}Web search is available with {provider}.")
        } else {
            let stand_ins: Vec<&str> = effective
                .mcp_servers()
                .iter()
                .map(|s| s.name.as_str())
                .filter(|name| effective.mcp_server_unless(name) == Some(WEB_FETCH))
                .collect();
            let fetch = self.model_has(agent, WEB_FETCH) || has_tools_of(agent, &stand_ins);
            let rest = if fetch {
                "; web pages can still be read with fetch."
            } else {
                "."
            };
            format!("{NOTE_PREFIX}Web search isn't available with {provider}{rest}")
        };
        if told == Some(note.as_str()) {
            return;
        }
        conversation.push_user_text(&note);
        drop(conversation);
        let message = note.trim_start_matches(NOTE_PREFIX).to_owned();
        if available {
            self.forget_extension_problems(&search.extension_id, CONTRIBUTION);
        } else {
            self.record_extension_problem(&search.extension_id, CONTRIBUTION, &message);
            agent.emit(&self.emitter, AgentEvent::Notice { message });
        }
    }

    /// A search, page read or citation by the provider, in the transcript:
    /// a quiet tool row ("Searched: … · 5 results") with the pages as links.
    pub(super) fn show_server_tool(&self, agent: &Agent, event: ServerToolEvent) {
        let emitter = &self.emitter;
        match event {
            ServerToolEvent::Started { id, name, input } => {
                let (tool, title, activity) = if name == WEB_SEARCH {
                    (
                        "web_search",
                        format!("Searched: {input}"),
                        "Searching the web",
                    )
                } else {
                    ("web_fetch", format!("Read: {input}"), "Reading a web page")
                };
                let call = ToolCall {
                    id,
                    name: tool.into(),
                    title,
                    detail: None,
                    child_agent_id: None,
                    description: None,
                };
                agent.emit(emitter, AgentEvent::ToolStarted { call });
                agent.set_status(emitter, AgentStatus::Thinking, Some(activity.into()));
            }
            ServerToolEvent::Finished {
                id,
                name,
                sources,
                error,
            } => {
                let summary = match (&error, sources.len()) {
                    (Some(code), _) => code.replace('_', " "),
                    _ if name == WEB_FETCH => String::new(),
                    (None, 0) => "no results".into(),
                    (None, 1) => "1 result".into(),
                    (None, n) => format!("{n} results"),
                };
                let result = ToolResult {
                    call_id: id,
                    ok: error.is_none(),
                    summary,
                    output: String::new(),
                    patch: None,
                    images: Vec::new(),
                    links: sources,
                };
                agent.emit(emitter, AgentEvent::ToolFinished { result });
            }
            ServerToolEvent::Cited(sources) => agent.emit(emitter, AgentEvent::Cited { sources }),
        }
    }
}

/// The text of the last web search note in the conversation.
fn last_note(messages: &[serde_json::Value]) -> Option<&str> {
    messages
        .iter()
        .rev()
        .filter(|m| m["role"] == "user")
        .filter_map(|m| m["content"].as_array())
        .flat_map(|blocks| blocks.iter().rev())
        .filter_map(|b| b["text"].as_str())
        .find(|text| text.starts_with(NOTE_PREFIX))
}

/// Whether the agent has a tool from one of the MCP `servers`.
fn has_tools_of(agent: &Agent, servers: &[&str]) -> bool {
    let prefixes: Vec<String> = servers.iter().map(|s| format!("mcp__{s}__")).collect();
    agent.tools.definitions(false).iter().any(|tool| {
        let name = tool["name"].as_str().unwrap_or_default();
        prefixes.iter().any(|prefix| name.starts_with(prefix))
    })
}
