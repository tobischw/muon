//! `muon-runner`: keeps Muon threads running on a machine that stays on,
//! and serves them to the desktop app (docs/remote-runners.md) and to the
//! people it shares projects with (docs/multiplayer/protocol.md).
//!
//! ```text
//! muon-runner up      [--yes] [--reconfigure] [--name NAME] [--projects DIR] [--profile ID] [--tailscale|--no-tailscale] [--bind ADDR] [--addr URL]... [--relay URL]...
//! muon-runner service --print [--systemd|--launchd]   (a user service that runs `up --yes`)
//! muon-runner serve   [--data DIR] [--bind ADDR] [--extensions DIR] [--share PROJECT]... [--listed] [--addr URL]... [--relay URL]...
//! muon-runner invite  --project P --role R --label L [--uses N] [--expires 1d] [--addr URL]... [--relay URL]...
//! muon-runner team-invite --label L [--uses N] [--expires 7d] [--addr URL]... [--relay URL]...
//! muon-runner pair    [--name DEVICE] [--addr URL]... [--relay URL]...   (an owner invite for your own device)
//! muon-runner members                                   (and who's waiting to be let in)
//! muon-runner admit   DEVICE_OR_CODE
//! muon-runner deny    DEVICE_OR_CODE
//! muon-runner remove  MEMBER [--project P]
//! muon-runner revoke-device DEVICE
//! muon-runner pair-token --name NAME                    (HTTP v1)
//! muon-runner clients
//! muon-runner revoke  CLIENT_ID
//! muon-runner set-key PROVIDER                          (reads the key from stdin)
//! muon-runner host-key                                  (for a team extension's `hostKey`)
//! muon-runner sso test                                  (checks company sign-in, docs/multiplayer/sso.md)
//! muon-runner sso set-secret                            (reads the client secret from stdin)
//! ```
//! Every command takes `--data DIR`. `--relay` adds to the relays in the
//! runner's `multiplayer.relays` setting (docs/multiplayer/relay.md).

mod ask;
mod qr;
mod service;
mod setup;
mod sso;
mod up;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use muon_core::Store;
use muon_core::chamber::audit::{AuditEntry, AuditLog};
use muon_core::chamber::configured;
use muon_core::chamber::host::SharedProjects;
use muon_core::chamber::invites::{InviteProject, Terms};
use muon_core::chamber::keys::{KeyPair, KeyRole};
use muon_core::chamber::members::{CreatedInvite, Members, WaitingEntry};
use muon_core::chamber::relay;
use muon_core::chamber::server;
use muon_core::chamber::stored_keys;
use muon_core::chamber::{HostId, Member, Role};
use muon_core::protocol::{ProjectPolicy, TurnMode, now_ms};
use muon_core::runners::Host;
use muon_core::runners::auth::Clients;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use crate::setup::{Choices, DEFAULT_BIND};

