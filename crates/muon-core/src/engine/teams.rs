//! Organizations' team profiles (`contributes.teams`,
//! docs/multiplayer/teams.md): the one place the rest of the engine reads
//! them from, and what they add to sharing.

use anyhow::{Result, bail};
use serde_json::Value;

use super::Engine;
use crate::chamber::relay;
use crate::chamber::sso::config::SsoConfig;
use crate::extensions::MAX_DAILY_BUDGET;
use crate::preferences::keys;
use crate::protocol::{
    PermissionMode, ProjectPolicy, RunnerProfile, TeamInfo, TeamPolicy, TurnMode,
};

impl Engine {
    /// The teams of the globally enabled extensions, in the order the
    /// extensions load (bundled, then installed, then dev).
    pub fn teams(&self) -> Vec<TeamInfo> {
        self.inner.extensions().effective(None).teams().to_vec()
    }

    /// Defaults for setting up a runner (docs/remote-runners.md §15), from
    /// the globally enabled extensions.
    pub fn runner_profiles(&self) -> Vec<RunnerProfile> {
        self.inner
            .extensions()
            .effective(None)
            .runner_profiles()
            .to_vec()
    }

    /// The relays a shared Mac registers with and its invites name: those
    /// in `multiplayer.relays`, then each team's.
    pub fn sharing_relays(&self) -> Vec<String> {
        let own = relay::usable(self.inner.prefs().values().get(keys::MULTIPLAYER_RELAYS));
        merge_relays(own, &self.teams())
    }

    /// What this computer accepts for company sign-in when it hosts
    /// (`multiplayer.sso`, docs/multiplayer/sso.md): `None` without it.
    pub fn sso_config(&self) -> Result<Option<SsoConfig>> {
        let prefs = self.inner.prefs();
        let value = prefs.values().get(keys::MULTIPLAYER_SSO);
        SsoConfig::from_setting(value.unwrap_or(&Value::Null))
    }

    /// The defaults for a newly shared project: the first team's policy,
    /// field by field; what it leaves out comes from the settings.
    pub fn team_policy(&self) -> TeamPolicy {
        first_policy(&self.teams())
    }

    /// The policy a project is first shared under: each field as `chosen`
    /// in the share dialog (or by a preset), else the team's default, else
    /// the `multiplayer.*` setting. Nothing looser than the dialog offers.
    pub fn new_share_policy(&self, chosen: &TeamPolicy) -> Result<ProjectPolicy> {
        let prefs = self.inner.prefs();
        let settings = TeamPolicy {
            turns: None,
            floor: prefs.get(keys::MULTIPLAYER_DEFAULT_FLOOR),
            daily_budget: prefs.get(keys::MULTIPLAYER_DEFAULT_DAILY_BUDGET),
        };
        share_policy(chosen, &self.team_policy(), &settings)
    }
}

/// [`Engine::new_share_policy`], given the three layers.
fn share_policy(
    chosen: &TeamPolicy,
    team: &TeamPolicy,
    settings: &TeamPolicy,
) -> Result<ProjectPolicy> {
    let layers = [chosen, team, settings];
    let turns = layers.iter().find_map(|l| l.turns).unwrap_or_default();
    let floor = layers.iter().find_map(|l| l.floor);
    let daily = layers.iter().find_map(|l| l.daily_budget);
    if floor == Some(PermissionMode::FullAuto) {
        bail!("Full auto with other people's input can only be set after sharing, by you");
    }
    if daily.is_some_and(|d| !(0.0..=MAX_DAILY_BUDGET).contains(&d)) {
        bail!("A daily budget is from $0 to ${MAX_DAILY_BUDGET}");
    }
    let mut policy = ProjectPolicy {
        turns,
        ..ProjectPolicy::default()
    };
    if let Some(floor) = floor {
        policy.floor = floor;
    }
    // Budgets limit what this Mac's keys pay for; in `members` mode they pay for nobody else.
    if turns == TurnMode::Host {
        policy.budgets.member_daily = daily;
    }
    Ok(policy)
}

