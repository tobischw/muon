//! The hub's side of shared projects (docs/multiplayer/plan.md R3, WP5):
//! joining a host with an invite, folding its project items, routing its
//! threads' commands, and running the turns it offers this person on their
//! own account (`members` mode, protocol §9).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use tokio::sync::watch;

use super::hub::{Hub, HubInner, new_runner_id};
use super::link::{Link, Shared};
use super::mirror::ProjectItems;
use super::offers::{self, OfferContext, OfferDecision};
use super::registry::{self, RunnerEntry};
use super::shared::{Admission, OpenUrl, PinnedHost, Waiting};
use super::turn_link::{Claim, HubTurnLink};
use super::wire::{Command, Subject};
use crate::chamber::host::ChamberHost;
use crate::chamber::invites::{self, Presented};
use crate::chamber::{ChamberError, ErrorCode, PublicKey, Role};
use crate::engine::turns::TurnOffer;
use crate::protocol::{
    AgentEvent, AgentId, EngineEvent, Envelope, InvitePreview, InviteProblem, JoinStatus,
    LOCAL_RUNNER, MemberId, Millis, Project, ProjectEnvelope, ProjectEvent, ProjectPolicy,
    RecurringSchedule, RunnerId, RunnerKind, RunnerState, RunnerSummary, TeamDirectory, TeamPolicy,
    TeamServer, TeamSso, ThreadFolder, TurnOfferReason, now_ms,
};
use crate::store::is_plain_id;

/// An invite waiting in a host's waiting room: `None` until it's decided,
/// then whether this device got in, or why not.
pub(super) type Joining = watch::Receiver<Option<Result<(), String>>>;

/// How long an own message's offer may wait for the thread it starts to be known.
const CREATE_WAIT: Duration = Duration::from_secs(5);

/// A team's server as a pinned host: its key is the one the team gave.
fn pinned(server: &TeamServer) -> Result<PinnedHost> {
    let key = serde_json::from_value(Value::String(server.host_key.clone()))
        .with_context(|| format!("{} has a host key that isn't one", server.name))?;
    Ok(PinnedHost {
        url: server.url.clone(),
        key,
        name: server.name.clone(),
    })
}

/// The host an owner invite (`muon-runner up` or `pair`) is for: joining
/// with it adds a runner of your own, not someone else's host.
fn owner_invite_host(text: &str) -> Option<PublicKey> {
    match invites::parse(text) {
        Ok(Presented::Link(invite)) if invite.body.role == Role::Owner => {
            Some(invite.body.host.key)
        }
        _ => None,
    }
}

/// What a pasted invite says, for the join sheet. A link's signature is
/// checked against the key it names, so edited terms show as invalid.
pub fn preview_invite(text: &str, now: Millis) -> InvitePreview {
    let none = InvitePreview {
        by_code: false,
        project_name: None,
        host_name: None,
        fingerprint: None,
        role: None,
        inviter: None,
        expires: None,
        problem: None,
    };
    match invites::parse(text) {
        Ok(Presented::Link(invite)) => {
            let body = invite.body;
            InvitePreview {
                project_name: body.project.map(|p| p.name),
                host_name: Some(body.host.name),
                fingerprint: Some(body.host.key.fingerprint()),
                role: Some(body.role),
                inviter: Some(body.by.name),
                expires: Some(body.expires),
                problem: (body.expires <= now).then_some(InviteProblem::Expired),
                ..none
            }
        }
        Ok(Presented::Code(_)) => InvitePreview {
            by_code: true,
            ..none
        },
        Err(_) => InvitePreview {
            problem: Some(InviteProblem::Invalid),
            ..none
        },
    }
}

impl Hub {
    /// Redeem an invite and wait in the host's waiting room. Answers the
    /// code to read to the inviter; [`Hub::await_admission`] follows.
    pub async fn join_project(
        &self,
        invite: &str,
        address: Option<&str>,
        name: &str,
    ) -> Result<JoinStatus> {
        let name = name.trim();
        if name.is_empty() {
            bail!("Say what to call you");
        }
        registry::turn_on_multiplayer(&self.inner.local)?;
        if let Some(key) = owner_invite_host(invite) {
            self.inner
                .owner_joins
                .lock()
                .expect("owner lock")
                .insert(key);
        }
        let pinned = address.and_then(|a| self.team_server_at(a)).map(|h| h.key);
        let waiting = self
            .inner
            .connector
            .join(invite, address, pinned, name)
            .await?;
        Ok(self.wait_to_be_let_in(waiting))
    }