const USAGE: &str = "usage:
  muon-runner up      [--yes] [--reconfigure] [--name NAME] [--projects DIR] [--profile ID]
                      [--tailscale|--no-tailscale] [--bind ADDR] [--addr URL]... [--relay URL]...
                      (sets the runner up the first time, then serves it and prints the invite for Muon)
  muon-runner service --print [--systemd|--launchd]   (a user service that runs `up --yes`)
  muon-runner serve   [--bind ADDR] [--extensions DIR] [--share PROJECT]... [--listed] [--addr URL]... [--relay URL]...
                      (--listed: members of the runner see the shared projects and may ask to join)
  muon-runner invite  --project P --role R --label L [--uses N] [--expires 1d] [--addr URL]... [--relay URL]...
  muon-runner team-invite --label L [--uses N] [--expires 7d] [--addr URL]... [--relay URL]...
                      (makes people members of the runner itself, to pick projects from its list)
  muon-runner pair    [--name DEVICE] [--addr URL]... [--relay URL]...   (an owner invite for your own device)
  muon-runner members
  muon-runner admit   DEVICE_OR_CODE
  muon-runner deny    DEVICE_OR_CODE
  muon-runner remove  MEMBER [--project P]
  muon-runner revoke-device DEVICE
  muon-runner pair-token --name NAME   (a token for HTTP v1)
  muon-runner clients
  muon-runner revoke  CLIENT_ID
  muon-runner set-key PROVIDER         (the key is read from stdin)
  muon-runner host-key                 (the public key a team extension lists as hostKey)
  muon-runner sso test                 (checks company sign-in in settings.json's multiplayer.sso)
  muon-runner sso set-secret           (the provider's client secret, read from stdin; empty clears it)
every command takes --data DIR (default ~/.muon-runner)";

/// The command line, parsed: a command, its one positional argument, and flags.
#[derive(Debug, Default)]
struct Args {
    command: String,
    positional: Option<String>,
    data: PathBuf,
    bind: String,
    extensions: Option<PathBuf>,
    name: Option<String>,
    project: Option<String>,
    role: Option<String>,
    label: Option<String>,
    uses: Option<u32>,
    expires: Option<Duration>,
    addrs: Vec<String>,
    relays: Vec<String>,
    share: Vec<String>,
    /// `up`: answer nothing, take the flags and what's remembered.
    yes: bool,
    reconfigure: bool,
    projects: Option<PathBuf>,
    profile: Option<String>,
    tailscale: Option<bool>,
    /// `service`: which kind to print, else this OS's.
    service: Option<service::Kind>,
    print: bool,
    /// `serve --listed`: the shared projects are listed for the runner's members.
    listed: bool,
}

fn parse(mut raw: impl Iterator<Item = String>) -> Result<Args> {
    let mut args = Args {
        command: raw.next().unwrap_or_default(),
        data: dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".muon-runner"),
        bind: DEFAULT_BIND.into(),
        ..Args::default()
    };
    while let Some(arg) = raw.next() {
        let mut value = || raw.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--data" => args.data = PathBuf::from(value()?),
            "--bind" => args.bind = value()?,
            "--extensions" => args.extensions = Some(PathBuf::from(value()?)),
            "--name" => args.name = Some(value()?),
            "--project" => args.project = Some(value()?),
            "--role" => args.role = Some(value()?),
            "--label" => args.label = Some(value()?),
            "--uses" => args.uses = Some(value()?.parse().context("--uses takes a number")?),
            "--expires" => args.expires = Some(parse_duration(&value()?)?),
            "--addr" => args.addrs.push(value()?),
            "--relay" => args.relays.push(value()?),
            "--share" => args.share.push(value()?),
            "--yes" | "-y" => args.yes = true,
            "--reconfigure" => args.reconfigure = true,
            "--projects" => args.projects = Some(PathBuf::from(value()?)),
            "--profile" => args.profile = Some(value()?),
            "--tailscale" => args.tailscale = Some(true),
            "--no-tailscale" => args.tailscale = Some(false),
            "--print" => args.print = true,
            "--systemd" => args.service = Some(service::Kind::Systemd),
            "--launchd" => args.service = Some(service::Kind::Launchd),
            "--listed" => args.listed = true,
            other if other.starts_with("--") => bail!("unknown option {other}\n{USAGE}"),
            other if args.positional.is_none() => args.positional = Some(other.to_owned()),
            other => bail!("unexpected {other}\n{USAGE}"),
        }
    }
    Ok(args)
}

/// `30m`, `12h` or `7d`.
fn parse_duration(text: &str) -> Result<Duration> {
    let text = text.trim();
    let split = text.len().saturating_sub(1);
    let (number, unit) = text.split_at(split);
    let number: u64 = number
        .parse()
        .with_context(|| format!("{text:?} isn't a duration like 30m, 12h or 7d"))?;
    let seconds = match unit {
        "m" => 60,
        "h" => 3600,
        "d" => 24 * 3600,
        _ => bail!("{text:?} isn't a duration like 30m, 12h or 7d"),
    };
    Ok(Duration::from_secs(number * seconds))
}

/// The extensions bundled with the app: `--extensions`; else
/// `share/muon-runner/extensions` beside the binary's `bin` folder, as the
/// install script and the Docker image lay it out; else an `extensions`
/// folder next to the binary.
fn bundled_extensions(args: &Args) -> PathBuf {
    if let Some(dir) = &args.extensions {
        return dir.clone();
    }
    let exe = std::env::current_exe().and_then(|exe| exe.canonicalize());
    let Some(bin) = exe.ok().and_then(|exe| exe.parent().map(Path::to_owned)) else {
        return PathBuf::from("extensions");
    };
    let installed = bin.join("../share/muon-runner/extensions");
    if installed.is_dir() {
        return installed;
    }
    bin.join("extensions")
}

