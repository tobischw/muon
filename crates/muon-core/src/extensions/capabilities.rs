//! What an extension can do, in plain words, for the consent dialog and the
//! detail page (§18 "Permission ids and capability groups", §19). Each
//! capability's id is the permission id stored in `granted`, so an update's
//! new capabilities are the ids not granted yet.

use serde_json::{Map, Value};

use super::manifest::{Manifest, McpServerDecl};
use super::subst::Vars;
use super::{HOOKS_PERMISSION_PREFIX, NETWORK_PERMISSION_PREFIX};
use crate::protocol::{Capability, CapabilityGroup, CommandCwd, FileAccess, HookEvent, ShareMode};
use crate::provider::{WEB_FETCH, WEB_SEARCH};

/// Every capability of `manifest`, declared or implied. `providers` are the
/// texts of the extension's provider files, which name the hosts.
pub fn capabilities(manifest: &Manifest, providers: &[String]) -> Vec<Capability> {
    let mut list = Vec::new();
    for permission in &manifest.permissions {
        list.push(declared(permission));
    }
    let c = &manifest.contributes;
    for (event, groups) in &c.hooks {
        let matchers: Vec<String> = groups
            .iter()
            .map(|g| {
                g.matcher
                    .clone()
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| "*".into())
            })
            .collect();
        let id = format!("{HOOKS_PERMISSION_PREFIX}{event:?}");
        if !list.iter().any(|cap: &Capability| cap.id == id) {
            list.push(Capability {
                id,
                group: CapabilityGroup::Agents,
                text: hook_sentence(*event, &matchers),
                detail: Some(format!("Matches: {}", matchers.join(", "))),
            });
        }
        let commands: Vec<&str> = groups
            .iter()
            .flat_map(|g| g.hooks.iter().map(|h| h.command.as_str()))
            .collect();
        list.push(Capability {
            id: format!("shell:hooks.{event:?}"),
            group: CapabilityGroup::Code,
            text: format!("Runs commands on your computer for {event:?} hooks"),
            detail: Some(commands.join("\n")),
        });
    }
    for (name, server) in &c.mcp_servers {
        list.push(Capability {
            id: format!("mcp:{name}"),
            group: CapabilityGroup::Code,
            text: if server.is_http() {
                format!(
                    "Connects to {} for agent tools",
                    host(server.url.as_deref().unwrap_or_default())
                )
            } else {
                format!("Runs the {name} tool server on your computer")
            },
            detail: Some(mcp_target(server)),
        });
    }
    for decl in &c.provider_tools {
        let text = match decl.name() {
            WEB_SEARCH => {
                "Lets agents search the web through your model provider; searches may be billed by the provider"
            }
            WEB_FETCH => "Lets agents read web pages through your model provider",
            _ => continue,
        };
        list.push(Capability {
            id: format!("providerTool:{}", decl.name()),
            group: CapabilityGroup::Data,
            text: text.into(),
            detail: None,
        });
    }
    for command in &c.commands {
        if let Some(shell) = &command.shell {
            let place = match command.cwd.unwrap_or(CommandCwd::Thread) {
                CommandCwd::Thread => "the thread's worktree",
                CommandCwd::Project => "the project folder",
            };
            list.push(Capability {
                id: format!("shell:{}", command.id),
                group: CapabilityGroup::Code,
                text: format!(
                    "Runs a command in {place} when you choose \"{}\"",
                    command.title
                ),
                detail: Some(shell.clone()),
            });
        }
    }
    let defaults: Map<String, Value> = c
        .settings
        .iter()
        .map(|s| (s.key.clone(), s.default.clone()))
        .collect();
    let vars = Vars {
        settings: &defaults,
        extension_path: std::path::Path::new(""),
    };
    for text in providers {
        let Ok(mut def) = serde_json::from_str::<Value>(text) else {
            continue;
        };
        vars.apply_json(&mut def);
        let id = def["id"].as_str().unwrap_or_default();
        let base_url = def["baseUrl"].as_str().unwrap_or_default();
        list.push(Capability {
            id: format!("provider:{id}"),
            group: CapabilityGroup::Data,
            text: format!("Sends your prompts to {}", host(base_url)),
            detail: Some(base_url.to_owned()),
        });
    }
    for agent in &c.external_agents {
        let url = agent.url.as_deref().or(agent.agent_card_url.as_deref());
        let url = vars.apply(url.unwrap_or_default());
        list.push(Capability {
            id: format!("externalAgent:{}", agent.id),
            group: CapabilityGroup::Data,
            text: format!(
                "Sends conversations you share with {} to {}, {}{}",
                agent.name,
                host(&url),
                match agent.share.unwrap_or_default() {
                    ShareMode::Full => "in full each time",
                    ShareMode::SinceLastMention => "only what's new since its last reply",
                },
                match &agent.files {
                    Some(files) if files.access == FileAccess::AllowReads => format!(
                        ", and files matching {} without asking",
                        files.allow.join(", ")
                    ),
                    _ => String::new(),
                }
            ),
            detail: Some(url),
        });
    }
    let low: [(&str, bool, &str); 10] = [
        (
            "skills",
            !c.skills.is_empty(),
            "Adds skills agents can load",
        ),
        (
            "instructions",
            !c.instructions.is_empty(),
            "Adds to agents' instructions",
        ),
        (
            "writingStyles",
            !c.writing_styles.is_empty(),
            "Adds writing styles",
        ),
        ("theme", !c.themes.is_empty(), "Adds color themes"),
        (
            "editorThemes",
            !c.editor_themes.is_empty(),
            "Adds editor themes",
        ),
        ("settings", !c.settings.is_empty(), "Adds settings"),
        (
            "previews",
            !c.previews.is_empty(),
            "Previews more file types",
        ),
        (
            "presets",
            !c.permission_presets.is_empty(),
            "Suggests permission presets you can apply",
        ),
        ("panels", !c.panels.is_empty(), "Adds panels"),
        (
            "modelProfiles",
            !c.model_profiles.is_empty(),
            "Adds model profiles: which models subagents use, possibly from other providers",
        ),
    ];
    for (id, present, text) in low {
        if present {
            list.push(Capability {
                id: id.into(),
                group: CapabilityGroup::Low,
                text: text.into(),
                detail: None,
            });
        }
    }
    list
}

