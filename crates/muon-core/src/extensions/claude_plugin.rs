//! Claude Code plugin folders, converted to Muon extensions on install
//! (Answer 6): `skills/` become skills, `commands/*.md` prompt commands,
//! `hooks/hooks.json` command hooks and `.mcp.json` MCP servers. Agents and
//! anything else Muon has no counterpart for are left out.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use serde_json::Value;

use super::manifest::{
    CommandDecl, Contributes, Engines, FILE_NAME, HookCommandDecl, HookGroupDecl, Manifest,
    McpServerDecl, Publisher,
};
use crate::protocol::HookEvent;
use crate::skills;

const PLUGIN_FILE: &str = ".claude-plugin/plugin.json";
/// Claude Code's variable for the plugin folder, in both shell spellings.
/// MCP server fields are data, so it becomes `${extensionPath}` there.
const PLUGIN_ROOT_VARIABLES: [&str; 2] = ["${CLAUDE_PLUGIN_ROOT}", "$CLAUDE_PLUGIN_ROOT"];

pub fn is_plugin(folder: &Path) -> bool {
    folder.join(PLUGIN_FILE).is_file()
}

/// Write a `muon-extension.json` for the plugin in `root`.
pub fn convert(root: &Path) -> Result<()> {
    let manifest = manifest_for(root)?;
    let mut text = serde_json::to_string_pretty(&manifest)?;
    text.push('\n');
    fs::write(root.join(FILE_NAME), text).context("Cannot write the converted manifest")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plugin {
    name: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    author: Option<Author>,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    repository: Option<Value>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
}

#[derive(Deserialize)]
struct Author {
    name: String,
}

/// The Muon manifest equivalent to the plugin in `root`.
pub fn manifest_for(root: &Path) -> Result<Manifest> {
    let text = fs::read_to_string(root.join(PLUGIN_FILE))
        .context("Cannot read the plugin's plugin.json")?;
    let plugin: Plugin = serde_json::from_str(&text).map_err(|e| anyhow!("{PLUGIN_FILE}: {e}"))?;
    let name = slug(&plugin.name, 64);
    if name.is_empty() {
        return Err(anyhow!(
            "{PLUGIN_FILE}: the name \"{}\" has no letters or digits",
            plugin.name
        ));
    }
    let publisher = plugin
        .author
        .as_ref()
        .map(|a| slug(&a.name, 39))
        .filter(|s| !s.is_empty() && s != "muon")
        .unwrap_or_else(|| "local".into());
    let version = plugin
        .version
        .filter(|v| semver::Version::parse(v).is_ok_and(|v| v.build.is_empty()))
        .unwrap_or_else(|| "0.0.0".into());
    let contributes = Contributes {
        skills: skill_paths(root),
        commands: commands(root)?,
        hooks: hooks(root)?,
        mcp_servers: mcp_servers(root)?,
        ..Contributes::default()
    };
    let https = |url: Option<String>| url.filter(|u| u.starts_with("https://"));
    let repository = match plugin.repository {
        Some(Value::String(url)) => Some(url),
        Some(Value::Object(map)) => map.get("url").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    };
    Ok(Manifest {
        schema: None,
        manifest_version: 1,
        id: format!("{publisher}.{name}"),
        version,
        engines: Engines { muon: "*".into() },
        display_name: truncate(&plugin.name, 40),
        description: truncate(
            plugin
                .description
                .as_deref()
                .filter(|d| !d.trim().is_empty())
                .unwrap_or("A Claude Code plugin."),
            200,
        ),
        icon: None,
        categories: categories(&contributes),
        keywords: plugin
            .keywords
            .iter()
            .map(|k| slug(k, 32))
            .filter(|k| !k.is_empty())
            .take(10)
            .collect(),
        publisher: plugin.author.map(|a| Publisher {
            display_name: a.name,
            url: None,
        }),
        license: plugin.license,
        repository: https(repository),
        homepage: https(plugin.homepage),
        readme: None,
        changelog: None,
        main: None,
        activation: None,
        styles: None,
        permissions: Vec::new(),
        supersedes: Vec::new(),
        contributes,
    })
}

/// `skills/<name>/` folders whose SKILL.md names and describes the skill.
fn skill_paths(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join("skills")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let text = fs::read_to_string(e.path().join("SKILL.md")).unwrap_or_default();
            let front = skills::parse_skill_md(&text);
            front.name.is_some() && front.description.is_some()
        })
        .map(|e| format!("skills/{}", e.file_name().to_string_lossy()))
        .collect();
    names.sort();
    names
}