    /// What a team's server lists for this device: the projects listed for
    /// the team it may ask to join, once it's a member of the host.
    pub async fn team_directory(&self, server: &TeamServer) -> Result<TeamDirectory> {
        self.inner.connector.directory(&pinned(server)?).await
    }

    /// Ask a team's server to let this device into `project`, or, with
    /// `None`, into the host itself; then wait to be let in, as with an
    /// invite. The team gave the server's key, so it's pinned up front.
    pub async fn request_join(
        &self,
        server: &TeamServer,
        project: Option<&str>,
        name: &str,
    ) -> Result<JoinStatus> {
        // A member of the host goes by the name they're known by there.
        let name = name.trim();
        if project.is_none() && name.is_empty() {
            bail!("Say what to call you");
        }
        registry::turn_on_multiplayer(&self.inner.local)?;
        let project = project.map(str::to_owned);
        let waiting = self
            .inner
            .connector
            .request_join(&pinned(server)?, project.as_ref(), name)
            .await?;
        Ok(self.wait_to_be_let_in(waiting))
    }

    /// Sign in to a team's server with the team's identity provider
    /// (docs/multiplayer/sso.md): `open` shows the provider's page in the
    /// system browser. Once the server has checked who this is, it's this
    /// device's like after an invite, with nothing to wait for.
    pub async fn sign_in(
        &self,
        server: &TeamServer,
        sso: &TeamSso,
        open: OpenUrl,
    ) -> Result<RunnerSummary> {
        registry::turn_on_multiplayer(&self.inner.local)?;
        let host = pinned(server)?;
        let admission = self.inner.connector.sign_in(&host, sso, open).await?;
        if let Some(runner) = self.inner.runner_for_host(&host) {
            // Signed in again: its link has been trying until now.
            let link = self.inner.link(&runner)?;
            link.people.lock().expect("people lock").you = Some(admission.you);
            link.retry.notify_one();
            self.inner.announce(&link);
            return self.runner_status(&runner);
        }
        let runner = new_runner_id();
        self.inner.admitted(&runner, host, admission)?;
        self.runner_status(&runner)
    }

    /// Open a project on a team's server that a sign-in rule lets this
    /// device into at once; its threads follow.
    pub async fn open_team_project(
        &self,
        server: &TeamServer,
        project: &str,
    ) -> Result<RunnerSummary> {
        let host = pinned(server)?;
        let admission = self
            .inner
            .connector
            .open_project(&host, &project.to_owned())
            .await?;
        let runner = self
            .inner
            .runner_for_host(&host)
            .unwrap_or_else(new_runner_id);
        self.inner.admitted(&runner, host, admission)?;
        self.runner_status(&runner)
    }

    /// Sign out of a team's server: it forgets this device, and this Mac
    /// forgets it. Its projects leave the sidebar; threads there stay.
    pub async fn sign_out(&self, runner: &str) -> Result<()> {
        let link = self.inner.link(runner)?;
        let shared = link
            .shared
            .as_ref()
            .ok_or_else(|| anyhow!("{runner} isn't a team's server"))?;
        if let Err(e) = shared.transport.sign_out().await {
            // Unreachable, or joined by invite: forgetting it here still signs out.
            tracing::info!("the server didn't take signing out: {e:#}");
        }
        self.remove_runner(runner).await
    }

    /// The team server at `address`, if a team names one there.
    fn team_server_at(&self, address: &str) -> Option<PinnedHost> {
        let address = address.trim().trim_end_matches('/');
        self.inner
            .local
            .teams()
            .iter()
            .flat_map(|team| &team.servers)
            .find(|s| s.url.trim_end_matches('/') == address)
            .and_then(|s| pinned(s).ok())
    }

    /// Follow a device in a waiting room until it's let in or turned away.
    fn wait_to_be_let_in(&self, waiting: Waiting) -> JoinStatus {
        let runner = self
            .inner
            .runner_for_host(&waiting.host)
            .unwrap_or_else(new_runner_id);
        let status = JoinStatus {
            runner: runner.clone(),
            code: waiting.code,
            expires: waiting.expires,
        };
        let (decided, joining) = watch::channel(None);
        self.inner
            .joining
            .lock()
            .expect("joining lock")
            .insert(runner.clone(), joining);
        let (inner, host) = (Arc::downgrade(&self.inner), waiting.host);
        let admission = waiting.admission;
        tokio::spawn(async move {
            let outcome = admission.await;
            let Some(inner) = inner.upgrade() else { return };
            let outcome = match outcome {
                Ok(admission) => inner.admitted(&runner, host, admission),
                Err(e) => Err(e),
            };
            let _ = decided.send(Some(outcome.map_err(|e| format!("{e:#}"))));
        });
        status
    }

