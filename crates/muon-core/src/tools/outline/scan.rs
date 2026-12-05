//! Masking for brace languages: every comment and the contents of every
//! string become spaces, so braces, semicolons and keywords inside them
//! can't confuse the structure pass. Lines keep their character count and
//! line numbers stay the same.

/// The comment and literal syntax of one brace language.
#[derive(Debug, Clone, Copy)]
pub(super) struct Syntax {
    /// Rust: block comments nest, `r#"…"#` raw strings, `'a` lifetimes next to `'a'` chars.
    pub rust: bool,
    /// What a backtick starts.
    pub backtick: Backtick,
    /// JavaScript: `/…/` regular expression literals.
    pub regex_literals: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Backtick {
    /// Not special.
    Plain,
    /// Go: a raw string, no escapes, may span lines.
    Raw,
    /// JavaScript: a template literal with `${…}` expressions.
    Template,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Code,
    BlockComment(u32),
    /// A quoted string or char; `multiline` strings survive a line end.
    Quoted {
        quote: char,
        multiline: bool,
    },
    /// Rust `r#"…"#` with this many hashes.
    RawString(usize),
    /// Go raw string.
    Backticks,
    /// JavaScript template literal text. Expressions inside it are masked too.
    Template,
    Regex {
        in_class: bool,
    },
}

/// `text` split into lines with comments and literal contents blanked.
pub(super) fn mask(text: &str, syntax: Syntax) -> Vec<String> {
    let mut state = State::Code;
    // Open `${` expressions of the template literals we're inside, as brace depths.
    let mut templates: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let chars: Vec<char> = line.chars().collect();
        let mut masked = String::with_capacity(line.len());
        let mut i = 0;
        // The last character of code before `i` that isn't whitespace, for regex detection.
        let mut previous: Option<char> = None;
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            match state {
                State::Code => {
                    let in_expression = !templates.is_empty();
                    let blank = |masked: &mut String, ch: char| {
                        masked.push(if in_expression { ' ' } else { ch })
                    };
                    if c == '/' && next == Some('/') {
                        // The rest of the line is a comment.
                        masked.extend(std::iter::repeat_n(' ', chars.len() - i));
                        break;
                    } else if c == '/' && next == Some('*') {
                        state = State::BlockComment(1);
                        masked.push_str("  ");
                        i += 2;
                        continue;
                    } else if c == '"' {
                        state = State::Quoted {
                            quote: '"',
                            multiline: syntax.rust,
                        };
                        blank(&mut masked, c);
                    } else if c == '\'' && syntax.rust {
                        match rust_char_len(&chars[i..]) {
                            Some(len) => {
                                blank(&mut masked, '\'');
                                masked.extend(std::iter::repeat_n(' ', len - 2));
                                blank(&mut masked, '\'');
                                i += len;
                                previous = Some('\'');
                                continue;
                            }
                            None => blank(&mut masked, c), // A lifetime.
                        }
                    } else if c == '\'' {
                        state = State::Quoted {
                            quote: '\'',
                            multiline: false,
                        };
                        blank(&mut masked, c);
                    } else if c == '`' && syntax.backtick == Backtick::Raw {
                        state = State::Backticks;
                        blank(&mut masked, c);
                    } else if c == '`' && syntax.backtick == Backtick::Template {
                        state = State::Template;
                        masked.push(' ');
                    } else if syntax.rust
                        && let Some(hashes) = raw_string_start(&chars, i)
                    {
                        // `r`, optional `b`, the hashes and the quote.
                        let prefix = chars[i..].iter().take_while(|ch| **ch != '"').count() + 1;
                        masked.extend(std::iter::repeat_n(' ', prefix));
                        state = State::RawString(hashes);
                        i += prefix;
                        continue;
                    } else if c == '/' && syntax.regex_literals && starts_regex(previous, next) {
                        state = State::Regex { in_class: false };
                        blank(&mut masked, c);
                    } else if in_expression && c == '{' {
                        *templates.last_mut().expect("in a template") += 1;
                        masked.push(' ');
                    } else if in_expression && c == '}' {
                        let depth = templates.last_mut().expect("in a template");
                        if *depth == 0 {
                            templates.pop();
                            state = State::Template;
                        } else {
                            *depth -= 1;
                        }
                        masked.push(' ');
                    } else {
                        blank(&mut masked, c);
                    }
                    if !c.is_whitespace() {
                        previous = Some(c);
                    }
                }
                State::BlockComment(depth) => {
                    if c == '*' && next == Some('/') {
                        state = if depth > 1 {
                            State::BlockComment(depth - 1)
                        } else {
                            State::Code
                        };
                        masked.push_str("  ");
                        i += 2;
                        continue;
                    }
                    if syntax.rust && c == '/' && next == Some('*') {
                        state = State::BlockComment(depth + 1);
                        masked.push_str("  ");
                        i += 2;
                        continue;
                    }
                    masked.push(' ');
                }
                State::Quoted { quote, .. } => {
                    if c == '\\' {
                        masked.push(' ');
                        if next.is_some() {
                            masked.push(' ');
                        }
                        i += 2;
                        continue;
                    }
                    if c == quote {
                        state = State::Code;
                        masked.push(if templates.is_empty() { c } else { ' ' });
                        previous = Some(c);
                    } else {
                        masked.push(' ');
                    }
                }
                State::RawString(hashes) => {
                    let closes = c == '"'
                        && chars.len() >= i + 1 + hashes
                        && chars[i + 1..i + 1 + hashes].iter().all(|h| *h == '#');
                    if closes {
                        masked.push('"');
                        masked.extend(std::iter::repeat_n(' ', hashes));
                        i += 1 + hashes;
                        state = State::Code;
                        previous = Some('"');
                        continue;
                    }
                    masked.push(' ');
                }
                State::Backticks => {
                    if c == '`' {
                        state = State::Code;
                        masked.push('`');
                        previous = Some('`');
                    } else {
                        masked.push(' ');
                    }
                }
                State::Template => {
                    if c == '\\' {
                        masked.push(' ');
                        if next.is_some() {
                            masked.push(' ');
                        }
                        i += 2;
                        continue;
                    }
                    if c == '`' {
                        state = State::Code;
                        previous = Some('`');
                    } else if c == '$' && next == Some('{') {
                        templates.push(0);
                        state = State::Code;
                        masked.push_str("  ");
                        i += 2;
                        continue;
                    }
                    masked.push(' ');
                }
                State::Regex { in_class } => {
                    if c == '\\' {
                        masked.push(' ');
                        if next.is_some() {
                            masked.push(' ');
                        }
                        i += 2;
                        continue;
                    }
                    state = match c {
                        '[' => State::Regex { in_class: true },
                        ']' => State::Regex { in_class: false },
                        '/' if !in_class => {
                            previous = Some('/');
                            State::Code
                        }
                        _ => state,
                    };
                    masked.push(if state == State::Code { '/' } else { ' ' });
                }
            }
            i += 1;
        }
        // Strings that can't span lines end with it, so one stray quote
        // doesn't blank the rest of the file.
        match state {
            State::Quoted {
                multiline: false, ..
            }
            | State::Regex { .. } => state = State::Code,
            _ => {}
        }
        out.push(masked);
    }
    out
}

