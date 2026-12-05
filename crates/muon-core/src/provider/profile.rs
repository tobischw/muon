//! Model profiles: which model serves each tier, possibly from different
//! providers (docs/model-routing.md, "Model profiles").
//!
//! An entry names a model as `<providerId>:<model id glob>`, resolved like a
//! provider's own `tiers`: the newest listed match. So a new release in a
//! family (`claude-opus-6`) is picked up without changing the profile. A
//! tier lists entries best first; the first that resolves serves it.

use globset::Glob;
use serde::{Deserialize, Deserializer, Serialize};

use super::Tier;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelProfile {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub tiers: ProfileTiers,
}

/// Entries per tier, best first. A tier left out is served by the thread's
/// own provider, as without a profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileTiers {
    #[serde(default, deserialize_with = "one_or_many")]
    pub frontier: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    pub standard: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    pub fast: Vec<String>,
}

impl ProfileTiers {
    pub fn get(&self, tier: Tier) -> &[String] {
        match tier {
            Tier::Frontier => &self.frontier,
            Tier::Standard => &self.standard,
            Tier::Fast => &self.fast,
        }
    }
}

/// A single entry may be written as a string instead of a list of one.
fn one_or_many<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(entry) => vec![entry],
        OneOrMany::Many(entries) => entries,
    })
}

/// An entry split into its provider id and model id glob.
pub fn split_entry(entry: &str) -> Option<(&str, &str)> {
    entry
        .split_once(':')
        .filter(|(provider, glob)| !provider.is_empty() && !glob.is_empty())
}

/// Whether the entry names one model exactly rather than a family. Such a
/// model may be routed to even when its price isn't listed.
pub fn names_exactly(entry: &str) -> bool {
    split_entry(entry).is_some_and(|(_, glob)| !glob.contains(['*', '?', '[', '{']))
}

impl ModelProfile {
    /// What's wrong with the profile, as `(field, message)`; fields are
    /// relative to the profile, e.g. `tiers.fast[0]`.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut problems = Vec::new();
        if self.title.trim().is_empty() {
            problems.push(("title".into(), "must not be empty".into()));
        }
        if Tier::LARGEST_FIRST
            .iter()
            .all(|&tier| self.tiers.get(tier).is_empty())
        {
            problems.push(("tiers".into(), "name a model for at least one tier".into()));
        }
        for tier in Tier::LARGEST_FIRST {
            for (i, entry) in self.tiers.get(tier).iter().enumerate() {
                let field = format!("tiers.{}[{i}]", tier.name());
                match split_entry(entry) {
                    None => problems.push((
                        field,
                        format!("\"{entry}\" must be <providerId>:<model glob>, e.g. \"anthropic:claude-sonnet-*\""),
                    )),
                    Some((_, glob)) => {
                        if let Err(e) = Glob::new(glob) {
                            problems.push((field, e.to_string()));
                        }
                    }
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> ModelProfile {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn tiers_take_one_entry_or_a_list() {
        let profile = parse(
            r#"{ "id": "mixed", "title": "Mixed", "tiers": {
                "standard": "anthropic:claude-sonnet-*",
                "fast": ["gemini:gemini-*-flash-lite*", "anthropic:claude-haiku-*"] } }"#,
        );
        assert_eq!(
            profile.tiers.get(Tier::Standard),
            ["anthropic:claude-sonnet-*"]
        );
        assert_eq!(profile.tiers.get(Tier::Fast).len(), 2);
        assert!(profile.tiers.get(Tier::Frontier).is_empty());
        assert!(profile.problems().is_empty());
    }

    #[test]
    fn unknown_fields_are_refused() {
        let parsed: Result<ModelProfile, _> =
            serde_json::from_str(r#"{ "id": "a", "title": "A", "tiers": { "huge": "x:y" } }"#);
        assert!(parsed.is_err());
    }

    #[test]
    fn entries_need_a_provider_and_a_valid_glob() {
        let profile = parse(
            r#"{ "id": "a", "title": " ", "tiers": { "fast": ["claude-haiku-*", "anthropic:[", "anthropic:claude-haiku-*"] } }"#,
        );
        let fields: Vec<String> = profile.problems().into_iter().map(|(f, _)| f).collect();
        assert_eq!(fields, ["title", "tiers.fast[0]", "tiers.fast[1]"]);
        let empty = parse(r#"{ "id": "a", "title": "A", "tiers": {} }"#);
        assert_eq!(empty.problems()[0].0, "tiers");
    }

    #[test]
    fn exact_entries_are_told_from_globs() {
        assert!(names_exactly("ollama:qwen3-coder:30b"));
        assert!(!names_exactly("anthropic:claude-sonnet-*"));
        assert!(!names_exactly("gemini:gemini-{4,5}-neon"));
        assert!(!names_exactly("no-provider"));
    }
}