    /// Wait until the host lets this device in (then its runner, connected
    /// to the projects it shares) or doesn't ("Tobi didn't let you in.").
    pub async fn await_admission(&self, runner: &str) -> Result<RunnerSummary> {
        let mut joining = self
            .inner
            .joining
            .lock()
            .expect("joining lock")
            .get(runner)
            .cloned()
            .ok_or_else(|| anyhow!("Nothing is waiting to join"))?;
        let decided = joining
            .wait_for(Option::is_some)
            .await
            .map_err(|_| anyhow!("Joining stopped"))?
            .clone();
        self.inner
            .joining
            .lock()
            .expect("joining lock")
            .remove(runner);
        match decided {
            Some(Ok(())) => self.runner_status(runner),
            Some(Err(e)) => Err(anyhow!(e)),
            None => unreachable!("waited for a decision"),
        }
    }

    /// Connect again to a shared host that disconnected this device.
    pub fn reconnect(&self, runner: &str) -> Result<()> {
        self.inner.link(runner)?.retry.notify_one();
        Ok(())
    }

    /// Leave a project someone shared with you. Turns running on your
    /// account pause on the host; your threads there stay. Leaving the last
    /// project on a host forgets the host.
    pub async fn leave_project(&self, project: &str) -> Result<()> {
        let link = self
            .inner
            .shared_link_of(project)
            .ok_or_else(|| anyhow!("{project} isn't a project shared with you"))?;
        let shared = link.shared.as_ref().expect("a shared link");
        shared.transport.leave(&project.to_owned()).await?;
        let you = link.you().map(|m| m.id);
        let left = ProjectEnvelope {
            seq: link.people.lock().expect("people lock").items_cursor,
            project_id: project.to_owned(),
            at: now_ms(),
            by: you.clone(),
            event: ProjectEvent::MemberLeft {
                member: you.unwrap_or_default(),
            },
        };
        self.inner.forget_project(&link, &left);
        if link.projects().is_empty() {
            return self.remove_runner(&link.id).await;
        }
        Ok(())
    }

    /// Continue someone's paused or waiting turn on this person's account.
    pub fn take_over_turn(&self, agent_id: &str, turn: u32) -> Result<()> {
        let offer = TurnOffer {
            agent_id: agent_id.to_owned(),
            turn,
            reason: TurnOfferReason::Message,
        };
        self.inner.run_shared_turn(offer, Claim::TakeOver)
    }

    /// Run a turn a host offered this person, after they said yes.
    pub fn claim_offer(&self, agent_id: &str, turn: u32, reason: TurnOfferReason) -> Result<()> {
        let offer = TurnOffer {
            agent_id: agent_id.to_owned(),
            turn,
            reason,
        };
        self.inner.run_shared_turn(offer, Claim::Offer)
    }

    /// This desktop's projects, then the ones shared with it. A shared
    /// project has no folder here: its files are on its host.
    pub fn projects(&self) -> Vec<Project> {
        let mut projects = self.inner.local.projects();
        let links = self.inner.links.read().expect("links lock");
        for link in links.values().filter(|l| l.is_shared()) {
            projects.extend(link.projects().into_iter().map(|p| Project {
                id: p.id,
                name: p.name,
                path: String::new(),
                is_git: true,
                default_model: None,
            }));
        }
        projects
    }

    /// What this Mac shares, as its Chamber host keeps it, for the window
    /// at launch; later changes arrive as project items.
    pub fn seed_local_shares(&self, chamber: &ChamberHost) {
        let link = self.inner.link(LOCAL_RUNNER).expect("the local runner");
        for project in chamber.shared().ids() {
            let Some(shared) = chamber.shared().get(&project) else {
                continue;
            };
            let item = |event| ProjectEnvelope {
                seq: 0,
                project_id: project.clone(),
                at: now_ms(),
                by: None,
                event,
            };
            let shared = ProjectEvent::Shared {
                name: shared.name,
                policy: shared.policy,
            };
            self.inner.fold_project_item(&link, 0, item(shared), false);
            for listed in chamber.members().list(&project) {
                let joined = ProjectEvent::MemberJoined {
                    member: listed.info,
                    invite: None,
                };
                self.inner.fold_project_item(&link, 0, item(joined), false);
            }
        }
    }

