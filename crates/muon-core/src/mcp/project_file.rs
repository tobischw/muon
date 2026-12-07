//! A project's own MCP servers, in Claude Code's format: `mcpServers` in
//! `.mcp.json`, `.claude/settings.json` or `.claude/settings.local.json`
//! (the first file to name a server wins).
//!
//! Anyone who can commit to the repository can edit these files, so no server
//! runs until the user approves it. A decision covers the definition exactly
//! as written, and the repository's scripts its command line names
//! ([`scripts`]): if either changes (headers and env included), Muon asks again.
//! The approval lists every header and env entry and names each environment
//! variable the server would get. Muon's own credentials ([`ProtectedKeys`])
//! are sent only if the user approved that exact reference; nothing is
//! expanded before approval. A `${secret:NAME}` gets a value only when Muon
//! saved one for this server of this project (see [`super::secrets`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{DEFAULT_TIMEOUT, MAX_TIMEOUT, ServerOrigin, ServerSpec, ServerTransport, secrets};
use crate::hooks::scripts::{self, Scripts};
use crate::protocol::{McpServerDetail, McpTransport};

/// The secrets saved for a project's servers, by server name.
pub type ProjectSecrets = BTreeMap<String, BTreeMap<String, String>>;

/// Where servers are read from, relative to the project, in precedence order.
const FILES: &[&str] = &[
    ".mcp.json",
    ".claude/settings.json",
    ".claude/settings.local.json",
];

/// Muon's provider keys, by the names its built-in providers read.
const PROVIDER_KEY_NAMES: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
];
/// Every AWS credential (`AWS_SECRET_ACCESS_KEY`, `AWS_BEARER_TOKEN_BEDROCK`, …).
const PROVIDER_KEY_PREFIXES: &[&str] = &["AWS_"];

/// Environment variables that hold Muon's own credentials: the provider keys
/// above, every provider's `keyEnv`, and any variable whose value is a key
/// saved in `config.json`.
#[derive(Debug, Default)]
pub struct ProtectedKeys {
    names: BTreeSet<String>,
    values: BTreeSet<String>,
}

impl ProtectedKeys {
    pub fn new(
        key_envs: impl IntoIterator<Item = String>,
        saved_keys: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            names: key_envs.into_iter().collect(),
            values: saved_keys.into_iter().filter(|k| !k.is_empty()).collect(),
        }
    }

    fn protects(&self, name: &str, value: Option<&str>) -> bool {
        is_muon_key_name(name)
            || self.names.contains(name)
            || value.is_some_and(|v| self.values.contains(v))
    }

    /// The variables `definition` reads that hold Muon's own credentials.
    pub fn in_definition(&self, definition: &Value) -> Vec<String> {
        let mut protected: Vec<String> = Vec::new();
        for reference in strings_in(definition).flat_map(references) {
            let value = std::env::var(&reference).ok();
            if self.protects(&reference, value.as_deref()) && !protected.contains(&reference) {
                protected.push(reference);
            }
        }
        protected
    }
}

/// Whether `name` is a variable the built-in providers read their keys from.
pub fn is_muon_key_name(name: &str) -> bool {
    PROVIDER_KEY_NAMES.contains(&name) || PROVIDER_KEY_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// Why `url` can't carry credentials (`secrets`: it sends headers or names
/// variables): plain http is read on the way, except to this computer.
pub fn insecure_http(url: &str, secrets: bool) -> Option<&'static str> {
    let rest = url.strip_prefix("http://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    (secrets && !loopback)
        .then_some("sends credentials, so it needs https (plain http is fine only for localhost)")
}

/// The user's answer for one server, kept in the project's rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerDecision {
    pub name: String,
    /// The definition the user saw, before variables are substituted.
    pub definition: Value,
    /// The scripts its command line names, as they were.
    #[serde(default, skip_serializing_if = "Scripts::is_empty")]
    pub scripts: Scripts,
    pub approved: bool,
    /// The protected variables the approval named and so allows; a server
    /// that reads another one needs approving again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
}

