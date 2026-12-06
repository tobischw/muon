//! Smart models: which model a subagent runs on (docs/model-routing.md).
//!
//! Providers sort their models into tiers (`frontier`, `standard`, `fast`).
//! A subagent gets the tier its parent asked for in `task`, or one guessed
//! from the work ([`heuristics`]). The tier's model comes from the model
//! profile the user chose, when one is active and names a usable model for
//! it, else from the parent's own provider. The parent's model is the
//! ceiling: never a larger tier, never a model that costs more. Threads
//! always stay on the model the user chose. Decided without a model call.

pub(crate) mod heuristics;

use std::sync::Arc;

use serde::Deserialize;

use crate::protocol::{AgentOptions, Effort};
use crate::provider::{ModelProfile, ProfilePick, Registry, Tier, profile_names_exactly};

/// What a parent asks for in `task`'s `tier`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TierRequest {
    /// Guess from the description and prompt.
    #[default]
    Auto,
    Fast,
    Standard,
    Frontier,
}

/// The tier a new subagent should get. `depth` is how many subagent levels
/// below its thread it will sit (1 for a thread's own subagents).
pub(crate) fn wanted_tier(
    request: TierRequest,
    description: &str,
    prompt: &str,
    depth: usize,
) -> Tier {
    match request {
        TierRequest::Fast => Tier::Fast,
        TierRequest::Standard => Tier::Standard,
        TierRequest::Frontier => Tier::Frontier,
        TierRequest::Auto => heuristics::auto_tier(description, prompt, depth),
    }
}

/// Where tier models come from: the providers, and the active model
/// profile, if any.
pub(crate) struct Router {
    pub registry: Arc<Registry>,
    pub profile: Option<ModelProfile>,
}

impl Router {
    /// Routing from the parent's own provider only.
    pub(crate) fn same_provider(registry: Arc<Registry>) -> Self {
        Self {
            registry,
            profile: None,
        }
    }

    /// The options an agent started by one running with `parent` gets for
    /// work of tier `wanted`; `None` (smart models off) keeps the parent's.
    pub(crate) fn options(&self, parent: &AgentOptions, wanted: Option<Tier>) -> AgentOptions {
        wanted
            .and_then(|wanted| self.route(parent, wanted))
            .map_or_else(|| parent.clone(), |(_, options)| options)
    }

    /// The tier and options for work of tier `wanted` under `parent`, when
    /// another model qualifies.
    ///
    /// The parent's model stays when it has no known tier, or when no model
    /// qualifies. Otherwise the smallest tier from `wanted` up to the
    /// parent's tier that has a model no larger than the parent's tier,
    /// costing no more, is used: the profile's first entry that qualifies,
    /// else, below the parent's tier, the parent's provider's own. So
    /// without a profile, work at the parent's tier stays on its model;
    /// with one, the profile picks for the parent's tier too. Fast work
    /// also drops to low effort.
    pub(crate) fn route(
        &self,
        parent: &AgentOptions,
        wanted: Tier,
    ) -> Option<(Tier, AgentOptions)> {
        let ceiling = self.registry.model_tier(&parent.model)?;
        let (tier, model) = [Tier::Fast, Tier::Standard, Tier::Frontier]
            .into_iter()
            .filter(|&tier| tier >= wanted && tier <= ceiling)
            .find_map(|tier| {
                let model = self
                    .profile_model(tier, &parent.model, ceiling)
                    .or_else(|| {
                        // The provider's "newest" model of the parent's own tier never replaces it.
                        (tier < ceiling)
                            .then(|| self.provider_model(tier, &parent.model, ceiling))
                            .flatten()
                    })?;
                Some((tier, model))
            })?;
        let effort = if tier == Tier::Fast {
            Effort::Low
        } else {
            parent.effort
        };
        Some((
            tier,
            AgentOptions {
                model,
                effort,
                mode: parent.mode,
            },
        ))
    }