    /// Whether `command` is for a host someone else shares projects from;
    /// otherwise it's for this Mac's own (its Chamber host answers it).
    pub fn is_for_shared_host(&self, command: &Command) -> bool {
        match command.subject() {
            Subject::Project(project) => self.inner.shared_link_of(project).is_some(),
            Subject::Agent(id) | Subject::Pending(id) => self.inner.route(id).is_shared(),
            Subject::NewThread | Subject::Everyone => false,
        }
    }

    /// The policy a project is first shared under: what the owner chose in
    /// the share dialog, then the team's defaults, then the settings'.
    pub fn new_share_policy(&self, chosen: &TeamPolicy) -> Result<ProjectPolicy> {
        self.inner.local.new_share_policy(chosen)
    }

    /// The folders of a project someone shares with this Mac, as its host
    /// last said them; `None` for this Mac's own projects.
    pub fn joined_folders(&self, project: &str) -> Option<Vec<ThreadFolder>> {
        let link = self.inner.shared_link_of(project)?;
        let people = link.people.lock().expect("people lock");
        Some(people.directory.projects.get(project)?.folders.clone())
    }

    /// The recurring schedules of a project someone shares with this Mac,
    /// as its host last said them, marked with the runner they fire on;
    /// `None` for this Mac's own projects.
    pub fn joined_recurring(&self, project: &str) -> Option<Vec<RecurringSchedule>> {
        let link = self.inner.shared_link_of(project)?;
        let people = link.people.lock().expect("people lock");
        let schedules = &people.directory.projects.get(project)?.recurring;
        Some(on_runner(schedules, &link.id))
    }

    /// A shared project's policy as its host last announced it.
    pub fn project_policy(&self, project: &str) -> Result<ProjectPolicy> {
        let links = self.inner.links.read().expect("links lock");
        links
            .values()
            .find_map(|link| {
                let people = link.people.lock().expect("people lock");
                Some(people.directory.projects.get(project)?.policy.clone())
            })
            .ok_or_else(|| anyhow!("{project} isn't shared"))
    }
}

impl HubInner {
    /// The runner already joined on this host, if any: joining another of
    /// its projects reuses it.
    fn runner_for_host(&self, host: &PinnedHost) -> Option<String> {
        self.links
            .read()
            .expect("links lock")
            .values()
            .find(|l| l.is_shared() && l.host_key == Some(host.key))
            .map(|l| l.id.clone())
    }

    /// Let in: pin the host and connect. On a host already joined, its
    /// stream is fetched again from the start, so the new project's history comes too.
    fn admitted(
        self: &Arc<Self>,
        runner: &str,
        host: PinnedHost,
        admission: Admission,
    ) -> Result<()> {
        if let Ok(link) = self.link(runner) {
            link.people.lock().expect("people lock").you = Some(admission.you);
            link.start_over
                .store(true, std::sync::atomic::Ordering::SeqCst);
            link.retry.notify_one();
            self.announce(&link);
            return Ok(());
        }
        let owned = self
            .owner_joins
            .lock()
            .expect("owner lock")
            .remove(&host.key);
        let entry = RunnerEntry {
            id: runner.to_owned(),
            name: host.name,
            url: host.url,
            kind: if owned {
                RunnerKind::Own
            } else {
                RunnerKind::Shared
            },
            host_key: Some(host.key),
        };
        let store = self.local.store();
        let mut entries = registry::entries(store);
        entries.push(entry.clone());
        registry::save_entries(store, &entries)?;
        self.attach_shared(&entry)?;
        let link = self.link(runner)?;
        link.people.lock().expect("people lock").you = Some(admission.you);
        self.announce(&link);
        Ok(())
    }

    /// Read `link`'s stream again from its start: the threads mirrored so far
    /// come again with it.
    pub(super) fn start_over(&self, link: &Link) {
        for thread in link.threads.lock().expect("threads lock").drain() {
            self.drop_thread(&thread);
        }
        link.cursor.store(0, std::sync::atomic::Ordering::SeqCst);
    }

