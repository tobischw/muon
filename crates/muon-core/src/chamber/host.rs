//! A shared host's side of Chamber (docs/multiplayer/protocol.md): one loop
//! per session, from `welcome` to close.
//!
//! - Who the device is comes from the handshake and the host's member book,
//!   never from a message (§4.3). A stranger may only redeem an invite; a
//!   waiting device only waits (§2.4, §2.5).
//! - A member subscribes to the host's stream from a cursor, filtered to
//!   their projects (§3.6), and calls commands, each checked against the
//!   role table first ([`crate::runners::auth`]).
//! - Everything that leaves for anyone but the owner is redacted (§4.4).
//! - Removing someone or revoking a device closes their sessions at once.
//!
//! Membership commands are in `membership`, what each member sees in
//! `visibility`, the shared projects in `shared`, who's looking where in
//! `presence`, company sign-in in `sso`, and people's pictures in `avatars`.

mod avatars;
mod membership;
mod presence;
mod shared;
mod sso;
mod sso_picture;
mod visibility;

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use bytes::Bytes;
use futures::FutureExt;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

pub use shared::{SharedProject, SharedProjects};
pub use sso::Checked;
pub use visibility::SharedDirectory;

use super::audit::{AuditEntry, AuditLog};
use super::keys::{KeyPair, KeyRole};
use super::limits::{Bucket, Limiter, defaults};
use super::members::{DeviceStatus, Members};
use super::presence::{PresenceBook, Report};
use super::redact::{Redactor, refuse_secret_file, skip_secret_files};
use super::session::{NoiseSession, close};
use super::stored_keys;
use super::wire::HostAbout;
use super::{
    BlobPurpose, ChamberError, DeviceId, Directory, ErrorCode, Incoming, Member, MemberId, Message,
    Roster, RosterChange, Session,
};
use crate::engine::Engine;
use crate::engine::turns::{TurnCommand, TurnNews, TurnOffer};
use crate::protocol::{
    AgentId, EngineEvent, LOCAL_RUNNER, MemberInfo, ProjectEvent, ProjectPolicy, Role,
};
use crate::runners::Command;
use crate::runners::auth::{Caller, forbidden, not_found};
use crate::runners::dispatch::{check, dispatch_as, project_of};
use crate::runners::journal::{Feed, Journal};
use crate::runners::wire::Frame;

/// The protocol version this host speaks.
pub const PROTOCOL: &str = "0.1";

/// What this host offers (§3.3).
const CAPS: &[&str] = &["presence", "turns.remote", "avatars"];

/// How often open sessions are checked against the member book, which
/// another process (`muon-runner admit`, `revoke-device`) may change.
const BOOK_EVERY: Duration = Duration::from_secs(1);

/// Sessions one member may have open at once (§10.5).
const MAX_SESSIONS: usize = 10;

/// Sessions not let in yet, strangers and the waiting room's, open at once
/// from one address (§10.5), so nobody holds a listener's connections.
const MAX_NOT_LET_IN: usize = 4;

/// How long a stranger has after the handshake to redeem an invite or ask
/// to join (§2.4).
const REDEEM_WITHIN: Duration = Duration::from_secs(60);
/// The same where company sign-in is offered: as long as the browser gives
/// the person, and a little more for the host to check the code.
const SIGN_IN_WITHIN: Duration =
    Duration::from_secs(crate::chamber::sso::browser::SIGN_IN_TIME.as_secs() + 30);

/// Refused commands in a row before a session is closed for abuse.
const MAX_REFUSALS: u32 = 100;

/// How long the host's secrets are cached for redaction.
const SECRETS_FOR: Duration = Duration::from_secs(1);

/// Serves Chamber sessions for one engine.
pub struct ChamberHost {
    engine: Engine,
    journal: Arc<Journal>,
    members: Arc<Members>,
    directory: Arc<SharedDirectory>,
    shared: Arc<SharedProjects>,
    audit: AuditLog,
    key: Arc<KeyPair>,
    name: String,
    /// Where the host is reached, for invite links.
    addrs: Mutex<Vec<String>>,
    sessions: Mutex<HashMap<u64, Live>>,
    next_session: AtomicU64,
    redeems: Mutex<Limiter<IpAddr>>,
    /// Messages to agents and new threads, per member (§10.5).
    messages: Mutex<Limiter<MemberId>>,
    threads: Mutex<Limiter<MemberId>>,
    /// Who answered each permission request and question here, for the
    /// loser of a race (`answeredBy`, §5.3).
    answered: Mutex<HashMap<String, MemberId>>,
    redactor: Mutex<Option<(Instant, Arc<Redactor>)>>,
    /// Who's looking where, in memory only (§7).
    presence: PresenceBook,
    /// What `welcome` says about this host: a runner's profile and sandbox.
    about: Mutex<HostAbout>,
    /// Company sign-in (docs/multiplayer/sso.md).
    sso: sso::SsoState,
    /// Members' pictures, in `avatars/`.
    avatars: avatars::Avatars,
    /// The engine runs a window here (a desktop), which hears project items
    /// as engine events.
    window: bool,
}

/// A session the host can reach from outside its loop.
struct Live {
    device: DeviceId,
    member: Option<MemberId>,
    /// Where it came from; `None` through a relay.
    ip: Option<IpAddr>,
    out: mpsc::UnboundedSender<Out>,
}

/// What other parts of the host hand a session's loop.
enum Out {
    Message(Message),
    /// Presence news, for a session that subscribed.
    Presence(Message),
    /// A call's answer, with its turn context to send as a blob first.
    Answer {
        id: u64,
        answer: Result<Answer>,
    },
    /// Admitted from the waiting room: a member from now on.
    Admitted(Member),
    /// Say `notice`, then close with `code`.
    Close {
        code: u16,
        notice: Option<Message>,
    },
}

/// A command's answer.
struct Answer {
    value: Value,
    /// A turn's context, which goes as a blob (§12.6, `claimTurn`).
    context: Option<Value>,
}

impl From<Value> for Answer {
    fn from(value: Value) -> Self {
        Self {
            value,
            context: None,
        }
    }
}

/// Where a device stands in its session.
enum Standing {
    Stranger,
    Waiting,
    Member(Member),
}

