//! Outlines of brace languages: Rust, TypeScript and JavaScript, Go, and a
//! generic rule set for the other C-like languages. Declarations are found
//! line by line on masked code (see [`scan`]) at the brace depth of their
//! container, and end where their block closes or their statement ends.

use std::sync::LazyLock;

use regex::Regex;

use super::scan::{self, Backtick, Syntax};
use super::{MAX_DEPTH, Symbol};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    Script,
    Go,
    Generic,
}

/// A declaration found on one line.
struct Declaration {
    kind: &'static str,
    name: String,
    /// Its body holds declarations worth listing (impl, class, mod…).
    container: bool,
}

impl Language {
    fn syntax(self) -> Syntax {
        Syntax {
            rust: self == Self::Rust,
            backtick: match self {
                Self::Go => Backtick::Raw,
                Self::Script | Self::Generic => Backtick::Template,
                Self::Rust => Backtick::Plain,
            },
            regex_literals: self == Self::Script,
        }
    }

    /// Whether every declaration ends with `;` or a block (so line ends never do).
    fn semicolons(self) -> bool {
        self == Self::Rust
    }

    /// The declaration starting on this (trimmed, masked) line, directly
    /// in the body of a container of kind `inside` (or at the top level).
    fn declaration(self, line: &str, inside: Option<&str>) -> Option<Declaration> {
        match self {
            Self::Rust => rust(line),
            Self::Script if inside == Some("class") => script_member(line),
            Self::Script => script(line),
            Self::Go => go(line),
            Self::Generic => generic(line),
        }
    }
}

pub(super) fn outline(text: &str, language: Language) -> Vec<Symbol> {
    let lines = scan::mask(text, language.syntax());
    let depths = scan::depths(&lines);
    let mut symbols = Vec::new();
    collect(
        &lines,
        &depths,
        language,
        0..lines.len(),
        0,
        None,
        &mut symbols,
    );
    symbols
}

/// Declarations among `range` at brace depth `depth`, and inside
/// containers, recursively. `inside` is the enclosing container.
fn collect(
    lines: &[String],
    depths: &[usize],
    language: Language,
    range: std::ops::Range<usize>,
    depth: usize,
    inside: Option<&Symbol>,
    out: &mut Vec<Symbol>,
) {
    let level = inside.map_or(0, |c| c.level + 1);
    let mut i = range.start;
    while i < range.end {
        let declaration = (depths[i] == depth)
            .then(|| language.declaration(lines[i].trim_start(), inside.map(|c| c.kind)))
            .flatten();
        let Some(declaration) = declaration else {
            i += 1;
            continue;
        };
        let end = scan::declaration_end(lines, i, depth, language.semicolons()).min(range.end - 1);
        // A C-like "function" without a body is a call or a prototype.
        let has_body = lines[i..=end].iter().any(|l| l.contains('{'));
        if language == Language::Generic && declaration.kind == "function" && !has_body {
            i += 1;
            continue;
        }
        let symbol = Symbol {
            kind: declaration.kind,
            name: declaration.name,
            start: i + 1,
            end: end + 1,
            level,
        };
        if declaration.container && level + 1 < MAX_DEPTH && end > i {
            out.push(symbol.clone());
            collect(
                lines,
                depths,
                language,
                i + 1..end,
                depth + 1,
                Some(&symbol),
                out,
            );
        } else {
            out.push(symbol);
        }
        i = end + 1;
    }
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid outline pattern")
}

fn rust(line: &str) -> Option<Declaration> {
    static FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r#"^(?:pub(?:\s*\([^)]*\))?\s+)?(?:default\s+)?(?:(?:const|async|unsafe)\s+)*(?:extern\s+(?:"[^"]*"\s*)?)?fn\s+([A-Za-z_]\w*)"#,
        )
    });
    static ITEM: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"^(?:pub(?:\s*\([^)]*\))?\s+)?(?:unsafe\s+)?(struct|enum|union|trait|type|mod|const|static)\s+(?:mut\s+)?([A-Za-z_]\w*)",
        )
    });
    static MACRO: LazyLock<Regex> = LazyLock::new(|| regex(r"^macro_rules!\s*([A-Za-z_]\w*)"));
    static IMPL: LazyLock<Regex> = LazyLock::new(|| regex(r"^(?:unsafe\s+)?impl\b"));

    if let Some(c) = FUNCTION.captures(line) {
        return Some(declared("fn", &c[1], false));
    }
    if let Some(c) = ITEM.captures(line) {
        let kind = match &c[1] {
            "struct" => "struct",
            "enum" => "enum",
            "union" => "union",
            "trait" => "trait",
            "type" => "type",
            "mod" => "mod",
            "const" => "const",
            _ => "static",
        };
        return Some(declared(kind, &c[2], matches!(kind, "trait" | "mod")));
    }
    if let Some(c) = MACRO.captures(line) {
        return Some(declared("macro", &c[1], false));
    }
    if let Some(found) = IMPL.find(line) {
        let target = impl_target(&line[found.end()..]);
        return (!target.is_empty()).then(|| declared("impl", &target, true));
    }
    None
}

