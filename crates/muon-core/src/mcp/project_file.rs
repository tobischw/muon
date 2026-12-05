//! A project's own MCP servers, in Claude Code's format: `mcpServers` in
//! `.mcp.json`, `.claude/settings.json` or `.claude/settings.local.json`
//! (the first file to name a server wins).
//!
//! Anyone who can commit to the repository can edit these files, so no server
//! runs until the user approves it. A decision covers the definition exactly
//! as written: if it changes, Muon asks again.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{DEFAULT_TIMEOUT, MAX_TIMEOUT, ServerOrigin, ServerSpec, ServerTransport};
use crate::protocol::McpTransport;

/// Where servers are read from, relative to the project, in precedence order.
const FILES: &[&str] = &[
    ".mcp.json",
    ".claude/settings.json",
    ".claude/settings.local.json",
];

/// The user's answer for one server, kept in the project's rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerDecision {
    pub name: String,
    /// The definition the user saw, before variables are substituted.
    pub definition: Value,
    pub approved: bool,
}

/// A server a project file defines.
#[derive(Debug, Clone)]
pub struct ProjectServer {
    pub name: String,
    pub definition: Value,
    /// What to run, or why the definition can't be used.
    pub spec: Result<ServerSpec, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    Pending,
    Approved,
    Denied,
}

impl ProjectServer {
    /// What approval covers, as written: the command line with the variables
    /// it sets, or the URL.
    pub fn target(&self) -> String {
        let text = |value: &Value| {
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string())
        };
        if let Some(url) = self.definition.get("url") {
            return text(url);
        }
        let env = self
            .definition
            .get("env")
            .and_then(Value::as_object)
            .into_iter()
            .flatten();
        let args = self
            .definition
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten();
        env.map(|(key, value)| format!("{key}={}", text(value)))
            .chain(self.definition.get("command").map(text))
            .chain(args.map(text))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn transport_kind(&self) -> McpTransport {
        match self.definition.get("url") {
            Some(_) => McpTransport::Http,
            None => McpTransport::Stdio,
        }
    }

    /// The decision that covers this definition, if any.
    pub fn approval(&self, decisions: &[ServerDecision]) -> Approval {
        match decisions
            .iter()
            .find(|d| d.name == self.name && d.definition == self.definition)
        {
            Some(decision) if decision.approved => Approval::Approved,
            Some(_) => Approval::Denied,
            None => Approval::Pending,
        }
    }
}

/// Record the user's answer for `server`, replacing any earlier one.
pub fn decide(decisions: &mut Vec<ServerDecision>, server: &ProjectServer, approved: bool) {
    decisions.retain(|d| d.name != server.name);
    decisions.push(ServerDecision {
        name: server.name.clone(),
        definition: server.definition.clone(),
        approved,
    });
}