impl ChamberHost {
    /// Serve `engine`, whose stream `journal` records, keeping the member
    /// book, audit log and shared projects in `dir`. `name` is the host's
    /// name; `owner` the name of the person who runs it; `window` whether
    /// the engine runs a window here (a desktop).
    pub fn open(
        engine: Engine,
        journal: Arc<Journal>,
        dir: &Path,
        name: &str,
        owner: &str,
        window: bool,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(dir)?;
        let key = Arc::new(stored_keys::load_or_create(engine.store(), KeyRole::Host)?);
        let members = Arc::new(Members::open(dir.join("members.json"))?);
        members.ensure_owner(owner)?;
        let shared = Arc::new(SharedProjects::open(dir.join("shared.json"))?);
        let sharing = shared.clone();
        journal.keep_folders_of(move |project| sharing.is_shared(project));
        let news = engine.turn_news();
        let host = Arc::new(Self {
            directory: Arc::new(SharedDirectory::new(members.clone(), shared.clone())),
            audit: AuditLog::open(dir.join("audit.jsonl"))?,
            engine,
            journal,
            members,
            shared,
            key,
            name: name.to_owned(),
            addrs: Mutex::default(),
            sessions: Mutex::default(),
            next_session: AtomicU64::new(1),
            redeems: Mutex::new(Limiter::new(defaults::redeems())),
            messages: Mutex::new(Limiter::new([defaults::messages()])),
            threads: Mutex::new(Limiter::new([defaults::threads()])),
            answered: Mutex::default(),
            redactor: Mutex::default(),
            presence: PresenceBook::default(),
            about: Mutex::default(),
            sso: sso::SsoState::default(),
            avatars: avatars::Avatars::new(dir.join("avatars")),
            window,
        });
        host.owner_avatar_from_profile();
        // Folders and schedules changed while nothing served them, or before they were shared.
        for project in host.shared.ids() {
            host.record_folders(&project);
        }
        tokio::spawn(tell_turn_news(Arc::downgrade(&host), news));
        tokio::spawn(follow_book(Arc::downgrade(&host)));
        tokio::spawn(presence::expire_silent(Arc::downgrade(&host)));
        tokio::spawn(sso::keep_checking(Arc::downgrade(&host)));
        Ok(host)
    }

    pub fn members(&self) -> &Arc<Members> {
        &self.members
    }

    pub fn shared(&self) -> &Arc<SharedProjects> {
        &self.shared
    }

    pub fn key(&self) -> &Arc<KeyPair> {
        &self.key
    }

