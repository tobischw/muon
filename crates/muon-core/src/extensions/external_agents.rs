//! External agents: agents outside Muon that the user can @-mention into a
//! thread (docs/external-agents.md). Declared by extensions under
//! `contributes.externalAgents`, or by the user in `~/.muon/agents/<id>.json`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};

use super::subst::Vars;
use crate::protocol::{AgentContact, FileAccess, ShareMode};

/// How long one reply may take, unless the declaration says otherwise.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(1800);
/// An icon file larger than this is skipped (it's embedded as a `data:` URL).
const MAX_ICON_BYTES: usize = 64 * 1024;

/// One external agent as written in a manifest or an `~/.muon/agents` file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExternalAgentDecl {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// `#rgb` or `#rrggbb`: how its mentions and name are marked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub protocol: String,
    /// The JSON-RPC endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_card_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<ExternalAuth>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<ShareMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<FilesDecl>,
    /// May the thread's agent ask it on its own (docs/external-agents.md §9).
    /// The user's choice in a project wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_initiated: Option<AgentContact>,
}

/// The file access an agent declares as its default (docs/external-agents.md
/// §8). The user's choices in a project always win.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FilesDecl {
    #[serde(default)]
    pub access: FileAccess,
    /// With `allowReads`: worktree globs sent without asking, e.g. `src/**`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow: Vec<String>,
}

/// Static credentials sent with every request to the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum ExternalAuth {
    None,
    /// `Authorization: Bearer <token>`. Without a token, the one saved in
    /// `config.json` under `apiKeys["agent:<participant id>"]`.
    Bearer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    /// `Authorization: Bearer $<var>`, read when the request is made.
    Env {
        var: String,
    },
    Header {
        name: String,
        value: String,
    },
    /// An API key where the agent's card puts it (`apiKeySecurityScheme`).
    /// Without a value, the one saved in Settings, as with `bearer`.
    ApiKey {
        location: ApiKeyLocation,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    /// HTTP Basic, as `user:password`. Without it, the one saved in Settings.
    Basic {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        credentials: Option<String>,
    },
}

/// Where an API key goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApiKeyLocation {
    Header,
    Query,
    Cookie,
}

/// A usable external agent: validated, variables substituted, icon resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalAgentSpec {
    /// The participant id: `<extensionId>/<id>`, or the bare id for a user file.
    pub id: String,
    pub name: String,
    /// `lucide:<name>` or a `data:` URL.
    pub icon: Option<String>,
    /// `#rrggbb` or `#rgb`, as declared.
    pub color: Option<String>,
    pub description: String,
    pub url: Option<String>,
    pub card_url: Option<String>,
    pub auth: ExternalAuth,
    pub share: ShareMode,
    pub timeout: Duration,
    pub extension_id: Option<String>,
    pub files: FilesDecl,
    /// Its declared `agentInitiated`.
    pub agent_initiated: AgentContact,
    /// The `~/.muon/agents` file it was read from; `None` for an extension's.
    pub file: Option<PathBuf>,
}

impl ExternalAgentSpec {
    /// Where its messages go, for consent and the participant list: the host.
    pub fn source(&self) -> String {
        host(
            self.url
                .as_deref()
                .or(self.card_url.as_deref())
                .unwrap_or_default(),
        )
    }

    /// The `id` part of the participant id, also accepted in mentions.
    pub fn short_id(&self) -> &str {
        self.id.rsplit_once('/').map_or(&self.id, |(_, id)| id)
    }

    /// Where a `bearer` token without a value is saved in `config.json`.
    pub fn token_key(&self) -> String {
        format!("agent:{}", self.id)
    }
}

/// The agents an extension declares. Invalid entries are skipped, with a
/// problem naming the field.
pub fn from_manifest(
    extension_id: &str,
    decls: &[ExternalAgentDecl],
    vars: &Vars,
    dir: &Path,
    problems: &mut Vec<(String, String)>,
) -> Vec<ExternalAgentSpec> {
    decls
        .iter()
        .enumerate()
        .filter_map(|(i, decl)| {
            let mut decl = decl.clone();
            substitute(&mut decl, vars);
            match spec(&decl, Some(extension_id), Some(dir)) {
                Ok(spec) => Some(spec),
                Err(problem) => {
                    let message = format!("contributes.externalAgents[{i}]: {problem}");
                    problems.push((extension_id.to_owned(), message));
                    None
                }
            }
        })
        .collect()
}