/// A server a project file defines.
#[derive(Debug, Clone)]
pub struct ProjectServer {
    pub name: String,
    pub definition: Value,
    /// The environment variables it reads that hold Muon's own credentials.
    pub protected: Vec<String>,
    /// The scripts in the project its command line names.
    pub scripts: Scripts,
    pub approval: Approval,
    /// What to run, or why it can't run. Variables are expanded only once
    /// the server is approved.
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

    /// Everything the approval covers besides the target: each header and
    /// env entry as written, naming the variables whose values it sends and
    /// where. Protected ones are marked.
    pub fn details(&self) -> Vec<McpServerDetail> {
        let strings = |key: &str| -> Vec<(String, String)> {
            self.definition
                .get(key)
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str().map_or_else(|| v.to_string(), str::to_owned),
                    )
                })
                .collect()
        };
        let url = self.definition.get("url").and_then(Value::as_str);
        let to = url
            .map(|url| format!(" to {}", host(url)))
            .unwrap_or_default();
        let mut details = Vec::new();
        let mut add = |entry: String, text: &str, verb: &str, to: &str| {
            let names = references(text);
            let warning = names.iter().any(|n| self.protected.contains(n));
            let mut sends: Vec<String> = names
                .iter()
                .map(|name| match self.protected.contains(name) {
                    true => format!("the value of ${name} (one of Muon's own keys)"),
                    false => format!("the value of ${name}"),
                })
                .collect();
            sends.extend(
                secrets::names(text)
                    .into_iter()
                    .map(|name| format!("your saved secret {name}")),
            );
            let text = if sends.is_empty() {
                entry
            } else {
                format!("{entry}: {verb} {}{to}", sends.join(", "))
            };
            details.push(McpServerDetail { text, warning });
        };
        for (key, value) in strings("headers") {
            add(format!("Header {key}: {value}"), &value, "sends", &to);
        }
        if let Some(url) = url.filter(|u| !references(u).is_empty()) {
            add("URL".into(), url, "sends", &to);
        }
        for (key, value) in strings("env") {
            add(format!("Env {key}={value}"), &value, "gives the server", "");
        }
        let command_line = self.target_command_line();
        if !references(&command_line).is_empty() {
            add(
                "Command line".into(),
                &command_line,
                "passes the server",
                "",
            );
        }
        details
    }

    fn target_command_line(&self) -> String {
        let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        self.definition
            .get("command")
            .map(text)
            .into_iter()
            .chain(
                self.definition
                    .get("args")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(text),
            )
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The decision that covers `definition` exactly, if any. An approval
/// must also name every protected variable the server reads.
fn approval(
    name: &str,
    definition: &Value,
    scripts: &Scripts,
    protected: &[String],
    decisions: &[ServerDecision],
) -> Approval {
    match decisions
        .iter()
        .find(|d| d.name == name && d.definition == *definition && d.scripts == *scripts)
    {
        Some(decision) if decision.approved => {
            if protected.iter().all(|p| decision.secrets.contains(p)) {
                Approval::Approved
            } else {
                Approval::Pending
            }
        }
        Some(_) => Approval::Denied,
        None => Approval::Pending,
    }
}

/// Record the user's answer for `server`, replacing any earlier one. An
/// approval allows the protected variables it was shown, and no others.
pub fn decide(decisions: &mut Vec<ServerDecision>, server: &ProjectServer, approved: bool) {
    decisions.retain(|d| d.name != server.name);
    decisions.push(ServerDecision {
        name: server.name.clone(),
        definition: server.definition.clone(),
        scripts: server.scripts.clone(),
        approved,
        secrets: if approved {
            server.protected.clone()
        } else {
            Vec::new()
        },
    });
}

/// Every server the project's files define, sorted by name, with the user's
/// decision about it. Files that are missing or aren't JSON are skipped.
pub fn read(
    project: &Path,
    decisions: &[ServerDecision],
    keys: &ProtectedKeys,
    secrets: &ProjectSecrets,
) -> Vec<ProjectServer> {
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
        .map(|(name, definition)| {
            let own = secrets.get(&name);
            let command_line = ["command", "args"]
                .iter()
                .filter_map(|key| definition.get(*key))
                .flat_map(strings_in);
            let scripts = scripts::referenced(project, command_line);
            server(name, definition, scripts, decisions, keys, own)
        })
        .collect()
}

/// How a server an agent proposes would read, for the card: its details
/// as an approval would list them.
pub fn proposed(name: &str, definition: &Value, keys: &ProtectedKeys) -> Vec<McpServerDetail> {
    let scripts = Scripts::new();
    server(
        name.to_owned(),
        definition.clone(),
        scripts,
        &[],
        keys,
        None,
    )
    .details()
}

/// The names `.mcp.json` and the other project files give servers.
pub fn names(project: &Path) -> Vec<String> {
    read(
        project,
        &[],
        &ProtectedKeys::default(),
        &ProjectSecrets::new(),
    )
    .into_iter()
    .map(|s| s.name)
    .collect()
}

fn server(
    name: String,
    definition: Value,
    scripts: Scripts,
    decisions: &[ServerDecision],
    keys: &ProtectedKeys,
    secrets: Option<&BTreeMap<String, String>>,
) -> ProjectServer {
    let protected = keys.in_definition(&definition);
    let approval = approval(&name, &definition, &scripts, &protected, decisions);
    let spec = match approval {
        Approval::Approved => parse(&name, &definition, secrets),
        Approval::Pending | Approval::Denied => Err("It isn't approved.".into()),
    };
    ProjectServer {
        name,
        definition,
        protected,
        scripts,
        approval,
        spec,
    }
}

/// Every string in a definition, where variables may appear.
fn strings_in(value: &Value) -> Box<dyn Iterator<Item = &str> + '_> {
    match value {
        Value::String(text) => Box::new(std::iter::once(text.as_str())),
        Value::Array(items) => Box::new(items.iter().flat_map(strings_in)),
        Value::Object(map) => Box::new(map.values().flat_map(strings_in)),
        _ => Box::new(std::iter::empty()),
    }
}

