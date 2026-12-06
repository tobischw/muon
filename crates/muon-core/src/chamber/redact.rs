//! What never leaves a shared host for anyone but its owner (protocol §4.4).
//!
//! - **Secret values.** The host knows its own secrets (provider keys, MCP
//!   secrets, anything in `config.json`, key-like environment variables),
//!   so every outgoing message is scanned for each, and for common key
//!   formats, and they become `[redacted]`. This catches an agent that
//!   printed a key in a tool result. The log keeps the original.
//! - **Secret files.** Reading one (`.env`, keys, `.npmrc`, …) is refused
//!   below admin, and code search skips them.
//! - **The host's paths.** Project and worktree paths are shown relative to
//!   the project. That's cosmetic, not a boundary.
//!
//! The session loop applies it to every stream item and answer; WP4 calls
//! [`Redactor::value`] for remote turns' context and tool results.

use std::borrow::Cow;
use std::sync::LazyLock;

use anyhow::Result;
use regex::Regex;
use serde_json::Value;

use crate::chamber::{ChamberError, ErrorCode};
use crate::engine::Engine;
use crate::runners::Command;

/// What a secret becomes.
pub const REDACTED: &str = "[redacted]";

/// Shorter values are too likely to be ordinary words or numbers.
const SHORTEST_SECRET: usize = 8;

/// Common key formats, for secrets the host doesn't hold itself: an agent
/// may print one it found in the project.
static KEY_FORMATS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // OpenAI, Anthropic and others: `sk-…`, `sk-ant-…`.
        r"\bsk-[A-Za-z0-9_\-]{16,}",
        // GitHub tokens.
        r"\bgh[pousr]_[A-Za-z0-9]{20,}",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}",
        // Slack tokens.
        r"\bxox[abposr]-[A-Za-z0-9\-]{10,}",
        // AWS access key ids, and secret keys where they're named.
        r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"(?i)aws_secret_access_key\s*[=:]\s*[A-Za-z0-9/+=]{20,}",
        // Google API keys.
        r"\bAIza[0-9A-Za-z_\-]{35}",
        // PEM private keys, whole.
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----",
        // Bearer tokens in headers or curl lines.
        r"\bBearer\s+[A-Za-z0-9._~+/=\-]{8,}",
    ]
    .iter()
    .map(|pattern| Regex::new(pattern).expect("a valid key pattern"))
    .collect()
});

/// Environment variables whose values are secrets.
static SECRET_VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(KEY|TOKEN|SECRET|PASSWORD|CREDENTIALS?)$").expect("a valid pattern")
});

/// Rewrites what leaves the host for a member.
#[derive(Debug, Default, Clone)]
pub struct Redactor {
    /// The host's own secret values, longest first, so a secret that
    /// contains another is replaced whole.
    secrets: Vec<String>,
    /// Absolute paths on the host and what members see instead, longest first.
    paths: Vec<(String, String)>,
}

impl Redactor {
    /// Redact `secrets`, and show each `(path, shown)` as `shown`.
    pub fn new(
        secrets: impl IntoIterator<Item = String>,
        paths: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        let mut secrets: Vec<String> = secrets
            .into_iter()
            .filter(|s| s.len() >= SHORTEST_SECRET)
            .collect();
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        secrets.dedup();
        let mut paths: Vec<(String, String)> = paths
            .into_iter()
            .filter(|(path, _)| path.len() > 1)
            .collect();
        paths.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
        Self { secrets, paths }
    }

    /// For `engine`'s host: every string in its `config.json`, key-like
    /// environment variables, and its projects' and worktrees' paths.
    pub fn for_engine(engine: &Engine) -> Self {
        let store = engine.store();
        let mut secrets = Vec::new();
        if let Ok(config) = serde_json::to_value(store.config()) {
            strings(&config, &mut secrets);
        }
        secrets.extend(
            std::env::vars()
                .filter(|(name, _)| SECRET_VARIABLE.is_match(name))
                .map(|(_, value)| value),
        );
        let mut paths: Vec<(String, String)> = store
            .projects()
            .into_iter()
            .map(|p| (p.path, p.name))
            .collect();
        // Worktrees are `<root>/worktrees/<project>/<thread>`: show the last two.
        let worktrees = store.worktrees_dir();
        paths.push((format!("{}/", worktrees.display()), String::new()));
        if let Some(home) = dirs::home_dir() {
            paths.push((home.display().to_string(), "~".into()));
        }
        Self::new(secrets, paths)
    }

    /// `text`, with secrets replaced and the host's paths shortened.
    pub fn text<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let mut out = Cow::Borrowed(text);
        for secret in &self.secrets {
            if out.contains(secret.as_str()) {
                out = Cow::Owned(out.replace(secret.as_str(), REDACTED));
            }
        }
        for format in KEY_FORMATS.iter() {
            if format.is_match(&out) {
                out = Cow::Owned(format.replace_all(&out, REDACTED).into_owned());
            }
        }
        for (path, shown) in &self.paths {
            if out.contains(path.as_str()) {
                out = Cow::Owned(out.replace(path.as_str(), shown));
            }
        }
        out
    }

    /// Redact every string in `value`, keys of objects included.
    pub fn value(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                if let Cow::Owned(redacted) = self.text(text) {
                    *text = redacted;
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.value(item)),
            Value::Object(map) => {
                let renamed: Vec<String> = map
                    .keys()
                    .filter(|key| matches!(self.text(key), Cow::Owned(_)))
                    .cloned()
                    .collect();
                for key in renamed {
                    if let Some(item) = map.remove(&key) {
                        map.insert(self.text(&key).into_owned(), item);
                    }
                }
                map.values_mut().for_each(|item| self.value(item));
            }
            _ => {}
        }
    }
}

