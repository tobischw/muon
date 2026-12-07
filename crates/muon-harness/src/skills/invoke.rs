//! Starting a skill from a message: `/name` at the start of a line, as the
//! composer inserts it, with the rest of the message as its arguments. The
//! agent gets the skill's instructions with the message, the way Claude
//! Code runs a skill from `/name`. Mirrored by src/features/skills/slash.ts.

use super::Skill;

/// A skill a message starts, and what the message says besides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation<'a> {
    pub skill: &'a Skill,
    pub arguments: String,
}

/// The skills `text` starts with `/name`, in order, once each. A token
/// counts at the start of a line (after spaces), followed by a space or the
/// end of the line, and only when it names a skill offered after `/`. So
/// `/Users/me` or `a/b` never does.
pub fn invocations<'a>(text: &str, skills: &'a [Skill]) -> Vec<Invocation<'a>> {
    let mut found: Vec<&Skill> = Vec::new();
    let mut rest = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let token = trimmed
            .strip_prefix('/')
            .map(|t| t.split(char::is_whitespace).next().unwrap_or(t));
        let skill = token.and_then(|name| skills.iter().find(|s| s.slash && s.name == name));
        match skill {
            Some(skill) => {
                if !found.iter().any(|s| s.name == skill.name) {
                    found.push(skill);
                }
                let after = &trimmed[1 + skill.name.len()..];
                rest.push(after.trim());
            }
            None => rest.push(line),
        }
    }
    let arguments = rest.join("\n").trim().to_owned();
    found
        .into_iter()
        .map(|skill| Invocation {
            skill,
            arguments: arguments.clone(),
        })
        .collect()
}

impl Invocation<'_> {
    /// What the agent reads after the message: the skill's instructions,
    /// with `$ARGUMENTS` and the rest filled in.
    pub fn note(&self) -> String {
        let skill = self.skill;
        format!(
            "<skill name=\"{}\" folder=\"{}\">\nThe user started this skill with /{}. Follow it for this request; \
             the rest of their message is its input. Read files it mentions with the `skill` tool's `file`.\n\n{}\n</skill>",
            skill.name,
            skill.dir.display(),
            skill.name,
            render(skill, Some(&self.arguments)),
        )
    }
}

/// A skill's instructions with Claude Code's substitutions: `${CLAUDE_SKILL_DIR}`
/// always, and with `arguments` (a `/name` start), `$ARGUMENTS`,
/// `$ARGUMENTS[N]` and `$N` (0-based, split like a shell). `\$` is a dollar.
pub fn render(skill: &Skill, arguments: Option<&str>) -> String {
    let text = skill
        .instructions
        .replace("${CLAUDE_SKILL_DIR}", &skill.dir.to_string_lossy());
    let Some(arguments) = arguments else {
        return text;
    };
    let words = split_words(arguments);
    let word = |n: usize| words.get(n).cloned().unwrap_or_default();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let rest = &text[at..];
        if c == '\\' && rest[1..].starts_with('$') {
            out.push('$');
            chars.next();
        } else if let Some(after) = rest.strip_prefix("$ARGUMENTS") {
            let (value, used) = match indexed(after) {
                Some((n, len)) => (word(n), "$ARGUMENTS".len() + len),
                None => (arguments.to_owned(), "$ARGUMENTS".len()),
            };
            out.push_str(&value);
            skip(&mut chars, used - 1);
        } else if c == '$' && rest[1..].starts_with(|d: char| d.is_ascii_digit()) {
            let digits = rest[1..].chars().take_while(char::is_ascii_digit).count();
            out.push_str(&word(rest[1..=digits].parse().unwrap_or(usize::MAX)));
            skip(&mut chars, digits);
        } else {
            out.push(c);
        }
    }
    out
}

/// `[N]` at the start of `text`: N and the bracket's length.
fn indexed(text: &str) -> Option<(usize, usize)> {
    let inner = text.strip_prefix('[')?;
    let end = inner.find(']')?;
    let n = inner[..end].parse().ok()?;
    Some((n, end + 2))
}

fn skip(chars: &mut std::iter::Peekable<std::str::CharIndices>, n: usize) {
    for _ in 0..n {
        chars.next();
    }
}

/// Words as a shell splits them: on whitespace, with quotes grouping.
fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}