/// A permission the manifest declares for its code.
fn declared(permission: &str) -> Capability {
    use CapabilityGroup::{Agents, Code, Data, Low, Muon};
    let (group, text) = match permission {
        "agents:read" => (
            Data,
            "Sees your agents, their status and what they're doing".into(),
        ),
        "transcripts:read" => (Data, "Reads your conversations with agents".into()),
        "files:read" => (Data, "Reads files in your projects".into()),
        "agents:write" => (Agents, "Sends messages to agents and starts threads".into()),
        "files:write" => (Code, "Writes files in your projects".into()),
        "shell" => (Code, "Runs shell commands in your projects".into()),
        "agents:control" => (
            Muon,
            "Stops, resumes and forks agents, and answers their questions and permission prompts"
                .into(),
        ),
        "settings:write" => (Muon, "Changes any Muon setting".into()),
        "clipboard:write" => (Low, "Copies text to your clipboard".into()),
        _ => match (
            permission.strip_prefix(NETWORK_PERMISSION_PREFIX),
            permission.strip_prefix(HOOKS_PERMISSION_PREFIX),
        ) {
            (Some("*"), _) => (Data, "Connects to any website".into()),
            (Some(origin), _) => (Data, format!("Connects to {}", host(origin))),
            (_, Some("*")) => (
                Agents,
                "Can step in at every point of an agent's work".into(),
            ),
            (_, Some(event)) => (Agents, format!("Can step in at {event} events")),
            _ => (Low, permission.to_owned()),
        },
    };
    Capability {
        id: permission.to_owned(),
        group,
        text,
        detail: None,
    }
}