/// Every agent in `dir` (`~/.muon/agents/*.json`), by file name. Files that
/// don't parse are skipped with a warning in the log.
pub fn from_folder(dir: &Path) -> Vec<ExternalAgentSpec> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    let vars_settings = serde_json::Map::new();
    let vars = Vars {
        settings: &vars_settings,
        extension_path: dir,
    };
    paths
        .iter()
        .filter_map(|path| {
            let parsed = std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| {
                    serde_json::from_str::<ExternalAgentDecl>(&text).map_err(|e| e.to_string())
                })
                .and_then(|mut decl| {
                    substitute(&mut decl, &vars);
                    spec(&decl, None, None)
                })
                .map(|spec| ExternalAgentSpec {
                    file: Some(path.clone()),
                    ..spec
                });
            parsed
                .inspect_err(|e| tracing::warn!("skipped external agent {}: {e}", path.display()))
                .ok()
        })
        .collect()
}

/// Whether a user file's declaration is valid, as `from_folder` would read it.
pub fn check(decl: &ExternalAgentDecl) -> Result<(), String> {
    spec(decl, None, None).map(|_| ())
}

fn substitute(decl: &mut ExternalAgentDecl, vars: &Vars) {
    for field in [&mut decl.url, &mut decl.agent_card_url] {
        if let Some(value) = field.as_mut() {
            *value = vars.apply(value);
        }
    }
    match &mut decl.auth {
        Some(ExternalAuth::Bearer { token: Some(token) }) => *token = vars.apply(token),
        Some(ExternalAuth::Header { value, .. })
        | Some(ExternalAuth::ApiKey {
            value: Some(value), ..
        })
        | Some(ExternalAuth::Basic {
            credentials: Some(value),
        }) => *value = vars.apply(value),
        _ => {}
    }
}

/// `dir` is the extension's folder, where icon files are read from; user
/// files (`None`) may only use `lucide:` icons.
fn spec(
    decl: &ExternalAgentDecl,
    extension_id: Option<&str>,
    dir: Option<&Path>,
) -> Result<ExternalAgentSpec, String> {
    if decl.protocol != "a2a" {
        return Err(format!(
            "protocol \"{}\" isn't supported; use \"a2a\"",
            decl.protocol
        ));
    }
    if decl.id.is_empty()
        || !decl
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("id must be lowercase letters, digits and dashes".into());
    }
    if decl.name.trim().is_empty() || decl.name.starts_with('@') {
        return Err("name must be a plain name, like \"River\"".into());
    }
    let url = decl.url.clone().filter(|u| !u.is_empty());
    let card_url = decl.agent_card_url.clone().filter(|u| !u.is_empty());
    if url.is_none() && card_url.is_none() {
        return Err("needs url or agentCardUrl".into());
    }
    for u in url.iter().chain(&card_url) {
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            return Err(format!("\"{u}\" isn't an http(s) URL"));
        }
    }
    let files = decl.files.clone().unwrap_or_default();
    if let Some(bad) = files
        .allow
        .iter()
        .find(|g| crate::permissions::check_file_glob(g).is_err())
    {
        return Err(format!("files.allow: \"{bad}\" isn't a valid glob"));
    }
    let icon = match (decl.icon.as_deref(), dir) {
        (None, _) => None,
        (Some(icon), _) if icon.starts_with("lucide:") => Some(icon.to_owned()),
        (Some(icon), Some(dir)) => Some(icon_data_url(dir, icon)?),
        (Some(_), None) => return Err("icon must be lucide:<name> here".into()),
    };
    if let Some(color) = decl.color.as_deref().filter(|c| !is_hex_color(c)) {
        return Err(format!("color \"{color}\" isn't #rgb or #rrggbb"));
    }
    Ok(ExternalAgentSpec {
        id: match extension_id {
            Some(ext) => format!("{ext}/{}", decl.id),
            None => decl.id.clone(),
        },
        name: decl.name.trim().to_owned(),
        icon,
        color: decl.color.clone(),
        description: decl.description.clone().unwrap_or_default(),
        url,
        card_url,
        auth: decl.auth.clone().unwrap_or(ExternalAuth::None),
        share: decl.share.unwrap_or_default(),
        timeout: decl
            .timeout_seconds
            .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
            .min(MAX_TIMEOUT),
        extension_id: extension_id.map(str::to_owned),
        files,
        agent_initiated: decl.agent_initiated.unwrap_or_default(),
        file: None,
    })
}

