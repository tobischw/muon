//! `runnerProfiles` (docs/remote-runners.md §15): defaults for setting up
//! `muon-runner`, such as a personal server, a team server or a CI box.
//! A profile only takes effect on a runner whose owner picks it with
//! `muon-runner up --profile <id>`, so it can't change anything on its own.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::MAX_DAILY_BUDGET;
use super::manifest::Contributes;
use super::validate::is_local_id;
use crate::chamber::relay;
use crate::protocol::{RunnerProfile, TurnMode};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RunnerProfileDecl {
    pub id: String,
    pub title: String,
    pub description: String,
    /// Where the runner's projects live, e.g. `~/projects`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<String>,
    /// `host` when left out: a runner pays for its shared projects' turns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<TurnMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_budget: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sandbox: bool,
    /// The projects are listed for the runner's members (a team server).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relays: Vec<String>,
    /// One of this extension's `sharingPresets`, or `<extensionId>/<presetId>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharing_preset: Option<String>,
}

/// Every problem with `c`'s runner profiles, as (field, message).
pub fn problems(c: &Contributes) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    for (i, profile) in c.runner_profiles.iter().enumerate() {
        let field = format!("contributes.runnerProfiles[{i}]");
        let mut problem = |inner: &str, message: String| {
            out.push((format!("{field}.{inner}"), message));
        };
        if !is_local_id(&profile.id) {
            problem(
                "id",
                format!(
                    "\"{}\" must start with a letter and use letters, digits and '-'",
                    profile.id
                ),
            );
        } else if !ids.insert(profile.id.as_str()) {
            problem("id", "used twice".into());
        }
        if profile.title.trim().is_empty() || profile.title.chars().count() > 40 {
            problem("title", "must be 1 to 40 characters".into());
        }
        if profile.description.trim().is_empty() {
            problem("description", "must not be empty".into());
        }
        if let Some(projects) = &profile.projects
            && !(projects.starts_with('/') || projects.starts_with("~/"))
        {
            problem(
                "projects",
                format!("\"{projects}\" must be a full path or start with ~/"),
            );
        }
        if let Some(budget) = profile.daily_budget {
            if !(0.0..=MAX_DAILY_BUDGET).contains(&budget) {
                problem(
                    "dailyBudget",
                    format!("must be from 0 to {MAX_DAILY_BUDGET}"),
                );
            } else if profile.turns == Some(TurnMode::Members) {
                problem(
                    "dailyBudget",
                    "only applies when turns use the runner's keys (\"turns\": \"host\")".into(),
                );
            }
        }
        for (j, provider) in profile.providers.iter().enumerate() {
            if provider.is_empty() || provider.contains(char::is_whitespace) {
                problem(
                    &format!("providers[{j}]"),
                    format!("\"{provider}\" isn't a provider id"),
                );
            }
        }
        for (j, address) in profile.relays.iter().enumerate() {
            if !is_relay(address) {
                problem(
                    &format!("relays[{j}]"),
                    format!("\"{address}\" must start with wss:// (ws:// only to this computer)"),
                );
            }
        }
        if let Some(preset) = &profile.sharing_preset
            && let Some(why) = preset_problem(preset, c)
        {
            problem("sharingPreset", why);
        }
    }
    out
}

/// A relay address as teams take them: `wss://`, or `ws://` to this computer.
fn is_relay(address: &str) -> bool {
    relay::parse(address).is_ok_and(|url| {
        url.scheme() == "wss" || matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    })
}

/// A preset of this extension must exist; another extension's is only
/// checked when the runner applies the profile, since it may not be installed.
fn preset_problem(preset: &str, c: &Contributes) -> Option<String> {
    match preset.split_once('/') {
        Some((extension, id)) => (extension.is_empty() || !is_local_id(id))
            .then(|| format!("\"{preset}\" must be a preset id or <extensionId>/<presetId>")),
        None => (!c.sharing_presets.iter().any(|p| p.id == preset))
            .then(|| format!("\"{preset}\" isn't one of this extension's sharingPresets")),
    }
}

/// The runner profiles of the extension `id`, with qualified ids.
pub fn profiles(id: &str, c: &Contributes) -> Vec<RunnerProfile> {
    c.runner_profiles
        .iter()
        .map(|p| RunnerProfile {
            id: format!("{id}/{}", p.id),
            extension_id: id.to_owned(),
            title: p.title.clone(),
            description: p.description.clone(),
            projects: p.projects.clone(),
            turns: p.turns.unwrap_or(TurnMode::Host),
            daily_budget: p.daily_budget,
            sandbox: p.sandbox,
            listed: p.listed,
            providers: p.providers.clone(),
            relays: p.relays.clone(),
            sharing_preset: p.sharing_preset.as_ref().map(|preset| match preset {
                qualified if qualified.contains('/') => qualified.clone(),
                own => format!("{id}/{own}"),
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn contributes(value: serde_json::Value) -> Contributes {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_sound_profile_has_no_problems_and_takes_qualified_ids() {
        let c = contributes(json!({
            "sharingPresets": [{ "id": "crew", "title": "Crew", "description": "Us.",
                                 "role": "collaborator", "inviteExpires": "7d" }],
            "runnerProfiles": [
                { "id": "team", "title": "Team server", "description": "For the team.",
                  "projects": "~/projects", "turns": "members", "sharingPreset": "crew",
                  "relays": ["wss://relay.example.org"] },
                { "id": "ci", "title": "CI box", "description": "Nothing else runs here.",
                  "dailyBudget": 20, "sandbox": true, "providers": ["anthropic"],
                  "sharingPreset": "muon.sharing/small-team" }
            ]
        }));
        assert_eq!(problems(&c), Vec::<(String, String)>::new());
        let listed = profiles("acme.runners", &c);
        assert_eq!(listed[0].id, "acme.runners/team");
        assert_eq!(
            listed[0].sharing_preset.as_deref(),
            Some("acme.runners/crew")
        );
        assert_eq!(listed[1].turns, TurnMode::Host, "a runner pays by default");
        assert_eq!(
            listed[1].sharing_preset.as_deref(),
            Some("muon.sharing/small-team")
        );
    }

    #[test]
    fn problems_name_each_bad_field() {
        let c = contributes(json!({
            "runnerProfiles": [
                { "id": "1bad", "title": "", "description": " ", "projects": "projects",
                  "turns": "members", "dailyBudget": 5, "providers": ["open ai"],
                  "relays": ["https://relay.example.org"], "sharingPreset": "missing" },
                { "id": "dup", "title": "A", "description": "a", "dailyBudget": 5000 },
                { "id": "dup", "title": "B", "description": "b", "sharingPreset": "/x" }
            ]
        }));
        let fields: Vec<String> = problems(&c).into_iter().map(|(f, _)| f).collect();
        let p = "contributes.runnerProfiles";
        assert_eq!(
            fields,
            [
                format!("{p}[0].id"),
                format!("{p}[0].title"),
                format!("{p}[0].description"),
                format!("{p}[0].projects"),
                format!("{p}[0].dailyBudget"),
                format!("{p}[0].providers[0]"),
                format!("{p}[0].relays[0]"),
                format!("{p}[0].sharingPreset"),
                format!("{p}[1].dailyBudget"),
                format!("{p}[2].id"),
                format!("{p}[2].sharingPreset"),
            ]
        );
    }
}