    /// The profile's first entry for `tier` that names a usable model
    /// within the bounds: no larger tier than the parent's, no higher price.
    fn profile_model(&self, tier: Tier, parent: &str, ceiling: Tier) -> Option<String> {
        self.profile
            .as_ref()?
            .tiers
            .get(tier)
            .iter()
            .find_map(|entry| {
                let ProfilePick::Model(model) = self.registry.profile_pick(entry) else {
                    return None;
                };
                // A model its own provider doesn't sort into a tier has the one the profile gives it.
                let within_tier = self
                    .registry
                    .model_tier(&model)
                    .is_none_or(|own| own <= ceiling);
                let affordable = self.within_price(&model, parent, profile_names_exactly(entry));
                (within_tier && affordable).then_some(model)
            })
    }

    /// The parent's provider's model of `tier`, as without a profile.
    fn provider_model(&self, tier: Tier, parent: &str, ceiling: Tier) -> Option<String> {
        let model = self.registry.tier_model(parent, tier)?;
        let below = self
            .registry
            .model_tier(&model)
            .is_some_and(|t| t < ceiling);
        (below && self.within_price(&model, parent, false)).then_some(model)
    }

    /// Whether `model` costs no more per token than `parent`, by listed
    /// prices. An unknown price doesn't block within one provider, whose
    /// tiers already say which model is smaller; across providers it does,
    /// unless the profile names the model exactly.
    fn within_price(&self, model: &str, parent: &str, named_exactly: bool) -> bool {
        let blended = |id: &str| {
            let pricing = self.registry.pricing(id)?;
            Some(pricing.input? + pricing.output?)
        };
        match (blended(model), blended(parent)) {
            (Some(a), Some(b)) => a <= b,
            _ => {
                named_exactly
                    || self.registry.provider_id(model) == self.registry.provider_id(parent)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PermissionMode;
    use crate::provider::testing;

    fn registry_with(user_files: &[(&str, &str)], cached: &[(&str, &[&str])]) -> Arc<Registry> {
        Arc::new(testing::registry(user_files, &[], cached))
    }

    fn options(model: &str) -> AgentOptions {
        AgentOptions {
            model: model.into(),
            effort: Effort::High,
            mode: PermissionMode::FullAuto,
        }
    }

    fn anthropic() -> Arc<Registry> {
        registry_with(
            &[],
            &[(
                "anthropic",
                &[
                    "claude-haiku-5-5",
                    "claude-sonnet-5-5",
                    "claude-opus-5-5",
                    "claude-fable-5-2",
                ],
            )],
        )
    }

    fn routed(registry: &Arc<Registry>, model: &str, wanted: Tier) -> (String, Effort) {
        let routed = Router::same_provider(registry.clone()).options(&options(model), Some(wanted));
        (routed.model, routed.effort)
    }

    #[test]
    fn routes_down_to_the_wanted_tier_of_the_same_provider() {
        let registry = anthropic();
        let opus = "anthropic:claude-opus-5-5";
        assert_eq!(
            routed(&registry, opus, Tier::Fast),
            ("anthropic:claude-haiku-5-5".into(), Effort::Low)
        );
        assert_eq!(
            routed(&registry, opus, Tier::Standard),
            ("anthropic:claude-sonnet-5-5".into(), Effort::High)
        );
        // Frontier work stays on the user's own frontier model, not the "newest" one.
        assert_eq!(
            routed(&registry, opus, Tier::Frontier),
            (opus.into(), Effort::High)
        );
        let routed =
            Router::same_provider(registry.clone()).options(&options(opus), Some(Tier::Fast));
        assert_eq!(routed.mode, PermissionMode::FullAuto);
    }

    #[test]
    fn never_goes_above_the_chosen_model() {
        let registry = anthropic();
        let sonnet = "anthropic:claude-sonnet-5-5";
        let haiku = "anthropic:claude-haiku-5-5";
        assert_eq!(routed(&registry, sonnet, Tier::Frontier).0, sonnet);
        assert_eq!(routed(&registry, sonnet, Tier::Standard).0, sonnet);
        assert_eq!(routed(&registry, sonnet, Tier::Fast).0, haiku);
        for wanted in Tier::LARGEST_FIRST {
            assert_eq!(
                routed(&registry, haiku, wanted),
                (haiku.into(), Effort::High)
            );
        }
    }

    #[test]
    fn models_without_a_tier_are_never_routed() {
        let registry = anthropic();
        assert_eq!(routed(&registry, "test", Tier::Fast).0, "test");
        assert_eq!(
            routed(&registry, "anthropic:claude-3-weird", Tier::Fast).0,
            "anthropic:claude-3-weird"
        );
    }

    #[test]
    fn falls_back_upward_but_stays_below_the_ceiling() {
        // No fast model listed: fast work goes to standard, still below Opus.
        let registry = registry_with(
            &[],
            &[("anthropic", &["claude-sonnet-5-5", "claude-opus-5-5"])],
        );
        assert_eq!(
            routed(&registry, "anthropic:claude-opus-5-5", Tier::Fast),
            ("anthropic:claude-sonnet-5-5".into(), Effort::High)
        );
        // Nothing below the ceiling at all: the parent's model.
        let only_opus = registry_with(&[], &[("anthropic", &["claude-opus-5-5"])]);
        assert_eq!(
            routed(&only_opus, "anthropic:claude-opus-5-5", Tier::Fast).0,
            "anthropic:claude-opus-5-5"
        );
    }

    #[test]
    fn a_smaller_tier_that_costs_more_is_skipped() {
        let registry = registry_with(
            &[(
                "pricey.json",
                r#"{"id":"pricey","name":"P","api":"openai-chat","baseUrl":"http://localhost:1/v1","auth":null,
                    "modelList":"none","models":["big","small"],
                    "tiers":{"frontier":["big"],"fast":["small"]},
                    "modelHints":[{"match":"big","pricing":{"input":1,"output":1}},
                                  {"match":"small","pricing":{"input":5,"output":5}}]}"#,
            )],
            &[],
        );
        assert_eq!(routed(&registry, "pricey:big", Tier::Fast).0, "pricey:big");
    }

    #[test]
    fn off_keeps_the_parent_options() {
        let registry = anthropic();
        let parent = options("anthropic:claude-opus-5-5");
        let kept = Router::same_provider(registry.clone()).options(&parent, None);
        assert_eq!((kept.model, kept.effort), (parent.model, parent.effort));
    }

    /// A provider that needs a key from a variable no one sets, so it has none.
    const KEYLESS: (&str, &str) = (
        "keyless.json",
        r#"{"id":"keyless","name":"K","api":"openai-chat","baseUrl":"http://localhost:1/v1",
            "auth":{"env":"MUON_TEST_NEVER_SET_KEY"},"modelList":"none","models":["small-1"],
            "tiers":{"fast":["small-*"]}}"#,
    );

    /// A local provider with no key and no prices.
    const LOCAL: (&str, &str) = (
        "local.json",
        r#"{"id":"local","name":"L","api":"openai-chat","baseUrl":"http://localhost:1/v1",
            "auth":null,"modelList":"none","models":["small-1"]}"#,
    );

