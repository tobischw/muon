//! What `muon-runner up` sets up, kept in `<data>/runner.json` so the next
//! `up`, `invite` or `pair` uses the same name, addresses and policy
//! (docs/remote-runners.md §15). Resolving a setup is pure: the prompts and
//! the network are elsewhere.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use muon_core::chamber::Role;
use muon_core::protocol::{
    Budgets, PermissionMode, ProjectPolicy, RunnerProfile, SharingPreset, TurnMode,
};
use serde::{Deserialize, Serialize};

/// Loopback only: reach it through an SSH tunnel, Tailscale or a relay.
pub const DEFAULT_BIND: &str = "127.0.0.1:7390";
const PORT: u16 = 7390;
const FILE: &str = "runner.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerSetup {
    /// What people see this runner as: "build-box".
    pub name: String,
    /// The folder whose git repositories the runner serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projects: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileRef>,
    pub bind: String,
    /// Where invites say to connect, before the relays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addrs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relays: Vec<String>,
    pub turns: TurnMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_budget: Option<f64>,
    #[serde(default)]
    pub sandbox: bool,
    /// Its projects are listed for the runner's members.
    #[serde(default)]
    pub listed: bool,
    /// Providers whose keys `up` checks for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    /// What `invite` uses when it isn't told, from the profile's sharing preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite: Option<InviteDefaults>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRef {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteDefaults {
    pub role: Role,
    pub expires_in_ms: u64,
    pub uses: u32,
}

/// What the command line or the prompts said; `None` leaves a field as
/// it was, or to the profile.
#[derive(Debug, Clone, Default)]
pub struct Choices {
    pub name: Option<String>,
    pub projects: Option<PathBuf>,
    /// A profile id; `Some("")` means none.
    pub profile: Option<String>,
    pub bind: Option<String>,
    pub addrs: Vec<String>,
    pub relays: Vec<String>,
    /// Listen on this machine's Tailscale address.
    pub tailscale: Option<bool>,
}

/// What `up` found about the machine.
#[derive(Debug, Clone)]
pub struct Machine {
    pub hostname: String,
    pub home: PathBuf,
    pub tailscale: Option<IpAddr>,
}

pub fn path(data: &Path) -> PathBuf {
    data.join(FILE)
}

pub fn load(data: &Path) -> Result<Option<RunnerSetup>> {
    let file = path(data);
    match std::fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .with_context(|| format!("{} isn't a runner setup", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", file.display())),
    }
}

pub fn save(data: &Path, setup: &RunnerSetup) -> Result<()> {
    std::fs::create_dir_all(data).with_context(|| format!("cannot create {}", data.display()))?;
    let file = path(data);
    std::fs::write(&file, serde_json::to_string_pretty(setup)? + "\n")
        .with_context(|| format!("cannot write {}", file.display()))
}

/// The profile `id` names: a full `<extensionId>/<profileId>`, or a
/// profile id only one extension has.
pub fn find_profile<'a>(profiles: &'a [RunnerProfile], id: &str) -> Result<&'a RunnerProfile> {
    if let Some(profile) = profiles.iter().find(|p| p.id == id) {
        return Ok(profile);
    }
    let short: Vec<&RunnerProfile> = profiles
        .iter()
        .filter(|p| p.id.rsplit_once('/').is_some_and(|(_, own)| own == id))
        .collect();
    match &short[..] {
        [one] => Ok(one),
        [] => {
            let known: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
            bail!(
                "There's no runner profile {id:?}. Known: {}",
                known.join(", ")
            )
        }
        _ => bail!("More than one extension has a profile {id:?}; give its full id"),
    }
}

