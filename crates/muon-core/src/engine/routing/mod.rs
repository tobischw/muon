//! Smart models: which model a subagent runs on (docs/model-routing.md).
//!
//! Providers sort their models into tiers (`frontier`, `standard`, `fast`).
//! A subagent gets the tier its parent asked for in `task`, or one guessed
//! from the work ([`heuristics`]), and runs on that tier's model from the
//! parent's own provider. The parent's model is the ceiling: routing only
//! ever goes down from it, and never to a model that costs more. Threads
//! always stay on the model the user chose. Decided without a model call.

pub(crate) mod heuristics;

use serde::Deserialize;

use crate::protocol::{AgentOptions, Effort};
use crate::provider::{Registry, Tier};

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

/// The options an agent started by one running with `parent` gets for work
/// of tier `wanted`; `None` (smart models off) keeps the parent's.
///
/// The parent's model stays when it has no known tier, when `wanted` isn't
/// below its tier, or when no smaller model qualifies. Otherwise the
/// smallest tier from `wanted` up that lists a model below the parent's
/// tier, costing no more, is used. Fast work also drops to low effort.
pub(crate) fn routed_options(
    registry: &Registry,
    parent: &AgentOptions,
    wanted: Option<Tier>,
) -> AgentOptions {
    let Some(wanted) = wanted else {
        return parent.clone();
    };
    let Some(ceiling) = registry.model_tier(&parent.model) else {
        return parent.clone();
    };
    let routed = [Tier::Fast, Tier::Standard]
        .into_iter()
        .filter(|&tier| tier >= wanted && tier < ceiling)
        .find_map(|tier| {
            let model = registry.tier_model(&parent.model, tier)?;
            let below = registry.model_tier(&model).is_some_and(|t| t < ceiling);
            (below && !costs_more(registry, &model, &parent.model)).then_some((tier, model))
        });
    match routed {
        Some((tier, model)) => AgentOptions {
            model,
            effort: if tier == Tier::Fast {
                Effort::Low
            } else {
                parent.effort
            },
            mode: parent.mode,
        },
        None => parent.clone(),
    }
}

/// Whether `model` is known to cost more per token than `than`. Unknown
/// prices don't block: the tiers already say which is smaller.
fn costs_more(registry: &Registry, model: &str, than: &str) -> bool {
    let blended = |id: &str| {
        let pricing = registry.pricing(id)?;
        Some(pricing.input? + pricing.output?)
    };
    matches!((blended(model), blended(than)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PermissionMode;
    use crate::provider::testing;

    fn registry_with(user_files: &[(&str, &str)], cached: &[(&str, &[&str])]) -> Registry {
        testing::registry(user_files, &[], cached)
    }

    fn options(model: &str) -> AgentOptions {
        AgentOptions {
            model: model.into(),
            effort: Effort::High,
            mode: PermissionMode::FullAuto,
        }
    }

    fn anthropic() -> Registry {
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

    fn routed(registry: &Registry, model: &str, wanted: Tier) -> (String, Effort) {
        let routed = routed_options(registry, &options(model), Some(wanted));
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
        let routed_options = routed_options(&registry, &options(opus), Some(Tier::Fast));
        assert_eq!(routed_options.mode, PermissionMode::FullAuto);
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
        let kept = routed_options(&registry, &parent, None);
        assert_eq!((kept.model, kept.effort), (parent.model, parent.effort));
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