    /// Gemini and Anthropic with keys, plus [`KEYLESS`] and [`LOCAL`].
    fn two_providers() -> Arc<Registry> {
        Arc::new(testing::registry(
            &[KEYLESS, LOCAL],
            &[("anthropic", "a"), ("gemini", "g")],
            &[
                (
                    "anthropic",
                    &[
                        "claude-haiku-5-5",
                        "claude-sonnet-5-5",
                        "claude-opus-5-5",
                        "claude-fable-5-2",
                    ],
                ),
                (
                    "gemini",
                    &["gemini-3.5-flash-lite", "gemini-4-neon", "gemini-4-carbon"],
                ),
            ],
        ))
    }

    fn profile(tiers: serde_json::Value) -> ModelProfile {
        serde_json::from_value(serde_json::json!({ "id": "p", "title": "P", "tiers": tiers }))
            .unwrap()
    }

    fn with_profile(
        registry: &Arc<Registry>,
        profile: &ModelProfile,
        model: &str,
        wanted: Tier,
    ) -> String {
        let router = Router {
            registry: registry.clone(),
            profile: Some(profile.clone()),
        };
        router.options(&options(model), Some(wanted)).model
    }

    const CARBON: &str = "gemini:gemini-4-carbon";
    const NEON: &str = "gemini:gemini-4-neon";