    /// Say what this host is in every `welcome` from now on: a runner's
    /// profile, and whether it's sandboxed.
    pub fn set_about(&self, about: HostAbout) {
        self.directory.set_sandboxed(about.sandboxed);
        *self.about.lock().expect("about lock") = about;
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The host's owner, as a member.
    pub fn owner(&self) -> Member {
        self.members
            .owner()
            .expect("the owner is made when the host opens")
    }

    /// Where the host is reached (`host:port`), for the invites it makes.
    pub fn set_addrs(&self, addrs: Vec<String>) {
        *self.addrs.lock().expect("addrs lock") = addrs;
    }

    /// Where the invites it makes say the host is reached.
    pub fn addrs(&self) -> Vec<String> {
        self.addrs.lock().expect("addrs lock").clone()
    }

    /// Start sharing `project` under `policy`, with its owner as its first
    /// member. Sharing it again changes the policy.
    pub fn share(&self, project: &str, policy: ProjectPolicy) -> Result<()> {
        let name = self
            .engine
            .projects()
            .into_iter()
            .find(|p| p.id == project)
            .map(|p| p.name)
            .ok_or_else(|| anyhow!("No project {project}"))?;
        let owner = self.owner();
        let again = self.shared.is_shared(project);
        self.shared.insert(
            project,
            SharedProject {
                name: name.clone(),
                policy: policy.clone(),
            },
        )?;
        if again {
            self.record(
                project,
                &owner.id,
                ProjectEvent::PolicyChanged {
                    policy: policy.clone(),
                },
            );
        } else {
            self.record(
                project,
                &owner.id,
                ProjectEvent::Shared {
                    name,
                    policy: policy.clone(),
                },
            );
            // The owner first, then whoever was kept from an earlier share,
            // so everyone's list of the project is whole again.
            let kept = self
                .members
                .list(project)
                .into_iter()
                .map(|l| l.info)
                .filter(|m| m.id != owner.id);
            for member in std::iter::once(info(&owner, Role::Owner)).chain(kept) {
                let joined = ProjectEvent::MemberJoined {
                    member,
                    invite: None,
                };
                self.record(project, &owner.id, joined);
            }
        }
        self.record_folders(project);
        if let Err(e) = self
            .engine
            .share_project(project, self.roster(project), policy)
        {
            tracing::debug!("the engine didn't take the shared project: {e:#}");
        }
        self.audit(AuditEntry::new(&owner.id, "shared").project(project));
        Ok(())
    }

    /// Stop sharing `project`: its open invites are revoked, and everyone
    /// in it is told and disconnected at once, unless another project keeps
    /// them here. Members stay in the book, so sharing it again brings them
    /// back; until then they can't connect for it.
    pub fn unshare(&self, project: &str) -> Result<()> {
        if !self.shared.is_shared(project) {
            return Ok(());
        }
        let owner = self.owner();
        let revoked = membership::revoke_open_invites(self, project)?;
        if !self.shared.remove(project)? {
            return Ok(());
        }
        self.record(project, &owner.id, ProjectEvent::Unshared);
        self.engine.unshare_project(project);
        self.audit(
            AuditEntry::new(&owner.id, "unshared")
                .project(project)
                .details(json!({ "invitesRevoked": revoked })),
        );
        for listed in self.members.list(project) {
            if listed.info.id != owner.id {
                self.out_of_project(&listed.info.id, project, "unshared", Some(&owner.id));
            }
        }
        Ok(())
    }

    /// Whether anything is shared, so the host should listen.
    pub fn is_sharing(&self) -> bool {
        !self.shared.is_empty()
    }

    /// Whether `member` has a session open.
    pub fn is_online(&self, member: &MemberId) -> bool {
        self.sessions
            .lock()
            .expect("sessions lock")
            .values()
            .any(|s| s.member.as_ref() == Some(member))
    }

    /// Whether any member has a session open.
    pub fn members_connected(&self) -> bool {
        self.sessions
            .lock()
            .expect("sessions lock")
            .values()
            .any(|s| s.member.is_some())
    }

    /// Offer `member`'s devices a turn to run on their account (§9.4).
    pub fn offer_turn(&self, member: &MemberId, offer: &TurnOffer) {
        let message = json!({
            "t": "turnOffer",
            "agentId": offer.agent_id,
            "turn": offer.turn,
            "reason": offer.reason,
        });
        self.to_member(member, message);
    }

    /// Tell `member`'s devices an offer is gone: claimed, taken over or ended.
    pub fn withdraw_offer(
        &self,
        member: &MemberId,
        agent: &AgentId,
        turn: u32,
        claimed_by: Option<&MemberId>,
    ) {
        let mut message = json!({ "t": "turnOfferGone", "agentId": agent, "turn": turn });
        if let Some(by) = claimed_by {
            message["claimedBy"] = json!(by);
        }
        self.to_member(member, message);
    }

    /// Run `command` as the host's owner: their own desktop's Share, invite
    /// and admit buttons, which never cross the network.
    pub async fn call_as_owner(&self, command: Command) -> Result<Value> {
        let owner = self.owner();
        let device = DeviceId::new();
        Ok(self.call(&owner.id, &device, command).await?.value)
    }

    /// Serve one session of the WebSocket server (`chamber::server`).
    pub async fn serve_noise(self: Arc<Self>, session: NoiseSession, ip: IpAddr) {
        self.serve(Box::new(session), Some(ip)).await;
    }

    /// Serve one session until it ends. `ip` is where it came from, for
    /// rate limits and the audit log.
    pub async fn serve(self: Arc<Self>, mut session: Box<dyn Session>, ip: Option<IpAddr>) {
        let device = session.peer().device_id();
        let (out, mut outbox) = mpsc::unbounded_channel();
        let id = self.next_session.fetch_add(1, Ordering::Relaxed);
        // Someone who signed in with their company is checked with the
        // provider first, when it's due (sso.md §6).
        if let DeviceStatus::Member(member) = self.members.status(&device)
            && self.check_due(&member.id)
        {
            let _ = tokio::time::timeout(sso::CHECK_ON_CONNECT, self.recheck(&member.id)).await;
        }
        let standing = match self.members.status(&device) {
            DeviceStatus::Member(member) if self.sessions_of(&member.id) >= MAX_SESSIONS => {
                close_now(&mut session, close::RATE_LIMITED, "tooManySessions").await;
                return;
            }
            // Its sign-in ran out: a stranger until it signs in again.
            DeviceStatus::Member(_) if self.sign_in_lapsed(&device) => Standing::Stranger,
            DeviceStatus::Member(member) if self.may_connect(&member.id) => {
                Standing::Member(member)
            }
            DeviceStatus::Member(member) => {
                let (code, why) = self.shut_out(&member.id);
                close_now(&mut session, code, why).await;
                return;
            }
            DeviceStatus::Waiting(_) => Standing::Waiting,
            DeviceStatus::Denied => {
                close_now(&mut session, close::DENIED, "denied").await;
                return;
            }
            DeviceStatus::Stranger => Standing::Stranger,
        };
        let live = Live {
            device: device.clone(),
            member: member_id(&standing),
            ip,
            out: out.clone(),
        };
        if !self.count_in(id, live) {
            close_now(&mut session, close::RATE_LIMITED, "tooManyFromAddress").await;
            return;
        }
        let let_in_by = self.let_in_by(&device, &standing);
        if let Some(member) = member_id(&standing) {
            self.engine.turn_device_connected(&member, &device);
        }
        let by = member_id(&standing).unwrap_or_else(|| "host".into());
        self.audit(AuditEntry::new(&by, "sessionOpened").details(json!({
            "device": device, "ip": ip.map(|ip| ip.to_string()),
        })));
        let mut loop_ = SessionLoop {
            host: self.clone(),
            session,
            id,
            device,
            ip,
            standing,
            let_in_by,
            out,
            feed: None,
            commands: Bucket::new(defaults::commands()),
            refusals: 0,
            next_blob: 1,
            picture: None,
        };
        let code = loop_.run(&mut outbox).await;
        self.sessions.lock().expect("sessions lock").remove(&id);
        self.presence_closed(&loop_.device);
        // A member admitted during the session counts too.
        if let Some(member) = loop_.member() {
            self.engine
                .turn_device_disconnected(&member.id, &loop_.device);
        }
        let _ = loop_.session.close(code).await;
        self.audit(AuditEntry::new(&by, "sessionClosed").details(json!({
            "device": loop_.device, "code": code,
        })));
    }

    /// Count a session in, unless it isn't a member's and its address has as
    /// many such sessions open as it may (§10.5). Members aren't limited by
    /// address: people share one behind a router or an SSH tunnel.
    fn count_in(&self, id: u64, live: Live) -> bool {
        let mut sessions = self.sessions.lock().expect("sessions lock");
        let not_let_in = |s: &&Live| s.member.is_none() && s.ip.is_some() && s.ip == live.ip;
        if live.member.is_none() && sessions.values().filter(not_let_in).count() >= MAX_NOT_LET_IN {
            return false;
        }
        sessions.insert(id, live);
        true
    }

    /// When a device that isn't a member must be let in by, or its session
    /// closes (§2.4): a stranger has a minute to redeem an invite or ask to
    /// join, or on a host that takes company sign-in, long enough to sign
    /// in; a waiting device has until its wait runs out.
    fn let_in_by(&self, device: &DeviceId, standing: &Standing) -> Option<tokio::time::Instant> {
        let within = match standing {
            Standing::Member(_) => return None,
            Standing::Waiting => self
                .members
                .waiting(None)
                .into_iter()
                .find(|w| &w.device == device)
                .map_or(REDEEM_WITHIN, |entry| until(entry.expires)),
            Standing::Stranger if self.sso_welcome().is_some() => SIGN_IN_WITHIN,
            Standing::Stranger => REDEEM_WITHIN,
        };
        Some(tokio::time::Instant::now() + within)
    }

    /// Sessions `member` has open.
    fn sessions_of(&self, member: &MemberId) -> usize {
        let sessions = self.sessions.lock().expect("sessions lock");
        sessions
            .values()
            .filter(|s| s.member.as_ref() == Some(member))
            .count()
    }

    /// Refuse a message or a new thread over `member`'s rate (§10.5).
    fn within_limits(&self, member: &MemberId, command: &Command) -> Result<()> {
        let limiter = match command {
            // Merge and Update ask the agent, which starts a turn like a message.
            Command::SendMessage { .. } | Command::Merge { .. } | Command::UpdateThread { .. } => {
                &self.messages
            }
            Command::CreateThread { .. } | Command::ScheduleThread { .. } => &self.threads,
            _ => return Ok(()),
        };
        let taken = limiter.lock().expect("limiter lock").take(member);
        taken.map_err(|wait| {
            let mut refusal =
                ChamberError::new(ErrorCode::RateLimited, "Too many at once. Try again later.");
            refusal
                .details
                .insert("retryAfterMs".into(), json!(wait.as_millis() as u64));
            refusal.into()
        })
    }

    /// A member with no shared project left (removed, or every project
    /// unshared) can't connect, unless they were let in to the host itself
    /// (a team member); the owner always can.
    fn may_connect(&self, member: &MemberId) -> bool {
        self.directory.is_owner(member)
            || self.members.on_team(member)
            || !self.directory.projects_of(member).is_empty()
    }

    /// How a member who may not connect is turned away, with the notice's
    /// code: still in a project that isn't shared now, as by a host that
    /// stopped sharing, so their Muon keeps trying and sharing it again
    /// brings them back (4011); in none, as removed (4003).
    fn shut_out(&self, member: &MemberId) -> (u16, &'static str) {
        if self.members.projects_of(member).is_empty() {
            (close::REVOKED, "removed")
        } else {
            (close::SHUTTING_DOWN, "unshared")
        }
    }

    /// The welcome message (§12.4) for a device standing as `standing`.
    fn welcome(&self, device: &DeviceId, standing: &Standing) -> Message {
        let about = self.about.lock().expect("about lock").clone();
        let you = match standing {
            // A device whose company sign-in ran out hears so (sso.md §6).
            Standing::Stranger if self.sign_in_lapsed(device) => {
                json!({ "status": "stranger", "device": device, "signInAgain": true })
            }
            Standing::Stranger => json!({ "status": "stranger", "device": device }),
            Standing::Waiting => {
                let entry = self
                    .members
                    .waiting(None)
                    .into_iter()
                    .find(|w| &w.device == device);
                json!({
                    "status": "waiting",
                    "device": device,
                    "code": entry.as_ref().map(|e| e.code.clone()),
                    "expires": entry.map(|e| e.expires),
                })
            }
            Standing::Member(member) => json!({
                "status": "member",
                "device": device,
                "member": self.member_card(member),
            }),
        };
        let mut host = json!({
            "id": self.key.public().host_id(),
            "name": self.name,
            "profile": about.profile,
            "sandboxed": about.sandboxed,
        });
        if let Some(sso) = self.sso_welcome() {
            host["sso"] = sso;
        }
        json!({
            "t": "welcome",
            "protocol": PROTOCOL,
            "caps": CAPS,
            "host": host,
            "you": you,
            "streamEnd": self.journal.end(),
        })
    }

    /// A member with their shared projects and roles, as `welcome` and
    /// `admitted` carry them.
    fn member_card(&self, member: &Member) -> Value {
        let projects: Vec<Value> = self
            .shared
            .ids()
            .into_iter()
            .filter_map(|project| {
                let role = self.directory.role(&member.id, &project)?;
                let name = self.shared.get(&project)?.name;
                Some(json!({ "id": project, "name": name, "role": role }))
            })
            .collect();
        json!({
            "id": member.id,
            "label": member.label,
            "name": member.name,
            "color": member.color,
            "avatar": member.avatar,
            "projects": projects,
        })
    }

    /// Run one command for `member`, whose session's device is `device`.
    async fn call(&self, member: &MemberId, device: &DeviceId, command: Command) -> Result<Answer> {
        let caller = Caller::Member {
            member,
            directory: &*self.directory,
        };
        if let Some(value) = membership::run(self, &caller, member, device, &command).await? {
            return Ok(value.into());
        }
        if let Command::Turn(turn) = command {
            return self.turn(&caller, member, turn).await;
        }
        check(&self.engine, &caller, &command)?;
        self.within_limits(member, &command)?;
        let project = project_of(&self.engine, &command);
        let below_admin = project
            .as_deref()
            .and_then(|p| self.directory.role(member, p))
            .is_none_or(|role| role < Role::Admin);
        if below_admin {
            refuse_secret_file(&command)?;
        }
        if let Command::CreateThread { base: Some(_), .. }
        | Command::ScheduleThread { base: Some(_), .. } = &command
        {
            // Code lives on the host; members don't push it (§5.1).
            return Err(ChamberError::new(
                ErrorCode::Invalid,
                "A shared project starts from the host's code.",
            )
            .into());
        }
        let answering = match &command {
            Command::ResolvePermission { request_id, .. }
            | Command::AnswerQuestion { request_id, .. } => Some(request_id.clone()),
            _ => None,
        };
        let searched = command.clone();
        let edited = guidance_edit(&command);
        let mut value = match dispatch_as(&self.engine, &caller, command).await {
            Ok(value) => value,
            Err(e) => match answering {
                Some(request) => return Err(self.lost_race(&request, e).await),
                None => return Err(e),
            },
        };
        if let Some(request) = answering {
            self.answered
                .lock()
                .expect("answers lock")
                .insert(request, member.clone());
        }
        if below_admin {
            skip_secret_files(&searched, &mut value);
        }
        if let (Some(action), Some(project)) = (edited, &project) {
            self.audit(AuditEntry::new(member, action).project(project));
        }
        Ok(value.into())
    }

    /// A turn command (§9.4), after the role check: to the engine, which
    /// checks the lease. A claim's context goes back as a blob.
    async fn turn(
        &self,
        caller: &Caller<'_>,
        member: &MemberId,
        turn: TurnCommand,
    ) -> Result<Answer> {
        let claim = matches!(
            turn,
            TurnCommand::ClaimTurn { .. }
                | TurnCommand::TakeOverTurn { .. }
                | TurnCommand::ResumeTurn { .. }
        );
        let command = Command::Turn(turn);
        // Claims name their thread, and a live lease names its thread too:
        // the role check is in that thread's project. A lease that names
        // nothing is the engine's to refuse (`no_lease`), but someone who
        // may send in none of their projects is refused first.
        if claim || project_of(&self.engine, &command).is_some() {
            check(&self.engine, caller, &command)?;
        } else if !self
            .directory
            .projects_of(member)
            .iter()
            .any(|p| caller.role_in(p) >= Some(Role::Collaborator))
            && !self.directory.is_owner(member)
        {
            return Err(forbidden(Role::Collaborator).into());
        }
        let Command::Turn(turn) = command else {
            unreachable!("built just above")
        };
        let mut value = self.engine.serve_turn(member, turn).await?;
        let context = claim
            .then(|| value.get_mut("context").map(Value::take))
            .flatten();
        Ok(Answer { value, context })
    }

    /// The error for an answer to a request someone else answered first:
    /// `conflict`, saying who (§5.3). Other failures pass through.
    async fn lost_race(&self, request: &str, error: anyhow::Error) -> anyhow::Error {
        if error.downcast_ref::<ChamberError>().is_some() {
            return error;
        }
        // The winner's answer may still be on its way to being recorded.
        for attempt in 0..3 {
            if let Some(by) = self.answered_by(request) {
                let mut conflict =
                    ChamberError::new(ErrorCode::Conflict, "This request is no longer pending.");
                conflict.details.insert("answeredBy".into(), json!(by));
                return conflict.into();
            }
            if attempt < 2 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        error
    }

    /// Who answered `request`: a member here, or whoever the engine
    /// recorded (the host's own user is its owner).
    fn answered_by(&self, request: &str) -> Option<MemberId> {
        if let Some(by) = self.answered.lock().expect("answers lock").get(request) {
            return Some(by.clone());
        }
        let by = self.engine.answered_by(request)?;
        Some(by.unwrap_or_else(|| self.owner().id))
    }

    /// The roster of `project`, for the engine.
    fn roster(&self, project: &str) -> Roster {
        Roster {
            owner: self.owner().id,
            members: self
                .members
                .list(project)
                .into_iter()
                .map(|l| l.info)
                .collect(),
        }
    }

    /// Record a project item, ordered with everything else in the stream.
    fn record(&self, project: &str, by: &MemberId, event: ProjectEvent) {
        match self
            .journal
            .record_project(project, Some(by.clone()), event)
        {
            Ok(envelope) if self.window => self.engine.announce(EngineEvent::ProjectEvent {
                runner: LOCAL_RUNNER.into(),
                envelope,
            }),
            Ok(_) => {}
            Err(e) => tracing::error!("couldn't record a project item: {e:#}"),
        }
    }

    /// Record `project`'s folders and recurring schedules as they are now,
    /// unless the stream has them already; later changes the journal
    /// records as they happen.
    fn record_folders(&self, project: &str) {
        if let Ok(folders) = self.engine.folders(project)
            && let Err(e) = self.journal.record_folders(project, folders)
        {
            tracing::error!("couldn't record {project}'s folders: {e:#}");
        }
        if let Ok(schedules) = self.engine.recurring_schedules(project)
            && let Err(e) = self.journal.record_recurring(project, schedules)
        {
            tracing::error!("couldn't record {project}'s recurring schedules: {e:#}");
        }
    }

    /// Close every session: the host stops serving.
    pub fn close_all(&self) {
        let notice = notice("hostShuttingDown", "The host stopped sharing.");
        self.each_session(
            |_| true,
            || Out::Close {
                code: close::SHUTTING_DOWN,
                notice: Some(notice.clone()),
            },
        );
    }

    fn audit(&self, entry: AuditEntry) {
        if let Err(e) = self.audit.append(entry) {
            tracing::error!("couldn't write the audit log: {e:#}");
        }
    }

    /// The redaction for what leaves for members, with the host's current secrets.
    fn redactor(&self) -> Arc<Redactor> {
        let mut cached = self.redactor.lock().expect("redactor lock");
        match &*cached {
            Some((at, redactor)) if at.elapsed() < SECRETS_FOR => redactor.clone(),
            _ => {
                let fresh = Arc::new(Redactor::for_engine(&self.engine));
                *cached = Some((Instant::now(), fresh.clone()));
                fresh
            }
        }
    }

    fn to_member(&self, member: &MemberId, message: Message) {
        self.each_session(
            |s| s.member.as_ref() == Some(member),
            || Out::Message(message.clone()),
        );
    }

    /// Close every session of `member`.
    fn close_member(&self, member: &MemberId, code: u16, why: &'static str, message: &str) {
        self.close_member_saying(member, code, notice(why, message));
    }

    /// Close every session of `member`, saying `notice` first.
    fn close_member_saying(&self, member: &MemberId, code: u16, notice: Message) {
        self.each_session(
            |s| s.member.as_ref() == Some(member),
            || Out::Close {
                code,
                notice: Some(notice.clone()),
            },
        );
    }

    /// Close every session of `device`.
    fn close_device(&self, device: &DeviceId, code: u16, why: &'static str, message: &str) {
        let notice = notice(why, message);
        self.each_session(
            |s| &s.device == device,
            || Out::Close {
                code,
                notice: Some(notice.clone()),
            },
        );
    }

    /// Close `member`'s sessions now, saying `by` did it (close 4005).
    /// They stay a member, and come back when they reconnect.
    fn disconnect(&self, member: &MemberId, by: &MemberId) {
        let by = self.label_of(by);
        let mut notice = notice("disconnected", &format!("{by} disconnected you."));
        notice["byName"] = json!(by);
        self.close_member_saying(member, close::DISCONNECTED, notice);
    }

    /// `member` is out of `project`. Their sessions are told, and closed if
    /// that was their last shared project.
    fn left_project(&self, member: &MemberId, project: &str, why: &'static str) {
        self.out_of_project(member, project, why, None);
    }

    /// `member` is out of `project` (`why`: left, removed or unshared), by
    /// `by` when someone did it. Their sessions hear it, naming the project
    /// and who, and close if they may no longer connect.
    fn out_of_project(
        &self,
        member: &MemberId,
        project: &str,
        why: &'static str,
        by: Option<&MemberId>,
    ) {
        let name = self.project_name(project);
        let by = by.map(|by| self.label_of(by));
        let message = match (why, &by) {
            ("removed", Some(by)) => format!("{by} removed you from {name}."),
            ("removed", None) => format!("You were removed from {name}."),
            ("unshared", Some(by)) => format!("{by} stopped sharing {name}."),
            _ => format!("You're no longer in {name}."),
        };
        let mut notice = notice(why, &message);
        notice["project"] = json!(project);
        notice["projectName"] = json!(name);
        if let Some(by) = by {
            notice["byName"] = json!(by);
        }
        if self.may_connect(member) {
            self.to_member(member, notice);
        } else {
            let (code, _) = self.shut_out(member);
            self.close_member_saying(member, code, notice);
        }
    }

    /// A project's name as it was shared, or as this computer calls it.
    fn project_name(&self, project: &str) -> String {
        self.shared
            .get(project)
            .map(|p| p.name)
            .or_else(|| {
                let mut projects = self.engine.projects().into_iter();
                projects.find(|p| p.id == project).map(|p| p.name)
            })
            .unwrap_or_else(|| project.to_owned())
    }

    /// What people here call `member`.
    fn label_of(&self, member: &MemberId) -> String {
        self.members
            .record(member)
            .map_or_else(|| "Someone".to_owned(), |r| r.label)
    }

    /// `device` was admitted as `member`: its waiting sessions become theirs.
    /// Marked here at once, so the book's watcher doesn't admit it twice.
    fn let_in(&self, device: &DeviceId, member: &Member) {
        let mut sessions = self.sessions.lock().expect("sessions lock");
        for live in sessions.values_mut().filter(|s| &s.device == device) {
            live.member = Some(member.id.clone());
            let _ = live.out.send(Out::Admitted(member.clone()));
        }
    }

    /// Bring open sessions in line with the member book, which `muon-runner
    /// admit`, `remove` and `revoke-device` change from another process:
    /// admit who was let in, close who was denied, removed or revoked.
    fn follow_book(&self) {
        let sessions: Vec<(DeviceId, Option<MemberId>)> = {
            let sessions = self.sessions.lock().expect("sessions lock");
            sessions
                .values()
                .map(|s| (s.device.clone(), s.member.clone()))
                .collect()
        };
        for (device, member) in sessions {
            match (self.members.status(&device), member) {
                // A lapsed sign-in waits to sign in again, not to be let in.
                (DeviceStatus::Member(_), None) if self.sign_in_lapsed(&device) => {}
                (DeviceStatus::Member(joined), None) => {
                    for project in self.directory.projects_of(&joined.id) {
                        let Some(role) = self.directory.role(&joined.id, &project) else {
                            continue;
                        };
                        let info = info(&joined, role);
                        let event = ProjectEvent::MemberJoined {
                            member: info.clone(),
                            invite: None,
                        };
                        // Admitted from the command line: by the owner.
                        self.record(&project, &self.owner().id, event);
                        if let Err(e) = self
                            .engine
                            .update_roster(&project, RosterChange::Joined(info))
                        {
                            tracing::debug!("the engine didn't take a roster change: {e:#}");
                        }
                    }
                    self.let_in(&device, &joined);
                }
                (DeviceStatus::Member(member), Some(_)) if !self.may_connect(&member.id) => {
                    let (code, why) = self.shut_out(&member.id);
                    self.close_device(
                        &device,
                        code,
                        why,
                        "You're no longer in any shared project here.",
                    );
                }
                (DeviceStatus::Member(_) | DeviceStatus::Waiting(_), _) => {}
                (DeviceStatus::Denied, _) => {
                    self.close_device(&device, close::DENIED, "denied", "You weren't let in.");
                }
                (DeviceStatus::Stranger, Some(_)) => {
                    self.close_device(
                        &device,
                        close::REVOKED,
                        "revoked",
                        "This device was revoked.",
                    );
                }
                (DeviceStatus::Stranger, None) => {}
            }
        }
    }

    fn each_session(&self, matches: impl Fn(&Live) -> bool, out: impl Fn() -> Out) {
        for live in self.sessions.lock().expect("sessions lock").values() {
            if matches(live) {
                let _ = live.out.send(out());
            }
        }
    }
}

/// The audit log's action for an edit of what every agent in a project
/// reads: its context document or shared memory (§10.4).
fn guidance_edit(command: &Command) -> Option<&'static str> {
    match command {
        Command::SetProjectContext { .. } => Some("contextEdited"),
        Command::SaveMemory { .. } | Command::RemoveMemory { .. } => Some("memoryEdited"),
        _ => None,
    }
}

/// One session's loop: the session itself, where its device stands, and
/// its subscription.
struct SessionLoop {
    host: Arc<ChamberHost>,
    session: Box<dyn Session>,
    id: u64,
    device: DeviceId,
    ip: Option<IpAddr>,
    standing: Standing,
    /// Until it's a member's, when the session closes (§2.4).
    let_in_by: Option<tokio::time::Instant>,
    out: mpsc::UnboundedSender<Out>,
    feed: Option<Feed>,
    commands: Bucket,
    refusals: u32,
    next_blob: u32,
    /// The last picture blob a member sent, for the `setAvatar` that names it.
    picture: Option<(u32, Bytes)>,
}

/// What woke the loop.
enum Woke {
    Incoming(Result<Incoming>),
    Out(Option<Out>),
    /// Boxed: a frame is much larger than the rest.
    Frame(Option<Box<Frame>>),
    /// The device wasn't let in in time.
    Late,
}

impl SessionLoop {
    /// Run until the session ends; answers the close code.
    async fn run(&mut self, outbox: &mut mpsc::UnboundedReceiver<Out>) -> u16 {
        let welcome = self.host.welcome(&self.device, &self.standing);
        if self.session.send(&welcome).await.is_err() {
            return close::NORMAL;
        }
        loop {
            let let_in_by = self.let_in_by;
            let woke = tokio::select! {
                incoming = self.session.recv() => Woke::Incoming(incoming),
                out = outbox.recv() => Woke::Out(out),
                frame = next_live(&mut self.feed), if self.feed.is_some() => Woke::Frame(frame.map(Box::new)),
                () = deadline(let_in_by) => Woke::Late,
            };
            let step = match woke {
                Woke::Incoming(Ok(Incoming::Message(message))) => self.received(message).await,
                // Blobs come before the commands that use them; only a
                // member's picture is used so far.
                Woke::Incoming(Ok(Incoming::Blob { id, purpose, bytes })) => {
                    self.blob_arrived(id, purpose, bytes);
                    Ok(None)
                }
                Woke::Incoming(Err(_)) | Woke::Out(None) => return close::NORMAL,
                Woke::Out(Some(out)) => self.handle(out).await,
                Woke::Frame(Some(frame)) => self.send_frame(&frame).await.map(|()| None),
                Woke::Frame(None) => self.resubscribe().map(|()| None),
                Woke::Late => {
                    let late = notice("notLetIn", "This device wasn't let in in time.");
                    let _ = self.session.send(&late).await;
                    return close::NOT_LET_IN;
                }
            };
            match step {
                Ok(None) => {}
                Ok(Some(code)) => return code,
                Err(_) => return close::NORMAL,
            }
        }
    }

