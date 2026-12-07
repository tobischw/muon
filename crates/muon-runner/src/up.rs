//! `muon-runner up`: set a runner up the first time, by asking or from
//! flags, then serve it and print the owner invite to paste into Muon
//! (docs/remote-runners.md §15). Later runs reuse `<data>/runner.json`.

use std::collections::HashSet;
use std::io::IsTerminal;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use muon_core::chamber::audit::{AuditEntry, AuditLog};
use muon_core::chamber::configured;
use muon_core::chamber::host::ChamberHost;
use muon_core::chamber::invites::Terms;
use muon_core::chamber::members::{CreatedInvite, WaitingEntry};
use muon_core::chamber::relay;
use muon_core::chamber::server::computer_name;
use muon_core::chamber::wire::HostAbout;
use muon_core::chamber::{HostId, Role};
use muon_core::protocol::{KeyStatus, RunnerProfile, SharingPreset, now_ms};
use muon_core::runners::Host;
use serde_json::json;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::ask::Ask;
use crate::qr;
use crate::setup::{self, Choices, Machine, RunnerSetup};

/// How often the projects folder is looked at again for new repositories.
const RESCAN: Duration = Duration::from_secs(60);
/// How often the waiting room is looked at while serving.
const WAITING_POLL: Duration = Duration::from_secs(1);

pub struct UpOptions {
    pub data: PathBuf,
    pub extensions: PathBuf,
    /// Don't ask: take the flags, the remembered setup and the profile.
    pub yes: bool,
    /// Ask again even though a setup is remembered.
    pub reconfigure: bool,
    pub choices: Choices,
    /// What this machine is: [`machine`], or a stand-in in tests.
    pub machine: Machine,
}

/// A runner set up and listening, before it serves.
pub struct Running {
    pub host: Arc<Host>,
    pub listener: TcpListener,
    pub setup: RunnerSetup,
    /// The owner invite, while none of the owner's devices is let in yet.
    pub invite: Option<CreatedInvite>,
    /// Whether someone at the terminal answers who's let in.
    pub console: bool,
}

pub fn run(options: UpOptions, ask: &mut dyn Ask) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let served = runtime.block_on(async {
        let running = start(&options, ask).await?;
        announce(&running);
        serve(running).await
    });
    // A question to the terminal may still be waiting for a line; don't wait for it.
    runtime.shutdown_timeout(Duration::from_secs(1));
    served
}

