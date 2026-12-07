//! Secrets MCP servers use, such as an API token. They're saved only in
//! `config.json`, never in a `.mcp.json` (which may be committed) or a
//! manifest, and a server's env and header values name them as
//! `${secret:NAME}`.
//!
//! Each value belongs to one server: it's saved under that server's owner,
//! `user.mcp/<server>` for a server every project gets or
//! `<project id>/<server>` for one in a project's `.mcp.json`, and only that
//! server's references resolve to it. Another project's file, or another
//! extension, naming the same secret gets nothing.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

/// The id of `user.mcp`, the extension Muon writes for the MCP servers
/// the user adds for all projects.
pub const USER_MCP: &str = "user.mcp";

/// Every saved value, by owner and then by name (`Config::mcp_secrets`).
pub type SecretStore = BTreeMap<String, BTreeMap<String, String>>;

static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\{secret:([A-Za-z0-9_.-]+)\}").expect("a valid pattern")
});

/// The owner of the secrets of `server` in `user.mcp`.
pub fn all_projects_owner(server: &str) -> String {
    format!("{USER_MCP}/{server}")
}

/// The owner of the secrets of `server` in a project's `.mcp.json`.
pub fn project_owner(project_id: &str, server: &str) -> String {
    format!("{project_id}/{server}")
}

/// The secrets `text` names, once each, in order.
pub fn names(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for caps in REFERENCE.captures_iter(text) {
        let name = &caps[1];
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Every secret a server definition names, once each.
pub fn in_definition(definition: &Value) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for text in strings(definition) {
        for name in names(text) {
            if !all.contains(&name) {
                all.push(name);
            }
        }
    }
    all
}

/// Secrets may only be env and header values: a command line or URL is
/// shown wherever the server is listed, so a secret there would be too.
pub fn check_placement(definition: &Value) -> Result<(), String> {
    let Value::Object(fields) = definition else {
        return Ok(());
    };
    for (key, value) in fields {
        if matches!(key.as_str(), "env" | "headers") {
            continue;
        }
        if strings(value).any(|text| !names(text).is_empty()) {
            return Err(format!(
                "`{key}` names a secret. Secrets go only in env or header values."
            ));
        }
    }
    Ok(())
}

/// `text` with each `${secret:NAME}` replaced by its value in `values`, the
/// secrets of the server `text` belongs to.
pub fn resolve(text: &str, values: Option<&BTreeMap<String, String>>) -> Result<String, String> {
    let mut missing = None;
    let resolved = REFERENCE.replace_all(text, |caps: &Captures| {
        match values.and_then(|v| v.get(&caps[1])) {
            Some(value) => value.clone(),
            None => {
                missing.get_or_insert_with(|| caps[1].to_owned());
                String::new()
            }
        }
    });
    match missing {
        Some(name) => Err(format!(
            "It needs the secret {name}, which isn't saved in Muon on this computer."
        )),
        None => Ok(resolved.into_owned()),
    }
}

fn strings(value: &Value) -> Box<dyn Iterator<Item = &str> + '_> {
    match value {
        Value::String(text) => Box::new(std::iter::once(text.as_str())),
        Value::Array(items) => Box::new(items.iter().flat_map(strings)),
        Value::Object(map) => Box::new(map.values().flat_map(strings)),
        _ => Box::new(std::iter::empty()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn references_resolve_only_from_their_own_server() {
        let linear = BTreeMap::from([("TOKEN".to_owned(), "lin_123".to_owned())]);
        assert_eq!(
            resolve("Bearer ${secret:TOKEN}", Some(&linear)).unwrap(),
            "Bearer lin_123"
        );
        assert_eq!(resolve("plain ${env:X}", None).unwrap(), "plain ${env:X}");
        let error = resolve("${secret:TOKEN}", None).unwrap_err();
        assert!(error.contains("TOKEN"), "{error}");
        assert_eq!(names("${secret:A}-${secret:B}-${secret:A}"), ["A", "B"]);
    }

    #[test]
    fn secrets_go_only_in_env_and_header_values() {
        let http = json!({ "url": "https://x.dev/mcp", "headers": { "Authorization": "Bearer ${secret:T}" } });
        assert!(check_placement(&http).is_ok());
        assert_eq!(in_definition(&http), ["T"]);
        let args = json!({ "command": "srv", "args": ["--token", "${secret:T}"] });
        assert!(check_placement(&args).unwrap_err().contains("`args`"));
        let url = json!({ "url": "https://x.dev/mcp?key=${secret:T}" });
        assert!(check_placement(&url).is_err());
    }
}