/// `own` followed by the teams' relays that are usable and not already in it.
fn merge_relays(own: Vec<String>, teams: &[TeamInfo]) -> Vec<String> {
    let mut all = own;
    for address in teams.iter().flat_map(|t| &t.relays) {
        let same = |known: &String| known.trim_end_matches('/') == address.trim_end_matches('/');
        if !all.iter().any(same) && relay::parse(address).is_ok() {
            all.push(address.clone());
        }
    }
    all
}

/// Each field from the first team that sets it. A floor looser than
/// Auto-edit is never taken (validation refuses it anyway).
fn first_policy(teams: &[TeamInfo]) -> TeamPolicy {
    let policies = || teams.iter().map(|t| &t.policy);
    TeamPolicy {
        turns: policies().find_map(|p| p.turns),
        floor: policies()
            .find_map(|p| p.floor)
            .filter(|f| *f != PermissionMode::FullAuto),
        daily_budget: policies().find_map(|p| p.daily_budget),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: &str, relays: &[&str], policy: TeamPolicy) -> TeamInfo {
        TeamInfo {
            id: format!("acme.team/{id}"),
            extension_id: "acme.team".into(),
            name: id.into(),
            relays: relays.iter().map(|r| (*r).to_owned()).collect(),
            servers: vec![],
            presets: vec![],
            policy,
            sso: None,
        }
    }

    #[test]
    fn team_relays_follow_the_users_own_once_each() {
        let teams = [
            team(
                "a",
                &["wss://relay.acme.dev/", "wss://mine.example.org"],
                TeamPolicy::default(),
            ),
            team(
                "b",
                &["wss://relay.acme.dev", "not a relay"],
                TeamPolicy::default(),
            ),
        ];
        assert_eq!(
            merge_relays(vec!["wss://mine.example.org".into()], &teams),
            ["wss://mine.example.org", "wss://relay.acme.dev/"]
        );
    }

    #[test]
    fn each_default_comes_from_the_first_team_that_sets_it() {
        let teams = [
            team(
                "a",
                &[],
                TeamPolicy {
                    floor: Some(PermissionMode::Ask),
                    ..TeamPolicy::default()
                },
            ),
            team(
                "b",
                &[],
                TeamPolicy {
                    turns: Some(TurnMode::Host),
                    floor: Some(PermissionMode::AutoEdit),
                    daily_budget: Some(10.0),
                },
            ),
        ];
        assert_eq!(
            first_policy(&teams),
            TeamPolicy {
                turns: Some(TurnMode::Host),
                floor: Some(PermissionMode::Ask),
                daily_budget: Some(10.0),
            }
        );
    }

    #[test]
    fn a_new_share_takes_the_choice_then_the_team_then_the_settings() {
        let settings = TeamPolicy {
            turns: None,
            floor: Some(PermissionMode::AutoEdit),
            daily_budget: Some(5.0),
        };
        let team = TeamPolicy {
            turns: Some(TurnMode::Host),
            floor: None,
            daily_budget: Some(10.0),
        };
        let policy = share_policy(&TeamPolicy::default(), &team, &settings).unwrap();
        assert_eq!(policy.turns, TurnMode::Host);
        assert_eq!(policy.floor, PermissionMode::AutoEdit);
        assert_eq!(policy.budgets.member_daily, Some(10.0));

        let chosen = TeamPolicy {
            turns: Some(TurnMode::Members),
            floor: Some(PermissionMode::Ask),
            daily_budget: None,
        };
        let policy = share_policy(&chosen, &team, &settings).unwrap();
        assert_eq!(policy.turns, TurnMode::Members);
        assert_eq!(policy.floor, PermissionMode::Ask);
        // Nobody's turns run on this Mac's keys, so there's nothing to budget.
        assert_eq!(policy.budgets.member_daily, None);

        let loose = TeamPolicy {
            floor: Some(PermissionMode::FullAuto),
            ..TeamPolicy::default()
        };
        assert!(share_policy(&loose, &team, &settings).is_err());
    }
}