/// Every string in `value`.
fn strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Value::Object(map) => map.values().for_each(|item| strings(item, out)),
        _ => {}
    }
}

/// Whether `path` looks like a file of secrets (protocol §4.4).
pub fn is_secret_file(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase();
    name.starts_with(".env")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name == ".npmrc"
        || name == ".netrc"
}

/// Refuse a command that would show a secret file's contents to someone
/// below admin.
pub fn refuse_secret_file(command: &Command) -> Result<()> {
    let path = match command {
        Command::ReadFile { path, .. }
        | Command::ReadAsset { path, .. }
        | Command::FileVersions { path, .. }
        | Command::TurnFileVersions { path, .. } => path,
        _ => return Ok(()),
    };
    if is_secret_file(path) {
        return Err(ChamberError::new(
            ErrorCode::Forbidden,
            "Files that look like secrets can only be opened by admins.",
        )
        .into());
    }
    Ok(())
}

/// Drop secret files from a code search's hits.
pub fn skip_secret_files(command: &Command, value: &mut Value) {
    if let (Command::SearchCode { .. }, Value::Array(hits)) = (command, value) {
        hits.retain(|hit| {
            !hit.get("path")
                .and_then(Value::as_str)
                .is_some_and(is_secret_file)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn redactor() -> Redactor {
        Redactor::new(
            ["hunter2-provider-key".to_owned(), "short".to_owned()],
            [
                ("/Users/tobi/shop".to_owned(), "shop-app".to_owned()),
                ("/Users/tobi".to_owned(), "~".to_owned()),
            ],
        )
    }

    #[test]
    fn the_hosts_secrets_and_common_key_formats_are_redacted() {
        let r = redactor();
        assert_eq!(r.text("key=hunter2-provider-key."), "key=[redacted].");
        assert_eq!(
            r.text("export OPENAI_API_KEY=sk-proj-abcdefghijklmnop1234"),
            "export OPENAI_API_KEY=[redacted]"
        );
        assert_eq!(
            r.text("curl -H 'Authorization: Bearer abc.def.ghi123'"),
            "curl -H 'Authorization: [redacted]'"
        );
        assert_eq!(
            r.text("token ghp_abcdefghijklmnopqrstuvwx"),
            "token [redacted]"
        );
        let pem = "a\n-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\nBBBB\n-----END OPENSSH PRIVATE KEY-----\nb";
        assert_eq!(r.text(pem), "a\n[redacted]\nb");
        // Too short to be told from ordinary text.
        assert_eq!(r.text("a short word"), "a short word");
        assert!(matches!(r.text("nothing here"), Cow::Borrowed(_)));
    }

    #[test]
    fn paths_are_shown_relative_to_the_project() {
        let r = redactor();
        assert_eq!(r.text("/Users/tobi/shop/src/a.rs"), "shop-app/src/a.rs");
        assert_eq!(r.text("/Users/tobi/other"), "~/other");
    }

    #[test]
    fn every_string_in_a_message_is_redacted() {
        let mut message = json!({
            "t": "event",
            "envelope": { "event": { "output": ["ok", "hunter2-provider-key"] } },
            "hunter2-provider-key": 1
        });
        redactor().value(&mut message);
        let text = message.to_string();
        assert!(!text.contains("hunter2"), "{text}");
        assert_eq!(message["envelope"]["event"]["output"][1], REDACTED);
    }

    #[test]
    fn secret_files_are_recognised_by_name() {
        for path in [
            ".env",
            "app/.env.local",
            "certs/server.PEM",
            "deploy.key",
            "/home/x/.ssh/id_rsa.pub",
            "id_ed25519",
            ".npmrc",
            ".netrc",
        ] {
            assert!(is_secret_file(path), "{path}");
        }
        for path in ["src/env.rs", "README.md", "keys.ts", "environment.md"] {
            assert!(!is_secret_file(path), "{path}");
        }
    }

    #[test]
    fn reading_a_secret_file_is_refused_and_search_skips_them() {
        let read = Command::ReadFile {
            agent_id: "t".into(),
            path: ".env".into(),
        };
        assert!(refuse_secret_file(&read).is_err());
        let search = Command::SearchCode {
            agent_id: "t".into(),
            query: "KEY".into(),
            options: crate::protocol::SearchOptions {
                regex: false,
                case_sensitive: false,
            },
        };
        let mut hits = json!([
            { "path": ".env", "line": 1, "text": "KEY=1" },
            { "path": "src/a.rs", "line": 2, "text": "KEY" }
        ]);
        skip_secret_files(&search, &mut hits);
        assert_eq!(hits.as_array().unwrap().len(), 1);
    }
}
