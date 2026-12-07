//! Applying `edit_file` replacements to a file's text, all or nothing.
//!
//! A replacement's `old_string` must match exactly. One match is replaced;
//! several need `replace_all`, unless exactly one of them lies in lines
//! the agent has read (or written), which is the one it was looking at.

use serde::Deserialize;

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
        let old = replacement.old_string.as_str();
        if old.is_empty() {
            return Err(format!("{label}old_string is empty.{unchanged}"));
        }
        if old == replacement.new_string {
            return Err(format!(
                "{label}old_string and new_string are identical.{unchanged}"
            ));
        }
        let matches: Vec<usize> = text.match_indices(old).map(|(at, _)| at).collect();
        // The last line a match touches, counted from its first.
        let reach = Hunk::new(1, old, "").old_end - 1;
        let chosen = match matches.len() {
            0 => {
                return Err(format!(
                    "{label}old_string was not found in {shown}.{unchanged}"
                ));
            }
            1 => matches,
            _ if replacement.replace_all => matches,
            count => {
                let lines: Vec<usize> = matches.iter().map(|at| line_of(&text, *at)).collect();
                let seen: Vec<usize> = matches
                    .iter()
                    .zip(&lines)
                    .filter(|(_, line)| reads::covered(&known, **line, **line + reach))
                    .map(|(at, _)| *at)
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
        for at in chosen.into_iter().rev() {
            let hunk = Hunk::new(line_of(&text, at), old, &replacement.new_string);
            text.replace_range(at..at + old.len(), &replacement.new_string);
            known = reads::shift_known(&known, &hunk);
            hunks.push(hunk);
        }
    }
    Ok(Applied { text, hunks })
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
}
