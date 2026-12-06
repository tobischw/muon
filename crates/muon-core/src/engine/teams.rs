//! Organizations' team profiles (`contributes.teams`,
//! docs/multiplayer/teams.md): the one place the rest of the engine reads
//! them from, and what they add to sharing.

use super::Engine;
use crate::chamber::relay;
use crate::preferences::keys;
use crate::protocol::{PermissionMode, TeamInfo, TeamPolicy};

impl Engine {
    /// The teams of the globally enabled extensions, in the order the
    /// extensions load (bundled, then installed, then dev).
    pub fn teams(&self) -> Vec<TeamInfo> {
        self.inner.extensions().effective(None).teams().to_vec()
    }

    /// The relays a shared Mac registers with and its invites name: those
    /// in `multiplayer.relays`, then each team's.
    pub fn sharing_relays(&self) -> Vec<String> {
        let own = relay::usable(self.inner.prefs().values().get(keys::MULTIPLAYER_RELAYS));
        merge_relays(own, &self.teams())
    }

    /// The defaults for a newly shared project: the first team's policy,
    /// field by field; what it leaves out comes from the settings.
    pub fn team_policy(&self) -> TeamPolicy {
        first_policy(&self.teams())
    }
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
    use crate::protocol::TurnMode;

    fn team(id: &str, relays: &[&str], policy: TeamPolicy) -> TeamInfo {
        TeamInfo {
            id: format!("acme.team/{id}"),
            extension_id: "acme.team".into(),
            name: id.into(),
            relays: relays.iter().map(|r| (*r).to_owned()).collect(),
            servers: vec![],
            presets: vec![],
            policy,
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
}
