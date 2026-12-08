//! Finding an `edit_file` `old_string` that doesn't match the file exactly.
//!
//! Models often retype text with typographic quotes, dashes or spaces where
//! the file has plain ones (or the reverse), or without trailing
//! whitespace the file has. Those differences are forgiven in two steps,
//! and a forgiving match is used only when it is the only one. When nothing
//! matches, the miss gets a hint: the new text is already there, the old
//! text carries `read_file`'s line numbers, or these are the closest lines.
//! The idea follows OpenCode's edit tool (MIT); the code is Muon's own.

use std::ops::Range;

/// A new_string shorter than this says nothing by being in the file.
const MIN_TELLING_CHARS: usize = 8;
/// The most lines a miss hint shows.
const MAX_HINT_LINES: usize = 12;
/// Lines less alike than this aren't worth showing as the closest.
const MIN_SIMILARITY: f64 = 0.5;
/// Lines compared for a hint, from the start of the file.
const MAX_SEARCHED_LINES: usize = 20_000;
/// The part of a line compared for a hint.
const MAX_COMPARED_CHARS: usize = 200;

/// How a forgiving match was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leniency {
    /// Typographic quotes, dashes and spaces read as plain ones.
    Typography,
    /// That, and trailing whitespace on each line ignored.
    TrailingWhitespace,
}

impl Leniency {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Typography => "treating typographic quotes, dashes and spaces as plain ones",
            Self::TrailingWhitespace => {
                "treating typographic quotes, dashes and spaces as plain ones and ignoring \
                 trailing whitespace"
            }
        }
    }
}

/// What forgiving matching found for `old` in `text`.
#[derive(Debug, PartialEq)]
pub enum Loose {
    /// No forgiving match either.
    None,
    /// One match, as a byte range of `text`.
    One(Range<usize>, Leniency),
    /// Several, so none is used.
    Several(usize, Leniency),
}

/// `old` in `text` once quotes, dashes and spaces are forgiven, then also
/// trailing whitespace; the first step that finds anything decides.
pub fn find(text: &str, old: &str) -> Loose {
    for leniency in [Leniency::Typography, Leniency::TrailingWhitespace] {
        let trim = leniency == Leniency::TrailingWhitespace;
        let haystack = Normalized::new(text, trim);
        let needle = Normalized::new(old, trim).text;
        if needle.is_empty() {
            continue;
        }
        let found: Vec<usize> = haystack
            .text
            .match_indices(&needle)
            .map(|(at, _)| at)
            .collect();
        match found.as_slice() {
            [] => continue,
            [at] => return Loose::One(haystack.original(*at, at + needle.len()), leniency),
            several => return Loose::Several(several.len(), leniency),
        }
    }
    Loose::None
}

/// Text with the differences a model makes when retyping it smoothed out,
/// and where each of its bytes came from in the original.
struct Normalized {
    text: String,
    /// For each byte of `text`, and one past its end, the original's offset.
    origin: Vec<usize>,
}

impl Normalized {
    fn new(original: &str, trim_trailing: bool) -> Self {
        let mut text = String::with_capacity(original.len());
        let mut origin = Vec::with_capacity(original.len() + 1);
        // Trailing blanks are held back until something other than a line end follows.
        let mut blanks: Vec<(usize, char)> = Vec::new();
        for (at, c) in original.char_indices() {
            let c = plain(c);
            if trim_trailing && (c == ' ' || c == '\t') {
                blanks.push((at, c));
                continue;
            }
            let line_end = c == '\n' || (c == '\r' && original[at..].starts_with("\r\n"));
            if !line_end || !trim_trailing {
                for (at, blank) in blanks.drain(..) {
                    push(&mut text, &mut origin, at, blank);
                }
            }
            blanks.clear();
            push(&mut text, &mut origin, at, c);
        }
        origin.push(original.len());
        Self { text, origin }
    }

    /// The original byte range of `start..end` of the normalized text.
    fn original(&self, start: usize, end: usize) -> Range<usize> {
        self.origin[start]..self.origin[end]
    }
}

fn push(text: &mut String, origin: &mut Vec<usize>, at: usize, c: char) {
    text.push(c);
    origin.extend(std::iter::repeat_n(at, c.len_utf8()));
}

/// A typographic quote, dash or space as its plain counterpart.
fn plain(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        '\u{00A0}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => ' ',
        c => c,
    }
}

/// Why `old` may have missed `text`, and what to look at instead.
pub fn miss_hint(text: &str, old: &str, new: &str) -> Option<String> {
    // A short new_string (a brace, a number) is in most files anyway.
    if new.trim().chars().count() >= MIN_TELLING_CHARS && text.contains(new) {
        return Some(
            "new_string is already in the file, so the edit may have been made already.".to_owned(),
        );
    }
    if has_line_numbers(old) {
        return Some(
            "old_string seems to start its lines with read_file's line numbers; leave them out."
                .to_owned(),
        );
    }
    closest_lines(text, old).map(|lines| format!("The closest lines in the file:\n{lines}"))
}