    /// Show what a shared host's projects were, then connect to it. Its
    /// threads aren't kept here, so they come again once it's reachable.
    pub(super) fn attach_shared(self: &Arc<Self>, entry: &RunnerEntry) -> Result<()> {
        if !is_plain_id(&entry.id) {
            bail!("A runner id that isn't plain ({:?})", entry.id);
        }
        let key = entry
            .host_key
            .context("A shared host is kept with its key")?;
        let host = PinnedHost {
            url: entry.url.clone(),
            key,
            name: entry.name.clone(),
        };
        let transport = self.connector.open(&host)?;
        let items = ProjectItems::open(self.runners_dir.join(&entry.id))?;
        let recorded = items.load();
        let mut link = Link::shared(
            entry.id.clone(),
            entry.name.clone(),
            entry.url.clone(),
            key,
            Shared { transport, items },
        );
        link.owned = entry.kind == RunnerKind::Own;
        let link = Arc::new(link);
        for item in recorded {
            self.fold_project_item(&link, item.seq, item, false);
        }
        self.links
            .write()
            .expect("links lock")
            .insert(link.id.clone(), link.clone());
        self.announce(&link);
        super::connection::start(Arc::downgrade(self), link);
        Ok(())
    }

    /// Every runner's project items, for the UI's snapshot.
    pub(super) fn project_items(&self) -> Vec<ProjectEnvelope> {
        let links = self.links.read().expect("links lock");
        links
            .values()
            .flat_map(|link| link.people.lock().expect("people lock").items.clone())
            .collect()
    }

    /// A project item from a runner's stream.
    pub(super) fn apply_project_item(
        self: &Arc<Self>,
        link: &Arc<Link>,
        n: u64,
        item: ProjectEnvelope,
    ) {
        self.fold_project_item(link, n, item, link.is_shared());
        let cursor = link.cursor().max(n);
        link.cursor
            .store(cursor, std::sync::atomic::Ordering::SeqCst);
    }

    /// Fold a project item into what the link knows and tell the UI. A
    /// shared host may only name projects that are its own: not one of this
    /// desktop's, nor one another runner shares.
    pub(super) fn fold_project_item(
        self: &Arc<Self>,
        link: &Arc<Link>,
        n: u64,
        mut item: ProjectEnvelope,
        record: bool,
    ) {
        let project = item.project_id.clone();
        if link.is_shared() {
            super::avatars::checked_avatars(&mut item);
            if !is_plain_id(&project) || self.project(&project).is_ok() {
                tracing::error!(
                    "{} sent a project it can't have ({project:?}); ignoring it",
                    link.name
                );
                return;
            }
            let elsewhere = self
                .links
                .read()
                .expect("links lock")
                .values()
                .any(|other| {
                    !Arc::ptr_eq(other, link)
                        && other
                            .people
                            .lock()
                            .expect("people lock")
                            .directory
                            .has(&project)
                });
            if elsewhere {
                tracing::error!("{} sent another runner's project ({project:?})", link.name);
                return;
            }
        }
        item.seq = n;
        let you = link.you().map(|m| m.id);
        let removes_you = you.as_ref().is_some_and(|you| {
            matches!(&item.event,
                ProjectEvent::MemberLeft { member } | ProjectEvent::MemberRemoved { member } if member == you)
        });
        {
            let mut people = link.people.lock().expect("people lock");
            // A remote stream is resumed and replayed; this Mac's items come once, in order.
            // Let in to another project, the stream starts over: what it left out of that
            // project before comes now, below the cursor, beside items already applied.
            let replayed = n <= people.items_cursor;
            if !link.is_local() && replayed && people.items.iter().any(|i| i.seq == n) {
                return;
            }
            people.items_cursor = people.items_cursor.max(n);
            people.directory.apply(&item, you.as_ref());
            if let (Some(you), ProjectEvent::RoleChanged { member, role }) =
                (&mut people.you, &item.event)
                && &you.id == member
            {
                you.role = *role;
            }
            people.items.push(item.clone());
        }
        if record && let Some(shared) = &link.shared {
            shared.items.record(n, &item);
        }
        if removes_you || matches!(item.event, ProjectEvent::Unshared) {
            self.drop_project_threads(link, &project);
        }
        // The sidebar hears a joined project's folders and schedules as it hears its own.
        match &item.event {
            ProjectEvent::FoldersChanged { folders } if link.is_shared() => {
                self.emitter.engine_event(EngineEvent::FoldersChanged {
                    project_id: project.clone(),
                    folders: folders.clone(),
                });
            }
            ProjectEvent::RecurringSchedulesChanged { schedules } if link.is_shared() => {
                self.emitter
                    .engine_event(EngineEvent::RecurringSchedulesChanged {
                        project_id: project.clone(),
                        schedules: on_runner(schedules, &link.id),
                    });
            }
            _ => {}
        }
        self.emitter.engine_event(EngineEvent::ProjectEvent {
            runner: link.id.clone(),
            envelope: item,
        });
        self.announce(link);
    }