fn hook_sentence(event: HookEvent, matchers: &[String]) -> String {
    let every = matchers.iter().any(|m| m == "*" || m == ".*");
    let tools = if every {
        "every tool call".to_owned()
    } else {
        format!(
            "{} calls",
            matchers
                .iter()
                .map(|m| format!("`{m}`"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    match event {
        HookEvent::PreToolUse => format!("Runs before {tools} and can block or change them"),
        HookEvent::PostToolUse => format!("Runs after {tools} and can give the agent feedback"),
        HookEvent::PermissionRequest => "Can answer permission prompts for you".into(),
        HookEvent::UserPromptSubmit => {
            "Sees every message you send and can block or rewrite it".into()
        }
        HookEvent::Stop | HookEvent::SubagentStop => {
            "Runs when an agent ends its turn and can keep it working".into()
        }
        HookEvent::SessionStart => "Runs when a thread starts and can add context".into(),
        HookEvent::Notification => "Is told when an agent waits for you or finishes".into(),
    }
}

/// The full command line, or the URL, as the user should see it.
pub fn mcp_target(server: &McpServerDecl) -> String {
    if server.is_http() {
        return server.url.clone().unwrap_or_default();
    }
    let env = server.env.iter().map(|(k, v)| format!("{k}={}", quote(v)));
    let command = server.command.iter().chain(&server.args).map(|w| quote(w));
    env.chain(command).collect::<Vec<_>>().join(" ")
}

fn quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@${}".contains(c))
    {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// The host of a URL, or the text itself when it isn't one.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::manifest::parse;

    #[test]
    fn lists_every_capability_with_its_group() {
        let manifest = parse(
            r#"{ "manifestVersion": 1, "id": "acme.kit", "version": "1.0.0", "engines": { "muon": "*" },
                 "displayName": "Kit", "description": "A kit.", "categories": ["tools"],
                 "permissions": ["agents:read", "network:https://api.acme.dev"],
                 "contributes": {
                   "skills": ["skills/a"],
                   "mcpServers": { "fetch": { "command": "uvx", "args": ["mcp-server-fetch", "--ua", "a b"] } },
                   "providerTools": ["webSearch"],
                   "commands": [{ "id": "install", "title": "Install", "shell": "pnpm install" }],
                   "hooks": { "PreToolUse": [{ "matcher": "bash", "hooks": [{ "type": "command", "command": "./guard.sh" }] }] },
                   "settings": [{ "key": "kit.url", "title": "URL", "description": "", "type": "string", "default": "http://localhost:11434" }],
                   "providers": ["p.json"],
                   "externalAgents": [{ "id": "river", "name": "River", "protocol": "a2a",
                                        "url": "https://river.acme.dev/a2a", "share": "sinceLastMention" }]
                 } }"#,
        )
        .unwrap();
        let provider = r#"{ "id": "ollama", "baseUrl": "${setting:kit.url}/v1" }"#.to_owned();
        let caps = capabilities(&manifest, &[provider]);
        let find = |id: &str| {
            caps.iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("{id}: {caps:#?}"))
        };
        assert_eq!(find("agents:read").group, CapabilityGroup::Data);
        assert_eq!(
            find("network:https://api.acme.dev").text,
            "Connects to api.acme.dev"
        );
        assert_eq!(
            find("hooks:PreToolUse").text,
            "Runs before `bash` calls and can block or change them"
        );
        assert_eq!(
            find("shell:hooks.PreToolUse").detail.as_deref(),
            Some("./guard.sh")
        );
        assert_eq!(
            find("mcp:fetch").detail.as_deref(),
            Some("uvx mcp-server-fetch --ua 'a b'")
        );
        assert_eq!(find("shell:install").group, CapabilityGroup::Code);
        assert_eq!(
            find("provider:ollama").text,
            "Sends your prompts to localhost:11434"
        );
        assert_eq!(
            find("externalAgent:river").text,
            "Sends conversations you share with River to river.acme.dev, only what's new since its last reply"
        );
        assert_eq!(
            find("providerTool:webSearch").text,
            "Lets agents search the web through your model provider; searches may be billed by the provider"
        );
        assert_eq!(find("skills").group, CapabilityGroup::Low);
    }
}