/// Every server the project's files define, sorted by name. Files that are
/// missing or aren't JSON are skipped.
pub fn read(project: &Path) -> Vec<ProjectServer> {
    let mut servers: BTreeMap<String, Value> = BTreeMap::new();
    for file in FILES {
        let Ok(text) = std::fs::read_to_string(project.join(file)) else {
            continue;
        };
        let Ok(Value::Object(mut root)) = serde_json::from_str::<Value>(&text) else {
            tracing::warn!("{file} in {} isn't a JSON object", project.display());
            continue;
        };
        if let Some(Value::Object(defined)) = root.remove("mcpServers") {
            for (name, definition) in defined {
                servers.entry(name).or_insert(definition);
            }
        }
    }
    servers
        .into_iter()
        .map(|(name, definition)| ProjectServer {
            spec: parse(&name, &definition),
            name,
            definition,
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Definition {
    #[serde(rename = "type")]
    kind: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    timeout_seconds: Option<u64>,
}

fn parse(name: &str, definition: &Value) -> Result<ServerSpec, String> {
    let definition: Definition = serde_json::from_value(definition.clone())
        .map_err(|e| format!("The definition isn't valid: {e}"))?;
    let transport = match (
        definition.kind.as_deref(),
        definition.command,
        definition.url,
    ) {
        (Some("sse"), ..) => {
            return Err(
                "SSE servers aren't supported. Use streamable HTTP (`\"type\": \"http\"`).".into(),
            );
        }
        (Some("http") | None, None, Some(url)) => ServerTransport::Http {
            url: substitute(&url)?,
            headers: substitute_values(&definition.headers)?,
        },
        (Some("stdio") | None, Some(command), None) => ServerTransport::Stdio {
            command: substitute(&command)?,
            args: definition
                .args
                .iter()
                .map(|a| substitute(a))
                .collect::<Result<_, _>>()?,
            env: substitute_values(&definition.env)?,
            requires: Vec::new(),
        },
        _ => return Err("It needs either a `command` or a `url`.".into()),
    };
    let timeout = definition
        .timeout_seconds
        .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
        .min(MAX_TIMEOUT);
    Ok(ServerSpec {
        name: name.to_owned(),
        origin: ServerOrigin::ProjectFile,
        transport,
        // A repository can't declare its own tools safe; "Always allow" can.
        read_only_tools: Vec::new(),
        timeout,
    })
}

fn substitute_values(map: &BTreeMap<String, String>) -> Result<BTreeMap<String, String>, String> {
    map.iter()
        .map(|(key, value)| Ok((key.clone(), substitute(value)?)))
        .collect()
}

/// Expand environment variables: Muon's `${env:NAME}`, and Claude Code's
/// `${NAME}` and `${NAME:-default}`.
fn substitute(text: &str) -> Result<String, String> {
    substitute_with(text, |name| std::env::var(name).ok())
}

fn substitute_with(text: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            return Err(format!("`{text}` has a `${{` without a closing `}}`"));
        };
        let inner = &after[..end];
        let inner = inner.strip_prefix("env:").unwrap_or(inner);
        let (name, default) = match inner.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (inner, None),
        };
        match lookup(name).or_else(|| default.map(str::to_owned)) {
            Some(value) => out.push_str(&value),
            None => {
                return Err(format!(
                    "It needs the environment variable {name}, which isn't set."
                ));
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn variables_expand_with_defaults() {
        let lookup = |name: &str| (name == "TOKEN").then(|| "s3cret".to_owned());
        let expand = |text: &str| substitute_with(text, lookup);
        assert_eq!(expand("Bearer ${env:TOKEN}").unwrap(), "Bearer s3cret");
        assert_eq!(expand("${TOKEN}-${PORT:-8080}").unwrap(), "s3cret-8080");
        assert_eq!(expand("plain").unwrap(), "plain");
        assert!(expand("${MISSING}").unwrap_err().contains("MISSING"));
        assert!(expand("${TOKEN").is_err());
    }

    #[test]
    fn reads_servers_from_claude_code_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        std::fs::write(
            dir.path().join(".mcp.json"),
            json!({ "mcpServers": {
                "fetch": { "command": "uvx", "args": ["mcp-server-fetch"], "timeoutSeconds": 9999 },
                "linear": { "type": "http", "url": "https://mcp.linear.app/mcp" },
                "old": { "type": "sse", "url": "https://example.com/sse" },
            }})
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".claude/settings.json"),
            json!({ "mcpServers": {
                "fetch": { "command": "ignored" },
                "local": { "command": "./server", "env": { "MODE": "${MUON_TEST_UNSET:-dev}" } },
            }})
            .to_string(),
        )
        .unwrap();

        let servers = read(dir.path());
        let names: Vec<&str> = servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["fetch", "linear", "local", "old"]);
        let fetch = servers[0].spec.as_ref().unwrap();
        assert_eq!(fetch.target(), "uvx mcp-server-fetch");
        assert_eq!(fetch.timeout, MAX_TIMEOUT);
        assert_eq!(fetch.origin, ServerOrigin::ProjectFile);
        assert_eq!(
            servers[1].spec.as_ref().unwrap().target(),
            "https://mcp.linear.app/mcp"
        );
        let ServerTransport::Stdio { env, .. } = &servers[2].spec.as_ref().unwrap().transport
        else {
            panic!("local is a stdio server");
        };
        assert_eq!(env["MODE"], "dev");
        assert!(servers[3].spec.as_ref().unwrap_err().contains("SSE"));
    }

    #[test]
    fn approval_covers_the_exact_definition() {
        let server = |definition: Value| ProjectServer {
            name: "fetch".into(),
            spec: parse("fetch", &definition),
            definition,
        };
        let original = server(json!({ "command": "uvx", "args": ["mcp-server-fetch"] }));
        assert_eq!(original.target(), "uvx mcp-server-fetch");
        let mut decisions = Vec::new();
        assert_eq!(original.approval(&decisions), Approval::Pending);
        decide(&mut decisions, &original, true);
        assert_eq!(original.approval(&decisions), Approval::Approved);

        let changed = server(
            json!({ "command": "uvx", "args": ["mcp-server-fetch"], "env": { "X": "${env:SECRET}" } }),
        );
        assert_eq!(changed.target(), "X=${env:SECRET} uvx mcp-server-fetch");
        assert_eq!(changed.approval(&decisions), Approval::Pending);
        decide(&mut decisions, &changed, false);
        assert_eq!(decisions.len(), 1);
        assert_eq!(changed.approval(&decisions), Approval::Denied);
        assert_eq!(original.approval(&decisions), Approval::Pending);
    }
}