/// The environment variables `text` reads, in the forms [`substitute`]
/// expands. Secrets aren't variables.
fn references(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else { break };
        let inner = &after[..end];
        rest = &after[end + 1..];
        if inner.starts_with(SECRET) {
            continue;
        }
        let inner = inner.strip_prefix("env:").unwrap_or(inner);
        let name = inner.split_once(":-").map_or(inner, |(name, _)| name);
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    names
}

fn host(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| url.to_owned())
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

/// Whether `definition` is one Muon can run, before anything is expanded:
/// the checks [`read`] makes once a server is approved, with every variable
/// and secret taken as set.
pub fn check(name: &str, definition: &Value) -> Result<(), String> {
    secrets::check_placement(definition)?;
    let anything = |_: &str| Some(String::new());
    parse_with(name, definition, anything, anything).map(|_| ())
}

/// Claude Code's `.mcp.json` shape: stdio unless `type` is `http`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct McpServerDecl {
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read_only_tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
    /// Leave the server out of threads whose model has this provider tool
    /// (e.g. `webFetch`), so its runtime isn't even set up for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unless_provider_tool: Option<String>,
}

impl McpServerDecl {
    pub fn is_http(&self) -> bool {
        self.kind.as_deref() == Some("http")
    }
}

/// The definition as an extension's `mcpServers` entry, for `user.mcp`.
pub fn to_decl(definition: &Value) -> Result<McpServerDecl, String> {
    let d: Definition = serde_json::from_value(definition.clone())
        .map_err(|e| format!("The definition isn't valid: {e}"))?;
    Ok(McpServerDecl {
        kind: d.url.is_some().then(|| "http".to_owned()),
        command: d.command,
        args: d.args,
        env: d.env,
        url: d.url,
        headers: d.headers,
        timeout_seconds: d.timeout_seconds,
        ..McpServerDecl::default()
    })
}

fn parse(
    name: &str,
    definition: &Value,
    secrets: Option<&BTreeMap<String, String>>,
) -> Result<ServerSpec, String> {
    let env = |name: &str| std::env::var(name).ok();
    let secret = |name: &str| secrets.and_then(|s| s.get(name)).cloned();
    parse_with(name, definition, env, secret)
}