/// Set up (asking what isn't remembered or given), open the host, find
/// its projects and listen.
pub async fn start(options: &UpOptions, ask: &mut dyn Ask) -> Result<Running> {
    let machine = &options.machine;
    let previous = setup::load(&options.data)?;
    let asking = !options.yes && (previous.is_none() || options.reconfigure);
    let mut choices = options.choices.clone();
    let remembered = |f: fn(&RunnerSetup) -> Option<String>| previous.as_ref().and_then(f);

    // The name comes first: the host opens under it.
    if asking && choices.name.is_none() {
        let name = remembered(|s| Some(s.name.clone())).unwrap_or(machine.hostname.clone());
        choices.name = Some(ask.line("Name this computer", &name)?);
    }
    let name = choices
        .name
        .clone()
        .or(remembered(|s| Some(s.name.clone())))
        .unwrap_or(machine.hostname.clone());
    let host = Host::open_as(options.data.clone(), options.extensions.clone(), &name)?;
    let profiles = host.engine().runner_profiles();

    if asking && choices.profile.is_none() && !profiles.is_empty() {
        let listed: Vec<String> = profiles
            .iter()
            .map(|p| format!("{}: {}", p.title, p.description))
            .collect();
        let picked = ask.pick(
            "What kind of runner is this?",
            &listed,
            Some("None: set each thing yourself"),
        )?;
        choices.profile = Some(picked.map(|i| profiles[i].id.clone()).unwrap_or_default());
    }
    let profile = match choices.profile.as_deref() {
        None | Some("") => None,
        Some(id) => Some(setup::find_profile(&profiles, id)?),
    };
    if asking && choices.projects.is_none() {
        let default = remembered(|s| s.projects.as_ref().map(|p| p.display().to_string()))
            .or(profile.and_then(|p| p.projects.clone()))
            .unwrap_or("~/projects".into());
        let projects = ask.line("Where do projects live", &default)?;
        choices.projects = Some(PathBuf::from(projects));
    }
    if asking {
        ask_how_to_reach(&mut choices, machine, profile, ask)?;
    } else if previous.is_none() && choices.tailscale.is_none() && choices.bind.is_none() {
        // Nobody said how: Tailscale, where it's on, is the quiet choice.
        choices.tailscale = machine.tailscale.map(|_| true);
    }
    let preset = match profile {
        Some(profile) => sharing_preset(&host, profile),
        None => None,
    };
    let setup = setup::resolve(
        previous.as_ref(),
        &choices,
        profile,
        preset.as_ref(),
        machine,
    );
    setup::save(&options.data, &setup)?;

    check_keys(&host, &setup.providers, asking.then_some(ask))?;
    host.chamber().set_about(HostAbout {
        profile: setup.profile.as_ref().map(|p| p.title.clone()),
        sandboxed: setup.sandbox,
    });
    let listener = TcpListener::bind(&setup.bind)
        .await
        .with_context(|| format!("cannot listen on {}", setup.bind))?;
    let host_id = host.chamber().key().public().host_id();
    let addrs = addresses(&setup, &options.data, &host_id, &listener)?;
    host.chamber().set_addrs(addrs.clone());
    if let Some(dir) = &setup.projects {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
        share_projects(&host, dir, &setup).await;
    }
    let invite = match owner_has_device(host.chamber()) {
        true => None,
        false => Some(owner_invite(
            host.chamber(),
            &options.data,
            &setup.name,
            addrs,
        )?),
    };
    Ok(Running {
        host,
        listener,
        setup,
        invite,
        console: !options.yes,
    })
}

/// Tailscale when it's on and wanted; otherwise a relay, or nothing for an
/// SSH tunnel.
fn ask_how_to_reach(
    choices: &mut Choices,
    machine: &Machine,
    profile: Option<&RunnerProfile>,
    ask: &mut dyn Ask,
) -> Result<()> {
    if choices.tailscale.is_none()
        && choices.bind.is_none()
        && let Some(ip) = machine.tailscale
    {
        let question = format!("Tailscale is on ({ip}). Reach this runner over your tailnet?");
        choices.tailscale = Some(ask.yes(&question, true)?);
    }
    let has_relay = !choices.relays.is_empty() || profile.is_some_and(|p| !p.relays.is_empty());
    if choices.tailscale != Some(true) && !has_relay {
        loop {
            let relay = ask.line(
                "A relay to reach it through (wss://…), or Enter for an SSH tunnel",
                "",
            )?;
            if relay.is_empty() {
                break;
            }
            match relay::parse(&relay) {
                Ok(_) => {
                    choices.relays.push(relay);
                    break;
                }
                Err(e) => println!("{e:#}"),
            }
        }
    }
    Ok(())
}

/// The profile's sharing preset, if the extension that has it is enabled here.
fn sharing_preset(host: &Host, profile: &RunnerProfile) -> Option<SharingPreset> {
    let id = profile.sharing_preset.as_ref()?;
    let presets = host
        .engine()
        .extension_contributions(None)
        .map(|c| c.sharing_presets)
        .unwrap_or_default();
    let found = presets.into_iter().find(|p| &p.id == id);
    if found.is_none() {
        tracing::warn!(
            "{} uses the sharing preset {id}, which isn't installed here",
            profile.title
        );
    }
    found
}

