//! Guessing a subagent's tier from how its parent describes the work, for
//! `task` calls without a `tier` (or with `auto`). Cheap and deterministic:
//! words in the description, then in the start of the prompt.
//!
//! Mechanical work (searching, reading, summarizing, renaming, formatting,
//! boilerplate) is `fast`; implementing, fixing and investigating is
//! `standard`; design and the genuinely hard kinds of bugs are `frontier`.
//! When words of several tiers appear, the larger tier wins, so a guess errs
//! toward the more capable model. No signal means `standard`.

use crate::provider::Tier;

/// How much of the prompt is read when the description says nothing: its
/// opening states the job; the rest is context full of incidental words.
const PROMPT_HEAD_CHARS: usize = 300;

/// Below this many levels of subagents, work is narrow enough that a guess
/// never asks for the frontier tier.
const FRONTIER_MAX_DEPTH: usize = 1;

/// Words naming work of each tier, largest tier first. A trailing `*`
/// matches any word starting with the rest; other words match whole.
/// Two-word entries match adjacent words.
const SIGNALS: [(Tier, &[&str]); 3] = [
    (
        Tier::Frontier,
        &[
            "architect*",
            "design*",
            "root cause",
            "race",
            "races",
            "deadlock*",
            "concurren*",
            "secur*",
            "vulnerab*",
            "tricky",
            "subtle",
            "prove",
            "proof",
        ],
    ),
    (
        Tier::Standard,
        &[
            "implement*",
            "fix",
            "fixes",
            "fixing",
            "debug*",
            "refactor*",
            "analy*",
            "investigat*",
            "review*",
            "migrat*",
            "port",
            "optimi*",
            "diagnos*",
        ],
    ),
    (
        Tier::Fast,
        &[
            "search*",
            "find",
            "finds",
            "finding",
            "locat*",
            "grep",
            "list",
            "lists",
            "listing",
            "read",
            "reads",
            "reading",
            "summar*",
            "renam*",
            "format*",
            "boilerplate",
            "lint",
            "collect*",
            "count",
            "scan*",
            "extract*",
            "explor*",
            "map",
            "inventory",
            "catalog*",
            "gather*",
            "fetch",
            "lookup",
            "look up",
            "look for",
            "typo",
            "typos",
            "where is",
            "where are",
        ],
    ),
];

/// The tier for a subagent `depth` levels below its thread whose parent
/// described its job as `description` and `prompt`.
pub(crate) fn auto_tier(description: &str, prompt: &str, depth: usize) -> Tier {
    let head: String = prompt.chars().take(PROMPT_HEAD_CHARS).collect();
    let tier = signal(description)
        .or_else(|| signal(&head))
        .unwrap_or(Tier::Standard);
    if depth > FRONTIER_MAX_DEPTH {
        tier.min(Tier::Standard)
    } else {
        tier
    }
}

/// The largest tier `text` names work of, if any.
fn signal(text: &str) -> Option<Tier> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    SIGNALS
        .iter()
        .find(|(_, signals)| signals.iter().any(|s| mentions(&words, s)))
        .map(|(tier, _)| *tier)
}

fn mentions(words: &[&str], signal: &str) -> bool {
    let parts: Vec<&str> = signal.split(' ').collect();
    words.windows(parts.len()).any(|window| {
        window
            .iter()
            .zip(&parts)
            .all(|(word, part)| matches(word, part))
    })
}

fn matches(word: &str, part: &str) -> bool {
    match part.strip_suffix('*') {
        Some(stem) => word.starts_with(stem),
        None => word == part,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tier(description: &str) -> Tier {
        auto_tier(description, "", 1)
    }

    #[test]
    fn mechanical_work_is_fast() {
        for description in [
            "Find the tests",
            "Map the API",
            "Search for callers of parse",
            "Summarize the changelog",
            "Rename userId to accountId",
            "Format the SQL files",
            "List unused dependencies",
            "Where is auth configured",
            "Write boilerplate for the routes",
        ] {
            assert_eq!(tier(description), Tier::Fast, "{description}");
        }
    }

    #[test]
    fn ordinary_engineering_is_standard() {
        for description in [
            "Implement the settings page",
            "Fix the flaky checkout test",
            "Debug the login redirect",
            "Refactor the parser",
            "Review the migration",
            "Add a dark theme",
        ] {
            assert_eq!(tier(description), Tier::Standard, "{description}");
        }
    }

    #[test]
    fn hard_reasoning_is_frontier() {
        for description in [
            "Design the sync protocol",
            "Find the root cause of the crash",
            "Investigate the deadlock in the pool",
            "Audit auth for security holes",
        ] {
            assert_eq!(tier(description), Tier::Frontier, "{description}");
        }
    }

    #[test]
    fn the_larger_tier_wins_when_both_appear() {
        assert_eq!(tier("Find and fix the leak"), Tier::Standard);
        assert_eq!(tier("Read the code and design a cache"), Tier::Frontier);
    }

    #[test]
    fn whole_words_only() {
        // "fixture" isn't "fix", "listen" isn't "list", "trace" isn't "race".
        assert_eq!(tier("Fixture listener trace"), Tier::Standard);
        assert_eq!(signal("Fixture listener trace"), None);
    }

    #[test]
    fn the_prompt_head_decides_when_the_description_says_nothing() {
        assert_eq!(
            auto_tier("Auth module", "Grep for every use of the token cache.", 1),
            Tier::Fast
        );
        // Only the start of the prompt counts.
        let late = format!("{}design", "x ".repeat(PROMPT_HEAD_CHARS));
        assert_eq!(auto_tier("Auth module", &late, 1), Tier::Standard);
        // The description wins over the prompt.
        assert_eq!(
            auto_tier("Find the tests", "then design the fix", 1),
            Tier::Fast
        );
    }

    #[test]
    fn deep_subagents_never_guess_frontier() {
        assert_eq!(auto_tier("Design the sync protocol", "", 1), Tier::Frontier);
        assert_eq!(auto_tier("Design the sync protocol", "", 2), Tier::Standard);
        assert_eq!(auto_tier("Find the tests", "", 3), Tier::Fast);
    }
}
