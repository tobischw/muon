//! Finding files and searching their contents. Both respect .gitignore.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use globset::{Glob as GlobPattern, GlobMatcher};
use ignore::WalkBuilder;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, CallView, Roots, Tool, ToolContext, ToolOutput, count, parse_input};
use crate::protocol::SearchHit;

const MAX_FILES: usize = 300;
const MAX_MATCHES: usize = 200;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_MATCH_CHARS: usize = 300;

/// Files under `root` (gitignore-aware), with their display paths.
fn walk_files<'a>(roots: &'a Roots, root: &Path) -> impl Iterator<Item = (PathBuf, String)> + 'a {
    WalkBuilder::new(root)
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(move |e| {
            let path = e.into_path();
            let shown = roots.display(&path);
            (path, shown)
        })
}

fn matcher(pattern: &str) -> Result<GlobMatcher, ToolOutput> {
    GlobPattern::new(pattern)
        .map(|g| g.compile_matcher())
        .map_err(|e| ToolOutput::error(format!("Invalid glob {pattern}: {e}")))
}

/// Glob patterns without a slash match file names at any depth, like `*.rs`.
fn matches_glob(matcher: &GlobMatcher, pattern: &str, relative: &str) -> bool {
    if pattern.contains('/') {
        matcher.is_match(relative)
    } else {
        Path::new(relative)
            .file_name()
            .is_some_and(|name| matcher.is_match(name))
    }
}

pub struct Glob;

#[derive(Deserialize)]
struct GlobInput {
    pattern: String,
    path: Option<String>,
}

#[async_trait]
impl Tool for Glob {
    fn name(&self) -> &'static str {
        "glob"
    }
    fn description(&self) -> &'static str {
        "Find files by glob pattern, e.g. `**/*.ts` or `src/**/mod.rs`. A pattern without a slash \
         matches file names at any depth. Skips gitignored files."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string"},
                "path": {"type": "string", "description": "Directory to search (default: working directory)"}
            },
            "required": ["pattern"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Read
    }
    fn view(&self, input: &Value) -> CallView {
        CallView {
            title: format!("Find {}", input["pattern"].as_str().unwrap_or("files")),
            detail: None,
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: GlobInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let root = match ctx.resolve(input.path.as_deref().unwrap_or(".")) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let glob = match matcher(&input.pattern) {
            Ok(m) => m,
            Err(e) => return e,
        };
        let roots = ctx.roots.clone();
        let pattern = input.pattern.clone();
        let mut found: Vec<String> = tokio::task::spawn_blocking(move || {
            walk_files(&roots, &root)
                .map(|(_, relative)| relative)
                .filter(|relative| matches_glob(&glob, &pattern, relative))
                .take(MAX_FILES + 1)
                .collect()
        })
        .await
        .unwrap_or_default();
        found.sort();
        let truncated = found.len() > MAX_FILES;
        found.truncate(MAX_FILES);
        let summary = count(found.len(), "file", "files");
        let mut content = if found.is_empty() {
            "No files found.".to_owned()
        } else {
            found.join("\n")
        };
        if truncated {
            content.push_str(&format!(
                "\n… more than {MAX_FILES} files. Narrow the pattern."
            ));
        }
        ToolOutput::ok(content, summary)
    }
}

#[derive(Default)]
pub struct ContentSearch {
    pub hits: Vec<SearchHit>,
    /// More matches exist than were collected.
    pub truncated: bool,
}

/// Lines under `root` matching `regex`, in walk order, at most `max`.
/// `filter` is a glob (matcher, pattern) that file paths must match.
pub fn search_contents(
    roots: &Roots,
    root: &Path,
    regex: &Regex,
    filter: Option<&(GlobMatcher, String)>,
    max: usize,
) -> ContentSearch {
    let mut found = ContentSearch::default();
    for (path, relative) in walk_files(roots, root) {
        if filter.is_some_and(|(m, g)| !matches_glob(m, g, &relative)) {
            continue;
        }
        if path
            .metadata()
            .map(|m| m.len() > MAX_FILE_BYTES)
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            if !regex.is_match(line) {
                continue;
            }
            if found.hits.len() == max {
                found.truncated = true;
                return found;
            }
            let text = line.trim().chars().take(MAX_MATCH_CHARS).collect();
            found.hits.push(SearchHit {
                path: relative.clone(),
                line: n as u32 + 1,
                text,
            });
        }
    }
    found
}

pub struct Grep;

#[derive(Deserialize)]
struct GrepInput {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
    #[serde(default)]
    ignore_case: bool,
}

#[async_trait]
impl Tool for Grep {
    fn name(&self) -> &'static str {
        "grep"
    }
    fn description(&self) -> &'static str {
        "Search file contents with a regular expression (Rust regex syntax). Returns `path:line: text`. \
         Narrow with `glob` (e.g. `*.rs`). Skips gitignored and binary files."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "Regular expression"},
                "path": {"type": "string", "description": "Directory or file to search"},
                "glob": {"type": "string", "description": "Only search files matching this glob"},
                "ignore_case": {"type": "boolean"}
            },
            "required": ["pattern"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Read
    }
    fn view(&self, input: &Value) -> CallView {
        CallView {
            title: format!("Search {}", input["pattern"].as_str().unwrap_or("")),
            detail: None,
        }
    }

    async fn run(&self, input: Value, ctx: &ToolContext) -> ToolOutput {
        let input: GrepInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let regex = match RegexBuilder::new(&input.pattern)
            .case_insensitive(input.ignore_case)
            .build()
        {
            Ok(r) => r,
            Err(e) => return ToolOutput::error(format!("Invalid regex: {e}")),
        };
        let root = match ctx.resolve(input.path.as_deref().unwrap_or(".")) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let filter = match input
            .glob
            .as_deref()
            .map(|g| matcher(g).map(|m| (m, g.to_owned())))
        {
            Some(Err(e)) => return e,
            Some(Ok(f)) => Some(f),
            None => None,
        };
        let roots = ctx.roots.clone();
        let found = tokio::task::spawn_blocking(move || {
            search_contents(&roots, &root, &regex, filter.as_ref(), MAX_MATCHES)
        })
        .await
        .unwrap_or_default();

        let files = {
            let mut paths: Vec<&str> = found.hits.iter().map(|h| h.path.as_str()).collect();
            paths.dedup();
            paths.len()
        };
        let summary = format!(
            "{} in {}",
            count(found.hits.len(), "match", "matches"),
            count(files, "file", "files")
        );
        let lines: Vec<String> = found
            .hits
            .iter()
            .map(|h| format!("{}:{}: {}", h.path, h.line, h.text))
            .collect();
        let mut content = if lines.is_empty() {
            "No matches.".to_owned()
        } else {
            lines.join("\n")
        };
        if found.truncated {
            content.push_str(&format!(
                "\n… stopped after {MAX_MATCHES} matches. Narrow the search."
            ));
        }
        ToolOutput::ok(content, summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn glob_and_grep_find_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src/nested")).unwrap();
        std::fs::write(
            dir.path().join("src/nested/lib.rs"),
            "fn alpha() {}\nfn beta() {}\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("notes.md"), "alpha notes\n").unwrap();
        let ctx = ToolContext::in_dir(dir.path());

        let out = Glob.run(json!({"pattern": "*.rs"}), &ctx).await;
        assert_eq!(out.content, "src/nested/lib.rs");

        let out = Grep
            .run(json!({"pattern": "alpha", "glob": "*.rs"}), &ctx)
            .await;
        assert_eq!(out.content, "src/nested/lib.rs:1: fn alpha() {}");
        assert_eq!(out.summary, "1 match in 1 file");
    }
}