/// Every non-blank line starts like `read_file`'s output: spaces, a number, a tab.
fn has_line_numbers(old: &str) -> bool {
    let numbered = |line: &str| {
        let rest = line.trim_start_matches(' ');
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        digits > 0 && rest[digits..].starts_with('\t')
    };
    let mut lines = old.lines().filter(|l| !l.trim().is_empty()).peekable();
    lines.peek().is_some() && lines.all(numbered)
}

/// The run of file lines most like `old`'s first lines, numbered like
/// `read_file`, when any is alike enough.
fn closest_lines(text: &str, old: &str) -> Option<String> {
    let wanted: Vec<Vec<(char, char)>> = old
        .lines()
        .take(MAX_HINT_LINES)
        .map(|line| bigrams(line.trim()))
        .collect();
    let lines: Vec<&str> = text.lines().take(MAX_SEARCHED_LINES).collect();
    if wanted.is_empty() || lines.is_empty() {
        return None;
    }
    let have: Vec<Vec<(char, char)>> = lines.iter().map(|l| bigrams(l.trim())).collect();
    let span = wanted.len().min(lines.len());
    let (start, score) = (0..=lines.len() - span)
        .map(|start| {
            let total: f64 = (0..span)
                .map(|i| similarity(&have[start + i], &wanted[i]))
                .sum();
            (start, total / span as f64)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    if score < MIN_SIMILARITY {
        return None;
    }
    let shown = lines[start..start + span]
        .iter()
        .enumerate()
        .map(|(i, line)| format!("{:>6}\t{line}", start + i + 1))
        .collect::<Vec<_>>()
        .join("\n");
    Some(shown)
}

/// A line's character pairs, sorted, for comparing it with others.
fn bigrams(line: &str) -> Vec<(char, char)> {
    let chars: Vec<char> = line.chars().take(MAX_COMPARED_CHARS).collect();
    let mut pairs: Vec<(char, char)> = chars.windows(2).map(|w| (w[0], w[1])).collect();
    pairs.sort_unstable();
    pairs
}

/// How alike two lines are, from 0 to 1 (the Dice coefficient of their
/// character pairs). Two blank lines are alike.
fn similarity(a: &[(char, char)], b: &[(char, char)]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let (mut i, mut j, mut shared) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    2.0 * shared as f64 / (a.len() + b.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, old: &str) -> Option<(String, Leniency)> {
        match find(text, old) {
            Loose::One(range, leniency) => Some((text[range].to_owned(), leniency)),
            _ => None,
        }
    }

    #[test]
    fn typographic_quotes_dashes_and_spaces_match_plain_ones() {
        let text = "let s = “it’s – here”;\nnext\n";
        assert_eq!(
            found(text, "let s = \"it's - here\";"),
            Some(("let s = “it’s – here”;".into(), Leniency::Typography))
        );
        // And the other way round.
        assert_eq!(
            found("a\u{00A0}= 'x' - 1\n", "a = ‘x’ — 1").unwrap().0,
            "a\u{00A0}= 'x' - 1"
        );
    }

    #[test]
    fn trailing_whitespace_is_forgiven_next() {
        let text = "fn a() {  \n    b();\t\n}\n";
        let (matched, leniency) = found(text, "fn a() {\n    b();\n}").unwrap();
        assert_eq!(matched, "fn a() {  \n    b();\t\n}");
        assert_eq!(leniency, Leniency::TrailingWhitespace);
        // A CRLF file keeps its line ends; only the blanks before them are forgiven.
        let crlf = "x = 1 \r\ny = 2\r\n";
        assert_eq!(found(crlf, "x = 1\r\ny = 2").unwrap().0, "x = 1 \r\ny = 2");
        // Whitespace inside a line still counts.
        assert_eq!(find("a  b\n", "a b"), Loose::None);
    }

    #[test]
    fn a_forgiving_match_must_be_the_only_one() {
        let text = "say(“hi”);\nsay(“hi”);\n";
        assert_eq!(
            find(text, "say(\"hi\");"),
            Loose::Several(2, Leniency::Typography)
        );
    }

    #[test]
    fn misses_say_what_to_look_at() {
        let text = "fn main() {\n    let total = sum(&items);\n    print(total);\n}\n";
        assert_eq!(
            miss_hint(text, "print(total)", "print(total);\n").unwrap(),
            "new_string is already in the file, so the edit may have been made already."
        );
        let numbered = "     2\t    let total = sum(&items);\n     3\t    print(total);";
        assert!(
            miss_hint(text, numbered, "x")
                .unwrap()
                .contains("line numbers")
        );
        let hint = miss_hint(text, "    let totl = sum(&item);\n    prnt(total);", "x").unwrap();
        assert_eq!(
            hint,
            "The closest lines in the file:\n     2\t    let total = sum(&items);\n     3\t    print(total);"
        );
        assert_eq!(miss_hint(text, "nothing like it at all", "x"), None);
    }
}