/// Ask for the keys of the providers the profile names that have none;
/// without a terminal, say how to add them.
fn check_keys(host: &Host, providers: &[String], ask: Option<&mut dyn Ask>) -> Result<()> {
    let summaries = host.engine().providers();
    let missing: Vec<_> = providers
        .iter()
        .filter_map(|id| summaries.iter().find(|p| &p.id == id))
        .filter(|p| p.key_status == KeyStatus::Missing)
        .collect();
    match ask {
        Some(ask) => {
            for provider in missing {
                let key = ask.secret(&format!(
                    "{} key, for turns on this runner (Enter to skip)",
                    provider.name
                ))?;
                if !key.is_empty() {
                    host.engine().set_provider_key(&provider.id, &key)?;
                }
            }
        }
        None => {
            for provider in missing {
                let env = provider.key_env.as_deref().unwrap_or("its key variable");
                println!(
                    "No {} key here yet: `muon-runner set-key {}`, or set {env}.",
                    provider.name, provider.id
                );
            }
        }
    }
    Ok(())
}

/// Where invites say to connect: the setup's own addresses, then its
/// relays; or, without any, the relays, then this listener.
fn addresses(
    setup: &RunnerSetup,
    data: &Path,
    host: &HostId,
    listener: &TcpListener,
) -> Result<Vec<String>> {
    let mut relays = configured::relays(data);
    for address in &setup.relays {
        if !relays.contains(address) {
            relays.push(address.clone());
        }
    }
    let through_relays = relays.iter().map(|r| relay::client_address(r, host));
    let own = match setup.addrs.is_empty() {
        true => vec![setup::listener_url(listener.local_addr()?)],
        false => setup.addrs.clone(),
    };
    Ok(match setup.addrs.is_empty() {
        true => through_relays.chain(own).collect(),
        false => own.into_iter().chain(through_relays).collect(),
    })
}

/// Add the git repositories in `dir` as projects, and share the new ones
/// so the owner's devices see them. Answers their names.
async fn share_projects(host: &Host, dir: &Path, setup: &RunnerSetup) -> Vec<String> {
    let mut shared = Vec::new();
    for repo in setup::repositories(dir) {
        let Some(path) = repo.to_str() else { continue };
        let project = match host.engine().add_project(path).await {
            Ok(project) => project,
            Err(e) => {
                tracing::warn!("couldn't add {path}: {e:#}");
                continue;
            }
        };
        if host.chamber().shared().is_shared(&project.id) {
            continue;
        }
        match host.chamber().share(&project.id, setup.share_policy()) {
            Ok(()) => shared.push(project.name),
            Err(e) => tracing::warn!("couldn't share {}: {e:#}", project.name),
        }
    }
    shared
}

fn owner_has_device(chamber: &ChamberHost) -> bool {
    let members = chamber.members();
    members.owner().is_some_and(|owner| {
        members
            .devices_of(&owner.id)
            .iter()
            .any(|d| d.revoked.is_none())
    })
}

/// An invite for the owner's own device, as `pair` makes.
fn owner_invite(
    chamber: &ChamberHost,
    data: &Path,
    name: &str,
    addrs: Vec<String>,
) -> Result<CreatedInvite> {
    let members = chamber.members();
    let owner = members.owner().context("the runner has no owner")?;
    let terms = Terms {
        project: None,
        role: Role::Owner,
        label: "Your device".into(),
        expires_in: None,
        uses: None,
        member: Some(owner.id.clone()),
    };
    let created = members.create_invite(chamber.key(), name, addrs, &owner.id, terms)?;
    record(
        data,
        AuditEntry::new(&owner.id, "inviteCreated")
            .details(json!({ "invite": created.invite.id, "device": true })),
    );
    Ok(created)
}

fn record(data: &Path, entry: AuditEntry) {
    if let Err(e) = AuditLog::open(data.join("audit.jsonl")).and_then(|log| log.append(entry)) {
        eprintln!("couldn't write the audit log: {e:#}");
    }
}