/// The name invites carry: the one `up` saved, else this machine's.
static HOST_NAME: OnceLock<String> = OnceLock::new();

fn computer_name() -> String {
    HOST_NAME
        .get()
        .cloned()
        .unwrap_or_else(server::computer_name)
}

/// What `up` saved, under the flags: the name, where the runner listens,
/// its addresses and relays, and the invite defaults of its profile.
fn with_setup(mut args: Args) -> Result<Args> {
    let Some(setup) = setup::load(&args.data)? else {
        return Ok(args);
    };
    let _ = HOST_NAME.set(setup.name.clone());
    if args.bind == DEFAULT_BIND {
        args.bind = setup.bind;
    }
    if args.addrs.is_empty() {
        args.addrs = setup.addrs;
    }
    args.relays.extend(setup.relays);
    if let Some(invite) = setup.invite.filter(|_| args.command == "invite") {
        args.role = args.role.or(serde_json::to_value(invite.role)?
            .as_str()
            .map(str::to_owned));
        args.expires = args
            .expires
            .or(Some(Duration::from_millis(invite.expires_in_ms)));
        args.uses = args.uses.or(Some(invite.uses));
    }
    Ok(args)
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args = parse(std::env::args().skip(1))?;
    // `up` decides on its setup itself; the rest follow what it saved.
    let args = match args.command.as_str() {
        "up" => args,
        _ => with_setup(args)?,
    };
    match args.command.as_str() {
        "up" => run_up(args),
        "service" => print_service(&args),
        "serve" => serve(&args),
        "invite" => invite(&args),
        "team-invite" => team_invite(&args),
        "pair" => pair(&args),
        "members" => members(&args),
        "admit" => admit(&args, true),
        "deny" => admit(&args, false),
        "remove" => remove(&args),
        "revoke-device" => revoke_device(&args),
        "pair-token" => pair_token(&args),
        "clients" => clients(&args),
        "revoke" => revoke(&args),
        "set-key" => set_key(&args),
        "host-key" => print_host_key(&args),
        "sso" => sso::run(&args),
        _ => bail!("{USAGE}"),
    }
}

/// Where invites tell people to connect: `--addr`, then the relays; or,
/// without `--addr`, the relays, then this runner's listener (reached
/// through an SSH tunnel to the same port, or Tailscale).
fn addresses(args: &Args, host: &HostId) -> Vec<String> {
    let through_relays = relays(args)
        .iter()
        .map(|r| relay::client_address(r, host))
        .collect::<Vec<_>>();
    if args.addrs.is_empty() {
        let listener = match args.bind.parse() {
            Ok(bound) => setup::listener_url(bound),
            Err(_) => format!("ws://{}/chamber", args.bind),
        };
        through_relays.into_iter().chain([listener]).collect()
    } else {
        args.addrs.iter().cloned().chain(through_relays).collect()
    }
}

/// `--relay`, and the relays in the runner's `multiplayer.relays` setting.
fn relays(args: &Args) -> Vec<String> {
    let mut relays = configured::relays(&args.data);
    for flag in &args.relays {
        match relay::parse(flag) {
            Ok(_) if !relays.contains(flag) => relays.push(flag.clone()),
            Ok(_) => {}
            Err(e) => tracing::warn!("{e:#}"),
        }
    }
    relays
}

