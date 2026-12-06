//! `sharingPresets` and `teams` (docs/multiplayer/teams.md): ways to share
//! a project in one pick, and an organization's relays, servers and
//! defaults for sharing. Presets hold only what the share dialog itself
//! offers, so picking one never allows more than picking by hand would.

use std::collections::HashSet;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::manifest::Contributes;
use super::validate::is_local_id;
use crate::chamber::invites::MAX_USES;
use crate::protocol::{
    PermissionMode, Role, SharingPreset, TeamInfo, TeamPolicy, TeamServer, TurnMode,
};

/// The most a preset or team may set as each person's daily budget, as
/// `multiplayer.defaultDailyBudget` allows.
pub const MAX_DAILY_BUDGET: f64 = 1000.0;

const HOUR_MS: u64 = 3_600_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SharingPresetDecl {
    pub id: String,
    pub title: String,
    pub description: String,
    pub role: Role,
    pub invite_expires: InviteExpiry,
    /// How many people can use the invite; 1 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<TurnMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_budget: Option<f64>,
}

/// The expiries the share dialog offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InviteExpiry {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "1d")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
}

impl InviteExpiry {
    pub fn millis(self) -> u64 {
        match self {
            Self::Hour => HOUR_MS,
            Self::Day => 24 * HOUR_MS,
            Self::Week => 7 * 24 * HOUR_MS,
            Self::Month => 30 * 24 * HOUR_MS,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TeamDecl {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relays: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<TeamServerDecl>,
    /// Ids of this extension's own `sharingPresets`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<TeamPolicyDecl>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TeamServerDecl {
    pub name: String,
    pub url: String,
    pub host_key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TeamPolicyDecl {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<TurnMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_budget: Option<f64>,
}

impl TeamPolicyDecl {
    fn to_policy(&self) -> TeamPolicy {
        TeamPolicy {
            turns: self.turns,
            floor: self.floor,
            daily_budget: self.daily_budget,
        }
    }
}

/// Every problem with `c`'s sharing presets and teams, as (field, message).
pub fn problems(c: &Contributes) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    for (i, preset) in c.sharing_presets.iter().enumerate() {
        let field = format!("contributes.sharingPresets[{i}]");
        let mut problem = |inner: &str, message: String| {
            out.push((format!("{field}.{inner}"), message));
        };
        id_problems(&preset.id, &mut ids, |m| problem("id", m));
        if preset.title.trim().is_empty() {
            problem("title", "must not be empty".into());
        }
        if preset.description.trim().is_empty() {
            problem("description", "must not be empty".into());
        }
        if preset.role == Role::Owner {
            problem("role", "nobody can be invited as an owner".into());
        }
        if let Some(uses) = preset.uses
            && !(1..=MAX_USES).contains(&uses)
        {
            problem("uses", format!("must be from 1 to {MAX_USES}"));
        }
        if let Some(why) = floor_problem(preset.floor) {
            problem("floor", why);
        }
        if let Some(why) = budget_problem(preset.daily_budget, preset.turns) {
            problem("dailyBudget", why);
        }
    }
    let mut team_ids = HashSet::new();
    for (i, team) in c.teams.iter().enumerate() {
        let field = format!("contributes.teams[{i}]");
        let mut problem = |inner: &str, message: String| {
            out.push((format!("{field}.{inner}"), message));
        };
        id_problems(&team.id, &mut team_ids, |m| problem("id", m));
        if team.name.trim().is_empty() || team.name.chars().count() > 40 {
            problem("name", "must be 1 to 40 characters".into());
        }
        for (j, relay) in team.relays.iter().enumerate() {
            if let Err(why) = websocket_address(relay) {
                problem(&format!("relays[{j}]"), why);
            }
        }
        for (j, server) in team.servers.iter().enumerate() {
            if server.name.trim().is_empty() {
                problem(&format!("servers[{j}].name"), "must not be empty".into());
            }
            if let Err(why) = websocket_address(&server.url) {
                problem(&format!("servers[{j}].url"), why);
            }
            if let Err(why) = host_key(&server.host_key) {
                problem(&format!("servers[{j}].hostKey"), why);
            }
        }
        for (j, preset) in team.presets.iter().enumerate() {
            if !c.sharing_presets.iter().any(|p| p.id == *preset) {
                problem(
                    &format!("presets[{j}]"),
                    format!("\"{preset}\" isn't one of this extension's sharingPresets"),
                );
            }
        }
        if let Some(policy) = &team.policy {
            if let Some(why) = floor_problem(policy.floor) {
                problem("policy.floor", why);
            }
            if let Some(why) = budget_problem(policy.daily_budget, None) {
                problem("policy.dailyBudget", why);
            }
        }
    }
    out
}

fn id_problems<'a>(id: &'a str, seen: &mut HashSet<&'a str>, mut problem: impl FnMut(String)) {
    if !is_local_id(id) {
        problem(format!(
            "\"{id}\" must start with a letter and use letters, digits and '-'"
        ));
    } else if !seen.insert(id) {
        problem("used twice".into());
    }
}

/// The share dialog offers Ask and Auto-edit; Full auto with other
/// people's input needs the owner to set it on purpose.
fn floor_problem(floor: Option<PermissionMode>) -> Option<String> {
    (floor == Some(PermissionMode::FullAuto)).then(|| {
        "must be \"ask\" or \"autoEdit\": a preset can't loosen what others' turns may do".into()
    })
}

fn budget_problem(budget: Option<f64>, turns: Option<TurnMode>) -> Option<String> {
    let budget = budget?;
    if !(0.0..=MAX_DAILY_BUDGET).contains(&budget) {
        return Some(format!("must be from 0 to {MAX_DAILY_BUDGET}"));
    }
    (turns == Some(TurnMode::Members))
        .then(|| "only applies when turns use this Mac's keys (\"turns\": \"host\")".into())
}

/// A relay's or server's address: `wss://`, or `ws://` to this computer.
fn websocket_address(address: &str) -> Result<(), String> {
    let url = Url::parse(address).map_err(|_| format!("\"{address}\" isn't a URL"))?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    match url.scheme() {
        "wss" => Ok(()),
        "ws" if loopback => Ok(()),
        _ => Err(format!(
            "\"{address}\" must start with wss:// (ws:// only to this computer)"
        )),
    }
}

/// An Ed25519 public key, base64url without padding (Chamber §12.1).
fn host_key(key: &str) -> Result<(), String> {
    match URL_SAFE_NO_PAD.decode(key) {
        Ok(bytes) if bytes.len() == 32 => Ok(()),
        Ok(_) => Err("must be an Ed25519 public key: 32 bytes".into()),
        Err(_) => Err("must be base64url without padding".into()),
    }
}

/// The presets of the extension `id`, with qualified ids.
pub fn presets(id: &str, c: &Contributes) -> Vec<SharingPreset> {
    c.sharing_presets
        .iter()
        .map(|p| SharingPreset {
            id: format!("{id}/{}", p.id),
            extension_id: id.to_owned(),
            title: p.title.clone(),
            description: p.description.clone(),
            role: p.role,
            expires_in: p.invite_expires.millis(),
            uses: p.uses.unwrap_or(1),
            turns: p.turns,
            floor: p.floor,
            daily_budget: p.daily_budget,
        })
        .collect()
}

/// The teams of the extension `id`, with qualified ids.
pub fn teams(id: &str, c: &Contributes) -> Vec<TeamInfo> {
    c.teams
        .iter()
        .map(|t| TeamInfo {
            id: format!("{id}/{}", t.id),
            extension_id: id.to_owned(),
            name: t.name.clone(),
            relays: t.relays.clone(),
            servers: t
                .servers
                .iter()
                .map(|s| TeamServer {
                    name: s.name.clone(),
                    url: s.url.clone(),
                    host_key: s.host_key.clone(),
                })
                .collect(),
            presets: t.presets.iter().map(|p| format!("{id}/{p}")).collect(),
            policy: t
                .policy
                .as_ref()
                .map(TeamPolicyDecl::to_policy)
                .unwrap_or_default(),
        })
        .collect()
}

/// What the consent dialog says a team does: "Adds Acme's relay and
/// servers, and sets defaults for sharing".
pub fn team_sentence(team: &TeamDecl) -> String {
    let plural = |n: usize, one: &str| match n {
        1 => one.to_owned(),
        _ => format!("{one}s"),
    };
    let adds: Vec<String> = [(team.relays.len(), "relay"), (team.servers.len(), "server")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| plural(n, what))
        .collect();
    let sets = team.policy.is_some() || !team.presets.is_empty();
    match (adds.is_empty(), sets) {
        (false, true) => format!(
            "Adds {}'s {}, and sets defaults for sharing",
            team.name,
            adds.join(" and ")
        ),
        (false, false) => format!("Adds {}'s {}", team.name, adds.join(" and ")),
        (true, _) => format!("Sets {}'s defaults for sharing", team.name),
    }
}

/// Everything a team's consent covers, one item a line: a change to any
/// of it asks again.
pub fn team_detail(team: &TeamDecl) -> String {
    let mut lines: Vec<String> = team.relays.iter().map(|r| format!("Relay {r}")).collect();
    lines.extend(
        team.servers
            .iter()
            .map(|s| format!("Server {} {} key {}", s.name, s.url, s.host_key)),
    );
    if let Some(policy) = &team.policy {
        lines.push(format!(
            "Defaults: {}",
            serde_json::to_string(policy).unwrap_or_default()
        ));
    }
    if !team.presets.is_empty() {
        lines.push(format!("Presets: {}", team.presets.join(", ")));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::validate::{Author, load};
    use super::*;

    /// A team extension with one preset, as an organization might write it.
    fn manifest() -> Value {
        json!({
            "manifestVersion": 1, "id": "acme.team", "version": "1.0.0",
            "engines": { "muon": ">=0.1.0" }, "displayName": "Acme",
            "description": "Acme's relay, build server and sharing defaults.", "categories": ["other"],
            "contributes": {
                "sharingPresets": [{
                    "id": "acme-default", "title": "Acme project", "description": "Colleagues, on their own keys.",
                    "role": "collaborator", "turns": "members", "inviteExpires": "7d", "uses": 20, "floor": "autoEdit"
                }],
                "teams": [{
                    "id": "acme", "name": "Acme",
                    "relays": ["wss://relay.acme.dev"],
                    "servers": [{ "name": "Acme build server", "url": "wss://muon.acme.dev/chamber",
                                  "hostKey": URL_SAFE_NO_PAD.encode([9u8; 32]) }],
                    "presets": ["acme-default"],
                    "policy": { "turns": "members", "floor": "autoEdit", "dailyBudget": 10 }
                }]
            }
        })
    }

    type Change = Box<dyn FnOnce(&mut Value)>;

    /// What loading `manifest` after `change` reports.
    fn problems_after(change: impl FnOnce(&mut Value)) -> Vec<String> {
        let mut m = manifest();
        change(&mut m);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("muon-extension.json"), m.to_string()).unwrap();
        match load(dir.path(), Author::Other) {
            Ok(_) => Vec::new(),
            Err(failure) => failure.problems,
        }
    }

    #[test]
    fn a_team_extension_loads_with_qualified_ids() {
        assert_eq!(problems_after(|_| {}), Vec::<String>::new());
        let m: super::super::manifest::Manifest = serde_json::from_value(manifest()).unwrap();
        let presets = presets(&m.id, &m.contributes);
        assert_eq!(presets[0].id, "acme.team/acme-default");
        assert_eq!(presets[0].expires_in, 7 * 24 * HOUR_MS);
        assert_eq!(presets[0].uses, 20);
        let teams = teams(&m.id, &m.contributes);
        assert_eq!(teams[0].id, "acme.team/acme");
        assert_eq!(teams[0].presets, ["acme.team/acme-default"]);
        assert_eq!(teams[0].policy.daily_budget, Some(10.0));
    }

    #[test]
    fn bad_presets_and_teams_are_refused() {
        let cases: Vec<(&str, Change, &str)> = vec![
            (
                "owner role",
                Box::new(|m| m["contributes"]["sharingPresets"][0]["role"] = json!("owner")),
                "sharingPresets[0].role: nobody can be invited as an owner",
            ),
            (
                "unknown role",
                Box::new(|m| m["contributes"]["sharingPresets"][0]["role"] = json!("superuser")),
                "superuser",
            ),
            (
                "loosened floor",
                Box::new(|m| m["contributes"]["sharingPresets"][0]["floor"] = json!("fullAuto")),
                "sharingPresets[0].floor: must be \"ask\" or \"autoEdit\"",
            ),
            (
                "loosened team floor",
                Box::new(|m| m["contributes"]["teams"][0]["policy"]["floor"] = json!("fullAuto")),
                "teams[0].policy.floor:",
            ),
            (
                "expiry the dialog doesn't offer",
                Box::new(|m| m["contributes"]["sharingPresets"][0]["inviteExpires"] = json!("90d")),
                "90d",
            ),
            (
                "too many uses",
                Box::new(|m| m["contributes"]["sharingPresets"][0]["uses"] = json!(500)),
                "sharingPresets[0].uses: must be from 1 to 100",
            ),
            (
                "budget on members' keys",
                Box::new(|m| m["contributes"]["sharingPresets"][0]["dailyBudget"] = json!(5)),
                "sharingPresets[0].dailyBudget: only applies",
            ),
            (
                "short host key",
                Box::new(|m| {
                    m["contributes"]["teams"][0]["servers"][0]["hostKey"] =
                        json!(URL_SAFE_NO_PAD.encode([9u8; 16]))
                }),
                "teams[0].servers[0].hostKey: must be an Ed25519 public key",
            ),
            (
                "host key that isn't base64url",
                Box::new(|m| {
                    m["contributes"]["teams"][0]["servers"][0]["hostKey"] = json!("a+b/c==")
                }),
                "teams[0].servers[0].hostKey: must be base64url",
            ),
            (
                "plain relay",
                Box::new(|m| {
                    m["contributes"]["teams"][0]["relays"][0] = json!("ws://relay.acme.dev")
                }),
                "teams[0].relays[0]:",
            ),
            (
                "unknown preset",
                Box::new(|m| m["contributes"]["teams"][0]["presets"][0] = json!("other")),
                "teams[0].presets[0]: \"other\" isn't one of this extension's sharingPresets",
            ),
            (
                "team id used twice",
                Box::new(|m| {
                    let team = m["contributes"]["teams"][0].clone();
                    m["contributes"]["teams"].as_array_mut().unwrap().push(team);
                }),
                "teams[1].id: used twice",
            ),
        ];
        let mut failed = Vec::new();
        for (name, change, expected) in cases {
            let found = problems_after(change);
            if !found.iter().any(|p| p.contains(expected)) {
                failed.push(format!("{name}: wanted {expected:?}, got {found:?}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    fn team(relays: usize, servers: usize, policy: bool) -> TeamDecl {
        TeamDecl {
            id: "acme".into(),
            name: "Acme".into(),
            relays: vec!["wss://relay.acme.dev".into(); relays],
            servers: (0..servers)
                .map(|_| TeamServerDecl {
                    name: "Build".into(),
                    url: "wss://muon.acme.dev/chamber".into(),
                    host_key: URL_SAFE_NO_PAD.encode([7u8; 32]),
                })
                .collect(),
            presets: vec![],
            policy: policy.then(TeamPolicyDecl::default),
        }
    }

    #[test]
    fn consent_says_plainly_what_a_team_adds() {
        assert_eq!(
            team_sentence(&team(1, 2, true)),
            "Adds Acme's relay and servers, and sets defaults for sharing"
        );
        assert_eq!(team_sentence(&team(2, 0, false)), "Adds Acme's relays");
        assert_eq!(
            team_sentence(&team(0, 0, true)),
            "Sets Acme's defaults for sharing"
        );
    }

    #[test]
    fn addresses_need_tls_except_to_this_computer() {
        assert!(websocket_address("wss://relay.acme.dev").is_ok());
        assert!(websocket_address("ws://127.0.0.1:7400").is_ok());
        assert!(websocket_address("ws://relay.acme.dev").is_err());
        assert!(websocket_address("https://relay.acme.dev").is_err());
    }

    #[test]
    fn host_keys_are_32_bytes_of_base64url() {
        assert!(host_key(&URL_SAFE_NO_PAD.encode([1u8; 32])).is_ok());
        assert!(host_key(&URL_SAFE_NO_PAD.encode([1u8; 31])).is_err());
        assert!(host_key("not base64!").is_err());
    }
}