    /// This device left `project`: fold that in as the host would say it.
    fn forget_project(self: &Arc<Self>, link: &Arc<Link>, left: &ProjectEnvelope) {
        let next = link.people.lock().expect("people lock").items_cursor + 1;
        self.fold_project_item(link, next, left.clone(), true);
    }

    /// The UI forgets a project's threads (you left it, or it was unshared).
    fn drop_project_threads(&self, link: &Link, project: &str) {
        let threads: Vec<AgentId> = link
            .threads
            .lock()
            .expect("threads lock")
            .iter()
            .filter(|t| {
                self.emitter
                    .info_of(t)
                    .is_some_and(|i| i.project_id == project)
            })
            .cloned()
            .collect();
        for thread in threads {
            link.threads.lock().expect("threads lock").remove(&thread);
            self.drop_thread(&thread);
        }
    }

    /// A shared host's engine news: what it may tell this desktop, with the
    /// runner always this link (a host can't speak for another).
    pub(super) fn apply_host_news(self: &Arc<Self>, link: &Arc<Link>, event: EngineEvent) {
        let runner = link.id.clone();
        match event {
            // Output of what the host lets this person see, in its own threads.
            EngineEvent::ProcessOutput { ref thread_id, .. } if link.mirrors(thread_id) => {
                self.emitter.engine_event(event)
            }
            EngineEvent::FilesChanged {
                thread_id: Some(ref thread_id),
                project_id: None,
                ..
            } if link.mirrors(thread_id) => self.emitter.engine_event(event),
            EngineEvent::ContextChanged { ref project_id }
            | EngineEvent::MemoryChanged { ref project_id }
                if link.has_project(project_id) =>
            {
                self.emitter.engine_event(event)
            }
            EngineEvent::Presence { entries, .. } => {
                self.emitter
                    .engine_event(EngineEvent::Presence { runner, entries });
            }
            EngineEvent::Waiting {
                project_id,
                device,
                label,
                role,
                code,
                expires,
                member,
                ..
            } if link.has_project(&project_id) && is_plain_id(&device) => {
                self.note_route(&runner, &device);
                // The host said whether it's its owner's device; here it's yours if it's this member's.
                let yours = member
                    .as_ref()
                    .is_some_and(|m| link.you().is_some_and(|you| &you.id == m));
                self.emitter.engine_event(EngineEvent::Waiting {
                    runner,
                    project_id,
                    device,
                    label,
                    role,
                    code,
                    expires,
                    member,
                    yours,
                });
            }
            EngineEvent::WaitingEnded {
                project_id, device, ..
            } if link.has_project(&project_id) => {
                self.emitter.engine_event(EngineEvent::WaitingEnded {
                    runner,
                    project_id,
                    device,
                });
            }
            EngineEvent::TurnOffer {
                agent_id,
                turn,
                reason,
                ..
            } => self.offered(link, agent_id, turn, reason),
            EngineEvent::HostNotice {
                kind,
                project_id,
                project_name,
                by,
                ..
            } if project_id.as_deref().is_none_or(is_plain_id) => {
                self.emitter.engine_event(EngineEvent::HostNotice {
                    runner,
                    kind,
                    project_id,
                    project_name,
                    by,
                });
            }
            other => tracing::debug!("{} sent news it can't send: {other:?}", link.name),
        }
    }

    /// A thread event from a shared host, on its way to the UI. Invites it
    /// announces route their revocation back to it.
    pub(super) fn apply_shared_event(&self, link: &Link, thread: &AgentId, envelope: &Envelope) {
        if let AgentEvent::Deleted = envelope.event {
            link.threads.lock().expect("threads lock").remove(thread);
        }
    }

