//! File outlines: the definitions in a source file with their line ranges,
//! so agents can see a file's structure and read only the parts they need.
//!
//! Lightweight line scanners rather than full parsers: masking comments and
//! strings, then matching declarations at the right brace depth (or
//! indentation for Python, headings for Markdown) gets names and ranges
//! right for ordinary code at a fraction of tree-sitter's cost, which would
//! add a C toolchain step, several megabytes of grammars to the app, and a
//! grammar crate per language to keep in step with its core. Unusual code
//! can make an outline miss something; it never stops a read, which can
//! always fall back to line ranges.

mod brace;
mod markdown;
mod python;
mod scan;

use std::path::Path;

use brace::Language;

/// How many levels an outline lists: top-level items, their members, and
/// members of containers inside those (`mod tests` › `impl` › `fn`).
const MAX_DEPTH: usize = 3;
/// The most entries an outline shows; deeper levels are dropped first.
const MAX_ENTRIES: usize = 250;

/// One definition in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// What it is, in the language's own words: `fn`, `class`, `##`…
    pub kind: &'static str,
    pub name: String,
    /// First and last line, 1-based and inclusive.
    pub start: usize,
    pub end: usize,
    /// How deep it's nested: 0 for top-level items.
    pub level: usize,
}

enum Format {
    Brace(Language),
    Python,
    Markdown,
}

fn format(path: &Path) -> Option<Format> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "rs" => Format::Brace(Language::Rust),
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => {
            Format::Brace(Language::Script)
        }
        "go" => Format::Brace(Language::Go),
        "py" | "pyi" => Format::Python,
        "md" | "markdown" | "mdx" => Format::Markdown,
        _ => return None,
    })
}

/// The outline of `text`, read as the language `path`'s extension names.
/// Other files get the generic brace rules, then top-level indented blocks;
/// `None` when neither finds anything.
pub fn outline(path: &Path, text: &str) -> Option<Vec<Symbol>> {
    let symbols = match format(path) {
        Some(Format::Brace(language)) => brace::outline(text, language),
        Some(Format::Python) => python::outline(text),
        Some(Format::Markdown) => markdown::outline(text),
        None => {
            let generic = brace::outline(text, Language::Generic);
            if generic.is_empty() {
                indented_blocks(text)
            } else {
                generic
            }
        }
    };
    (!symbols.is_empty()).then_some(symbols)
}

/// Lines at the left margin followed by indented ones (YAML sections,
/// Makefile rules, Lisp forms…), each running to the next such line.
fn indented_blocks(text: &str) -> Vec<Symbol> {
    const MAX_NAME_CHARS: usize = 60;
    let lines: Vec<&str> = text.lines().collect();
    let at_margin = |line: &str| !line.trim().is_empty() && !line.starts_with([' ', '\t']);
    let heads: Vec<usize> = (0..lines.len()).filter(|i| at_margin(lines[*i])).collect();
    let mut symbols = Vec::new();
    for (n, &head) in heads.iter().enumerate() {
        let next = heads.get(n + 1).copied().unwrap_or(lines.len());
        let Some(end) = (head + 1..next)
            .rev()
            .find(|j| !lines[*j].trim().is_empty())
        else {
            continue; // Nothing indented under it.
        };
        symbols.push(Symbol {
            kind: "block",
            name: lines[head].trim().chars().take(MAX_NAME_CHARS).collect(),
            start: head + 1,
            end: end + 1,
            level: 0,
        });
    }
    symbols
}

/// The outline as text for the model: one symbol per line, indented by
/// level, with its line range.
pub fn render(symbols: &[Symbol]) -> String {
    let mut depth = MAX_DEPTH;
    let mut shown: Vec<&Symbol> = symbols.iter().collect();
    while shown.len() > MAX_ENTRIES && depth > 1 {
        depth -= 1;
        shown.retain(|s| s.level < depth);
    }
    let hidden = symbols.len() - shown.len().min(MAX_ENTRIES);
    let mut out = String::new();
    for symbol in shown.into_iter().take(MAX_ENTRIES) {
        let range = if symbol.start == symbol.end {
            symbol.start.to_string()
        } else {
            format!("{}-{}", symbol.start, symbol.end)
        };
        out.push_str(&format!(
            "{}{} {}  {range}\n",
            "  ".repeat(symbol.level),
            symbol.kind,
            symbol.name
        ));
    }
    if hidden > 0 {
        out.push_str(&format!(
            "… {hidden} more symbols. Read a section's range for the rest.\n"
        ));
    }
    out
}