/// The length of a Rust char literal starting at `chars[0] == '\''`, or
/// `None` when it's a lifetime or label (`'a`, `'static`).
fn rust_char_len(chars: &[char]) -> Option<usize> {
    match chars.get(1)? {
        '\\' => {
            // `'\n'`, `'\''`, `'\u{1F600}'`: up to the next unescaped quote.
            let close = chars[3..].iter().position(|c| *c == '\'')?;
            Some(close + 4)
        }
        _ if chars.get(2) == Some(&'\'') => Some(3),
        _ => None,
    }
}

/// The hash count when a Rust raw string (`r"`, `r#"`, `br#"`) starts at `i`.
fn raw_string_start(chars: &[char], i: usize) -> Option<usize> {
    let after_ident = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
    if after_ident {
        return None;
    }
    let mut j = i;
    if chars.get(j) == Some(&'b') {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let hashes = chars[j..].iter().take_while(|c| **c == '#').count();
    (chars.get(j + hashes) == Some(&'"')).then_some(hashes)
}

/// Whether a `/` between `previous` and `next` starts a regex rather than
/// dividing. JSX's `/>` and `</` are tags, not regexes.
fn starts_regex(previous: Option<char>, next: Option<char>) -> bool {
    if next == Some('>') || previous == Some('<') {
        return false;
    }
    match previous {
        None => true,
        Some(c) => "(,=:[!&|?{};+-*%>~^".contains(c),
    }
}

/// The brace depth at the start of each masked line.
pub(super) fn depths(lines: &[String]) -> Vec<usize> {
    let mut depth = 0usize;
    lines
        .iter()
        .map(|line| {
            let start = depth;
            for c in line.chars() {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
            }
            start
        })
        .collect()
}

/// The last line (0-based) of the declaration starting on `lines[first]`
/// at brace depth `depth`: where its block closes, or the `;` that ends it.
/// Without `semicolons`, a line that ends at the declaration's depth with
/// nothing left open, and that the next line doesn't continue, ends it too.
pub(super) fn declaration_end(
    lines: &[String],
    first: usize,
    depth: usize,
    semicolons: bool,
) -> usize {
    let mut braces = depth;
    let mut brackets = 0usize;
    for (j, line) in lines.iter().enumerate().skip(first) {
        for c in line.chars() {
            match c {
                '{' => braces += 1,
                '}' if braces == depth => {
                    // The enclosing block closed before this declaration ended.
                    return j.saturating_sub(1).max(first);
                }
                '}' => {
                    braces -= 1;
                    if braces == depth && brackets == 0 {
                        return j;
                    }
                }
                '(' | '[' => brackets += 1,
                ')' | ']' => brackets = brackets.saturating_sub(1),
                ';' if braces == depth && brackets == 0 => return j,
                _ => {}
            }
        }
        if !semicolons && braces == depth && brackets == 0 && !continues(lines, j) {
            return j;
        }
    }
    lines.len().saturating_sub(1)
}

/// Whether the statement on `lines[j]` goes on past the line end.
fn continues(lines: &[String], j: usize) -> bool {
    let trimmed = lines[j].trim_end();
    if trimmed
        .chars()
        .last()
        .is_none_or(|c| "=,([{.+-*/%&|?:<>!\\".contains(c))
    {
        return true;
    }
    let Some(next) = lines[j + 1..]
        .iter()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
    else {
        return false;
    };
    next.starts_with(|c: char| "{.)]?:=|&+-*/,<>".contains(c))
        || ["where", "extends", "implements", "->", "=>"]
            .iter()
            .any(|word| next.starts_with(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUST: Syntax = Syntax {
        rust: true,
        backtick: Backtick::Plain,
        regex_literals: false,
    };
    const JS: Syntax = Syntax {
        rust: false,
        backtick: Backtick::Template,
        regex_literals: true,
    };

    #[test]
    fn masks_comments_and_strings_but_not_code() {
        let lines = mask(
            "let s = \"{\"; // }\nlet c = '{'; let l: &'a str = r#\"}\"#;\n/* { /* } */ */ fn x() {}",
            RUST,
        );
        assert_eq!(depths(&lines), vec![0, 0, 0]);
        assert!(lines[2].contains("fn x() {}"));
        assert!(lines[1].contains("&'a str"));
        assert_eq!(
            lines[0].chars().count(),
            "let s = \"{\"; // }".chars().count()
        );
    }

    #[test]
    fn masks_template_literals_and_regexes() {
        let lines = mask(
            "const a = `x ${ {b: 1}.b } {`;\nconst r = /[{]/g; const q = a / 2;\nfunction f() {",
            JS,
        );
        assert_eq!(depths(&lines), vec![0, 0, 0]);
        assert!(lines[1].contains("a / 2"));
    }

    #[test]
    fn jsx_tags_are_not_regexes() {
        let lines = mask(
            "{ok && <Button onClick={go} />}\n<a>{x}</a>\n<>{y}</>\nconst z = 1;",
            JS,
        );
        assert_eq!(depths(&lines), vec![0, 0, 0, 0]);
    }

    #[test]
    fn finds_where_a_declaration_ends() {
        let lines = mask(
            "fn a(\n    x: u32,\n) -> u32\nwhere\n    T: X,\n{\n    x\n}\nconst B: u32 = 1;\n",
            RUST,
        );
        assert_eq!(declaration_end(&lines, 0, 0, true), 7);
        assert_eq!(declaration_end(&lines, 8, 0, true), 8);

        let lines = mask(
            "const a = 1\nconst b = [\n  1,\n]\nfunction f()\n{\n}\n",
            JS,
        );
        assert_eq!(declaration_end(&lines, 0, 0, false), 0);
        assert_eq!(declaration_end(&lines, 1, 0, false), 3);
        assert_eq!(declaration_end(&lines, 4, 0, false), 6);
    }
}
