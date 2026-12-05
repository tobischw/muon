//! Adding a server to a project's `.mcp.json`: the file is created if it's
//! missing and merged otherwise, keeping the other entries, their order and
//! the file's indentation. No other file is touched. The definition holds
//! `${secret:NAME}` references, never secret values, since the file may be
//! committed.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use crate::store::write_atomic;

pub const PROJECT_FILE: &str = ".mcp.json";

/// Permissions for a `.mcp.json` Muon creates; an existing file keeps its own.
const NEW_FILE_MODE: u32 = 0o644;

/// Write `name` into the project's `.mcp.json`. A name it already has is an error.
pub fn add_to_project_file(project: &Path, name: &str, definition: &Value) -> Result<()> {
    let path = project.join(PROJECT_FILE);
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("Can't read {}", path.display())),
    };
    let text = merged(existing.as_deref(), name, definition)?;
    let mode = mode_of(&path).unwrap_or(NEW_FILE_MODE);
    write_atomic(&path, text.as_bytes(), mode)
}

/// The file's new text with `name` added under `mcpServers`.
fn merged(existing: Option<&str>, name: &str, definition: &Value) -> Result<String> {
    let mut root = match existing.filter(|t| !t.trim().is_empty()) {
        Some(text) => serde_json::from_str(text)
            .with_context(|| format!("{PROJECT_FILE} isn't valid JSON; fix it first"))?,
        None => json!({}),
    };
    let Value::Object(fields) = &mut root else {
        bail!("{PROJECT_FILE} isn't a JSON object");
    };
    let Value::Object(servers) = fields.entry("mcpServers").or_insert_with(|| json!({})) else {
        bail!("`mcpServers` in {PROJECT_FILE} isn't an object");
    };
    if servers.contains_key(name) {
        bail!("This project's {PROJECT_FILE} already has a server called “{name}”");
    }
    servers.insert(name.to_owned(), definition.clone());

    let indent = existing.and_then(indent_of).unwrap_or("  ");
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    root.serialize(&mut serde_json::Serializer::with_formatter(&mut out, formatter))?;
    let mut text = String::from_utf8(out)?;
    if existing.is_none_or(|t| t.ends_with('\n')) {
        text.push('\n');
    }
    Ok(text)
}

/// The indentation of the first indented line, e.g. two spaces or a tab.
fn indent_of(text: &str) -> Option<&str> {
    text.lines().find_map(|line| {
        let content = line.trim_start();
        let indent = &line[..line.len() - content.len()];
        (!indent.is_empty() && !content.is_empty()).then_some(indent)
    })
}

#[cfg(unix)]
fn mode_of(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(std::fs::metadata(path).ok()?.permissions().mode() & 0o777)
}

#[cfg(not(unix))]
fn mode_of(_: &Path) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fetch() -> Value {
        json!({ "command": "uvx", "args": ["mcp-server-fetch"] })
    }

    #[test]
    fn a_missing_file_is_created() {
        let text = merged(None, "fetch", &fetch()).unwrap();
        assert_eq!(
            text,
            "{\n  \"mcpServers\": {\n    \"fetch\": {\n      \"command\": \"uvx\",\n      \"args\": [\n        \"mcp-server-fetch\"\n      ]\n    }\n  }\n}\n"
        );
    }

    #[test]
    fn other_entries_order_and_indentation_are_kept() {
        let existing = "{\n    \"$schema\": \"x\",\n    \"mcpServers\": {\n        \"zeta\": { \"url\": \"https://z.dev/mcp\" },\n        \"alpha\": { \"command\": \"a\" }\n    },\n    \"other\": true\n}";
        let text = merged(Some(existing), "fetch", &fetch()).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["$schema", "mcpServers", "other"]);
        let servers: Vec<&String> = value["mcpServers"].as_object().unwrap().keys().collect();
        assert_eq!(servers, ["zeta", "alpha", "fetch"]);
        assert!(text.starts_with("{\n    \"$schema\""), "{text}");
        assert!(!text.ends_with('\n'), "no newline was added");
    }

    #[test]
    fn a_file_without_servers_gets_the_key() {
        let text = merged(Some("{\"other\": 1}\n"), "fetch", &fetch()).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["other"], 1);
        assert_eq!(value["mcpServers"]["fetch"], fetch());
    }

    #[test]
    fn clashes_and_broken_files_are_errors() {
        let existing = json!({ "mcpServers": { "fetch": fetch() } }).to_string();
        let clash = merged(Some(&existing), "fetch", &fetch()).unwrap_err();
        assert!(clash.to_string().contains("already has a server called “fetch”"));
        assert!(merged(Some("{ nope"), "fetch", &fetch()).is_err());
        assert!(merged(Some("[]"), "fetch", &fetch()).is_err());
        let bad = json!({ "mcpServers": [] }).to_string();
        assert!(merged(Some(&bad), "fetch", &fetch()).is_err());
    }

    #[test]
    fn writing_touches_only_the_project_file() {
        let dir = tempfile::tempdir().unwrap();
        add_to_project_file(dir.path(), "fetch", &fetch()).unwrap();
        add_to_project_file(dir.path(), "other", &json!({ "url": "https://o.dev/mcp" })).unwrap();
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [PROJECT_FILE]);
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(PROJECT_FILE)).unwrap())
                .unwrap();
        assert_eq!(value["mcpServers"].as_object().unwrap().len(), 2);
    }
}