    /// A command for a thread or project on a shared host. Code lives on
    /// the host, so nothing is sent along or merged here.
    pub(super) async fn call_shared(
        self: &Arc<Self>,
        link: &Arc<Link>,
        command: Command,
    ) -> Result<Value> {
        if link.state() != RunnerState::Connected {
            bail!("{} is offline.", link.name);
        }
        match &command {
            Command::ResumeTurn { agent_id }
                if self.paused_on_your_account(link, agent_id).is_some() =>
            {
                let turn = self
                    .paused_on_your_account(link, agent_id)
                    .unwrap_or_default();
                let offer = TurnOffer {
                    agent_id: agent_id.clone(),
                    turn,
                    reason: TurnOfferReason::Message,
                };
                self.run_shared_turn(offer, Claim::Resume)?;
                return Ok(Value::Null);
            }
            Command::SendMessage { agent_id, .. } | Command::InterruptWith { agent_id, .. } => {
                link.sent
                    .lock()
                    .expect("sent lock")
                    .insert(agent_id.clone(), now_ms());
            }
            _ => {}
        }
        let creating = matches!(command, Command::CreateThread { .. });
        if creating {
            link.creating
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let answer = link.transport.call(command).await;
        if creating {
            if let Ok(Value::String(thread)) = &answer {
                link.sent
                    .lock()
                    .expect("sent lock")
                    .insert(thread.clone(), now_ms());
            }
            link.creating
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
        answer
    }

    /// The turn this person's paused turn in `agent`'s thread is at, if the
    /// thread's last pause was of a turn running on their account.
    fn paused_on_your_account(&self, link: &Link, agent_id: &str) -> Option<u32> {
        let you = link.you()?.id;
        self.emitter.read(|events| {
            let mut paused = None;
            for e in events.iter().filter(|e| e.agent_id == agent_id) {
                match &e.event {
                    AgentEvent::TurnPaused {
                        turn, loop_owner, ..
                    } => {
                        paused = (loop_owner == &you).then_some(*turn);
                    }
                    AgentEvent::TurnResumed { .. } | AgentEvent::TurnTakenOver { .. } => {
                        paused = None
                    }
                    _ => {}
                }
            }
            paused
        })
    }

    /// A host offered this device a turn: claim it if this person asked for
    /// it, else ask them (protocol §10.7).
    fn offered(
        self: &Arc<Self>,
        link: &Arc<Link>,
        agent_id: AgentId,
        turn: u32,
        reason: TurnOfferReason,
    ) {
        let (hub, link) = (Arc::downgrade(self), link.clone());
        tokio::spawn(async move {
            // The offer for a new thread can arrive before `createThread` answers.
            let deadline = tokio::time::Instant::now() + CREATE_WAIT;
            while link.creating.load(std::sync::atomic::Ordering::SeqCst) > 0
                && tokio::time::Instant::now() < deadline
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let Some(hub) = hub.upgrade() else { return };
            let known_thread = is_plain_id(&agent_id)
                && hub
                    .emitter
                    .root_of(&agent_id)
                    .is_some_and(|root| link.mirrors(&root));
            let queued_by_you = link
                .you()
                .is_some_and(|you| hub.waiting_message_by(&agent_id, &you.id));
            let decision = {
                let mut sent = link.sent.lock().expect("sent lock");
                let cx = OfferContext {
                    known_thread,
                    sent: &mut sent,
                    queued_by_you,
                    now: now_ms(),
                };
                offers::decide(&agent_id, reason, cx)
            };
            let offer = TurnOffer {
                agent_id: agent_id.clone(),
                turn,
                reason,
            };
            match decision {
                OfferDecision::Claim => {
                    if let Err(e) = hub.run_turn_on(&link, offer, Claim::Offer) {
                        tracing::warn!("couldn't claim a turn on {}: {e:#}", link.name);
                    }
                }
                OfferDecision::Ask => hub.emitter.engine_event(EngineEvent::TurnOffer {
                    runner: link.id.clone(),
                    agent_id,
                    turn,
                    reason,
                }),
                OfferDecision::Ignore => {
                    tracing::warn!("{} offered a turn of a thread it doesn't share", link.name);
                }
            }
        });
    }

    /// Whether a message `member` queued in `agent`'s thread is still waiting.
    fn waiting_message_by(&self, agent: &str, member: &MemberId) -> bool {
        self.emitter.read(|events| {
            let mut waiting: HashMap<&str, bool> = HashMap::new();
            for e in events.iter().filter(|e| e.agent_id == agent) {
                match &e.event {
                    AgentEvent::MessageQueued { message_id, .. } => {
                        waiting.insert(message_id, e.by.as_ref() == Some(member));
                    }
                    AgentEvent::MessageDelivered { message_id }
                    | AgentEvent::MessageCancelled { message_id, .. } => {
                        waiting.remove(message_id.as_str());
                    }
                    _ => {}
                }
            }
            waiting.values().any(|&yours| yours)
        })
    }

    /// Run a turn of a shared host's thread on this person's account.
    fn run_shared_turn(self: &Arc<Self>, offer: TurnOffer, claim: Claim) -> Result<()> {
        let link = self.route(&offer.agent_id);
        if !link.is_shared() {
            bail!("This thread isn't in a project shared with you");
        }
        if link.state() != RunnerState::Connected {
            bail!("{} is offline.", link.name);
        }
        self.run_turn_on(&link, offer, claim)
    }

    /// Hand the turn to the engine's client loop, which runs it here with
    /// this person's providers against the host. A failure is said in the
    /// thread, on this desktop only.
    fn run_turn_on(
        self: &Arc<Self>,
        link: &Arc<Link>,
        offer: TurnOffer,
        claim: Claim,
    ) -> Result<()> {
        let shared = link.shared.as_ref().context("a shared host")?;
        let turn_link = Arc::new(HubTurnLink {
            transport: shared.transport.clone(),
            claim,
        });
        let (hub, engine) = (Arc::downgrade(self), self.local.clone());
        tokio::spawn(async move {
            let agent = offer.agent_id.clone();
            let Err(e) = engine.claim_remote_turn(turn_link, offer).await else {
                return;
            };
            let Some(hub) = hub.upgrade() else { return };
            let message = match e.downcast_ref::<ChamberError>() {
                Some(e) if e.code == ErrorCode::Conflict => {
                    "Someone else already took this turn.".to_owned()
                }
                Some(e) => e.message.clone(),
                None => format!("{e:#}"),
            };
            hub.local_notice(&agent, message);
        });
        Ok(())
    }

    /// A notice in a thread's transcript here only: its runner doesn't know.
    pub(super) fn local_notice(&self, agent: &str, message: String) {
        let thread = self
            .emitter
            .root_of(agent)
            .unwrap_or_else(|| agent.to_owned());
        let envelope = Envelope {
            seq: 0,
            agent_id: agent.to_owned(),
            at: now_ms(),
            by: None,
            loop_owner: None,
            event: AgentEvent::Notice { message },
        };
        self.emitter.relay(&thread, envelope);
    }
}

/// `schedules` as they fire on `runner`.
fn on_runner(schedules: &[RecurringSchedule], runner: &RunnerId) -> Vec<RecurringSchedule> {
    schedules
        .iter()
        .map(|s| RecurringSchedule {
            runner: Some(runner.clone()),
            ..s.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::invites::{InviteAuthor, InviteProject, Terms};
    use crate::chamber::keys::KeyPair;
    use crate::protocol::Role;

    fn link(now: Millis) -> String {
        let host = KeyPair::generate().unwrap();
        let by = InviteAuthor {
            id: "m_tobixq2w7hpe4nva".into(),
            name: "Tobi".into(),
        };
        let terms = Terms {
            project: Some(InviteProject {
                id: "p_shop".into(),
                name: "shop-app".into(),
            }),
            role: Role::Collaborator,
            label: "Mom".into(),
            expires_in: None,
            uses: None,
            member: None,
        };
        let addrs = vec!["wss://tobis-mac.example.ts.net:7391/chamber".into()];
        let (invite, _) = invites::create(&host, "Tobi's Mac", addrs, by, terms, now).unwrap();
        invite.link()
    }

    #[test]
    fn a_link_shows_its_terms_and_a_code_shows_none() {
        let preview = preview_invite(&link(1_000), 2_000);
        assert_eq!(preview.project_name.as_deref(), Some("shop-app"));
        assert_eq!(preview.host_name.as_deref(), Some("Tobi's Mac"));
        assert_eq!(preview.inviter.as_deref(), Some("Tobi"));
        assert_eq!(preview.role, Some(Role::Collaborator));
        assert_eq!(preview.fingerprint.unwrap().split(' ').count(), 8);
        assert_eq!(preview.problem, None);

        let code = preview_invite("7KQ4-XM2P-9DRT-Q3VB", 0);
        assert!(code.by_code);
        assert_eq!(code.host_name, None);
    }

    #[test]
    fn an_edited_or_expired_invite_says_so() {
        let mut edited = link(1_000);
        // Flip a character in the signed body.
        let at = "muon://join#c1.".len() + 10;
        let flipped = if &edited[at..=at] == "A" { "B" } else { "A" };
        edited.replace_range(at..=at, flipped);
        assert_eq!(
            preview_invite(&edited, 0).problem,
            Some(InviteProblem::Invalid)
        );
        assert_eq!(
            preview_invite("hello", 0).problem,
            Some(InviteProblem::Invalid)
        );
        let expired = preview_invite(&link(1_000), u64::MAX);
        assert_eq!(expired.problem, Some(InviteProblem::Expired));
    }
}