    fn member(&self) -> Option<&Member> {
        match &self.standing {
            Standing::Member(member) => Some(member),
            _ => None,
        }
    }

    /// Whether what leaves this session is redacted: for all but the owner.
    fn redacts(&self) -> bool {
        self.member()
            .is_none_or(|m| !self.host.directory.is_owner(&m.id))
    }

    async fn send(&mut self, mut message: Message) -> Result<()> {
        if self.redacts() {
            self.host.redactor().value(&mut message);
        }
        self.session.send(&message).await
    }

    /// One message from the client. `Some(code)` closes the session.
    async fn received(&mut self, message: Message) -> Result<Option<u16>> {
        let id = message.get("id").and_then(Value::as_u64);
        let kind = message
            .get("t")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if id.is_some() && self.commands.take().is_err() {
            return self
                .refuse(
                    id,
                    ChamberError::new(ErrorCode::RateLimited, "Too many requests."),
                )
                .await;
        }
        let member = self.member().cloned();
        match (kind.as_str(), member) {
            ("ping", _) => {
                let at = message.get("at").cloned().unwrap_or(Value::Null);
                self.send(json!({ "t": "pong", "at": at })).await?;
            }
            ("pong", _) => {}
            ("redeem", _) => self.redeem(id, &message).await?,
            ("requestJoin", _) => self.request_join(id, &message).await?,
            ("signIn", _) => self.sign_in(id, &message).await?,
            ("signOut", Some(member)) => {
                let out = self.host.sign_out(&member.id, &self.device);
                let done = out.is_ok();
                self.reply(id, out.map(|()| json!({}).into())).await?;
                if done {
                    return Ok(Some(close::NORMAL));
                }
            }
            (_, None) => {
                if let Some(id) = id {
                    let refusal =
                        ChamberError::new(ErrorCode::NotAdmitted, "You haven't been let in yet.");
                    return self.refuse(Some(id), refusal).await;
                }
            }
            ("subscribe", Some(member)) => self.subscribe(id, &message, &member.id).await?,
            ("unsubscribe", Some(_)) => {
                self.feed = None;
                self.reply(id, Ok(json!({}).into())).await?;
            }
            ("call", Some(member)) => {
                let Some(id) = id else { return Ok(None) };
                match serde_json::from_value::<Command>(
                    message.get("cmd").cloned().unwrap_or_default(),
                ) {
                    Ok(command) => self.spawn_call(id, member.id, command),
                    Err(e) => {
                        let refusal =
                            ChamberError::new(ErrorCode::Invalid, format!("Not a command: {e}"));
                        return self.refuse(Some(id), refusal).await;
                    }
                }
            }
            ("stream", Some(member)) => self.stream(&message, member.id),
            ("leave", Some(member)) => {
                let project = message
                    .get("project")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let left = membership::leave(&self.host, &member.id, &project);
                self.reply(id, left.map(|()| json!({}).into())).await?;
            }
            ("setAvatar", Some(member)) => {
                let answer = self.set_avatar(&member.id, &message);
                self.reply(id, answer.map(Answer::from)).await?;
            }
            ("readAvatar", Some(member)) => self.read_avatar(id, &member.id, &message).await?,
            ("presence", Some(member)) => {
                // A malformed report is dropped like an extra one.
                if let Ok(report) = serde_json::from_value::<Report>(message) {
                    self.host.hear_presence(&member.id, &self.device, report);
                }
            }
            (_, Some(_)) => {
                if let Some(id) = id {
                    let refusal = ChamberError::new(
                        ErrorCode::Unsupported,
                        format!("Unknown message {kind}."),
                    );
                    return self.refuse(Some(id), refusal).await;
                }
            }
        }
        self.refusals = 0;
        Ok(None)
    }