/// The setup `up` runs with: each field from `choices`, else as `previous`
/// had it, else from the profile, else the default. Picking a profile
/// again applies all of it; without one, a remembered setup keeps its own.
pub fn resolve(
    previous: Option<&RunnerSetup>,
    choices: &Choices,
    profile: Option<&RunnerProfile>,
    preset: Option<&SharingPreset>,
    machine: &Machine,
) -> RunnerSetup {
    let mut setup = match (profile, previous) {
        (Some(profile), _) => from_profile(profile, preset, machine),
        (None, Some(previous)) if choices.profile.is_none() => previous.clone(),
        (None, _) => bare(machine),
    };
    if let Some(previous) = previous {
        setup.name.clone_from(&previous.name);
        setup.bind.clone_from(&previous.bind);
        setup.addrs.clone_from(&previous.addrs);
        setup.projects = previous.projects.clone().or(setup.projects);
        for relay in &previous.relays {
            add_once(&mut setup.relays, relay);
        }
    }
    if let Some(name) = choices
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        setup.name = name.to_owned();
    }
    if let Some(projects) = &choices.projects {
        setup.projects = Some(expand_home(projects, &machine.home));
    }
    match (choices.tailscale, machine.tailscale) {
        (Some(true), Some(ip)) => setup.bind = tailscale_bind(ip),
        (Some(false), _) if is_tailscale_bind(&setup.bind) => setup.bind = DEFAULT_BIND.into(),
        _ => {}
    }
    if let Some(bind) = &choices.bind {
        setup.bind.clone_from(bind);
    }
    if !choices.addrs.is_empty() {
        setup.addrs.clone_from(&choices.addrs);
    }
    for relay in &choices.relays {
        add_once(&mut setup.relays, relay);
    }
    setup
}

/// A setup for a runner nobody described: this machine's name, loopback,
/// and turns on the runner's keys.
fn bare(machine: &Machine) -> RunnerSetup {
    RunnerSetup {
        name: machine.hostname.clone(),
        projects: None,
        profile: None,
        bind: DEFAULT_BIND.into(),
        addrs: Vec::new(),
        relays: Vec::new(),
        turns: TurnMode::Host,
        floor: None,
        daily_budget: None,
        sandbox: false,
        listed: false,
        providers: Vec::new(),
        invite: None,
    }
}

fn from_profile(
    profile: &RunnerProfile,
    preset: Option<&SharingPreset>,
    machine: &Machine,
) -> RunnerSetup {
    RunnerSetup {
        projects: profile
            .projects
            .as_deref()
            .map(|p| expand_home(Path::new(p), &machine.home)),
        profile: Some(ProfileRef {
            id: profile.id.clone(),
            title: profile.title.clone(),
        }),
        relays: profile.relays.clone(),
        turns: profile.turns,
        floor: preset.and_then(|p| p.floor),
        daily_budget: profile
            .daily_budget
            .filter(|_| profile.turns == TurnMode::Host),
        sandbox: profile.sandbox,
        listed: profile.listed,
        providers: profile.providers.clone(),
        invite: preset.map(|p| InviteDefaults {
            role: p.role,
            expires_in_ms: p.expires_in,
            uses: p.uses,
        }),
        ..bare(machine)
    }
}

fn add_once(list: &mut Vec<String>, item: &str) {
    let same = |known: &String| known.trim_end_matches('/') == item.trim_end_matches('/');
    if !list.iter().any(same) {
        list.push(item.to_owned());
    }
}

pub fn expand_home(path: &Path, home: &Path) -> PathBuf {
    match path.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => path.to_owned(),
    }
}

fn tailscale_bind(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => format!("{v4}:{PORT}"),
        IpAddr::V6(v6) => format!("[{v6}]:{PORT}"),
    }
}

fn is_tailscale_bind(bind: &str) -> bool {
    bind.starts_with("100.") || bind.starts_with("[fd7a:115c:a1e0")
}