/// `commands/<name>.md` as prompt commands that fill the composer, since
/// Claude Code's commands often expect arguments after them.
fn commands(root: &Path) -> Result<Vec<CommandDecl>> {
    let Ok(entries) = fs::read_dir(root.join("commands")) else {
        return Ok(Vec::new());
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    paths.sort();
    let mut commands: Vec<CommandDecl> = Vec::new();
    for path in paths {
        let stem = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let id = camel_id(&stem);
        let body = skills::parse_skill_md(&fs::read_to_string(&path)?).body;
        if id.is_empty() || body.is_empty() || commands.iter().any(|c| c.id == id) {
            continue;
        }
        commands.push(CommandDecl {
            id,
            title: humanize(&stem),
            category: None,
            icon: None,
            shell: None,
            prompt: Some(body),
            panel: None,
            code: None,
            cwd: None,
            confirm: None,
            send: Some(false),
        });
    }
    Ok(commands)
}

#[derive(Deserialize)]
struct HooksFile {
    hooks: BTreeMap<String, Vec<RawHookGroup>>,
}

#[derive(Deserialize)]
struct RawHookGroup {
    #[serde(default)]
    matcher: Option<String>,
    hooks: Vec<RawHook>,
}

#[derive(Deserialize)]
struct RawHook {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    timeout: Option<u64>,
}

/// `hooks/hooks.json`, with tool names in matchers mapped to Muon's. Events
/// and hook types Muon doesn't have are left out.
fn hooks(root: &Path) -> Result<BTreeMap<HookEvent, Vec<HookGroupDecl>>> {
    let path = root.join("hooks/hooks.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(BTreeMap::new());
    };
    let file: HooksFile =
        serde_json::from_str(&text).map_err(|e| anyhow!("hooks/hooks.json: {e}"))?;
    let mut hooks = BTreeMap::new();
    for (event, groups) in file.hooks {
        let Ok(event) = serde_json::from_value::<HookEvent>(Value::String(event)) else {
            continue;
        };
        let groups: Vec<HookGroupDecl> = groups
            .into_iter()
            .filter_map(|group| {
                let commands: Vec<HookCommandDecl> = group
                    .hooks
                    .into_iter()
                    .filter(|h| h.kind == "command")
                    .filter_map(|h| {
                        // Kept as written: command hooks get `CLAUDE_PLUGIN_ROOT`
                        // in their environment, and shell text is never substituted.
                        Some(HookCommandDecl {
                            kind: h.kind,
                            command: h.command?,
                            timeout: h.timeout.map(|t| t.clamp(1, 600)),
                            fail_closed: Default::default(),
                        })
                    })
                    .collect();
                (!commands.is_empty()).then(|| HookGroupDecl {
                    matcher: group.matcher.as_deref().and_then(muon_matcher),
                    hooks: commands,
                })
            })
            .collect();
        if !groups.is_empty() {
            hooks.insert(event, groups);
        }
    }
    Ok(hooks)
}

/// A Claude Code matcher (`Edit|Write`, `Bash`, `*`) over Muon's tool names.
pub fn muon_matcher(matcher: &str) -> Option<String> {
    let matcher = matcher.trim();
    if matcher.is_empty() || matcher == "*" {
        return None;
    }
    let mut names: Vec<&str> = Vec::new();
    for name in matcher.split('|') {
        let mapped = match name.trim() {
            "Bash" => "bash",
            "Read" => "read_file",
            "Write" => "write_file",
            "Edit" | "MultiEdit" => "edit_file",
            "Glob" => "glob",
            "Grep" => "grep",
            other => other,
        };
        if !names.contains(&mapped) {
            names.push(mapped);
        }
    }
    Some(names.join("|"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct McpFile {
    mcp_servers: BTreeMap<String, RawServer>,
}

#[derive(Deserialize)]
struct RawServer {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

/// `.mcp.json`. Muon speaks stdio and streamable HTTP, so SSE servers are left out.
fn mcp_servers(root: &Path) -> Result<BTreeMap<String, McpServerDecl>> {
    let Ok(text) = fs::read_to_string(root.join(".mcp.json")) else {
        return Ok(BTreeMap::new());
    };
    let file: McpFile = serde_json::from_str(&text).map_err(|e| anyhow!(".mcp.json: {e}"))?;
    let map = |values: BTreeMap<String, String>| {
        values
            .into_iter()
            .map(|(k, v)| (k, plugin_root(&v)))
            .collect()
    };
    Ok(file
        .mcp_servers
        .into_iter()
        .filter_map(|(name, server)| {
            let decl = match server.kind.as_deref() {
                Some("http") => McpServerDecl {
                    kind: Some("http".into()),
                    url: server.url.as_deref().map(plugin_root),
                    headers: map(server.headers),
                    ..McpServerDecl::default()
                },
                None | Some("stdio") => McpServerDecl {
                    command: server.command.as_deref().map(plugin_root),
                    args: server.args.iter().map(|a| plugin_root(a)).collect(),
                    env: map(server.env),
                    ..McpServerDecl::default()
                },
                Some(_) => return None,
            };
            Some((name, decl))
        })
        .collect())
}

fn plugin_root(text: &str) -> String {
    PLUGIN_ROOT_VARIABLES
        .iter()
        .fold(text.to_owned(), |text, variable| {
            text.replace(variable, "${extensionPath}")
        })
}

fn categories(c: &Contributes) -> Vec<String> {
    let found = [
        (!c.skills.is_empty(), "skills"),
        (!c.commands.is_empty(), "commands"),
        (!c.hooks.is_empty(), "hooks"),
        (!c.mcp_servers.is_empty(), "tools"),
    ];
    let mut categories: Vec<String> = found
        .iter()
        .filter(|(present, _)| *present)
        .map(|(_, name)| (*name).to_owned())
        .take(3)
        .collect();
    if categories.is_empty() {
        categories.push("other".into());
    }
    categories
}

/// Lowercase letters, digits and single dashes, at most `max` long.
fn slug(text: &str, max: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(max);
    out.trim_matches('-').to_owned()
}

/// `review-pr` → `reviewPr`, a valid command id.
fn camel_id(stem: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for c in stem.chars() {
        if !c.is_ascii_alphanumeric() {
            upper = !out.is_empty();
        } else if out.is_empty() && c.is_ascii_digit() {
            continue;
        } else if upper {
            out.push(c.to_ascii_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// `review-pr` → `Review pr`.
fn humanize(stem: &str) -> String {
    let words = stem.replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn truncate(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_claude_code_tool_names() {
        assert_eq!(
            muon_matcher("Edit|Write|MultiEdit").as_deref(),
            Some("edit_file|write_file")
        );
        assert_eq!(muon_matcher("Bash").as_deref(), Some("bash"));
        assert_eq!(muon_matcher("*"), None);
        assert_eq!(
            muon_matcher("mcp__github__.*").as_deref(),
            Some("mcp__github__.*")
        );
        assert_eq!(camel_id("review-pr"), "reviewPr");
        assert_eq!(slug("Jane Doe & Co.", 39), "jane-doe-co");
    }
}
