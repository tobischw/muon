//! Model profiles (docs/model-routing.md): the one `agent.modelProfile`
//! picks, for routing subagents, and every profile resolved against the
//! providers now, for the picker.

use super::routing::Router;
use super::{Engine, Inner};
use crate::extensions::EffectiveSet;
use crate::preferences::{Prefs, THREAD_PROFILE, USER_PROFILE_PREFIX, keys};
use crate::protocol::{ModelProfileSummary, ProfileTierChoice};
use crate::provider::{ModelProfile, ProfilePick, Registry, Tier};

impl Inner {
    /// Routes subagents: the providers, and the profile the user chose.
    pub(super) fn router(&self) -> Router {
        let prefs = self.prefs();
        let chosen = prefs.str(keys::MODEL_PROFILE);
        // An id that no longer exists (an extension turned off) follows the thread's provider.
        let profile = (chosen != THREAD_PROFILE)
            .then(|| {
                all_profiles(&prefs, &self.extensions().effective(None))
                    .into_iter()
                    .find(|(id, _)| id == chosen)
                    .map(|(_, profile)| profile)
            })
            .flatten();
        Router {
            registry: self.providers(),
            profile,
        }
    }
}

impl Engine {
    /// Every profile, extensions' first, then the user's own, with what each
    /// tier resolves to now.
    pub fn model_profiles(&self) -> Vec<ModelProfileSummary> {
        let effective = self.inner.extensions().effective(None);
        let registry = self.inner.providers();
        all_profiles(&self.inner.prefs(), &effective)
            .into_iter()
            .map(|(id, profile)| summary(&registry, id, &profile))
            .collect()
    }
}

/// Profiles by the id `agent.modelProfile` takes: extensions' (by
/// extension id), then the user's own from `agent.modelProfiles`.
fn all_profiles(prefs: &Prefs, effective: &EffectiveSet) -> Vec<(String, ModelProfile)> {
    let own: Vec<ModelProfile> = prefs.get(keys::MODEL_PROFILES).unwrap_or_default();
    effective
        .model_profiles()
        .iter()
        .map(|p| (p.id.clone(), p.profile.clone()))
        .chain(
            own.into_iter()
                .map(|p| (format!("{USER_PROFILE_PREFIX}{}", p.id), p)),
        )
        .collect()
}

fn summary(registry: &Registry, id: String, profile: &ModelProfile) -> ModelProfileSummary {
    let choice = |tier| tier_choice(registry, profile.tiers.get(tier));
    ModelProfileSummary {
        id,
        title: profile.title.clone(),
        description: profile.description.clone(),
        frontier: choice(Tier::Frontier),
        standard: choice(Tier::Standard),
        fast: choice(Tier::Fast),
    }
}

/// The first entry that resolves; or, when none does, the providers that
/// would need a key. Bounds that depend on the thread's model (its tier and
/// price) aren't applied here, since the profile serves every thread.
fn tier_choice(registry: &Registry, entries: &[String]) -> ProfileTierChoice {
    let mut needs_keys: Vec<String> = Vec::new();
    for entry in entries {
        match registry.profile_pick(entry) {
            ProfilePick::Model(model) => {
                return ProfileTierChoice {
                    model: Some(model),
                    needs_keys: Vec::new(),
                };
            }
            ProfilePick::NeedsKey(provider) if !needs_keys.contains(&provider) => {
                needs_keys.push(provider)
            }
            _ => {}
        }
    }
    ProfileTierChoice {
        model: None,
        needs_keys,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::testing;

    #[test]
    fn a_tier_shows_its_first_usable_model_or_the_keys_it_needs() {
        let keyless = (
            "keyless.json",
            r#"{"id":"keyless","name":"K","api":"openai-chat","baseUrl":"http://localhost:1/v1",
                "auth":{"env":"MUON_TEST_NEVER_SET_KEY"},"modelList":"none","models":["small-1"]}"#,
        );
        let registry = testing::registry(
            &[keyless],
            &[("anthropic", "a")],
            &[("anthropic", &["claude-haiku-5-5", "claude-sonnet-5-5"])],
        );
        let entries = |list: &[&str]| list.iter().map(|e| e.to_string()).collect::<Vec<_>>();
        let first_usable = tier_choice(
            &registry,
            &entries(&["keyless:small-*", "anthropic:claude-haiku-*"]),
        );
        assert_eq!(
            first_usable.model.as_deref(),
            Some("anthropic:claude-haiku-5-5")
        );
        let none = tier_choice(
            &registry,
            &entries(&["keyless:small-*", "keyless:other-*", "anthropic:nope-*"]),
        );
        assert_eq!(
            (none.model, none.needs_keys),
            (None, vec!["keyless".into()])
        );
        let unset = tier_choice(&registry, &[]);
        assert_eq!((unset.model, unset.needs_keys.len()), (None, 0));
    }
}
