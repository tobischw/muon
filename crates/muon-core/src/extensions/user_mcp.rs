//! `user.mcp`: the extension Muon writes for the MCP servers the user adds
//! for all projects (Settings → MCP servers, or an agent's `add_mcp_server`
//! that the user confirmed). It's installed like any local extension, so it
//! shows on the Extensions page and can be turned off or deleted, but only
//! Muon writes it ([`install::install_managed`](super::install::install_managed)).
//! Adding a server is the user's consent to it, recorded as its `mcp:<name>`
//! permission. Secret values live in `config.json`, never in the manifest.

use anyhow::{Result, bail};
use serde_json::{Map, Value, json};

use super::manifest::McpServerDecl;

pub use crate::mcp::secrets::USER_MCP as ID;
pub const VERSION: &str = "1.0.0";

/// The manifest with `name` added to the servers of `existing` (the current
/// manifest, if there is one). Everything but the servers is Muon's own.
pub fn with_server(existing: Option<&Value>, name: &str, server: &McpServerDecl) -> Result<Value> {
    let mut servers = servers(existing);
    if servers.contains_key(name) {
        bail!("You already added an MCP server called “{name}” for all projects");
    }
    servers.insert(name.to_owned(), serde_json::to_value(server)?);
    Ok(json!({
        "manifestVersion": 1,
        "id": ID,
        "version": VERSION,
        "engines": { "muon": ">=0.1.0" },
        "displayName": "Your MCP servers",
        "description": "MCP servers you added for all projects. Add more in Settings → MCP servers.",
        "icon": "lucide:plug",
        "categories": ["tools"],
        "publisher": { "displayName": "You" },
        "contributes": { "mcpServers": servers },
    }))
}

/// The server keys of a `user.mcp` manifest.
pub fn server_names(manifest: Option<&Value>) -> Vec<String> {
    servers(manifest).keys().cloned().collect()
}

fn servers(manifest: Option<&Value>) -> Map<String, Value> {
    manifest
        .and_then(|m| m.pointer("/contributes/mcpServers"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_accumulate_and_names_stay_unique() {
        let fetch = McpServerDecl {
            command: Some("uvx".into()),
            args: vec!["mcp-server-fetch".into()],
            ..McpServerDecl::default()
        };
        let first = with_server(None, "fetch", &fetch).unwrap();
        let linear = McpServerDecl {
            kind: Some("http".into()),
            url: Some("https://mcp.linear.app/mcp".into()),
            ..McpServerDecl::default()
        };
        let second = with_server(Some(&first), "linear", &linear).unwrap();
        assert_eq!(server_names(Some(&second)), ["fetch", "linear"]);
        assert_eq!(second["contributes"]["mcpServers"]["fetch"]["args"][0], "mcp-server-fetch");
        let clash = with_server(Some(&second), "fetch", &fetch).unwrap_err();
        assert!(clash.to_string().contains("already"), "{clash}");
        crate::extensions::manifest::parse(&second.to_string()).unwrap();
    }
}