fn is_hex_color(color: &str) -> bool {
    color
        .strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

fn icon_data_url(dir: &Path, icon: &str) -> Result<String, String> {
    let mime = match Path::new(icon).extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        _ => return Err("icon must be lucide:<name>, or an .svg or .png file".into()),
    };
    let path = dir.join(icon);
    if !path.starts_with(dir) || icon.contains("..") {
        return Err("icon must be inside the extension".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("can't read icon {icon}: {e}"))?;
    if bytes.len() > MAX_ICON_BYTES {
        return Err(format!(
            "icon {icon} is larger than {} KB",
            MAX_ICON_BYTES / 1024
        ));
    }
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{data}"))
}

pub(crate) fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or(rest)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(json: serde_json::Value) -> ExternalAgentDecl {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn resolves_ids_variables_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = serde_json::Map::new();
        settings.insert("river.host".into(), "river.example.com".into());
        let vars = Vars {
            settings: &settings,
            extension_path: dir.path(),
        };
        let decls = vec![
            decl(serde_json::json!({
                "id": "river", "name": "River", "protocol": "a2a", "icon": "lucide:waves",
                "url": "https://${setting:river.host}/a2a",
                "auth": { "type": "env", "var": "RIVER_TOKEN" }, "share": "sinceLastMention"
            })),
            decl(
                serde_json::json!({ "id": "Bad Id", "name": "X", "protocol": "a2a", "url": "https://x" }),
            ),
            decl(serde_json::json!({ "id": "nourl", "name": "X", "protocol": "a2a" })),
            decl(
                serde_json::json!({ "id": "mcp", "name": "X", "protocol": "mcp", "url": "https://x" }),
            ),
            decl(
                serde_json::json!({ "id": "red", "name": "X", "protocol": "a2a", "url": "https://x", "color": "red" }),
            ),
            decl(
                serde_json::json!({ "id": "teal", "name": "Teal", "protocol": "a2a", "url": "https://x", "color": "#0aB" }),
            ),
        ];
        let mut problems = Vec::new();
        let specs = from_manifest("acme.agents", &decls, &vars, dir.path(), &mut problems);
        assert_eq!(specs.len(), 2);
        let river = &specs[0];
        assert_eq!(river.color, None);
        assert_eq!(specs[1].color.as_deref(), Some("#0aB"));
        assert_eq!(river.id, "acme.agents/river");
        assert_eq!(river.short_id(), "river");
        assert_eq!(river.url.as_deref(), Some("https://river.example.com/a2a"));
        assert_eq!(river.source(), "river.example.com");
        assert_eq!(river.share, ShareMode::SinceLastMention);
        assert_eq!(river.timeout, DEFAULT_TIMEOUT);
        assert_eq!(river.token_key(), "agent:acme.agents/river");
        assert_eq!(problems.len(), 4);
        assert!(
            problems[3]
                .1
                .ends_with("color \"red\" isn't #rgb or #rrggbb")
        );
        assert!(
            problems[0]
                .1
                .starts_with("contributes.externalAgents[1]: id")
        );
    }

    #[test]
    fn embeds_icon_files_and_reads_user_folders() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.png"), [137, 80, 78, 71]).unwrap();
        let settings = serde_json::Map::new();
        let vars = Vars {
            settings: &settings,
            extension_path: dir.path(),
        };
        let with_icon = decl(serde_json::json!({
            "id": "a", "name": "A", "protocol": "a2a", "icon": "a.png", "agentCardUrl": "http://localhost:1/card"
        }));
        let specs = from_manifest("x.y", &[with_icon], &vars, dir.path(), &mut Vec::new());
        assert!(
            specs[0]
                .icon
                .as_deref()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );

        let agents = dir.path().join("agents");
        std::fs::create_dir(&agents).unwrap();
        std::fs::write(
            agents.join("river.json"),
            r#"{ "id": "river", "name": "River", "protocol": "a2a", "url": "https://river.example.com/a2a" }"#,
        )
        .unwrap();
        std::fs::write(agents.join("broken.json"), "{").unwrap();
        let specs = from_folder(&agents);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, "river");
        assert_eq!(specs[0].extension_id, None);
        assert_eq!(specs[0].file, Some(agents.join("river.json")));
    }
}
