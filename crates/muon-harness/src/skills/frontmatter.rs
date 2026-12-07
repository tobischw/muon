//! A `SKILL.md`'s frontmatter: the small part of YAML that skills use
//! (scalars, quoted or not, and `>`/`|` blocks), without a YAML parser.
//! Fields Muon doesn't act on, such as `allowed-tools`, are skipped; see
//! docs/skills.md for what each Claude Code field does here.

/// A `SKILL.md` (or Claude Code command file) split into its frontmatter
/// fields and body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillFile {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Claude Code's `when_to_use`: more about when it applies, appended to
    /// the description agents see.
    pub when_to_use: Option<String>,
    /// `argument-hint`, shown after `/name` in the composer.
    pub argument_hint: Option<String>,
    /// `disable-model-invocation: true`.
    pub user_only: bool,
    /// `user-invocable`, on unless `false`.
    pub slash: bool,
    /// Trimmed.
    pub body: String,
}

/// The most of a description agents see in a listing, as Claude Code caps it.
const MAX_LISTED_CHARS: usize = 1536;

pub fn parse_skill_md(text: &str) -> SkillFile {
    let (front, body) = split_frontmatter(text);
    let fields = fields(front);
    let field = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let flag = |key: &str| field(key).map(|v| v.eq_ignore_ascii_case("true"));
    SkillFile {
        name: field("name"),
        description: field("description"),
        when_to_use: field("when_to_use"),
        argument_hint: field("argument-hint"),
        user_only: flag("disable-model-invocation").unwrap_or(false),
        slash: flag("user-invocable").unwrap_or(true),
        body: body.trim().to_owned(),
    }
}

/// A description as one line of a listing: whitespace collapsed, capped.
pub(super) fn listing(description: &str) -> String {
    let line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_LISTED_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

fn split_frontmatter(text: &str) -> (&str, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---") else {
        return ("", text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let body = &rest[end + 4..];
            let body = body.split_once('\n').map_or("", |(_, b)| b);
            (&rest[..end], body)
        }
        None => ("", text),
    }
}

/// Top-level `key: value` pairs. A block (`>`, `|`) or a value continued on
/// indented lines is joined; a list (`- item` lines) reads as empty.
fn fields(front: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = front.lines().collect();
    let mut fields = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if line.starts_with([' ', '\t']) || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let mut more = Vec::new();
        while i < lines.len() && (lines[i].starts_with([' ', '\t']) || lines[i].trim().is_empty())
        {
            more.push(lines[i].trim());
            i += 1;
        }
        while more.last().is_some_and(|l| l.is_empty()) {
            more.pop();
        }
        fields.push((key.trim().to_owned(), value_of(value.trim(), &more)));
    }
    fields
}

fn value_of(head: &str, more: &[&str]) -> String {
    match head {
        "|" | "|-" | "|+" => more.join("\n"),
        ">" | ">-" | ">+" => more.join(" ").trim().to_owned(),
        _ if more.first().is_some_and(|l| l.starts_with("- ")) => String::new(),
        _ => {
            let mut parts = vec![unquote(head)];
            parts.extend(more.iter().map(|l| (*l).to_owned()));
            parts.join(" ").trim().to_owned()
        }
    }
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return inner.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    value.to_owned()
}