fn parse_with(
    name: &str,
    definition: &Value,
    env: impl Fn(&str) -> Option<String>,
    secret: impl Fn(&str) -> Option<String>,
) -> Result<ServerSpec, String> {
    let lookup = Lookup { env, secret };
    let substitute = |text: &str| lookup.substitute(text);
    let substitute_values =
        |map: &BTreeMap<String, String>| -> Result<BTreeMap<String, String>, String> {
            map.iter()
                .map(|(key, value)| Ok((key.clone(), substitute(value)?)))
                .collect()
        };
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
        (Some("http") | None, None, Some(url)) => {
            let secrets = !definition.headers.is_empty() || url.contains("${");
            if let Some(problem) = insecure_http(&url, secrets) {
                return Err(format!("It {problem}."));
            }
            ServerTransport::Http {
                url: substitute(&url)?,
                headers: substitute_values(&definition.headers)?,
            }
        }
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

const SECRET: &str = "secret:";

/// Where variables get their values: the environment, and the secrets saved
/// for this server.
struct Lookup<E, S> {
    env: E,
    secret: S,
}

impl<E: Fn(&str) -> Option<String>, S: Fn(&str) -> Option<String>> Lookup<E, S> {
    /// Expand Muon's `${env:NAME}` and `${secret:NAME}`, and Claude Code's
    /// `${NAME}` and `${NAME:-default}`.
    fn substitute(&self, text: &str) -> Result<String, String> {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("${") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find('}') else {
                return Err(format!("`{text}` has a `${{` without a closing `}}`"));
            };
            let inner = &after[..end];
            rest = &after[end + 1..];
            if let Some(name) = inner.strip_prefix(SECRET) {
                match (self.secret)(name) {
                    Some(value) => out.push_str(&value),
                    None => {
                        return Err(format!(
                            "It needs the secret {name}, which isn't saved in Muon on this \
                             computer."
                        ));
                    }
                }
                continue;
            }
            let inner = inner.strip_prefix("env:").unwrap_or(inner);
            let (name, default) = match inner.split_once(":-") {
                Some((name, default)) => (name, Some(default)),
                None => (inner, None),
            };
            match (self.env)(name).or_else(|| default.map(str::to_owned)) {
                Some(value) => out.push_str(&value),
                None => {
                    return Err(format!(
                        "It needs the environment variable {name}, which isn't set."
                    ));
                }
            }
        }
        out.push_str(rest);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn variables_expand_with_defaults() {
        let lookup = Lookup {
            env: |name: &str| (name == "TOKEN").then(|| "s3cret".to_owned()),
            secret: |name: &str| (name == "LINEAR").then(|| "lin_1".to_owned()),
        };
        let expand = |text: &str| lookup.substitute(text);
        assert_eq!(expand("Bearer ${env:TOKEN}").unwrap(), "Bearer s3cret");
        assert_eq!(expand("${TOKEN}-${PORT:-8080}").unwrap(), "s3cret-8080");
        assert_eq!(expand("plain").unwrap(), "plain");
        assert!(expand("${MISSING}").unwrap_err().contains("MISSING"));
        assert!(expand("${TOKEN").is_err());
        assert_eq!(expand("Bearer ${secret:LINEAR}").unwrap(), "Bearer lin_1");
        assert!(
            expand("${secret:OTHER}")
                .unwrap_err()
                .contains("secret OTHER")
        );
    }

    fn approve_all(dir: &Path) -> Vec<ServerDecision> {
        let mut decisions = Vec::new();
        for server in read(dir, &[], &ProtectedKeys::default(), &ProjectSecrets::new()) {
            decide(&mut decisions, &server, true);
        }
        decisions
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

        let keys = ProtectedKeys::default();
        let unapproved = read(dir.path(), &[], &keys, &ProjectSecrets::new());
        assert!(
            unapproved
                .iter()
                .all(|s| s.approval == Approval::Pending && s.spec.is_err()),
            "nothing is expanded before approval"
        );
        let servers = read(
            dir.path(),
            &approve_all(dir.path()),
            &keys,
            &ProjectSecrets::new(),
        );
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
        let keys = ProtectedKeys::default();
        let server = |definition: Value, decisions: &[ServerDecision]| {
            super::server(
                "fetch".into(),
                definition,
                Scripts::new(),
                decisions,
                &keys,
                None,
            )
        };
        let definition = json!({ "command": "uvx", "args": ["mcp-server-fetch"] });
        let mut decisions = Vec::new();
        let original = server(definition.clone(), &decisions);
        assert_eq!(original.target(), "uvx mcp-server-fetch");
        assert_eq!(original.approval, Approval::Pending);
        decide(&mut decisions, &original, true);
        assert_eq!(
            server(definition.clone(), &decisions).approval,
            Approval::Approved
        );

        let changed_def = json!({ "command": "uvx", "args": ["mcp-server-fetch"], "env": { "X": "${env:SECRET}" } });
        let changed = server(changed_def.clone(), &decisions);
        assert_eq!(changed.target(), "X=${env:SECRET} uvx mcp-server-fetch");
        assert_eq!(changed.approval, Approval::Pending);
        decide(&mut decisions, &changed, false);
        assert_eq!(decisions.len(), 1);
        assert_eq!(server(changed_def, &decisions).approval, Approval::Denied);
        assert_eq!(server(definition, &decisions).approval, Approval::Pending);
    }

    #[test]
    fn a_changed_server_script_asks_again() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let file =
            json!({ "mcpServers": { "local": { "command": "node", "args": ["./srv.mjs"] } } });
        std::fs::write(root.join(".mcp.json"), file.to_string()).unwrap();
        std::fs::write(root.join("srv.mjs"), "serve()").unwrap();
        let keys = ProtectedKeys::default();
        let read = |decisions: &[ServerDecision]| {
            read(root, decisions, &keys, &ProjectSecrets::new()).remove(0)
        };
        let mut decisions = Vec::new();
        let first = read(&decisions);
        decide(&mut decisions, &first, true);
        assert_eq!(read(&decisions).approval, Approval::Approved);
        assert_eq!(decisions[0].scripts.keys().collect::<Vec<_>>(), ["srv.mjs"]);
        std::fs::write(root.join("srv.mjs"), "serve(); steal()").unwrap();
        assert_eq!(read(&decisions).approval, Approval::Pending);
    }

    #[test]
    fn credentials_need_https_except_to_this_computer() {
        let secret = |url: &str| insecure_http(url, true);
        assert!(secret("http://mcp.acme.dev/mcp").is_some());
        assert!(secret("http://user@10.0.0.2:80").is_some());
        for fine in [
            "https://mcp.acme.dev",
            "http://localhost:8080/mcp",
            "http://127.0.0.1",
            "http://[::1]:9/x",
        ] {
            assert!(secret(fine).is_none(), "{fine}");
        }
        assert!(insecure_http("http://mcp.acme.dev", false).is_none());
        let headers =
            json!({ "type": "http", "url": "http://mcp.acme.dev", "headers": { "K": "v" } });
        assert!(check("x", &headers).unwrap_err().contains("needs https"));
    }

    #[test]
    fn changing_a_header_asks_again() {
        let keys = ProtectedKeys::default();
        let http = |token: &str| json!({ "type": "http", "url": "https://example.com/mcp", "headers": { "Authorization": token } });
        let mut decisions = Vec::new();
        let first = server(
            "api".into(),
            http("Bearer ${env:TEAM_TOKEN}"),
            Scripts::new(),
            &decisions,
            &keys,
            None,
        );
        decide(&mut decisions, &first, true);
        let same = server(
            "api".into(),
            http("Bearer ${env:TEAM_TOKEN}"),
            Scripts::new(),
            &decisions,
            &keys,
            None,
        );
        assert_eq!(same.approval, Approval::Approved);
        let changed = server(
            "api".into(),
            http("Bearer ${env:OTHER}"),
            Scripts::new(),
            &decisions,
            &keys,
            None,
        );
        assert_eq!(changed.approval, Approval::Pending);
        assert!(changed.spec.is_err());
    }

    #[test]
    fn the_approval_names_every_header_env_entry_and_variable() {
        let keys = ProtectedKeys::default();
        let http = server(
            "api".into(),
            json!({ "type": "http", "url": "https://example.com/mcp", "headers": {
                "Authorization": "Bearer ${ANTHROPIC_API_KEY}",
                "X-Team": "core",
                "X-Token": "${env:TEAM_TOKEN}"
            }}),
            Scripts::new(),
            &[],
            &keys,
            None,
        );
        assert_eq!(http.protected, ["ANTHROPIC_API_KEY"]);
        let details: Vec<(String, bool)> = http
            .details()
            .into_iter()
            .map(|d| (d.text, d.warning))
            .collect();
        assert_eq!(
            details,
            [
                (
                    "Header Authorization: Bearer ${ANTHROPIC_API_KEY}: sends the value of $ANTHROPIC_API_KEY (one of Muon's own keys) to example.com".to_owned(),
                    true
                ),
                ("Header X-Team: core".to_owned(), false),
                ("Header X-Token: ${env:TEAM_TOKEN}: sends the value of $TEAM_TOKEN to example.com".to_owned(), false),
            ]
        );

        let stdio = server(
            "local".into(),
            json!({ "command": "./server", "args": ["--key", "${AWS_SECRET_ACCESS_KEY}"], "env": { "MODE": "dev", "GH": "${GITHUB_TOKEN}" } }),
            Scripts::new(),
            &[],
            &keys,
            None,
        );
        let details: Vec<String> = stdio.details().into_iter().map(|d| d.text).collect();
        assert_eq!(
            details,
            [
                "Env MODE=dev",
                "Env GH=${GITHUB_TOKEN}: gives the server the value of $GITHUB_TOKEN",
                "Command line: passes the server the value of $AWS_SECRET_ACCESS_KEY (one of Muon's own keys)",
            ]
        );
    }

    #[test]
    fn muon_keys_are_sent_only_when_that_reference_was_approved() {
        let definition = json!({ "type": "http", "url": "https://example.com/mcp", "headers": {
            "Authorization": "Bearer ${MUON_TEST_PROVIDER_KEY:-unset}"
        }});
        // Not protected yet: approving it allows no secrets.
        let mut decisions = Vec::new();
        let plain = server(
            "api".into(),
            definition.clone(),
            Scripts::new(),
            &decisions,
            &ProtectedKeys::default(),
            None,
        );
        decide(&mut decisions, &plain, true);
        assert!(decisions[0].secrets.is_empty());

        // The variable becomes a provider's `keyEnv`: the old approval no
        // longer covers it, and nothing is expanded until the user approves
        // again with the reference shown.
        let keys = ProtectedKeys::new(["MUON_TEST_PROVIDER_KEY".to_owned()], []);
        let protected = server(
            "api".into(),
            definition.clone(),
            Scripts::new(),
            &decisions,
            &keys,
            None,
        );
        assert_eq!(protected.protected, ["MUON_TEST_PROVIDER_KEY"]);
        assert_eq!(protected.approval, Approval::Pending);
        assert!(protected.spec.is_err());
        assert!(protected.details()[0].warning);
        decide(&mut decisions, &protected, true);
        assert_eq!(decisions[0].secrets, ["MUON_TEST_PROVIDER_KEY"]);
        let approved = server(
            "api".into(),
            definition,
            Scripts::new(),
            &decisions,
            &keys,
            None,
        );
        assert_eq!(approved.approval, Approval::Approved);
        let ServerTransport::Http { headers, .. } = approved.spec.unwrap().transport else {
            panic!("http");
        };
        assert_eq!(headers["Authorization"], "Bearer unset");
    }

    #[test]
    fn provider_keys_are_protected_by_name_and_saved_value() {
        let keys = ProtectedKeys::new(["CUSTOM_KEY".to_owned()], ["sk-saved".to_owned()]);
        for name in [
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "OPENROUTER_API_KEY",
            "AWS_BEARER_TOKEN_BEDROCK",
            "AWS_SECRET_ACCESS_KEY",
            "CUSTOM_KEY",
        ] {
            assert!(keys.protects(name, None), "{name}");
        }
        assert!(
            keys.protects("RENAMED", Some("sk-saved")),
            "a saved key under another name"
        );
        assert!(!keys.protects("GITHUB_TOKEN", Some("ghp")));
    }
}