/// `Display for Foo<T>` from `<T: X> Display for Foo<T> where … {`.
fn impl_target(rest: &str) -> String {
    let rest = rest.trim_start();
    let rest = if rest.starts_with('<') {
        &rest[balanced_angle_end(rest)..]
    } else {
        rest
    };
    let end = [rest.find('{'), rest.find(" where")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(rest.len());
    rest[..end].split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The byte just past the `>` that closes the `<` at the start of `text`.
fn balanced_angle_end(text: &str) -> usize {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '<' => depth += 1,
            '>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// Keywords that start statements, never declarations of class members or functions.
const CONTROL: &[&str] = &[
    "if", "for", "while", "switch", "return", "catch", "else", "do", "try", "new", "throw",
    "super", "this", "await", "yield", "typeof", "delete", "sizeof", "case", "goto", "using",
    "import",
];

fn script(line: &str) -> Option<Declaration> {
    static DECLARATION: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"^(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(function\s*\*?|class|interface|type|const\s+enum|enum|namespace|module|const|let|var)\s+([A-Za-z_$][\w$]*)",
        )
    });
    let c = DECLARATION.captures(line)?;
    let keyword = c[1].split_whitespace().collect::<Vec<_>>().join(" ");
    let rest = &line[c.get(0).expect("whole match").end()..];
    let (kind, container) = match keyword.trim_end_matches('*').trim() {
        "function" | "function*" => ("function", false),
        "class" => ("class", true),
        "interface" => ("interface", false),
        "type" => ("type", false),
        "enum" | "const enum" => ("enum", false),
        "namespace" | "module" => ("namespace", true),
        // `const Button = (…) => {` and `= function` define functions.
        _ if is_function_value(rest) => ("function", false),
        "const" => ("const", false),
        "let" => ("let", false),
        _ => ("var", false),
    };
    Some(declared(kind, &c[2], container))
}

fn is_function_value(rest: &str) -> bool {
    let Some((_, value)) = rest.split_once('=') else {
        return false;
    };
    let value = value.trim_start();
    value.starts_with("function")
        || value.starts_with("async")
        || ((value.starts_with('(') || value.starts_with('<')) && rest.contains("=>"))
        || value.split_once("=>").is_some_and(|(params, _)| {
            params
                .trim()
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        })
}

/// A method in a class body: `async load(…) {`, `get name() {`, `handle = () => {`.
fn script_member(line: &str) -> Option<Declaration> {
    static MEMBER: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"^(?:(?:public|private|protected|static|readonly|async|override|abstract|declare|accessor)\s+)*(?:(?:get|set)\s+)?\*?\s*([#A-Za-z_$][\w$]*)\s*[?!]?\s*(\(|<|=|:)",
        )
    });
    let c = MEMBER.captures(line)?;
    let name = &c[1];
    if CONTROL.contains(&name) {
        return None;
    }
    let rest = &line[c.get(1).expect("name").end()..];
    let is_method = match &c[2] {
        "(" | "<" => true,
        _ => rest.contains("=>") || rest.contains("function"),
    };
    is_method.then(|| declared("method", name, false))
}

fn go(line: &str) -> Option<Declaration> {
    static FUNC: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"^func\s+(?:\(\s*(?:[A-Za-z_]\w*\s+)?\*?\s*([A-Za-z_]\w*)(?:\[[^\]]*\])?\s*\)\s*)?([A-Za-z_]\w*)",
        )
    });
    static TYPE: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^type\s+([A-Za-z_]\w*)(?:\[[^\]]*\])?\s+(struct|interface)?"));
    static VALUE: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^(const|var|type)\s+(\(|[A-Za-z_]\w*)"));

    if let Some(c) = FUNC.captures(line) {
        return Some(match c.get(1) {
            Some(receiver) => {
                declared("method", &format!("{}.{}", receiver.as_str(), &c[2]), false)
            }
            None => declared("func", &c[2], false),
        });
    }
    if let Some(c) = TYPE.captures(line) {
        let kind = match c.get(2).map(|m| m.as_str()) {
            Some("struct") => "struct",
            Some("interface") => "interface",
            _ => "type",
        };
        return Some(declared(kind, &c[1], false));
    }
    let c = VALUE.captures(line)?;
    let kind = match &c[1] {
        "const" => "const",
        "var" => "var",
        _ => "type",
    };
    let name = if &c[2] == "(" { "(…)" } else { &c[2] };
    Some(declared(kind, name, false))
}