/// The symbols `query` names, best matches first: an exact name
/// (`parse_config`, `Server.handle`), or a member with its container
/// (`Config::load`, `Store.save`, `Display for Foo::fmt`). Headings match
/// without regard to case.
pub fn find<'a>(symbols: &'a [Symbol], query: &str) -> Vec<&'a Symbol> {
    let query = query.trim();
    let exact: Vec<&Symbol> = symbols.iter().filter(|s| s.name == query).collect();
    if !exact.is_empty() {
        return exact;
    }
    let (container, name) = match query.rsplit_once("::").or_else(|| query.rsplit_once('.')) {
        Some((container, name)) => (Some(container), name),
        None => (None, query),
    };
    let container_word = container.and_then(|c| c.rsplit(['.', ':', ' ']).next());
    let members: Vec<&Symbol> = symbols
        .iter()
        .enumerate()
        .filter(|(_, s)| s.name == name || s.name.ends_with(&format!(".{name}")))
        .filter(|(i, _)| {
            container_word.is_none_or(|word| {
                parent(symbols, *i).is_some_and(|p| {
                    p.name
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|w| w == word)
                })
            })
        })
        .map(|(_, s)| s)
        .collect();
    if !members.is_empty() {
        return members;
    }
    let lower = query.to_lowercase();
    let headings = symbols.iter().filter(|s| s.kind.starts_with('#'));
    let equal: Vec<&Symbol> = headings
        .clone()
        .filter(|s| s.name.to_lowercase() == lower)
        .collect();
    if !equal.is_empty() {
        return equal;
    }
    headings
        .filter(|s| s.name.to_lowercase().contains(&lower))
        .collect()
}

/// The symbol that `symbols[index]` is a member of.
fn parent(symbols: &[Symbol], index: usize) -> Option<&Symbol> {
    let level = symbols[index].level.checked_sub(1)?;
    symbols[..index].iter().rev().find(|s| s.level == level)
}

