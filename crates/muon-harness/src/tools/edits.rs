//! Applying `edit_file` replacements to a file's text, all or nothing.
//!
//! A replacement's `old_string` should match exactly. One match is
//! replaced; several need `replace_all`, unless exactly one of them lies in
//! lines the agent has read (or written), which is the one it was looking
//! at. Without an exact match, a forgiving one is used if it's the only one
//! (`loose_match`), and a miss says what to look at. A file with CRLF line
//! ends keeps them: the model reads lines without the `\r`.

use serde::Deserialize;

use super::loose_match::{self, Loose};
use super::reads::{self, Hunk};

#[derive(Debug, Clone, Deserialize)]
pub struct Replacement {
    #[serde(alias = "old")]
    pub old_string: String,
    #[serde(alias = "new")]
    pub new_string: String,
    #[serde(default)]
    pub replace_all: bool,
}

/// The text after every replacement, and where each one landed.
#[derive(Debug)]
pub struct Applied {
    pub text: String,
    /// In the order applied; each in line numbers of the text it changed.
    pub hunks: Vec<Hunk>,
    /// What the agent should know about how they applied.
    pub notes: Vec<String>,
}

/// Apply `replacements` to `text` in order. `known` holds the lines of
/// `text` the agent has seen, used to pick among several matches. The
/// error names the replacement that failed; nothing is applied then.
pub fn apply(
    text: &str,
    replacements: &[Replacement],
    mut known: Vec<(usize, usize)>,
    shown: &str,
) -> Result<Applied, String> {
    let mut text = text.to_owned();
    let mut hunks = Vec::new();
    let mut notes = Vec::new();
    let crlf = text.contains("\r\n");
    for (n, replacement) in replacements.iter().enumerate() {
        let label = if replacements.len() > 1 {
            format!("Edit {} of {}: ", n + 1, replacements.len())
        } else {
            String::new()
        };
        let unchanged = if replacements.len() > 1 {
            " Nothing was changed."
        } else {
            ""
        };
        if replacement.old_string.is_empty() {
            return Err(format!("{label}old_string is empty.{unchanged}"));
        }
        if replacement.old_string == replacement.new_string {
            return Err(format!(
                "{label}old_string and new_string are identical.{unchanged}"
            ));
        }
        let (old, new) = match crlf {
            true => (
                with_crlf(&replacement.old_string),
                with_crlf(&replacement.new_string),
            ),
            false => (
                replacement.old_string.clone(),
                replacement.new_string.clone(),
            ),
        };
        let mut matches: Vec<(usize, usize)> = text
            .match_indices(old.as_str())
            .map(|(at, _)| (at, old.len()))
            .collect();
        if matches.is_empty() {
            match loose_match::find(&text, &old) {
                Loose::One(range, leniency) => {
                    notes.push(format!(
                        "{label}old_string matched only after {}.",
                        leniency.describe()
                    ));
                    matches.push((range.start, range.len()));
                }
                Loose::Several(count, leniency) => {
                    return Err(format!(
                        "{label}old_string isn't in {shown} as written; after {}, it matches \
                         {count} times. Copy the exact text, with enough surrounding lines to \
                         pick one.{unchanged}",
                        leniency.describe()
                    ));
                }
                Loose::None => {
                    let hint = loose_match::miss_hint(&text, &old, &new)
                        .map(|hint| format!("\n{hint}"))
                        .unwrap_or_default();
                    return Err(format!(
                        "{label}old_string was not found in {shown}.{unchanged}{hint}"
                    ));
                }
            }
        }
        // The last line a match touches, counted from its first.
        let reach = Hunk::new(1, &old, "").old_end - 1;
        let chosen = match matches.len() {
            1 => matches,
            _ if replacement.replace_all => matches,
            count => {
                let lines: Vec<usize> = matches.iter().map(|(at, _)| line_of(&text, *at)).collect();
                let seen: Vec<(usize, usize)> = matches
                    .iter()
                    .zip(&lines)
                    .filter(|(_, line)| reads::covered(&known, **line, **line + reach))
                    .map(|(found, _)| *found)
                    .collect();
                if seen.len() == 1 {
                    seen
                } else {
                    let listed: Vec<String> = lines.iter().map(usize::to_string).collect();
                    return Err(format!(
                        "{label}old_string matches {count} times in {shown} (lines {}). Add \
                         surrounding lines to pick one, or set replace_all.{unchanged}",
                        listed.join(", ")
                    ));
                }
            }
        };
        // From the last match up, so earlier offsets and line numbers stay put.
        for (at, len) in chosen.into_iter().rev() {
            let hunk = Hunk::new(line_of(&text, at), &text[at..at + len], &new);
            text.replace_range(at..at + len, &new);
            known = reads::shift_known(&known, &hunk);
            hunks.push(hunk);
        }
    }
    Ok(Applied { text, hunks, notes })
}

/// `text` with CRLF line ends, for a file that uses them.
fn with_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

