//! Updating a context document instead of rebuilding it: when that's
//! possible, what the context agent is asked, how its reply is read, and the
//! note running agents get. Pure.

use super::change::join_and;
use crate::protocol::ProjectContext;

/// Further behind than this, the document is rebuilt from scratch.
pub const MAX_INCREMENTAL_COMMITS: usize = 200;
/// Most commits listed in the update request.
pub const LOGGED_COMMITS: usize = 60;
/// Most characters of `git log --stat` in the update request.
pub const MAX_LOG_CHARS: usize = 12_000;
/// Most characters of the diff summary in the update request.
pub const MAX_DIFF_CHARS: usize = 6_000;
/// Most summary lines in a note.
const MAX_NOTE_LINES: usize = 4;

/// Starts every note about an updated document, so a newer one can replace it.
pub const NOTE_PREFIX: &str = "[Muon] Project context was updated";

/// The reply that means the document needs no change.
const UNCHANGED: &str = "UNCHANGED";

#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// Update the document from what changed since `base`.
    Incremental { base: String },
    /// Explore the project and write it anew.
    Full,
}

/// Whether `previous` can be updated, given how many commits it's behind
/// (`None` when that's unknown, e.g. its base commit is gone).
pub fn plan(previous: Option<&ProjectContext>, commits_behind: Option<usize>) -> Plan {
    let Some(previous) = previous.filter(|c| has_sections(&c.text)) else {
        return Plan::Full;
    };
    match (&previous.base_sha, commits_behind) {
        (Some(base), Some(behind)) if behind <= MAX_INCREMENTAL_COMMITS => {
            Plan::Incremental { base: base.clone() }
        }
        _ => Plan::Full,
    }
}

/// A document agents wrote has Markdown headings; one without them (a
/// seed, a stray reply) isn't worth updating.
fn has_sections(text: &str) -> bool {
    text.lines().any(|line| line.starts_with('#'))
}

/// What changed, as given to the context agent.
pub struct UpdateInput<'a> {
    pub reason: Option<&'a str>,
    pub previous: &'a str,
    pub commits: usize,
    pub log: &'a str,
    pub diff_summary: &'a str,
}

/// The first message of a context agent that updates a document.
pub fn request(input: &UpdateInput) -> String {
    let after = input
        .reason
        .map(|r| format!(" after {r}"))
        .unwrap_or_default();
    let commits = if input.commits == 1 {
        "1 commit".to_owned()
    } else {
        format!("{} commits", input.commits)
    };
    format!(
        "Update the context document for this project{after}.\n\n\
         The document as it is now:\n<previous_context>\n{previous}\n</previous_context>\n\n\
         What changed since it was written ({commits}, newest first):\n<git_log>\n{log}\n</git_log>\n\n\
         Files changed overall:\n<diff_summary>\n{diff}\n</diff_summary>\n\n\
         Change only the sections these changes affect; check the files when the log leaves you unsure. \
         Keep everything else exactly as it is. Reply with the complete updated document, then, after it, \
         a summary for agents already at work of what changed in the document, at most four short lines:\n\
         <changes>\n- …\n</changes>\n\n\
         If nothing in the document needs to change, reply with only {UNCHANGED}.",
        previous = input.previous.trim(),
        log = input.log.trim(),
        diff = input.diff_summary.trim(),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum UpdateReply {
    Unchanged,
    Updated {
        document: String,
        summary: Vec<String>,
    },
}

/// Split an update reply into the document and its summary of changes.
pub fn parse_reply(reply: &str, previous: &str) -> UpdateReply {
    let reply = reply.trim();
    if reply == UNCHANGED {
        return UpdateReply::Unchanged;
    }
    let (document, summary) = match reply.rfind("<changes>") {
        Some(start) => {
            let block = &reply[start + "<changes>".len()..];
            let block = block.split("</changes>").next().unwrap_or(block);
            (reply[..start].trim(), summary_lines(block))
        }
        None => (reply, Vec::new()),
    };
    match compare(previous, document) {
        UpdateReply::Updated { document, .. } if !summary.is_empty() => {
            UpdateReply::Updated { document, summary }
        }
        compared => compared,
    }
}

/// A new document against the previous one; the summary names the sections that changed.
pub fn compare(previous: &str, document: &str) -> UpdateReply {
    if document.is_empty() || document == previous.trim() {
        return UpdateReply::Unchanged;
    }
    UpdateReply::Updated {
        document: document.to_owned(),
        summary: fallback_summary(previous, document),
    }
}

fn summary_lines(block: &str) -> Vec<String> {
    block
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim())
        .filter(|l| !l.is_empty())
        .take(MAX_NOTE_LINES)
        .map(str::to_owned)
        .collect()
}

/// Without the agent's summary: which sections changed.
fn fallback_summary(previous: &str, document: &str) -> Vec<String> {
    let before = sections(previous);
    let changed: Vec<String> = sections(document)
        .into_iter()
        .filter(|section| !before.contains(section))
        .map(|(heading, _)| heading)
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }
    vec![format!("Updated sections: {}", join_and(&changed))]
}

/// (heading, body) for each Markdown section.
fn sections(text: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') {
            let heading = line.trim_start_matches('#').trim().to_owned();
            sections.push((heading, String::new()));
        } else if let Some((_, body)) = sections.last_mut() {
            body.push_str(line.trim_end());
            body.push('\n');
        }
    }
    for (_, body) in &mut sections {
        *body = body.trim().to_owned();
    }
    sections
}

