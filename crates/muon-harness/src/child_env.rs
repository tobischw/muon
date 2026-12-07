//! Provider API keys stay out of the processes Muon starts: agent shell
//! commands, background processes, hooks, extension commands and MCP
//! servers. Muon reads keys from its own environment, so without this every
//! child would inherit them. A child that needs one names it in its own
//! approved definition (an MCP server's `env`), which callers apply after
//! scrubbing, so it wins.
//!
//! Programs started for extensions also get a PATH without relative entries.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::process::Command;
use std::sync::RwLock;

/// The built-in providers' key variables.
const PROVIDER_KEY_VARS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
    "AWS_BEARER_TOKEN_BEDROCK",
];

/// Variables named by provider files' `auth.env`, as loaded so far. Only
/// ever grows: a provider removed this session may have left its key set.
static PROVIDER_FILE_VARS: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// Record the key variables provider files name. Core's provider registry calls it.
#[doc(hidden)]
pub fn note_key_vars(names: impl IntoIterator<Item = String>) {
    let mut known = PROVIDER_FILE_VARS.write().expect("key vars lock");
    known.extend(names.into_iter().filter(|name| !name.is_empty()));
}

/// `path` (a PATH value) with only its absolute folders. An empty or relative
/// entry (`.`, `node_modules/.bin`) is looked up from the child's working
/// folder, usually an agent's worktree, so a repository could put its own
/// `node` or `git` there. Programs Muon starts for extensions, and Muon's own
/// lookups for them, use this.
pub fn absolute_entries(path: &OsStr) -> OsString {
    let absolute = std::env::split_paths(path).filter(|dir| dir.is_absolute());
    std::env::join_paths(absolute).unwrap_or_default()
}

/// [`absolute_entries`] of Muon's own PATH.
pub fn absolute_path() -> OsString {
    absolute_entries(&std::env::var_os("PATH").unwrap_or_default())
}

/// Remove every provider key variable from what `command` inherits. Call it
/// before setting the child's own variables. For a `tokio::process::Command`,
/// pass `as_std_mut()`.
pub fn scrub(command: &mut Command) -> &mut Command {
    for name in PROVIDER_KEY_VARS {
        command.env_remove(name);
    }
    for name in PROVIDER_FILE_VARS.read().expect("key vars lock").iter() {
        command.env_remove(name);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_path_entries_are_dropped() {
        let path = OsStr::new("node_modules/.bin:/opt/homebrew/bin::.:/usr/bin:bin");
        assert_eq!(absolute_entries(path), "/opt/homebrew/bin:/usr/bin");
        assert_eq!(absolute_entries(OsStr::new("")), "");
    }

    #[test]
    fn keys_are_removed_but_explicit_values_win() {
        note_key_vars(["MUON_TEST_PROVIDER_KEY".to_owned()]);
        let mut command = Command::new("env");
        scrub(&mut command).env("OPENAI_API_KEY", "given");
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        assert!(removed.contains(&"ANTHROPIC_API_KEY".to_owned()));
        assert!(removed.contains(&"MUON_TEST_PROVIDER_KEY".to_owned()));
        let openai = command
            .get_envs()
            .find(|(name, _)| *name == "OPENAI_API_KEY")
            .and_then(|(_, value)| value);
        assert_eq!(openai.and_then(|v| v.to_str()), Some("given"));
    }
}