/// The 1-based line that byte `at` is on.
fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replace(old: &str, new: &str) -> Replacement {
        Replacement {
            old_string: old.into(),
            new_string: new.into(),
            replace_all: false,
        }
    }

    const TEXT: &str = "a\nx = 1\nb\nx = 1\nc\n";

    #[test]
    fn a_unique_match_needs_no_read() {
        let applied = apply(TEXT, &[replace("b", "B")], vec![], "f").unwrap();
        assert_eq!(applied.text, "a\nx = 1\nB\nx = 1\nc\n");
    }

    #[test]
    fn of_several_matches_the_one_read_is_used() {
        let applied = apply(TEXT, &[replace("x = 1", "x = 2")], vec![(3, 5)], "f").unwrap();
        assert_eq!(applied.text, "a\nx = 1\nb\nx = 2\nc\n");
        assert_eq!(applied.hunks[0].line, 4);
    }

    #[test]
    fn ambiguous_unread_or_both_read_matches_are_refused() {
        let unread = apply(TEXT, &[replace("x = 1", "x = 2")], vec![], "f").unwrap_err();
        assert_eq!(
            unread,
            "old_string matches 2 times in f (lines 2, 4). Add surrounding lines to pick one, or set replace_all."
        );
        assert!(apply(TEXT, &[replace("x = 1", "x = 2")], vec![(1, 5)], "f").is_err());
        let all = Replacement {
            replace_all: true,
            ..replace("x = 1", "x = 2")
        };
        assert_eq!(
            apply(TEXT, &[all], vec![], "f").unwrap().text,
            "a\nx = 2\nb\nx = 2\nc\n"
        );
    }

    #[test]
    fn several_edits_apply_in_order_or_not_at_all() {
        let edits = [
            replace("a\n", "a\nA1\nA2\n"),
            replace("c", "C"),
            replace("b", "B"),
        ];
        let applied = apply(TEXT, &edits, vec![], "f").unwrap();
        assert_eq!(applied.text, "a\nA1\nA2\nx = 1\nB\nx = 1\nC\n");
        assert_eq!(applied.hunks.len(), 3);

        let failing = [replace("c", "C"), replace("missing", "y")];
        let error = apply(TEXT, &failing, vec![], "f").unwrap_err();
        assert_eq!(
            error,
            "Edit 2 of 2: old_string was not found in f. Nothing was changed."
        );
    }

    #[test]
    fn a_read_range_follows_earlier_edits_in_the_same_call() {
        // Lines 4-5 were read; the first edit adds two lines above them.
        let edits = [replace("a\n", "a\nA1\nA2\n"), replace("x = 1", "x = 2")];
        let applied = apply(TEXT, &edits, vec![(4, 5)], "f").unwrap();
        assert_eq!(applied.text, "a\nA1\nA2\nx = 1\nb\nx = 2\nc\n");
    }

    #[test]
    fn crlf_files_keep_their_line_ends() {
        let text = "one\r\ntwo\r\nthree\r\n";
        let applied = apply(text, &[replace("one\ntwo\n", "1\n2\n2b\n")], vec![], "f").unwrap();
        assert_eq!(applied.text, "1\r\n2\r\n2b\r\nthree\r\n");
        assert_eq!((applied.hunks[0].line, applied.hunks[0].delta), (1, 1));
        // Within a line nothing changes; LF files stay LF.
        let applied = apply(text, &[replace("three", "3")], vec![], "f").unwrap();
        assert_eq!(applied.text, "one\r\ntwo\r\n3\r\n");
        let lf = apply("a\nb\n", &[replace("a\nb", "c\nd")], vec![], "f").unwrap();
        assert_eq!(lf.text, "c\nd\n");
    }

    #[test]
    fn a_forgiving_match_applies_only_when_unique() {
        let text = "msg = “don’t”\nend  \n";
        let applied = apply(
            text,
            &[replace("msg = \"don't\"", "msg = \"do\"")],
            vec![],
            "f",
        )
        .unwrap();
        assert_eq!(applied.text, "msg = \"do\"\nend  \n");
        assert_eq!(
            applied.notes,
            [
                "old_string matched only after treating typographic quotes, dashes and spaces as plain ones."
            ]
        );
        let applied = apply(text, &[replace("“don’t”\nend\n", "x\n")], vec![], "f").unwrap();
        assert_eq!(applied.text, "msg = x\n");
        assert!(applied.notes[0].contains("ignoring trailing whitespace"));

        let twice = "a = “x”\nb = 1\na = “x”\n";
        let error = apply(twice, &[replace("a = \"x\"", "a = 2")], vec![], "f").unwrap_err();
        assert_eq!(
            error,
            "old_string isn't in f as written; after treating typographic quotes, dashes and \
             spaces as plain ones, it matches 2 times. Copy the exact text, with enough \
             surrounding lines to pick one."
        );
        // Even replace_all doesn't take several forgiving matches.
        let all = Replacement {
            replace_all: true,
            ..replace("a = \"x\"", "a = 2")
        };
        assert!(apply(twice, &[all], vec![], "f").is_err());
    }

    #[test]
    fn a_miss_shows_the_closest_lines() {
        let text = "fn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n";
        let error = apply(
            text,
            &[replace(
                "    item.iter().sum();",
                "    items.iter().copied().sum()",
            )],
            vec![],
            "f",
        )
        .unwrap_err();
        assert_eq!(
            error,
            "old_string was not found in f.\nThe closest lines in the file:\n     2\t    items.iter().sum()"
        );
        let done = apply(
            text,
            &[replace("items.iter().count()", "items.iter().sum()")],
            vec![],
            "f",
        )
        .unwrap_err();
        assert!(
            done.ends_with("the edit may have been made already."),
            "{done}"
        );
    }
}