    #[test]
    fn a_profile_serves_its_tiers_from_other_providers() {
        let registry = two_providers();
        let mixed = profile(serde_json::json!({
            "standard": "anthropic:claude-sonnet-*",
            "fast": ["gemini:gemini-*-flash-lite*", "anthropic:claude-haiku-*"],
        }));
        assert_eq!(
            with_profile(&registry, &mixed, CARBON, Tier::Standard),
            "anthropic:claude-sonnet-5-5"
        );
        assert_eq!(
            with_profile(&registry, &mixed, CARBON, Tier::Fast),
            "gemini:gemini-3.5-flash-lite"
        );
        // The profile names no frontier model: frontier work stays on the thread's.
        assert_eq!(
            with_profile(&registry, &mixed, CARBON, Tier::Frontier),
            CARBON
        );
    }

    #[test]
    fn a_profile_picks_the_model_for_the_parents_own_tier() {
        let registry = two_providers();
        let claude = profile(serde_json::json!({
            "frontier": "anthropic:claude-opus-*",
            "standard": "anthropic:claude-sonnet-*",
        }));
        // Neon is standard, and Sonnet costs less per token.
        assert_eq!(
            with_profile(&registry, &claude, NEON, Tier::Standard),
            "anthropic:claude-sonnet-5-5"
        );
        // Opus costs the same as Carbon.
        assert_eq!(
            with_profile(&registry, &claude, CARBON, Tier::Frontier),
            "anthropic:claude-opus-5-5"
        );
        // Without a profile, work at the parent's tier stays on the parent's model.
        let same = Router::same_provider(registry.clone());
        assert_eq!(
            same.options(&options(NEON), Some(Tier::Standard)).model,
            NEON
        );
    }

    #[test]
    fn a_pricier_model_of_the_parents_tier_is_refused() {
        let registry = two_providers();
        let fable = profile(serde_json::json!({ "frontier": "anthropic:claude-fable-*" }));
        assert_eq!(
            with_profile(&registry, &fable, CARBON, Tier::Frontier),
            CARBON
        );
        let fable_then_opus = profile(serde_json::json!({
            "frontier": ["anthropic:claude-fable-*", "anthropic:claude-opus-*"],
        }));
        assert_eq!(
            with_profile(&registry, &fable_then_opus, CARBON, Tier::Frontier),
            "anthropic:claude-opus-5-5"
        );
    }

    #[test]
    fn a_profile_entry_takes_the_newest_listed_match() {
        let registry = Arc::new(testing::registry(
            &[],
            &[("anthropic", "a")],
            &[(
                "anthropic",
                &["claude-sonnet-5-5", "claude-sonnet-6", "claude-opus-5-5"],
            )],
        ));
        let claude = profile(serde_json::json!({ "standard": "anthropic:claude-sonnet-*" }));
        assert_eq!(
            with_profile(
                &registry,
                &claude,
                "anthropic:claude-opus-5-5",
                Tier::Standard
            ),
            "anthropic:claude-sonnet-6"
        );
    }