fn serve(args: &Args) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let host = Host::open_as(
            args.data.clone(),
            bundled_extensions(args),
            &computer_name(),
        )?;
        let host_id = host.chamber().key().public().host_id();
        host.chamber().set_addrs(addresses(args, &host_id));
        // A runner pays for its shared projects' turns, under budgets (§9.1).
        let policy = ProjectPolicy {
            turns: TurnMode::Host,
            discoverable: args.listed,
            ..ProjectPolicy::default()
        };
        for project in &args.share {
            host.chamber()
                .share(project, policy.clone())
                .with_context(|| format!("cannot share {project}"))?;
            tracing::info!(
                "sharing {project}: `muon-runner invite --project {project}` adds people"
            );
        }
        let listener = tokio::net::TcpListener::bind(&args.bind)
            .await
            .with_context(|| format!("cannot listen on {}", args.bind))?;
        if host.clients().list().iter().all(|c| c.revoked_at.is_some()) {
            tracing::info!("to use this runner from your desktop: `muon-runner pair`");
        }
        tracing::info!("serving {} on {}", args.data.display(), args.bind);
        // A runner stays registered at its relays for as long as it serves,
        // as it listens: its owner's own devices reach it that way too.
        let relays = relays(args);
        host.serve_relays(&relays, CancellationToken::new());
        let served = tokio::select! {
            served = host.clone().serve(listener) => served,
            _ = tokio::signal::ctrl_c() => Ok(()),
        };
        host.engine().shutdown();
        served
    })
}

fn run_up(args: Args) -> Result<()> {
    let options = up::UpOptions {
        extensions: bundled_extensions(&args),
        yes: args.yes,
        reconfigure: args.reconfigure,
        choices: Choices {
            name: args.name,
            projects: args.projects,
            profile: args.profile,
            bind: (args.bind != DEFAULT_BIND).then_some(args.bind),
            addrs: args.addrs,
            relays: args.relays,
            tailscale: args.tailscale,
        },
        machine: up::machine(),
        data: args.data,
    };
    up::run(options, &mut ask::Terminal)
}

fn print_service(args: &Args) -> Result<()> {
    if !args.print {
        bail!("`muon-runner service --print` prints a user service; it doesn't install one");
    }
    let exe = std::env::current_exe()?.canonicalize()?;
    let data = std::path::absolute(&args.data)?;
    let kind = args.service.unwrap_or_else(service::Kind::for_this_os);
    print!("{}", service::print(&kind, &exe, &data));
    Ok(())
}

/// This runner's public host key, base64url, as a team extension's
/// `hostKey` lists it (docs/multiplayer/teams.md), and its fingerprint.
fn print_host_key(args: &Args) -> Result<()> {
    let key = stored_keys::load_or_create(&Store::open(args.data.clone())?, KeyRole::Host)?;
    let public = serde_json::to_value(key.public())?;
    println!("{}", public.as_str().unwrap_or_default());
    eprintln!("Fingerprint: {}", key.public().fingerprint());
    Ok(())
}

/// The member book, the host key and the audit log, as the running host
/// keeps them in `--data`. Both processes may change them at once.
struct Book {
    members: Members,
    audit: AuditLog,
    owner: Member,
    data: PathBuf,
}

fn open_book(args: &Args) -> Result<Book> {
    std::fs::create_dir_all(&args.data)
        .with_context(|| format!("cannot create {}", args.data.display()))?;
    let members = Members::open(args.data.join("members.json"))?;
    // The same owner the host makes on its first start.
    let owner = members.ensure_owner(&std::env::var("USER").unwrap_or_else(|_| "Owner".into()))?;
    Ok(Book {
        audit: AuditLog::open(args.data.join("audit.jsonl"))?,
        members,
        owner,
        data: args.data.clone(),
    })
}

impl Book {
    fn host_key(&self) -> Result<KeyPair> {
        stored_keys::load_or_create(&Store::open(self.data.clone())?, KeyRole::Host)
    }

    fn record(&self, entry: AuditEntry) {
        if let Err(e) = self.audit.append(entry) {
            eprintln!("couldn't write the audit log: {e:#}");
        }
    }
}

fn invite(args: &Args) -> Result<()> {
    let (created, project_name) = make_invite(args)?;
    let label = args.label.as_deref().unwrap_or_default();
    println!(
        "Invite for {label} to {project_name} as {:?}:",
        created.invite.role
    );
    println!();
    println!("{}", created.link);
    println!();
    println!(
        "Or the code {} with the address {}.",
        created.code,
        addresses(args, &open_book(args)?.host_key()?.public().host_id())[0]
    );
    print_wait_note(created.invite.expires);
    Ok(())
}