/// Where the doc comments, attributes and decorators directly above line
/// `start` (1-based) begin.
pub fn preamble_start(lines: &[&str], start: usize) -> usize {
    const PREFIXES: &[&str] = &["///", "//", "/*", "*", "#[", "#", "@", "--"];
    let mut first = start;
    while first > 1 {
        let above = lines[first - 2].trim_start();
        if !above.is_empty() && PREFIXES.iter().any(|p| above.starts_with(p)) {
            first -= 1;
        } else {
            break;
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `kind name start-end`, indented by level, for compact assertions.
    fn listed(path: &str, text: &str) -> Vec<String> {
        outline(Path::new(path), text)
            .unwrap_or_default()
            .iter()
            .map(|s| {
                format!(
                    "{}{} {} {}-{}",
                    "  ".repeat(s.level),
                    s.kind,
                    s.name,
                    s.start,
                    s.end
                )
            })
            .collect()
    }

    #[test]
    fn rust_outline() {
        let listed = listed("lib.rs", include_str!("fixtures/sample.rs.txt"));
        assert_eq!(
            listed,
            [
                "const LIMIT 5-5",
                "struct Config 8-12",
                "impl Config 14-29",
                "  fn new 15-20",
                "  fn load 23-28",
                "trait Store 31-34",
                "  fn save 32-32",
                "  fn name 33-33",
                "impl fmt::Display for Wrapper<'a> 36-40",
                "  fn fmt 37-39",
                "fn parse 43-55",
                "macro rules_here 57-61",
                "enum Mode 63-66",
                "mod tests 69-81",
                "  fn parses 73-75",
                "  fn rejects 78-80",
            ]
        );
    }

    #[test]
    fn typescript_outline() {
        let listed = listed("store.tsx", include_str!("fixtures/sample.tsx.txt"));
        assert_eq!(
            listed,
            [
                "const MAX_TABS 3-3",
                "interface Tab 5-9",
                "type Pinned 11-11",
                "function pinTab 14-22",
                "class TabStore 24-44",
                "  method constructor 27-29",
                "  method save 31-35",
                "  method count 37-39",
                "  method onChange 41-43",
                "function TabList 46-55",
                "function handler 56-56",
                "enum Mode 58-61",
                "function legacy 63-65",
                "namespace Tabs 67-69",
                "  function reset 68-68",
            ]
        );
    }

    #[test]
    fn python_outline() {
        let listed = listed("app.py", include_str!("fixtures/sample.py.txt"));
        assert_eq!(
            listed,
            [
                "const MAX_TABS 3-3",
                "def load_tabs 6-14",
                "class TabStore 17-37",
                "  def __init__ 20-21",
                "  def save 23-29",
                "  def pinned 31-33",
                "  def _write 35-37",
                "def main 40-44",
            ]
        );
    }

    #[test]
    fn go_outline() {
        let listed = listed("tabs.go", include_str!("fixtures/sample.go.txt"));
        assert_eq!(
            listed,
            [
                "const MaxTabs 5-5",
                "var (…) 7-10",
                "struct Tab 12-16",
                "interface Store 18-21",
                "func NewTab 23-25",
                "method Tab.Pin 27-35",
                "func load 37-43",
            ]
        );
    }

    #[test]
    fn markdown_outline() {
        let listed = listed("README.md", include_str!("fixtures/sample.md.txt"));
        assert_eq!(
            listed,
            [
                "# Muon 5-22",
                "  ## Install 9-14",
                "  ## Usage 16-22",
                "    ### Tabs 20-22",
            ]
        );
    }

    #[test]
    fn unknown_files_fall_back_to_generic_rules() {
        let java = "public class Main {\n    private int x = f(1);\n    public void run() {\n        if (x) {\n        }\n    }\n}\n";
        assert_eq!(
            listed("Main.java", java),
            ["class Main 1-7", "  function run 3-6"]
        );
        let yaml = "name: ci\njobs:\n  build:\n    runs-on: x\n\nsteps:\n  - a\n";
        assert_eq!(
            listed("ci.yml", yaml),
            ["block jobs: 2-4", "block steps: 6-7"]
        );
        assert_eq!(outline(Path::new("notes.txt"), "just\nsome\nlines\n"), None);
    }

    #[test]
    fn finds_symbols_by_name_and_container() {
        let symbols = outline(Path::new("lib.rs"), include_str!("fixtures/sample.rs.txt")).unwrap();
        let found = |query: &str| -> Vec<String> {
            find(&symbols, query)
                .iter()
                .map(|s| format!("{}-{}", s.start, s.end))
                .collect()
        };
        assert_eq!(found("parse"), ["43-55"]);
        assert_eq!(found("Config::load"), ["23-28"]);
        assert_eq!(found("Wrapper::fmt"), ["37-39"]);
        assert_eq!(found("Config"), ["8-12", "14-29"]);
        assert_eq!(found("Store::load"), Vec::<String>::new());
        let markdown = outline(Path::new("a.md"), include_str!("fixtures/sample.md.txt")).unwrap();
        assert_eq!(find(&markdown, "usage")[0].start, 16);
    }

    #[test]
    fn preambles_include_docs_and_attributes() {
        let text = "x\n\n/// Docs.\n#[inline]\nfn a() {}\n";
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(preamble_start(&lines, 5), 3);
        assert_eq!(preamble_start(&lines, 1), 1);
    }

    #[test]
    fn long_outlines_drop_nested_levels_first() {
        let symbols: Vec<Symbol> = (0..MAX_ENTRIES * 2)
            .map(|i| Symbol {
                kind: "fn",
                name: format!("f{i}"),
                start: i + 1,
                end: i + 1,
                level: i % 2,
            })
            .collect();
        let rendered = render(&symbols);
        assert!(!rendered.contains("\n  fn"), "members dropped");
        assert!(rendered.ends_with(&format!(
            "… {MAX_ENTRIES} more symbols. Read a section's range for the rest.\n"
        )));
    }
}