    /// Answer `id` with `error`, closing the session after too many in a row.
    async fn refuse(&mut self, id: Option<u64>, error: ChamberError) -> Result<Option<u16>> {
        self.refusals += 1;
        if self.refusals > MAX_REFUSALS {
            return Ok(Some(close::RATE_LIMITED));
        }
        self.reply(id, Err(error.into())).await?;
        Ok(None)
    }

    async fn reply(&mut self, id: Option<u64>, answer: Result<Answer>) -> Result<()> {
        let Some(id) = id else { return Ok(()) };
        let message = match answer {
            Ok(Answer { mut value, context }) => {
                if let Some(mut context) = context {
                    if self.redacts() {
                        self.host.redactor().value(&mut context);
                    }
                    let blob = self.next_blob;
                    self.next_blob += 1;
                    self.session
                        .send_blob(blob, BlobPurpose::Context, &serde_json::to_vec(&context)?)
                        .await?;
                    value["context"] = json!(blob);
                }
                json!({ "t": "result", "id": id, "value": value })
            }
            Err(e) => error_message(id, &e),
        };
        self.send(message).await
    }

    /// Run a call off the loop: it may wait on an approver for a long time.
    fn spawn_call(&self, id: u64, member: MemberId, command: Command) {
        let host = self.host.clone();
        let device = self.device.clone();
        let out = self.out.clone();
        tokio::spawn(async move {
            let answer = host.call(&member, &device, command).await;
            let _ = out.send(Out::Answer { id, answer });
        });
    }

