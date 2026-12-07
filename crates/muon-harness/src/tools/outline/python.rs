//! Python outlines: `def` and `class` blocks by indentation, methods inside
//! classes, decorators included, and top-level CONSTANTS. Strings
//! (triple-quoted too), comments and bracketed continuation lines never
//! count as the start of a statement.

use std::sync::LazyLock;

use regex::Regex;

use super::{MAX_DEPTH, Symbol};

/// One source line as the outline sees it.
struct Line {
    /// Comments and string contents blanked.
    code: String,
    /// It continues a statement from an earlier line (open bracket or string).
    continued: bool,
}

impl Line {
    fn is_statement(&self) -> bool {
        !self.continued && !self.code.trim().is_empty()
    }

    fn indent(&self) -> usize {
        self.code.len() - self.code.trim_start().len()
    }
}

pub(super) fn outline(text: &str) -> Vec<Symbol> {
    let lines = scan(text);
    let mut symbols = Vec::new();
    collect(&lines, 0..lines.len(), 0, 0, &mut symbols);
    symbols
}

fn collect(
    lines: &[Line],
    range: std::ops::Range<usize>,
    indent: usize,
    level: usize,
    out: &mut Vec<Symbol>,
) {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:async\s+)?(def|class)\s+([A-Za-z_]\w*)").expect("valid pattern")
    });
    static CONSTANT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^([A-Z][A-Z0-9_]*)\s*(?::[^=]+)?=[^=]").expect("valid pattern")
    });
    let mut i = range.start;
    while i < range.end {
        let line = &lines[i];
        if !line.is_statement() || line.indent() != indent {
            i += 1;
            continue;
        }
        let code = line.code.trim();
        let (kind, name) = if let Some(c) = BLOCK.captures(code) {
            (
                if &c[1] == "class" { "class" } else { "def" },
                c[2].to_owned(),
            )
        } else if let Some(c) = CONSTANT.captures(code).filter(|_| level == 0) {
            ("const", c[1].to_owned())
        } else {
            i += 1;
            continue;
        };
        let end = block_end(lines, i, indent).min(range.end - 1);
        let start = decorators_start(lines, i, indent);
        out.push(Symbol {
            kind,
            name,
            start: start + 1,
            end: end + 1,
            level,
        });
        if kind == "class"
            && level + 1 < MAX_DEPTH
            && let Some(body) = lines[i + 1..=end].iter().find(|l| l.is_statement())
        {
            collect(lines, i + 1..end + 1, body.indent(), level + 1, out);
        }
        i = end + 1;
    }
}

/// The last line of the block that starts at `first` with `indent`.
fn block_end(lines: &[Line], first: usize, indent: usize) -> usize {
    let mut last = first;
    for (j, line) in lines.iter().enumerate().skip(first + 1) {
        if line.is_statement() && line.indent() <= indent {
            break;
        }
        if !line.code.trim().is_empty() || line.continued {
            last = j;
        }
    }
    last
}

/// Where the decorators right above `line` start.
fn decorators_start(lines: &[Line], line: usize, indent: usize) -> usize {
    let mut start = line;
    while start > 0 {
        let above = &lines[start - 1];
        if above.is_statement() && above.indent() == indent && above.code.trim().starts_with('@') {
            start -= 1;
        } else {
            break;
        }
    }
    start
}

fn scan(text: &str) -> Vec<Line> {
    // The open string (its quote and whether it's triple) and bracket depth carried across lines.
    let mut string: Option<(char, bool)> = None;
    let mut brackets = 0usize;
    text.lines()
        .map(|source| {
            let continued = string.is_some() || brackets > 0;
            let chars: Vec<char> = source.chars().collect();
            let mut code = String::with_capacity(source.len());
            let mut i = 0;
            while i < chars.len() {
                let c = chars[i];
                match string {
                    Some((quote, triple)) => {
                        if c == '\\' {
                            code.push_str(if i + 1 < chars.len() { "  " } else { " " });
                            i += 2;
                            continue;
                        }
                        let closes = c == quote
                            && (!triple
                                || (chars.get(i + 1) == Some(&quote)
                                    && chars.get(i + 2) == Some(&quote)));
                        if closes {
                            let width = if triple { 3 } else { 1 };
                            code.extend(std::iter::repeat_n(quote, width));
                            string = None;
                            i += width;
                            continue;
                        }
                        code.push(' ');
                    }
                    None => match c {
                        '#' => {
                            code.extend(std::iter::repeat_n(' ', chars.len() - i));
                            break;
                        }
                        '"' | '\'' => {
                            let triple =
                                chars.get(i + 1) == Some(&c) && chars.get(i + 2) == Some(&c);
                            string = Some((c, triple));
                            let width = if triple { 3 } else { 1 };
                            code.extend(std::iter::repeat_n(c, width));
                            i += width;
                            continue;
                        }
                        '(' | '[' | '{' => {
                            brackets += 1;
                            code.push(c);
                        }
                        ')' | ']' | '}' => {
                            brackets = brackets.saturating_sub(1);
                            code.push(c);
                        }
                        _ => code.push(c),
                    },
                }
                i += 1;
            }
            // Only triple-quoted strings span lines.
            if string.is_some_and(|(_, triple)| !triple) {
                string = None;
            }
            Line { code, continued }
        })
        .collect()
}