/// The invite `invite` prints, filed in the book; with the project's name.
fn make_invite(args: &Args) -> Result<(CreatedInvite, String)> {
    let project = args
        .project
        .as_deref()
        .context("invite needs --project, the id of a shared project")?;
    let label = args
        .label
        .as_deref()
        .context("invite needs --label, what you call the person")?;
    let role: Role = match args.role.as_deref() {
        Some(role) => serde_json::from_value(json!(role)).with_context(|| {
            format!("{role:?} isn't a role: viewer, commenter, collaborator, approver or admin")
        })?,
        None => Role::Viewer,
    };
    let shared = SharedProjects::open(args.data.join("shared.json"))?;
    let Some(shared) = shared.get(project) else {
        bail!("{project} isn't shared. Share it with `muon-runner serve --share {project}`.");
    };
    let book = open_book(args)?;
    let terms = Terms {
        project: Some(InviteProject {
            id: project.to_owned(),
            name: shared.name.clone(),
        }),
        role,
        label: label.to_owned(),
        expires_in: args.expires,
        uses: args.uses,
        member: None,
    };
    let key = book.host_key()?;
    let created = book.members.create_invite(
        &key,
        &computer_name(),
        addresses(args, &key.public().host_id()),
        &book.owner.id,
        terms,
    )?;
    book.record(
        AuditEntry::new(&book.owner.id, "inviteCreated")
            .project(project)
            .details(json!({ "invite": created.invite.id, "role": role, "label": label })),
    );
    Ok((created, shared.name))
}

fn print_wait_note(expires: u64) {
    let hours = expires.saturating_sub(now_ms()) / 3_600_000;
    println!("It expires in {hours} hours. Whoever uses it waits until you compare");
    println!("their six-digit code (`muon-runner members`) and `muon-runner admit` them.");
}

/// A team invite: whoever uses it, once let in, is a member of the runner
/// itself, and picks the projects listed for the team to ask to join.
fn team_invite(args: &Args) -> Result<()> {
    let label = args
        .label
        .as_deref()
        .context("team-invite needs --label, such as your team's name")?;
    let book = open_book(args)?;
    let terms = Terms {
        project: None,
        role: Role::Viewer,
        label: label.to_owned(),
        expires_in: args.expires,
        uses: args.uses,
        member: None,
    };
    let key = book.host_key()?;
    let created = book.members.create_invite(
        &key,
        &computer_name(),
        addresses(args, &key.public().host_id()),
        &book.owner.id,
        terms,
    )?;
    book.record(
        AuditEntry::new(&book.owner.id, "inviteCreated")
            .details(json!({ "invite": created.invite.id, "team": true })),
    );
    println!(
        "Team invite for {label}, for {} people:",
        created.invite.uses
    );
    println!();
    println!("{}", created.link);
    println!();
    println!("Projects shared with --listed show in Join for whoever is let in.");
    print_wait_note(created.invite.expires);
    Ok(())
}

/// An owner invite for another of your own devices.
fn pair(args: &Args) -> Result<()> {
    let book = open_book(args)?;
    let terms = Terms {
        project: None,
        role: Role::Owner,
        label: args.name.clone().unwrap_or_else(|| "New device".into()),
        expires_in: args.expires,
        uses: None,
        member: Some(book.owner.id.clone()),
    };
    let key = book.host_key()?;
    let created = book.members.create_invite(
        &key,
        &computer_name(),
        addresses(args, &key.public().host_id()),
        &book.owner.id,
        terms,
    )?;
    book.record(
        AuditEntry::new(&book.owner.id, "inviteCreated")
            .details(json!({ "invite": created.invite.id, "device": true })),
    );
    println!("Open this link in Muon on your device to add this runner:");
    println!();
    println!("{}", created.link);
    println!();
    print_wait_note(created.invite.expires);
    Ok(())
}