    /// A loop owner's live delta, one-way (§9.6). The engine checks the
    /// lease and the rate.
    fn stream(&self, message: &Message, member: MemberId) {
        let mut command = message.clone();
        command["method"] = json!("stream");
        let Ok(command) = serde_json::from_value::<TurnCommand>(command) else {
            return;
        };
        let engine = self.host.engine.clone();
        tokio::spawn(async move {
            if let Err(e) = engine.serve_turn(&member, command).await {
                tracing::debug!("dropped a stream delta: {e:#}");
            }
        });
    }

    async fn handle(&mut self, out: Out) -> Result<Option<u16>> {
        match out {
            Out::Message(message) => self.send(message).await?,
            Out::Presence(message) if self.feed.is_some() => self.send(message).await?,
            Out::Presence(_) => {}
            Out::Answer { id, answer } => self.reply(Some(id), answer).await?,
            Out::Admitted(member) => {
                let card = self.host.member_card(&member);
                self.standing = Standing::Member(member.clone());
                self.let_in_by = None;
                if let Some(live) = self
                    .host
                    .sessions
                    .lock()
                    .expect("sessions lock")
                    .get_mut(&self.id)
                {
                    live.member = Some(member.id.clone());
                }
                self.host
                    .engine
                    .turn_device_connected(&member.id, &self.device);
                self.send(json!({ "t": "admitted", "member": card }))
                    .await?;
            }
            Out::Close { code, notice } => {
                // What the stream holds already goes first: someone removed
                // hears it as an item too, and their Muon drops the project.
                self.send_waiting_frames().await;
                if let Some(notice) = notice {
                    let _ = self.send(notice).await;
                }
                return Ok(Some(code));
            }
        }
        Ok(None)
    }

