//! The multiplayer floor (protocol §8.5, §9.5): what's risky in a
//! shared-input turn beyond what the thread's mode already asks about.
//! Network tools, because reading a file and then fetching a URL is how data
//! leaves; and reads of secret-looking files, because in a turn someone else
//! runs their content leaves the host for that person's provider.

use serde_json::Value;

/// Words in an MCP server's or tool's name that say it reaches the network.
const NETWORK_WORDS: &[&str] = &[
    "fetch", "http", "web", "url", "browse", "browser", "download", "request", "curl",
];

/// Whether the tool `name` reaches the network. MCP tools are named
/// `mcp__<server>__<tool>`; the engine's own tools stay on the machine.
pub(crate) fn is_network_tool(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("mcp__") else {
        return false;
    };
    rest.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| NETWORK_WORDS.contains(&word))
}

/// Whether a read with `input` names a secret-looking file.
pub(crate) fn reads_secret_file(input: &Value) -> bool {
    ["path", "file", "glob", "pattern"]
        .iter()
        .filter_map(|key| input[key].as_str())
        .any(is_secret_file)
}

/// Whether `path` looks like a file of secrets (protocol §4.4).
pub(crate) fn is_secret_file(path: &str) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mcp_tools_that_reach_the_network_are_known_by_name() {
        assert!(is_network_tool("mcp__fetch__fetch"));
        assert!(is_network_tool("mcp__playwright__browser_navigate"));
        assert!(is_network_tool("mcp__tools__http_get"));
        assert!(!is_network_tool("mcp__github__list_issues"));
        assert!(!is_network_tool("read_file"));
        assert!(!is_network_tool("fetch"));
    }

    #[test]
    fn secret_looking_files_match_by_name_in_any_case() {
        for path in [
            ".env",
            "app/.env.local",
            "certs/Server.PEM",
            "id_rsa.pub",
            ".netrc",
        ] {
            assert!(is_secret_file(path), "{path}");
        }
        for path in ["src/env.ts", "README.md", "keys.rs"] {
            assert!(!is_secret_file(path), "{path}");
        }
        assert!(reads_secret_file(&json!({ "path": "config/.env" })));
        assert!(!reads_secret_file(&json!({ "path": "src/main.rs" })));
    }
}