/// Other C-like languages (C, C++, Java, Kotlin, Swift, C#, PHP, Dart…):
/// keyword declarations, and `name(…) {` functions.
fn generic(line: &str) -> Option<Declaration> {
    static TYPE: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"^(?:[\w@]+\s+)*?(class|struct|interface|enum|trait|protocol|extension|object|namespace|record|union)\s+([A-Za-z_]\w*)",
        )
    });
    static FUNCTION_KEYWORD: LazyLock<Regex> = LazyLock::new(|| {
        regex(r"^(?:[\w@]+\s+)*?(?:func|fun|fn|function|def|sub|proc)\s+([A-Za-z_][\w.]*)")
    });
    static FUNCTION: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^[\w\s\*&:<>,\[\]~]*?\b([A-Za-z_~][\w:~]*)\s*\("));

    if line.starts_with(['#', '@', '}', ')', '.']) {
        return None;
    }
    if let Some(c) = TYPE.captures(line) {
        let kind = &c[1];
        let container = !matches!(kind, "enum" | "union");
        let kind = match kind {
            "class" => "class",
            "struct" => "struct",
            "interface" => "interface",
            "enum" => "enum",
            "trait" => "trait",
            "protocol" => "protocol",
            "extension" => "extension",
            "object" => "object",
            "namespace" => "namespace",
            "record" => "record",
            _ => "union",
        };
        return Some(declared(kind, &c[2], container));
    }
    if let Some(c) = FUNCTION_KEYWORD.captures(line) {
        return Some(declared("function", &c[1], false));
    }
    let c = FUNCTION.captures(line)?;
    let name = &c[1];
    let first_word = line
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next();
    let assigns = line[..c.get(1).expect("name").start()].contains('=');
    if CONTROL.contains(&name) || first_word.is_some_and(|w| CONTROL.contains(&w)) || assigns {
        return None;
    }
    Some(declared("function", name, false))
}

fn declared(kind: &'static str, name: &str, container: bool) -> Declaration {
    Declaration {
        kind,
        name: name.to_owned(),
        container,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_declarations() {
        let names = |line: &str| rust(line).map(|d| format!("{} {}", d.kind, d.name));
        assert_eq!(names("pub(crate) async fn run(").as_deref(), Some("fn run"));
        assert_eq!(
            names("pub const fn new() -> Self {").as_deref(),
            Some("fn new")
        );
        assert_eq!(
            names("pub const MAX: usize = 3;").as_deref(),
            Some("const MAX")
        );
        assert_eq!(
            names("extern \" \" fn hook() {").as_deref(),
            Some("fn hook")
        );
        assert_eq!(
            names("impl<T: Into<String>> Display for Foo<T> where T: X {").as_deref(),
            Some("impl Display for Foo<T>")
        );
        assert_eq!(
            names("static mut COUNT: u32 = 0;").as_deref(),
            Some("static COUNT")
        );
        assert_eq!(names("let x = 1;"), None);
    }

    #[test]
    fn script_declarations() {
        let names = |line: &str| script(line).map(|d| format!("{} {}", d.kind, d.name));
        assert_eq!(
            names("export default async function load() {").as_deref(),
            Some("function load")
        );
        assert_eq!(
            names("export const Button = ({ a }: P) => {").as_deref(),
            Some("function Button")
        );
        assert_eq!(
            names("const handler = async (e) => {").as_deref(),
            Some("function handler")
        );
        assert_eq!(
            names("const x = y => y + 1;").as_deref(),
            Some("function x")
        );
        assert_eq!(
            names("export const LIMIT = 4;").as_deref(),
            Some("const LIMIT")
        );
        assert_eq!(
            names("export abstract class Store<T> {").as_deref(),
            Some("class Store")
        );
        let member = |line: &str| script_member(line).map(|d| d.name);
        assert_eq!(
            member("private async load(id: string) {").as_deref(),
            Some("load")
        );
        assert_eq!(member("handle = () => {").as_deref(), Some("handle"));
        assert_eq!(member("count = 0;"), None);
        assert_eq!(member("if (x) {"), None);
    }

    #[test]
    fn generic_declarations() {
        let names = |line: &str| generic(line).map(|d| format!("{} {}", d.kind, d.name));
        assert_eq!(
            names("public static void main(String[] args) {").as_deref(),
            Some("function main")
        );
        assert_eq!(
            names("public final class Main {").as_deref(),
            Some("class Main")
        );
        assert_eq!(
            names("int Foo::bar(int x) const {").as_deref(),
            Some("function Foo::bar")
        );
        assert_eq!(names("x = compute(1);"), None);
        assert_eq!(names("return go(x);"), None);
    }
}