    /// Send the live frames already waiting, without waiting for more.
    async fn send_waiting_frames(&mut self) {
        while let Some(frame) = self
            .feed
            .as_mut()
            .and_then(|feed| feed.next_live().now_or_never())
            .flatten()
        {
            if self.send_frame(&frame).await.is_err() {
                return;
            }
        }
    }

    /// Whether this session's address tried to get in too often (§10.5):
    /// redemptions and requests to join count together.
    fn over_redeem_limit(&self) -> bool {
        self.ip.is_some_and(|ip| {
            self.host
                .redeems
                .lock()
                .expect("redeems lock")
                .take(&ip)
                .is_err()
        })
    }

    /// `redeem` (§2.4): from a stranger, or a member joining another project.
    async fn redeem(&mut self, id: Option<u64>, message: &Message) -> Result<()> {
        let answer = if self.over_redeem_limit() {
            Err(too_many_attempts())
        } else {
            let invite = message
                .get("invite")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let name = message
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            membership::redeem(
                &self.host,
                self.session.peer(),
                invite,
                name,
                &self.session.handshake_hash(),
            )
        };
        self.now_waiting(id, answer).await
    }

    /// `requestJoin` (§12.6): a member of the host asks to join a project
    /// listed for the team; a stranger, to be let in to the host. Waiting
    /// devices wait.
    async fn request_join(&mut self, id: Option<u64>, message: &Message) -> Result<()> {
        let project = message.get("project").and_then(Value::as_str);
        // A project a sign-in rule covers opens at once (sso.md §5).
        if let (Standing::Member(member), Some(project)) = (&self.standing, project) {
            match self.host.join_by_rule(member, project) {
                Ok(None) => {}
                Ok(Some(card)) => {
                    let joined = json!({ "status": "member", "member": card });
                    return self.reply(id, Ok(joined.into())).await;
                }
                Err(e) => return self.reply(id, Err(e)).await,
            }
        }
        let name = match (&self.standing, message.get("name").and_then(Value::as_str)) {
            (Standing::Member(member), _) => member.label.clone(),
            (_, name) => name.unwrap_or_default().to_owned(),
        };
        let answer = if self.over_redeem_limit() {
            Err(too_many_attempts())
        } else {
            membership::request_join(
                &self.host,
                self.session.peer(),
                project,
                &name,
                &self.session.handshake_hash(),
            )
        };
        self.now_waiting(id, answer).await
    }