/// What `up` prints once it's listening: where it is and, for a new
/// runner, the invite to paste into Muon.
fn announce(running: &Running) {
    let setup = &running.setup;
    let profile = setup
        .profile
        .as_ref()
        .map(|p| format!(" ({})", p.title))
        .unwrap_or_default();
    println!();
    println!("{} is up{profile}.", setup.name);
    if let Some(dir) = &setup.projects {
        let names: Vec<String> = setup::repositories(dir)
            .iter()
            .filter_map(|r| r.file_name()?.to_str().map(str::to_owned))
            .collect();
        match names.is_empty() {
            true => println!("Clone repositories into {} to work on them.", dir.display()),
            false => println!("Projects in {}: {}.", dir.display(), names.join(", ")),
        }
    }
    let Some(invite) = &running.invite else {
        println!("Add another of your devices with `muon-runner pair`.");
        return;
    };
    println!();
    println!("In Muon, open Add a runner, pick A server I control, and paste:");
    println!();
    println!("{}", invite.link);
    println!();
    // Only for a person at a terminal: in a log, it's noise.
    if std::io::stdout().is_terminal()
        && let Some(code) = qr::render(&invite.link)
    {
        println!("{code}");
    }
    let hours = invite.invite.expires.saturating_sub(now_ms()) / 3_600_000;
    println!("It works once and expires in {hours} hours. When Muon shows a six-digit code,");
    match running.console {
        true => println!("check that it matches the one here."),
        false => println!("let it in with `muon-runner admit <code>`."),
    }
}

/// Serve until stopped: connections, relays, new repositories and, with
/// someone at the terminal, who's let in.
pub async fn serve(running: Running) -> Result<()> {
    let Running {
        host,
        listener,
        setup,
        console,
        ..
    } = running;
    let data = host.engine().data_dir().to_path_buf();
    let mut relays = configured::relays(&data);
    relays.extend(
        setup
            .relays
            .iter()
            .filter(|r| !relays.contains(r))
            .cloned()
            .collect::<Vec<_>>(),
    );
    let stop = CancellationToken::new();
    host.serve_relays(&relays, stop.clone());
    if let Some(dir) = setup.projects.clone() {
        tokio::spawn(rescan(Arc::downgrade(&host), dir, setup.clone()));
    }
    tokio::spawn(follow_waiting_room(Arc::downgrade(&host), data, console));
    tracing::info!("serving on {}", listener.local_addr()?);
    let served = tokio::select! {
        served = host.clone().serve(listener) => served,
        _ = tokio::signal::ctrl_c() => Ok(()),
    };
    stop.cancel();
    host.engine().shutdown();
    served
}

async fn rescan(host: std::sync::Weak<Host>, dir: PathBuf, setup: RunnerSetup) {
    loop {
        tokio::time::sleep(RESCAN).await;
        let Some(host) = host.upgrade() else { return };
        for name in share_projects(&host, &dir, &setup).await {
            println!("Found {name} in {}.", dir.display());
        }
    }
}

/// Tell the terminal about each device that waits to be let in. With
/// someone there, ask; otherwise say how to admit it.
async fn follow_waiting_room(host: std::sync::Weak<Host>, data: PathBuf, console: bool) {
    let mut told = HashSet::new();
    loop {
        tokio::time::sleep(WAITING_POLL).await;
        let Some(host) = host.upgrade() else { return };
        let waiting = host.chamber().members().waiting(None);
        for entry in waiting.into_iter().filter(|w| !w.denied) {
            if !told.insert(entry.device.clone()) {
                continue;
            }
            println!();
            println!("{}", waiting_line(&entry));
            if !console {
                let code = entry.code.replace(' ', "");
                println!("Let them in with `muon-runner admit {code}`.");
                continue;
            }
            let question = "Does Muon show the same code? Let them in?";
            let answer =
                tokio::task::spawn_blocking(move || crate::ask::Terminal.yes(question, false))
                    .await;
            let admit = matches!(answer, Ok(Ok(true)));
            if let Err(e) = decide(&host, &data, &entry, admit) {
                println!("{e:#}");
            }
        }
    }
}

/// "Laptop wants in as your device, with the code 482 913."
fn waiting_line(entry: &WaitingEntry) -> String {
    let wants = match (&entry.project, &entry.member) {
        (Some(project), _) => format!("wants to join {project}"),
        (None, Some(_)) => "wants in as your device".into(),
        (None, None) => "wants to join this runner".into(),
    };
    format!("{} {wants}, with the code {}.", entry.name, entry.code)
}