fn members(args: &Args) -> Result<()> {
    let book = open_book(args)?;
    let shared = SharedProjects::open(args.data.join("shared.json"))?;
    println!("Owner: {} ({})", book.owner.label, book.owner.id);
    for project in shared.ids() {
        let name = shared.get(&project).map(|p| p.name).unwrap_or_default();
        println!();
        println!("{name} ({project})");
        for listed in book.members.list(&project) {
            let info = &listed.info;
            let devices: Vec<&str> = listed
                .devices
                .iter()
                .filter(|d| d.revoked.is_none())
                .map(|d| d.id.as_str())
                .collect();
            println!(
                "  {:<20} {:<12} {}  {}",
                info.label,
                format!("{:?}", info.role).to_lowercase(),
                info.id,
                devices.join(" ")
            );
        }
    }
    let waiting = book.members.waiting(None);
    if !waiting.is_empty() {
        println!();
        println!("Waiting to be let in (compare the code with them, then admit):");
        for entry in waiting {
            let wants = match (&entry.project, &entry.member) {
                (Some(project), _) => project.as_str(),
                (None, Some(_)) => "a new device",
                (None, None) => "the team",
            };
            println!(
                "  {}  {:<20} {wants:<16} {}",
                entry.code, entry.label, entry.device
            );
        }
    }
    Ok(())
}

/// The waiting entry `which` names: a device id, or its verification code.
fn waiting_entry(book: &Book, which: &str) -> Result<WaitingEntry> {
    let code: String = which.chars().filter(char::is_ascii_digit).collect();
    let matches: Vec<WaitingEntry> = book
        .members
        .waiting(None)
        .into_iter()
        .filter(|w| w.device == which || (code.len() == 6 && w.code.replace(' ', "") == code))
        .collect();
    match &matches[..] {
        [one] => Ok(one.clone()),
        [] => bail!("Nobody is waiting with {which}. `muon-runner members` lists who is."),
        _ => bail!("More than one person has that code; name their device instead."),
    }
}

fn admit(args: &Args, admit: bool) -> Result<()> {
    let which = args
        .positional
        .as_deref()
        .context("name a waiting device, or its six-digit code")?;
    let book = open_book(args)?;
    let entry = waiting_entry(&book, which)?;
    let mut audit = AuditEntry::new(&book.owner.id, if admit { "admitted" } else { "denied" })
        .details(json!({ "device": entry.device, "invite": entry.invite }));
    if let Some(project) = &entry.project {
        audit = audit.project(project.clone());
    }
    if admit {
        let admitted = book.members.admit(&entry.device)?;
        println!(
            "Let {} in as {:?}.",
            admitted.member.label, admitted.member.role
        );
    } else {
        book.members.deny(&entry.device)?;
        println!("Turned {} away.", entry.label);
    }
    book.record(audit);
    Ok(())
}

fn remove(args: &Args) -> Result<()> {
    let member = args.positional.clone().context("name a member id")?;
    let book = open_book(args)?;
    let mut audit =
        AuditEntry::new(&book.owner.id, "memberRemoved").details(json!({ "member": member }));
    match &args.project {
        Some(project) => {
            book.members.remove_from_project(project, &member)?;
            audit = audit.project(project.clone());
            println!("Removed {member} from {project}.");
        }
        None => {
            book.members.remove_from_host(&member)?;
            println!("Removed {member} from every project here, and revoked their devices.");
        }
    }
    book.record(audit);
    Ok(())
}

fn revoke_device(args: &Args) -> Result<()> {
    let device = args.positional.clone().context("name a device id")?;
    let book = open_book(args)?;
    let member = book.members.revoke_device(&device)?;
    book.record(
        AuditEntry::new(&book.owner.id, "deviceRevoked")
            .details(json!({ "device": device, "member": member })),
    );
    println!("Revoked {device}. It can't connect any more.");
    Ok(())
}

fn open_clients(data: &Path) -> Result<Clients> {
    std::fs::create_dir_all(data).with_context(|| format!("cannot create {}", data.display()))?;
    Clients::open(data.join("clients.json"))
}

/// A token for a desktop that connects over HTTP v1.
fn pair_token(args: &Args) -> Result<()> {
    let name = args
        .name
        .as_deref()
        .context("pair-token needs --name, e.g. --name Laptop")?;
    let (client, token) = open_clients(&args.data)?.pair(name)?;
    println!("Paired {} ({}).", client.name, client.id);
    println!("Add this runner in Muon with this token. It isn't shown again:");
    println!();
    println!("{token}");
    Ok(())
}