/// "merging `a`", "merging `a` and `b`", "merging `a` and new commits on `main`",
/// "merging `a` and 2 other changes".
pub fn combined_reason(reasons: &[String]) -> Option<String> {
    const MERGING: &str = "merging ";
    if reasons.len() > 1 && reasons.iter().all(|r| r.starts_with(MERGING)) {
        let branches: Vec<String> = reasons
            .iter()
            .map(|r| r[MERGING.len()..].to_owned())
            .collect();
        let shown = match branches.as_slice() {
            [_, _] | [_, _, _] => join_and(&branches),
            [first, rest @ ..] => format!("{first} and {} other branches", rest.len()),
            _ => unreachable!("more than one reason"),
        };
        return Some(format!("{MERGING}{shown}"));
    }
    match reasons {
        [] => None,
        [_] | [_, _] => Some(join_and(reasons)),
        [first, rest @ ..] => Some(format!("{first} and {} other changes", rest.len())),
    }
}

/// The note running agents get: what happened, the gist, and where the full document is.
pub fn note(reason: Option<&str>, summary: &[String]) -> String {
    let after = reason.map(|r| format!(" after {r}")).unwrap_or_default();
    let mut note = format!("{NOTE_PREFIX}{after}.");
    for line in summary.iter().take(MAX_NOTE_LINES) {
        note.push_str(&format!("\n- {line}"));
    }
    note.push_str(
        "\nNew threads start with the full document. Your branch may not have these changes yet.",
    );
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "## What this is\nA demo.\n\n## Commands\n- `make test`";

    fn context(text: &str, base: Option<&str>) -> ProjectContext {
        ProjectContext {
            text: text.into(),
            updated_at: 0,
            agent_id: None,
            base_sha: base.map(str::to_owned),
            reason: None,
            by: None,
        }
    }

    #[test]
    fn updates_a_recent_document_and_rebuilds_a_stale_or_missing_one() {
        let recent = context(DOC, Some("abc"));
        assert_eq!(
            plan(Some(&recent), Some(3)),
            Plan::Incremental { base: "abc".into() }
        );
        assert_eq!(
            plan(Some(&recent), Some(MAX_INCREMENTAL_COMMITS)),
            Plan::Incremental { base: "abc".into() }
        );
        assert_eq!(
            plan(Some(&recent), Some(MAX_INCREMENTAL_COMMITS + 1)),
            Plan::Full,
            "too stale"
        );
        assert_eq!(plan(Some(&recent), None), Plan::Full, "base commit gone");
        assert_eq!(plan(None, Some(1)), Plan::Full, "missing");
        assert_eq!(
            plan(Some(&context(DOC, None)), Some(1)),
            Plan::Full,
            "no base"
        );
        let seed = context("> Build a habit tracker", Some("abc"));
        assert_eq!(
            plan(Some(&seed), Some(1)),
            Plan::Full,
            "no sections to update"
        );
    }

    #[test]
    fn the_request_carries_the_document_and_the_log() {
        let text = request(&UpdateInput {
            reason: Some("merging `muon/web`"),
            previous: DOC,
            commits: 2,
            log: "abc1 Add web app\n web/package.json | 12 +",
            diff_summary: " web/package.json (new) | 12 +",
        });
        assert!(
            text.starts_with(
                "Update the context document for this project after merging `muon/web`."
            )
        );
        assert!(text.contains(&format!("<previous_context>\n{DOC}\n</previous_context>")));
        assert!(text.contains("(2 commits, newest first)"));
        assert!(text.contains("<git_log>\nabc1 Add web app"));
        assert!(text.contains("web/package.json (new)"));
    }

    #[test]
    fn replies_split_into_document_and_summary() {
        let reply = format!(
            "{DOC}\n- `pnpm test`\n\n<changes>\n- Added `pnpm test`\n- New `web/` app\n</changes>"
        );
        assert_eq!(
            parse_reply(&reply, DOC),
            UpdateReply::Updated {
                document: format!("{DOC}\n- `pnpm test`"),
                summary: vec!["Added `pnpm test`".into(), "New `web/` app".into()],
            }
        );
        assert_eq!(parse_reply("  UNCHANGED\n", DOC), UpdateReply::Unchanged);
        assert_eq!(
            parse_reply(&format!("{DOC}\n<changes>\n</changes>"), DOC),
            UpdateReply::Unchanged
        );
    }

    #[test]
    fn without_a_summary_the_changed_sections_are_named() {
        let updated = "## What this is\nA demo.\n\n## Commands\n- `just test`\n\n## Gotchas\nNone.";
        assert_eq!(
            parse_reply(updated, DOC),
            UpdateReply::Updated {
                document: updated.into(),
                summary: vec!["Updated sections: Commands and Gotchas".into()],
            }
        );
    }

    #[test]
    fn reasons_combine_and_notes_stay_short() {
        let reasons = |list: &[&str]| list.iter().map(|r| (*r).to_owned()).collect::<Vec<_>>();
        assert_eq!(combined_reason(&[]), None);
        assert_eq!(
            combined_reason(&reasons(&["merging `a`", "merging `b`"])).unwrap(),
            "merging `a` and `b`"
        );
        let four = reasons(&["merging `a`", "merging `b`", "merging `c`", "merging `d`"]);
        assert_eq!(
            combined_reason(&four).unwrap(),
            "merging `a` and 3 other branches"
        );
        assert_eq!(
            combined_reason(&reasons(&["merging `a`", "new commits on `main`"])).unwrap(),
            "merging `a` and new commits on `main`"
        );
        assert_eq!(
            combined_reason(&reasons(&["merging `a`", "x", "y"])).unwrap(),
            "merging `a` and 2 other changes"
        );

        let lines: Vec<String> = (1..=6).map(|i| format!("line {i}")).collect();
        let note = note(Some("merging `a`"), &lines);
        assert!(
            note.starts_with("[Muon] Project context was updated after merging `a`.\n- line 1")
        );
        assert!(note.contains("- line 4") && !note.contains("line 5"));
    }
}