/// Admit or turn away a waiting device, as `admit` and `deny` do.
pub fn decide(host: &Host, data: &Path, entry: &WaitingEntry, admit: bool) -> Result<()> {
    let members = host.chamber().members();
    let owner = members.owner().context("the runner has no owner")?;
    let action = if admit { "admitted" } else { "denied" };
    let mut audit = AuditEntry::new(&owner.id, action)
        .details(json!({ "device": entry.device, "invite": entry.invite }));
    if let Some(project) = &entry.project {
        audit = audit.project(project.clone());
    }
    if admit {
        let admitted = members.admit(&entry.device)?;
        println!("Let {} in.", admitted.member.label);
    } else {
        members.deny(&entry.device)?;
        println!("Turned {} away.", entry.name);
    }
    record(data, audit);
    Ok(())
}

/// This machine's name, home and Tailscale address.
pub fn machine() -> Machine {
    Machine {
        hostname: computer_name(),
        home: dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")),
        tailscale: tailscale_ip(),
    }
}

/// This machine's Tailscale IPv4 address, when the `tailscale` command is
/// installed and connected.
fn tailscale_ip() -> Option<IpAddr> {
    let output = std::process::Command::new("tailscale")
        .args(["ip", "-4"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let ip: IpAddr = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()?;
    // 100.64.0.0/10, Tailscale's range.
    match ip {
        IpAddr::V4(v4) if v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64 => Some(ip),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use muon_core::chamber::invites::{self, Presented};
    use muon_core::protocol::{Envelope, RunnerKind, RunnerState, TurnMode};
    use muon_core::runners::Hub;

    use super::*;
    use crate::ask::Scripted;

    const PATIENCE: Duration = Duration::from_secs(30);

    fn bundled() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/extensions")
    }

    fn stand_in() -> Machine {
        Machine {
            hostname: "build-box".into(),
            home: PathBuf::from("/home/ana"),
            tailscale: None,
        }
    }

    /// A folder of projects with one repository, `shop-app`.
    fn projects() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("shop-app");
        std::fs::create_dir(&repo).unwrap();
        std::fs::write(repo.join("README.md"), "shop\n").unwrap();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
                .args(args)
                .current_dir(&repo)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "first"]);
        dir
    }

    fn options(data: &Path, choices: Choices) -> UpOptions {
        UpOptions {
            data: data.to_owned(),
            extensions: bundled(),
            yes: true,
            reconfigure: false,
            choices,
            machine: stand_in(),
        }
    }

    fn ci_box(projects: &Path) -> Choices {
        Choices {
            projects: Some(projects.to_owned()),
            profile: Some("muon.runners/ci-box".into()),
            bind: Some("127.0.0.1:0".into()),
            ..Choices::default()
        }
    }

    #[tokio::test]
    async fn up_yes_writes_the_setup_shares_the_projects_and_offers_an_owner_invite() {
        let data = tempfile::tempdir().unwrap();
        let projects = projects();
        let running = start(
            &options(data.path(), ci_box(projects.path())),
            &mut Scripted::new(&[]),
        )
        .await
        .unwrap();

        let saved = setup::load(data.path()).unwrap().unwrap();
        assert_eq!(saved.name, "build-box");
        assert_eq!(saved.profile.as_ref().unwrap().title, "CI box");
        assert!(saved.sandbox);
        assert_eq!(saved.providers, ["anthropic"]);

        let chamber = running.host.chamber();
        let ids = chamber.shared().ids();
        assert_eq!(ids.len(), 1, "shop-app is shared for the owner's devices");
        let policy = chamber.shared().get(&ids[0]).unwrap().policy;
        assert_eq!(policy.turns, TurnMode::Host);
        assert_eq!(policy.budgets.member_daily, Some(20.0));
        assert_eq!(policy.shell, Role::Admin);

        let invite = running.invite.as_ref().expect("an owner invite");
        let Presented::Link(link) = invites::parse(&invite.link).unwrap() else {
            panic!("not a link");
        };
        assert_eq!(link.body.role, Role::Owner);
        assert_eq!(link.body.host.name, "build-box");
        let port = running.listener.local_addr().unwrap().port();
        assert_eq!(
            link.body.host.addrs,
            [format!("ws://127.0.0.1:{port}/chamber")]
        );
        running.host.engine().shutdown();
        drop(running);

        // Again, with nothing said: the same setup, and the project isn't shared twice.
        let again = start(
            &options(data.path(), Choices::default()),
            &mut Scripted::new(&[]),
        )
        .await
        .unwrap();
        assert_eq!(setup::load(data.path()).unwrap().unwrap(), saved);
        assert_eq!(again.host.chamber().shared().ids(), ids);
        again.host.engine().shutdown();
    }

    #[tokio::test]
    async fn the_first_up_asks_and_remembers_the_answers() {
        let data = tempfile::tempdir().unwrap();
        let projects = projects();
        let mut answers = Scripted::new(&[
            "studio",                          // name
            "2",                               // Team server
            projects.path().to_str().unwrap(), // where projects live
            "wss://relay.example.org",         // a relay
        ]);
        let mut asked = options(data.path(), Choices::default());
        asked.yes = false;
        asked.choices.bind = Some("127.0.0.1:0".into());
        let running = start(&asked, &mut answers).await.unwrap();
        let saved = setup::load(data.path()).unwrap().unwrap();
        assert_eq!(saved.name, "studio");
        assert_eq!(saved.profile.unwrap().id, "muon.runners/team");
        assert_eq!(saved.turns, TurnMode::Members);
        assert_eq!(saved.relays, ["wss://relay.example.org"]);
        assert_eq!(saved.invite.unwrap().uses, 10, "the Small team preset");
        assert!(answers.0.is_empty(), "every question was asked");
        running.host.engine().shutdown();
    }

    struct Quiet;

    impl muon_core::EventSink for Quiet {
        fn emit(&self, _: &Envelope) {}
    }

    /// The whole way: `up --yes` on a runner, and a desktop's hub pasting
    /// its owner invite over a localhost Chamber session. The runner's
    /// owner compares codes and lets it in; it shows as a runner of your
    /// own, with its profile and project.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_desktop_adds_a_runner_set_up_with_up_yes() {
        let data = tempfile::tempdir().unwrap();
        let projects = projects();
        let running = start(
            &options(data.path(), ci_box(projects.path())),
            &mut Scripted::new(&[]),
        )
        .await
        .unwrap();
        let invite = running.invite.clone().unwrap().link;
        let host = running.host.clone();
        tokio::spawn(serve(running));

        let home = tempfile::tempdir().unwrap();
        let hub = Hub::open(home.path().to_owned(), bundled(), Arc::new(Quiet)).unwrap();
        let status = hub.join_project(&invite, None, "Laptop").await.unwrap();
        let entry = host
            .chamber()
            .members()
            .waiting(None)
            .into_iter()
            .find(|w| w.code == status.code)
            .expect("the same code on both sides");
        decide(&host, data.path(), &entry, true).unwrap();
        let added = tokio::time::timeout(PATIENCE, hub.await_admission(&status.runner))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(added.name, "build-box");
        assert_eq!(
            added.kind,
            RunnerKind::Own,
            "your own runner, not someone's host"
        );

        let connected = tokio::time::timeout(PATIENCE, async {
            loop {
                let runner = hub.runner_status(&status.runner).unwrap();
                if runner.state == RunnerState::Connected && !runner.projects.is_empty() {
                    return runner;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("connected, with the runner's project");
        assert_eq!(connected.profile.as_deref(), Some("CI box"));
        assert_eq!(connected.sandboxed, Some(true));
        assert_eq!(connected.projects[0].name, "shop-app");
        hub.shutdown();
        host.engine().shutdown();
    }
}