fn clients(args: &Args) -> Result<()> {
    for client in open_clients(&args.data)?.list() {
        let state = if client.revoked_at.is_some() {
            "revoked"
        } else {
            "active"
        };
        println!("{}  {}  {state}", client.id, client.name);
    }
    Ok(())
}

fn revoke(args: &Args) -> Result<()> {
    let id = args
        .positional
        .as_deref()
        .context("revoke needs a client id")?;
    open_clients(&args.data)?.revoke(id)?;
    println!("Revoked {id}. Its open streams close within 15 seconds.");
    Ok(())
}

/// The runner's own provider keys: the desktop never sends them.
fn set_key(args: &Args) -> Result<()> {
    let provider = args
        .positional
        .as_deref()
        .context("set-key needs a provider id, e.g. anthropic")?;
    let mut key = String::new();
    std::io::stdin().read_to_string(&mut key)?;
    let key = key.trim();
    if key.is_empty() {
        bail!("no key on stdin");
    }
    let store = Store::open(args.data.clone())?;
    store.update_config(|config| config.api_keys.insert(provider.to_owned(), key.to_owned()))?;
    println!(
        "Saved the {provider} key in {}.",
        args.data.join("config.json").display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use muon_core::chamber::invites::{self, Presented};

    use super::*;

    fn args(line: &str, data: &Path) -> Args {
        let mut words: Vec<String> = line.split_whitespace().map(String::from).collect();
        words.push("--data".into());
        words.push(data.display().to_string());
        parse(words.into_iter()).unwrap()
    }

    #[test]
    fn durations_and_flags_parse() {
        assert_eq!(parse_duration("1d").unwrap(), Duration::from_secs(86_400));
        assert_eq!(parse_duration("30m").unwrap(), Duration::from_secs(1800));
        assert!(parse_duration("1w").is_err());
        let parsed = args(
            "invite --project p_shop --role collaborator --label Mom --uses 2 --expires 12h --addr wss://a/chamber --addr wss://b/chamber",
            Path::new("/tmp/x"),
        );
        assert_eq!(parsed.uses, Some(2));
        assert_eq!(parsed.addrs.len(), 2);
        assert_eq!(parsed.expires, Some(Duration::from_secs(12 * 3600)));
    }

    #[test]
    fn a_team_invite_makes_members_of_the_runner_itself() {
        let dir = tempfile::tempdir().unwrap();
        team_invite(&args("team-invite --label Acme --uses 20", dir.path())).unwrap();
        let book = open_book(&args("members", dir.path())).unwrap();
        let filed = book.members.invites(None);
        assert_eq!(filed.len(), 1);
        assert_eq!((filed[0].uses, filed[0].member.as_ref()), (20, None));
        assert!(team_invite(&args("team-invite", dir.path())).is_err());
    }

    /// The link `invite` prints is signed by the host key the runner serves
    /// with, names the project and role, and redeems against its book;
    /// `admit` with the joiner's code lets them in.
    #[test]
    fn invite_makes_a_link_the_host_accepts() {
        let dir = tempfile::tempdir().unwrap();
        let shared = SharedProjects::open(dir.path().join("shared.json")).unwrap();
        let project = muon_core::chamber::host::SharedProject {
            name: "shop-app".into(),
            policy: ProjectPolicy::default(),
        };
        shared.insert("p_shop", project).unwrap();
        let line = "invite --project p_shop --role collaborator --label Mom";
        let (created, name) = make_invite(&args(line, dir.path())).unwrap();
        assert_eq!(name, "shop-app");

        let book = open_book(&args("members", dir.path())).unwrap();
        let Presented::Link(link) = invites::parse(&created.link).unwrap() else {
            panic!("not a link");
        };
        assert_eq!(link.body.host.key, *book.host_key().unwrap().public());
        assert_eq!(link.body.role, Role::Collaborator);
        assert_eq!(link.body.host.addrs, ["ws://127.0.0.1:7390/chamber"]);

        // With a relay, invites name it before the listener.
        let line = "invite --project p_shop --label Ana --relay wss://relay.example.org";
        let (relayed, _) = make_invite(&args(line, dir.path())).unwrap();
        let Presented::Link(relayed) = invites::parse(&relayed.link).unwrap() else {
            panic!("not a link");
        };
        let host = book.host_key().unwrap().public().host_id();
        assert_eq!(
            relayed.body.host.addrs,
            [
                format!("wss://relay.example.org/c/{host}"),
                "ws://127.0.0.1:7390/chamber".into()
            ]
        );

        let device = KeyPair::generate().unwrap();
        let waiting = book
            .members
            .redeem(device.public(), &created.link, "Gisela", &[1; 32])
            .unwrap();
        let code = waiting.code.replace(' ', "");
        admit(&args(&format!("admit {code}"), dir.path()), true).unwrap();
        use muon_core::chamber::Directory;
        let member = book
            .members
            .member_of(&device.public().device_id())
            .unwrap();
        assert_eq!(member.label, "Mom");
        assert_eq!(
            book.members.role(&member.id, "p_shop"),
            Some(Role::Collaborator)
        );
        muon_core::chamber::audit::verify(&dir.path().join("audit.jsonl")).unwrap();
    }

    #[test]
    fn up_flags_parse() {
        let parsed = args(
            "up --yes --name studio --projects ~/code --profile ci-box --no-tailscale --relay wss://r.example.org",
            Path::new("/tmp/x"),
        );
        assert!(parsed.yes && !parsed.reconfigure);
        assert_eq!(parsed.name.as_deref(), Some("studio"));
        assert_eq!(parsed.projects, Some(PathBuf::from("~/code")));
        assert_eq!(parsed.profile.as_deref(), Some("ci-box"));
        assert_eq!(parsed.tailscale, Some(false));
        assert_eq!(parsed.relays, ["wss://r.example.org"]);
    }

    /// After `up`, `invite` and `pair` use its name, addresses and the
    /// profile's invite defaults; flags still win.
    #[test]
    fn commands_follow_what_up_saved() {
        let dir = tempfile::tempdir().unwrap();
        let saved = setup::RunnerSetup {
            name: "build-box".into(),
            projects: None,
            profile: None,
            bind: "0.0.0.0:7400".into(),
            addrs: Vec::new(),
            relays: vec!["wss://relay.example.org".into()],
            turns: TurnMode::Host,
            floor: None,
            daily_budget: None,
            sandbox: false,
            listed: false,
            providers: Vec::new(),
            invite: Some(setup::InviteDefaults {
                role: Role::Collaborator,
                expires_in_ms: 3_600_000,
                uses: 5,
            }),
        };
        setup::save(dir.path(), &saved).unwrap();
        let invite = with_setup(args("invite --project p --label Mom", dir.path())).unwrap();
        assert_eq!(invite.bind, "0.0.0.0:7400");
        assert_eq!(invite.role.as_deref(), Some("collaborator"));
        assert_eq!(invite.uses, Some(5));
        assert_eq!(invite.expires, Some(Duration::from_secs(3600)));
        let host = book_key(dir.path());
        assert_eq!(
            addresses(&invite, &host),
            [
                format!("wss://relay.example.org/c/{host}"),
                "ws://127.0.0.1:7400/chamber".into()
            ]
        );
        assert_eq!(computer_name(), "build-box");
        let flagged = with_setup(args(
            "invite --project p --label Mom --role viewer",
            dir.path(),
        ))
        .unwrap();
        assert_eq!(flagged.role.as_deref(), Some("viewer"));
    }

    fn book_key(data: &Path) -> HostId {
        open_book(&args("members", data))
            .unwrap()
            .host_key()
            .unwrap()
            .public()
            .host_id()
    }

    #[test]
    fn invite_refuses_a_project_that_isnt_shared() {
        let dir = tempfile::tempdir().unwrap();
        let line = "invite --project p_shop --label Mom";
        let refused = invite(&args(line, dir.path())).unwrap_err();
        assert!(refused.to_string().contains("--share"), "{refused}");
    }

    #[test]
    fn pair_makes_an_owner_device_invite() {
        let dir = tempfile::tempdir().unwrap();
        pair(&args("pair --name Laptop", dir.path())).unwrap();
        let book = open_book(&args("members", dir.path())).unwrap();
        let filed = book.members.invites(None).pop().unwrap();
        assert_eq!(filed.member.as_ref(), Some(&book.owner.id));
        assert_eq!(filed.role, Role::Owner);
    }
}