impl RunnerSetup {
    /// The policy its projects are shared under when they're first found:
    /// the profile's turns, budget and floor. Admins may use terminals
    /// only on a sandboxed runner (protocol §4.1).
    pub fn share_policy(&self) -> ProjectPolicy {
        let defaults = ProjectPolicy::default();
        ProjectPolicy {
            turns: self.turns,
            floor: self.floor.unwrap_or(defaults.floor),
            budgets: Budgets {
                member_daily: self.daily_budget.filter(|_| self.turns == TurnMode::Host),
                ..Budgets::default()
            },
            shell: if self.sandbox {
                Role::Admin
            } else {
                Role::Owner
            },
            discoverable: self.listed,
            ..defaults
        }
    }
}

/// Where a listener on `bound` is reached, for invites: "every interface"
/// becomes loopback, as reached through an SSH tunnel or Docker's
/// published port.
pub fn listener_url(bound: SocketAddr) -> String {
    let ip = match bound.ip() {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(v6) if v6.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    format!("ws://{}/chamber", SocketAddr::new(ip, bound.port()))
}

/// The git repositories in `dir`: its own, if it's one, else its folders
/// that are.
pub fn repositories(dir: &Path) -> Vec<PathBuf> {
    if dir.join(".git").exists() {
        return vec![dir.to_owned()];
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut repos: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| !is_hidden(p) && p.join(".git").exists())
        .collect();
    repos.sort();
    repos
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(tailscale: Option<&str>) -> Machine {
        Machine {
            hostname: "build-box".into(),
            home: PathBuf::from("/home/ana"),
            tailscale: tailscale.map(|ip| ip.parse().unwrap()),
        }
    }

    fn profile(id: &str, turns: TurnMode) -> RunnerProfile {
        RunnerProfile {
            id: format!("muon.runners/{id}"),
            extension_id: "muon.runners".into(),
            title: format!("{id} title"),
            description: "d".into(),
            projects: Some("~/projects".into()),
            turns,
            daily_budget: Some(20.0),
            sandbox: id == "ci-box",
            listed: id == "team",
            providers: vec!["anthropic".into()],
            relays: vec!["wss://relay.example.org".into()],
            sharing_preset: Some("muon.sharing/small-team".into()),
        }
    }

    fn preset() -> SharingPreset {
        SharingPreset {
            id: "muon.sharing/small-team".into(),
            extension_id: "muon.sharing".into(),
            title: "Small team".into(),
            description: "d".into(),
            role: Role::Collaborator,
            expires_in: 7 * 24 * 3_600_000,
            uses: 10,
            turns: None,
            floor: Some(PermissionMode::Ask),
            daily_budget: None,
        }
    }

    #[test]
    fn a_first_setup_takes_the_profile_and_this_machine() {
        let ci = profile("ci-box", TurnMode::Host);
        let setup = resolve(
            None,
            &Choices::default(),
            Some(&ci),
            Some(&preset()),
            &machine(None),
        );
        assert_eq!(setup.name, "build-box");
        assert_eq!(setup.projects, Some(PathBuf::from("/home/ana/projects")));
        assert_eq!(setup.bind, DEFAULT_BIND);
        assert_eq!(setup.profile.as_ref().unwrap().title, "ci-box title");
        assert_eq!(setup.relays, ["wss://relay.example.org"]);
        assert_eq!(setup.invite.as_ref().unwrap().uses, 10);

        let policy = setup.share_policy();
        assert_eq!(policy.turns, TurnMode::Host);
        assert_eq!(policy.budgets.member_daily, Some(20.0));
        assert_eq!(policy.floor, PermissionMode::Ask);
        assert_eq!(
            policy.shell,
            Role::Admin,
            "a sandboxed runner lets admins in"
        );
    }

    #[test]
    fn a_profile_on_members_keys_sets_no_budget_and_keeps_terminals_for_the_owner() {
        let team = profile("team", TurnMode::Members);
        let setup = resolve(None, &Choices::default(), Some(&team), None, &machine(None));
        let policy = setup.share_policy();
        assert_eq!(policy.turns, TurnMode::Members);
        assert!(policy.discoverable, "a team server lists its projects");
        assert_eq!(policy.budgets.member_daily, None);
        assert_eq!(policy.shell, Role::Owner);
        assert_eq!(policy.floor, ProjectPolicy::default().floor);
    }

    #[test]
    fn flags_win_and_a_remembered_setup_is_kept() {
        let first = resolve(
            None,
            &Choices {
                name: Some("studio".into()),
                projects: Some("~/code".into()),
                tailscale: Some(true),
                relays: vec!["wss://mine.example.org".into()],
                ..Choices::default()
            },
            Some(&profile("personal", TurnMode::Host)),
            None,
            &machine(Some("100.101.102.103")),
        );
        assert_eq!(first.name, "studio");
        assert_eq!(first.projects, Some(PathBuf::from("/home/ana/code")));
        assert_eq!(first.bind, "100.101.102.103:7390");
        assert_eq!(
            first.relays,
            ["wss://relay.example.org", "wss://mine.example.org"]
        );

        // `up --yes` later, with nothing new: the same setup.
        let again = resolve(
            Some(&first),
            &Choices::default(),
            None,
            None,
            &machine(None),
        );
        assert_eq!(again, first);

        // Another profile replaces the profile's part, and keeps the rest.
        let switched = resolve(
            Some(&first),
            &Choices {
                profile: Some("muon.runners/team".into()),
                tailscale: Some(false),
                ..Choices::default()
            },
            Some(&profile("team", TurnMode::Members)),
            None,
            &machine(None),
        );
        assert_eq!(switched.name, "studio");
        assert_eq!(switched.turns, TurnMode::Members);
        assert_eq!(switched.bind, DEFAULT_BIND);
        assert_eq!(switched.projects, first.projects);

        // No profile at all, on purpose.
        let none = resolve(
            Some(&first),
            &Choices {
                profile: Some(String::new()),
                ..Choices::default()
            },
            None,
            None,
            &machine(None),
        );
        assert_eq!(none.profile, None);
        assert_eq!(none.turns, TurnMode::Host);
    }

    #[test]
    fn docker_listens_everywhere_but_invites_name_loopback() {
        let url = |bound: &str| listener_url(bound.parse().unwrap());
        assert_eq!(url("0.0.0.0:7390"), "ws://127.0.0.1:7390/chamber");
        assert_eq!(url("[::]:7390"), "ws://[::1]:7390/chamber");
        assert_eq!(
            url("100.101.102.103:7390"),
            "ws://100.101.102.103:7390/chamber"
        );
    }

    #[test]
    fn the_setup_file_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), None);
        let setup = resolve(
            None,
            &Choices::default(),
            Some(&profile("ci-box", TurnMode::Host)),
            Some(&preset()),
            &machine(None),
        );
        save(dir.path(), &setup).unwrap();
        assert_eq!(load(dir.path()).unwrap(), Some(setup));
        std::fs::write(path(dir.path()), "{").unwrap();
        assert!(load(dir.path()).is_err());
    }

    #[test]
    fn profiles_are_found_by_full_or_short_id() {
        let profiles = [
            profile("team", TurnMode::Members),
            profile("ci-box", TurnMode::Host),
        ];
        assert_eq!(
            find_profile(&profiles, "ci-box").unwrap().id,
            "muon.runners/ci-box"
        );
        assert_eq!(
            find_profile(&profiles, "muon.runners/team").unwrap().id,
            "muon.runners/team"
        );
        let missing = find_profile(&profiles, "nope").unwrap_err().to_string();
        assert!(missing.contains("muon.runners/team"), "{missing}");
    }

    #[test]
    fn repositories_are_the_folder_or_its_git_folders() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b-app", "a-site", ".hidden", "notes"] {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
        }
        for repo in ["b-app", "a-site", ".hidden"] {
            std::fs::create_dir(dir.path().join(repo).join(".git")).unwrap();
        }
        assert_eq!(
            repositories(dir.path()),
            [dir.path().join("a-site"), dir.path().join("b-app")]
        );
        assert_eq!(
            repositories(&dir.path().join("b-app")),
            [dir.path().join("b-app")]
        );
    }
}
