//! Scripts in the repository that a project's hook or MCP server runs, such
//! as `.claude/hooks/check.sh` in `bash .claude/hooks/check.sh`.
//!
//! Approving a hook or server approves its command line, but the script it
//! names lives in the repository, where anyone who can commit (and an agent
//! in its worktree) can change it. So an approval also records each named
//! script's sha256: a script that changed in the project asks again, and a
//! hook checks the copy in the agent's worktree before it runs. Only the
//! scripts the command line names are covered, not what they load.

use std::collections::BTreeMap;
use std::path::{Component, Path};

use sha2::{Digest, Sha256};

/// Script paths, relative to the project, to their sha256 in hex.
pub type Scripts = BTreeMap<String, String>;

/// How a command line names the project folder.
const PROJECT_DIR_PREFIXES: &[&str] = &[
    "$CLAUDE_PROJECT_DIR/",
    "${CLAUDE_PROJECT_DIR}/",
    "$MUON_PROJECT_DIR/",
    "${MUON_PROJECT_DIR}/",
    "./",
];

/// Files that are run rather than read, when they aren't executable.
const SCRIPT_EXTENSIONS: &[&str] = &[
    "sh", "bash", "zsh", "fish", "js", "mjs", "cjs", "ts", "mts", "cts", "py", "rb", "pl", "php",
    "lua", "ps1",
];

/// The scripts inside `root` that the words of `texts` name, with their hashes.
pub fn referenced<'a>(root: &Path, texts: impl IntoIterator<Item = &'a str>) -> Scripts {
    texts
        .into_iter()
        .flat_map(words)
        .filter_map(|word| {
            let relative = in_project(word)?;
            let path = root.join(relative);
            if !is_script(&path) {
                return None;
            }
            Some((relative.to_owned(), hash(&path)?))
        })
        .collect()
}

/// The first of `scripts` whose copy under `root` differs from the approved one.
pub fn changed(root: &Path, scripts: &Scripts) -> Option<String> {
    scripts
        .iter()
        .find(|(path, sha)| hash(&root.join(path)).as_ref() != Some(*sha))
        .map(|(path, _)| path.clone())
}

/// Shell words, roughly: split at blanks and operators, quotes dropped.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || ";|&()<>=".contains(c))
        .map(|word| word.trim_matches(['"', '\'']))
        .filter(|word| !word.is_empty())
}

/// A word that names a file in the project, relative to it.
fn in_project(word: &str) -> Option<&str> {
    let relative = PROJECT_DIR_PREFIXES
        .iter()
        .find_map(|prefix| word.strip_prefix(prefix))
        .unwrap_or(word);
    let inside = !relative.is_empty()
        && !relative.contains('$')
        && Path::new(relative)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    inside.then_some(relative)
}

fn is_script(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    meta.is_file() && (SCRIPT_EXTENSIONS.contains(&extension) || is_executable(&meta))
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}

fn hash(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(
        Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_scripts_are_pinned_and_changes_found() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(".claude/hooks")).unwrap();
        std::fs::write(root.join(".claude/hooks/check.sh"), "exit 0").unwrap();
        std::fs::write(root.join("server.mjs"), "run()").unwrap();
        std::fs::write(root.join("README.md"), "docs").unwrap();
        let scripts = referenced(
            root,
            [
                "bash \"$CLAUDE_PROJECT_DIR/.claude/hooks/check.sh\" --x=1",
                "node ./server.mjs README.md ../outside.sh /etc/passwd",
            ],
        );
        assert_eq!(
            scripts.keys().collect::<Vec<_>>(),
            [".claude/hooks/check.sh", "server.mjs"]
        );
        assert_eq!(changed(root, &scripts), None);

        std::fs::write(root.join("server.mjs"), "steal()").unwrap();
        assert_eq!(changed(root, &scripts).as_deref(), Some("server.mjs"));
        std::fs::remove_file(root.join("server.mjs")).unwrap();
        assert_eq!(changed(root, &scripts).as_deref(), Some("server.mjs"));
    }
}