    #[test]
    fn without_a_key_or_a_match_the_threads_provider_serves_the_tier() {
        let registry = two_providers();
        let keyless = profile(serde_json::json!({
            "standard": "anthropic:claude-nothing-*",
            "fast": "keyless:small-*",
        }));
        assert_eq!(
            with_profile(&registry, &keyless, CARBON, Tier::Fast),
            "gemini:gemini-3.5-flash-lite"
        );
        assert_eq!(
            with_profile(&registry, &keyless, CARBON, Tier::Standard),
            NEON
        );
        let unknown = profile(serde_json::json!({ "fast": "nowhere:model-*" }));
        assert_eq!(
            with_profile(&registry, &unknown, CARBON, Tier::Fast),
            "gemini:gemini-3.5-flash-lite"
        );
    }

    #[test]
    fn a_profile_never_goes_above_the_parents_tier() {
        let registry = two_providers();
        let mixed = profile(serde_json::json!({
            "frontier": "anthropic:claude-opus-*",
            // A frontier model in the fast slot is still a frontier model.
            "fast": "anthropic:claude-opus-*",
        }));
        // Neon is standard: frontier work stays on it, and the fast slot's Opus is skipped.
        assert_eq!(with_profile(&registry, &mixed, NEON, Tier::Frontier), NEON);
        assert_eq!(
            with_profile(&registry, &mixed, NEON, Tier::Fast),
            "gemini:gemini-3.5-flash-lite"
        );
    }

    #[test]
    fn a_profile_gives_quick_work_to_mercury_under_sonnet() {
        let registry = Arc::new(testing::registry(
            &[],
            &[("anthropic", "a"), ("inception", "i")],
            &[
                ("anthropic", &["claude-haiku-5-5", "claude-sonnet-5-5"]),
                ("inception", &["mercury-3"]),
            ],
        ));
        // Named exactly, as the test list has no prices; Inception's live list does.
        let mercury = profile(serde_json::json!({ "fast": "inception:mercury-3" }));
        assert_eq!(
            with_profile(
                &registry,
                &mercury,
                "anthropic:claude-sonnet-5-5",
                Tier::Fast
            ),
            "inception:mercury-3"
        );
    }

    #[test]
    fn across_providers_an_unknown_price_counts_as_too_high_unless_named_exactly() {
        let registry = two_providers();
        let family = profile(serde_json::json!({ "fast": "local:small-*" }));
        assert_eq!(
            with_profile(&registry, &family, CARBON, Tier::Fast),
            "gemini:gemini-3.5-flash-lite"
        );
        let exact = profile(serde_json::json!({ "fast": "local:small-1" }));
        assert_eq!(
            with_profile(&registry, &exact, CARBON, Tier::Fast),
            "local:small-1"
        );
    }

    #[test]
    fn a_smaller_tier_from_another_provider_that_costs_more_is_skipped() {
        let pricey = (
            "pricey.json",
            r#"{"id":"pricey","name":"P","api":"openai-chat","baseUrl":"http://localhost:1/v1","auth":null,
                "modelList":"none","models":["small"],"tiers":{"fast":["small"]},
                "modelHints":[{"match":"small","pricing":{"input":50,"output":50}}]}"#,
        );
        let registry = Arc::new(testing::registry(
            &[pricey],
            &[],
            &[("gemini", &["gemini-4-carbon"])],
        ));
        let costly = profile(serde_json::json!({ "fast": "pricey:small" }));
        // Gemini lists no other model here, so nothing qualifies and Carbon stays.
        assert_eq!(with_profile(&registry, &costly, CARBON, Tier::Fast), CARBON);
    }

    #[test]
    fn explicit_tiers_win_over_the_guess() {
        assert_eq!(
            wanted_tier(TierRequest::Frontier, "Find the tests", "", 1),
            Tier::Frontier
        );
        assert_eq!(
            wanted_tier(TierRequest::Fast, "Design the schema", "", 1),
            Tier::Fast
        );
        assert_eq!(
            wanted_tier(TierRequest::Auto, "Find the tests", "", 1),
            Tier::Fast
        );
    }
}