    /// `signIn` (sso.md §3): a stranger, or a device whose sign-in lapsed,
    /// brings back the code from the browser; once the host has checked it
    /// with the provider, the session is a member's.
    async fn sign_in(&mut self, id: Option<u64>, message: &Message) -> Result<()> {
        let answer = match sso::SignInRequest::from_message(message) {
            _ if matches!(self.standing, Standing::Member(_)) => Err(ChamberError::new(
                ErrorCode::AlreadyMember,
                "This device is already signed in.",
            )
            .into()),
            _ if self.over_redeem_limit() => Err(too_many_attempts()),
            None => Err(ChamberError::new(ErrorCode::Invalid, "Not a sign-in.").into()),
            Some(request) => {
                let hash = self.session.handshake_hash();
                self.host
                    .sign_in(self.session.peer(), &hash, &request)
                    .await
            }
        };
        let answer = answer.map(|signed_in| {
            let member = signed_in.member;
            if let Some(live) = self
                .host
                .sessions
                .lock()
                .expect("sessions lock")
                .get_mut(&self.id)
            {
                live.member = Some(member.id.clone());
            }
            self.host
                .engine
                .turn_device_connected(&member.id, &self.device);
            let card = self.host.member_card(&member);
            self.standing = Standing::Member(member);
            self.let_in_by = None;
            json!({ "status": "member", "member": card, "email": signed_in.email }).into()
        });
        self.reply(id, answer).await
    }

    /// Answer a redemption or a request with the waiting room's code; a
    /// stranger now waits.
    async fn now_waiting(
        &mut self,
        id: Option<u64>,
        entry: Result<super::members::WaitingEntry>,
    ) -> Result<()> {
        let answer = entry.map(|entry| {
            if matches!(self.standing, Standing::Stranger) {
                self.standing = Standing::Waiting;
            }
            if !matches!(self.standing, Standing::Member(_)) {
                self.let_in_by = Some(tokio::time::Instant::now() + until(entry.expires));
            }
            json!({ "status": "waiting", "code": entry.code, "expires": entry.expires }).into()
        });
        self.reply(id, answer).await
    }

    /// `subscribe { after }`: what's recorded after the cursor, `live`, then
    /// new items, all through this member's filter (§3.6).
    async fn subscribe(
        &mut self,
        id: Option<u64>,
        message: &Message,
        member: &MemberId,
    ) -> Result<()> {
        let after = message.get("after").and_then(Value::as_u64).unwrap_or(0);
        self.reply(id, Ok(json!({}).into())).await?;
        if self.host.journal.is_stale(after) {
            self.feed = None;
            let end = self.host.journal.end();
            return self.send(json!({ "t": "reset", "end": end })).await;
        }
        let filter = visibility::filter(
            self.host.directory.clone(),
            self.host.journal.clone(),
            member.clone(),
        );
        let mut feed = self.host.journal.subscribe(after, filter)?;
        while let Some(frame) = feed.next_recorded() {
            self.send_frame(&frame).await?;
        }
        let n = feed.sent();
        self.feed = Some(feed);
        self.send(json!({ "t": "live", "n": n })).await?;
        let everyone = self.host.presence_all(member);
        self.send(everyone).await
    }

    /// The live feed fell behind: pick it up again from where it was.
    fn resubscribe(&mut self) -> Result<()> {
        let (Some(feed), Some(member)) = (self.feed.take(), self.member()) else {
            return Ok(());
        };
        let filter = visibility::filter(
            self.host.directory.clone(),
            self.host.journal.clone(),
            member.id.clone(),
        );
        self.feed = Some(self.host.journal.subscribe(feed.sent(), filter)?);
        Ok(())
    }

    async fn send_frame(&mut self, frame: &Frame) -> Result<()> {
        let message = match frame {
            Frame::Event { n, envelope } => json!({ "t": "event", "n": n, "envelope": envelope }),
            Frame::Project { n, envelope } => json!({
                "t": "project",
                "n": n,
                "projectId": envelope.project_id,
                "at": envelope.at,
                "by": envelope.by,
                "event": envelope.event,
            }),
            Frame::Engine { event } => json!({ "t": "engine", "event": event }),
        };
        self.send(message).await
    }
}

/// Follow the member book while the host is open ([`ChamberHost::follow_book`]).
async fn follow_book(host: Weak<ChamberHost>) {
    let mut every = tokio::time::interval(BOOK_EVERY);
    loop {
        every.tick().await;
        let Some(host) = host.upgrade() else { return };
        host.follow_book();
    }
}

/// Tell people's devices about turns waiting for them (protocol §9.4),
/// as the engine's turn server decides, until the host is gone.
async fn tell_turn_news(host: Weak<ChamberHost>, mut news: broadcast::Receiver<TurnNews>) {
    loop {
        let item = match news.recv().await {
            Ok(item) => item,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let Some(host) = host.upgrade() else { return };
        match item {
            TurnNews::Offer { member, offer } => host.offer_turn(&member, &offer),
            TurnNews::OfferGone {
                member,
                agent_id,
                turn,
                claimed_by,
            } => host.withdraw_offer(&member, &agent_id, turn, claimed_by.as_ref()),
        }
    }
}

/// The next live frame of `feed`, which is there (the select's guard).
async fn next_live(feed: &mut Option<Feed>) -> Option<Frame> {
    match feed {
        Some(feed) => feed.next_live().await,
        None => std::future::pending().await,
    }
}

/// An `error` answer (§12.7). Failures that aren't Chamber errors (an
/// engine's "No such thread") go as `invalid`, with their message.
fn error_message(id: u64, error: &anyhow::Error) -> Message {
    match error.downcast_ref::<ChamberError>() {
        Some(e) => json!({
            "t": "error", "id": id, "code": e.code, "message": e.message, "details": e.details,
        }),
        None => {
            json!({ "t": "error", "id": id, "code": ErrorCode::Invalid, "message": format!("{error:#}") })
        }
    }
}

fn too_many_attempts() -> anyhow::Error {
    ChamberError::new(
        ErrorCode::RateLimited,
        "Too many attempts. Try again later.",
    )
    .into()
}

/// Say why, then end a session that may not go on.
async fn close_now(session: &mut Box<dyn Session>, code: u16, why: &str) {
    let _ = session
        .send(&notice(why, "This device can't connect."))
        .await;
    let _ = session.close(code).await;
}

/// Wait until `at`, or forever without one.
async fn deadline(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// How long until `at`, a time in milliseconds since the epoch.
fn until(at: crate::protocol::Millis) -> Duration {
    Duration::from_millis(at.saturating_sub(crate::protocol::now_ms()))
}

/// A `notice` (§12.7): a code, and a line for the person.
fn notice(code: &str, message: &str) -> Message {
    json!({ "t": "notice", "code": code, "message": message })
}

fn member_id(standing: &Standing) -> Option<MemberId> {
    match standing {
        Standing::Member(member) => Some(member.id.clone()),
        _ => None,
    }
}

fn info(member: &Member, role: Role) -> MemberInfo {
    MemberInfo {
        id: member.id.clone(),
        label: member.label.clone(),
        name: member.name.clone(),
        color: member.color,
        role,
        avatar: member.avatar.clone(),
    }
}

/// A member who can't see `project` gets `not_found` for it (§4.2).
fn visible(directory: &SharedDirectory, member: &MemberId, project: &str) -> Result<Role> {
    directory
        .role(member, project)
        .ok_or_else(|| not_found().into())
}
