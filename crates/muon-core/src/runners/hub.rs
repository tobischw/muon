//! The desktop's hub (docs/remote-runners.md §2): one link per runner, the
//! local one included. It merges their streams into the one local-seq
//! stream the UI folds, and routes each thread command to the thread's runner.
//! Hosts other people shared projects from are runners too (`sharing.rs`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result, anyhow, bail};
use futures::{FutureExt, StreamExt};
use serde_json::Value;

use super::avatars::Pictures;
use super::git_sync;
use super::http::Http;
use super::in_process::{FanOut, InProcess};
use super::link::Link;
use super::mirror::Mirror;
use super::registry::{self, RunnerEntry};
use super::shared::{Connector, DeviceConnector};
use super::sharing::Joining;
use super::transport::{LinkError, Transport};
use super::wire::{Command, Frame, Subject};
use crate::chamber::PublicKey;
use crate::engine::{Emitter, Engine, EventSink};
use crate::protocol::{
    AgentEvent, AgentInfo, Envelope, LOCAL_RUNNER, MergeOutcome, Project, RunnerId, RunnerKind,
    RunnerState, RunnerSummary, ScheduleCondition, Snapshot,
};
use crate::store::is_plain_id;

#[derive(Clone)]
pub struct Hub {
    pub(super) inner: Arc<HubInner>,
}

pub(super) struct HubInner {
    /// The local runner's engine, which also serves the desktop's
    /// engine-wide calls (settings, providers, extensions).
    pub local: Engine,
    /// Numbers what every runner sends and hands it to the UI.
    pub emitter: Emitter,
    pub links: RwLock<BTreeMap<RunnerId, Arc<Link>>>,
    /// Which runner owns each agent, permission request, question, schedule
    /// proposal and process the hub has seen.
    pub routes: Mutex<HashMap<String, RunnerId>>,
    /// `~/.muon/runners`: each remote runner's mirror.
    pub runners_dir: PathBuf,
    /// Opens sessions with shared hosts.
    pub connector: Arc<dyn Connector>,
    /// Invites redeemed and waiting to be let in, by the runner id they'll get.
    pub joining: Mutex<HashMap<RunnerId, Joining>>,
    /// Hosts this device is joining with an owner invite: its own runners.
    pub owner_joins: Mutex<HashSet<PublicKey>>,
    /// People's pictures fetched from shared hosts.
    pub pictures: Pictures,
}

impl Hub {
    /// Open the local runner on `root` (usually `~/.muon`) and connect to the
    /// remote ones in settings. Every runner's events reach `sink`. Must be
    /// called inside a Tokio runtime.
    pub fn open(
        root: PathBuf,
        bundled_extensions: PathBuf,
        sink: Arc<dyn EventSink>,
    ) -> Result<Self> {
        Self::open_with(root, bundled_extensions, sink, None)
    }

    /// Like [`Hub::open`], reaching shared hosts through `connector`; by
    /// default Chamber, with this install's device key.
    pub fn open_with(
        root: PathBuf,
        bundled_extensions: PathBuf,
        sink: Arc<dyn EventSink>,
        connector: Option<Arc<dyn Connector>>,
    ) -> Result<Self> {
        let fan_out = Arc::new(FanOut::default());
        let local = Engine::open(root.clone(), bundled_extensions, fan_out.clone())?;
        let connector =
            connector.unwrap_or_else(|| Arc::new(DeviceConnector::new(local.store().clone())));
        let inner = Arc::new(HubInner {
            emitter: Emitter::for_hub(sink),
            links: RwLock::default(),
            routes: Mutex::default(),
            runners_dir: root.join("runners"),
            local: local.clone(),
            connector,
            joining: Mutex::default(),
            owner_joins: Mutex::default(),
            pictures: Pictures::new(&root),
        });
        let transport = Arc::new(InProcess::new(local, fan_out));
        let link = Arc::new(Link::new(
            LOCAL_RUNNER.into(),
            "This computer".into(),
            String::new(),
            transport,
            None,
        ));
        inner.attach_local(link)?;
        for entry in registry::entries(inner.local.store()) {
            if let Err(e) = inner.attach_remote(&entry) {
                tracing::warn!("couldn't open runner {}: {e:#}", entry.name);
            }
        }
        Ok(Self { inner })
    }

    /// The local runner's engine, for the desktop's engine-wide calls.
    pub fn local(&self) -> &Engine {
        &self.inner.local
    }

    /// What the UI starts from: every runner's history, and the last seq it
    /// covers, with the project items of the hosts it's in.
    pub fn snapshot(&self) -> Snapshot {
        let mut snapshot = self.inner.emitter.snapshot_for_ui();
        snapshot.project_events = self.inner.project_items();
        snapshot
    }

    /// Run a thread command on the runner it's about. New threads go to
    /// the default target.
    pub async fn call(&self, command: Command) -> Result<Value> {
        self.call_on(None, command).await
    }

    /// Like [`Hub::call`], with new threads going to `target` when given.
    pub async fn call_on(&self, target: Option<&str>, command: Command) -> Result<Value> {
        let inner = &self.inner;
        let link = match command.subject() {
            // A shared project's threads start on its host, wherever new threads go.
            Subject::NewThread => match inner.shared_link_of(new_thread_project(&command)) {
                Some(link) => link,
                None => {
                    let target = match target {
                        Some(t) if !t.is_empty() => t.to_owned(),
                        _ => registry::default_target(inner.local.store()),
                    };
                    inner.link(&target)?
                }
            },
            Subject::Agent(id) | Subject::Pending(id) => inner.route(id),
            Subject::Everyone => return inner.call_everyone(command).await,
            Subject::Project(project) => inner
                .shared_link_of(project)
                .unwrap_or_else(|| inner.link(LOCAL_RUNNER).expect("the local runner")),
        };
        if link.transport.shares_disk() {
            return link.transport.call(command).await;
        }
        if link.is_shared() {
            return inner.call_shared(&link, command).await;
        }
        inner.call_remote(&link, command).await
    }

    pub fn runners(&self) -> Vec<RunnerSummary> {
        let default = registry::default_target(self.inner.local.store());
        let links = self.inner.links.read().expect("links lock");
        let mut list: Vec<RunnerSummary> = links.values().map(|l| l.summary(&default)).collect();
        list.sort_by_key(|r| !r.local);
        list
    }

    pub fn runner_status(&self, id: &str) -> Result<RunnerSummary> {
        let default = registry::default_target(self.inner.local.store());
        Ok(self.inner.link(id)?.summary(&default))
    }

    /// Pair with a runner (`muon-runner pair` printed the token). Fails if
    /// it can't be reached or refuses the token.
    pub async fn add_runner(&self, name: &str, url: &str, token: &str) -> Result<RunnerSummary> {
        let url = url.trim().trim_end_matches('/').to_owned();
        let token = token.trim();
        let name = match name.trim() {
            "" => url.clone(),
            name => name.to_owned(),
        };
        if token.is_empty() {
            bail!("Paste the token `muon-runner pair` printed");
        }
        let probe = Http::new(&url, token)?;
        probe.hello().await.map_err(|e| match e.downcast_ref() {
            Some(LinkError::Refused) => anyhow!("The runner refused this token"),
            _ => anyhow!("Couldn't reach {url}: {e:#}"),
        })?;
        let store = self.inner.local.store();
        let entry = RunnerEntry {
            id: new_runner_id(),
            name,
            url,
            kind: RunnerKind::Own,
            host_key: None,
        };
        registry::set_token(store, &entry.id, Some(token))?;
        let mut entries = registry::entries(store);
        entries.push(entry.clone());
        registry::save_entries(store, &entries)?;
        self.inner.attach_remote(&entry)?;
        self.runner_status(&entry.id)
    }

    /// Forget a runner: its threads leave this desktop (they keep running
    /// there), with its mirror and token. Branches already synced stay.
    pub async fn remove_runner(&self, id: &str) -> Result<()> {
        if id == LOCAL_RUNNER {
            bail!("This computer's runner can't be removed");
        }
        let link = self
            .inner
            .links
            .write()
            .expect("links lock")
            .remove(id)
            .ok_or_else(|| anyhow!("No runner {id}"))?;
        link.stop.cancel();
        let threads: Vec<_> = link.threads.lock().expect("threads lock").drain().collect();
        for thread in threads {
            self.inner.drop_thread(&thread);
        }
        if let Some(mirror) = &link.mirror {
            mirror.flush();
        }
        let dir = self.inner.runners_dir.join(id);
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            tracing::warn!("couldn't remove {}: {e}", dir.display());
        }
        let store = self.inner.local.store();
        let mut entries = registry::entries(store);
        entries.retain(|e| e.id != id);
        registry::save_entries(store, &entries)?;
        registry::set_token(store, id, None)?;
        if registry::default_target(store) == id {
            registry::set_default_target(store, LOCAL_RUNNER)?;
        }
        Ok(())
    }

    /// Where new threads run unless told otherwise.
    pub fn set_default_runner(&self, id: &str) -> Result<()> {
        self.inner.link(id)?;
        registry::set_default_target(self.inner.local.store(), id)
    }

    /// Stop the links, save the mirrors and shut the local runner down.
    pub fn shutdown(&self) {
        for link in self.inner.links.read().expect("links lock").values() {
            link.stop.cancel();
            if let Some(mirror) = &link.mirror {
                mirror.flush();
                mirror.save_cursor(link.cursor());
            }
        }
        self.inner.local.shutdown();
    }
}

impl HubInner {
    pub fn link(&self, id: &str) -> Result<Arc<Link>> {
        self.links
            .read()
            .expect("links lock")
            .get(id)
            .cloned()
            .ok_or_else(|| anyhow!("No runner {id}"))
    }

    /// The runner that owns `id`; the local one for what the hub hasn't seen,
    /// which then answers that it doesn't know it.
    pub(super) fn route(&self, id: &str) -> Arc<Link> {
        let runner = self.routes.lock().expect("routes lock").get(id).cloned();
        runner
            .and_then(|r| self.link(&r).ok())
            .unwrap_or_else(|| self.link(LOCAL_RUNNER).expect("the local runner"))
    }

    /// The shared host `project` is on, if it's on one.
    pub fn shared_link_of(&self, project: &str) -> Option<Arc<Link>> {
        self.links
            .read()
            .expect("links lock")
            .values()
            .find(|l| l.is_shared() && l.has_project(project))
            .cloned()
    }

    /// Ask every reachable runner and put the answers (lists) together.
    async fn call_everyone(&self, command: Command) -> Result<Value> {
        let links: Vec<Arc<Link>> = self
            .links
            .read()
            .expect("links lock")
            .values()
            .cloned()
            .collect();
        let mut all = Vec::new();
        for link in links {
            if link.state() != RunnerState::Connected {
                continue;
            }
            match link.transport.call(command.clone()).await {
                Ok(Value::Array(items)) => all.extend(items),
                Ok(_) => {}
                Err(e) if link.is_local() => return Err(e),
                Err(e) => tracing::warn!("{} didn't answer: {e:#}", link.name),
            }
        }
        Ok(Value::Array(all))
    }

    /// A command for a runner that doesn't share our disk: code goes along
    /// with new threads, and merges happen here, into the user's checkout,
    /// straight away: the remote agent can't see that checkout's branch to
    /// prepare a merge, so a remote thread's Merge stays mechanical.
    async fn call_remote(&self, link: &Arc<Link>, mut command: Command) -> Result<Value> {
        if link.state() != RunnerState::Connected {
            bail!("{} is unreachable", link.name);
        }
        match &mut command {
            Command::CreateThread {
                project_id, base, ..
            } => *base = Some(self.send_project(link, project_id).await?),
            Command::ScheduleThread {
                project_id,
                request,
                base,
            } => {
                self.check_same_runner(link, &request.trigger)?;
                *base = Some(self.send_project(link, project_id).await?);
            }
            Command::Merge { agent_id } | Command::MergeNow { agent_id } => {
                let head = self.merge_remote(link, agent_id).await?;
                return Ok(serde_json::to_value(MergeOutcome::Done { head })?);
            }
            _ => {}
        }
        link.transport.call(command).await
    }

    /// Schedules wait only for threads on their own runner (§9).
    fn check_same_runner(&self, link: &Link, trigger: &[ScheduleCondition]) -> Result<()> {
        for condition in trigger {
            if let ScheduleCondition::AfterThreads { thread_ids, .. } = condition {
                for id in thread_ids {
                    if self.route(id).id != link.id {
                        bail!(
                            "A thread on {} can only wait for threads on the same runner",
                            link.name
                        );
                    }
                }
            }
        }
        Ok(())
    }

    pub fn project(&self, id: &str) -> Result<Project> {
        self.local
            .projects()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow!("No project {id}"))
    }

    /// Send the project's HEAD to the runner; returns the commit to start from.
    async fn send_project(&self, link: &Link, project_id: &str) -> Result<String> {
        let project = self.project(project_id)?;
        let repo = Path::new(&project.path);
        if !crate::git::is_repo(repo).await {
            bail!("Threads on another machine need a git repository");
        }
        let mirror = link
            .mirror
            .as_ref()
            .context("a remote runner has a mirror")?;
        let sent = mirror.sent_bases().remove(project_id);
        let head = git_sync::push_head(
            link.transport.as_ref(),
            repo,
            &project.id,
            &project.name,
            sent.as_deref(),
        )
        .await
        .context("Couldn't send the project's code to the runner")?;
        mirror.save_sent_base(&project.id, &head);
        Ok(head)
    }

    /// Bring the thread's branch home, then merge it into the user's checkout.
    async fn merge_remote(&self, link: &Arc<Link>, agent_id: &str) -> Result<String> {
        let thread = self
            .emitter
            .root_of(agent_id)
            .ok_or_else(|| anyhow!("No agent {agent_id}"))?;
        let info = self.emitter.info_of(&thread).context("a mirrored thread")?;
        let branch = info
            .branch
            .ok_or_else(|| anyhow!("This thread isn't on its own branch"))?;
        let project = self.project(&info.project_id)?;
        let repo = Path::new(&project.path);
        git_sync::pull_thread(link.transport.as_ref(), repo, &thread, Some(&branch)).await?;
        // Without hooks: the branch was written on another machine, and it
        // can change hook scripts the repository keeps in its tree.
        crate::git::merge(repo, &branch, crate::git::Hooks::Off).await
    }

    /// Tell the UI a thread is gone (its runner was removed or deleted it
    /// while we were away).
    pub fn drop_thread(&self, thread: &str) {
        let envelope = Envelope {
            seq: 0,
            agent_id: thread.to_owned(),
            at: crate::protocol::now_ms(),
            by: None,
            loop_owner: None,
            event: AgentEvent::Deleted,
        };
        self.emitter.relay(&thread.to_owned(), envelope);
    }

    /// Replay the local runner's history now, so the first snapshot has
    /// it, then follow it live.
    fn attach_local(self: &Arc<Self>, link: Arc<Link>) -> Result<()> {
        self.links
            .write()
            .expect("links lock")
            .insert(link.id.clone(), link.clone());
        let mut stream = link
            .transport
            .subscribe(0)
            .now_or_never()
            .expect("the in-process stream is ready at once")?;
        while let Some(Some(frame)) = stream.next().now_or_never() {
            self.apply(&link, frame?);
        }
        let hub = Arc::downgrade(self);
        tokio::spawn(async move {
            while let Some(frame) = stream.next().await {
                let Some(hub) = hub.upgrade() else { break };
                match frame {
                    Ok(frame) => hub.apply(&link, frame),
                    Err(e) => tracing::error!("the local runner's stream failed: {e:#}"),
                }
            }
        });
        Ok(())
    }

    /// Show what was mirrored from a remote runner, then connect to it.
    pub(super) fn attach_remote(self: &Arc<Self>, entry: &RunnerEntry) -> Result<()> {
        // A Chamber host, someone else's or your own: it's known by its key.
        if entry.kind == RunnerKind::Shared || entry.host_key.is_some() {
            return self.attach_shared(entry);
        }
        let token = registry::token(self.local.store(), &entry.id).unwrap_or_default();
        let transport = Arc::new(Http::new(&entry.url, &token)?);
        let mirror = Mirror::open(self.runners_dir.join(&entry.id))?;
        let (recorded, cursor) = mirror.load();
        let link = Arc::new(Link::new(
            entry.id.clone(),
            entry.name.clone(),
            entry.url.clone(),
            transport,
            Some(mirror),
        ));
        for envelope in recorded {
            self.apply_recorded(&link, envelope);
        }
        link.cursor
            .store(cursor, std::sync::atomic::Ordering::SeqCst);
        self.links
            .write()
            .expect("links lock")
            .insert(link.id.clone(), link.clone());
        self.announce(&link);
        super::connection::start(Arc::downgrade(self), link);
        Ok(())
    }

    /// Tell the UI how a runner's link is doing.
    pub fn announce(&self, link: &Link) {
        let default = registry::default_target(self.local.store());
        self.emitter
            .engine_event(crate::protocol::EngineEvent::RunnerStatus {
                runner: link.summary(&default),
            });
    }

    /// Apply one frame of a runner's stream, in order.
    pub fn apply(self: &Arc<Self>, link: &Arc<Link>, frame: Frame) {
        match frame {
            Frame::Engine { event } if link.is_shared() => self.apply_host_news(link, event),
            // This Mac's Chamber host recording a project item, as it shares one.
            Frame::Engine {
                event: crate::protocol::EngineEvent::ProjectEvent { envelope, .. },
            } if link.is_local() => self.fold_project_item(link, envelope.seq, envelope, false),
            Frame::Engine { event } => {
                // A remote runner's other engine news is about its own settings.
                let wanted = link.is_local()
                    || matches!(event, crate::protocol::EngineEvent::ProcessOutput { .. });
                if wanted {
                    self.emitter.engine_event(event);
                }
            }
            Frame::Event { n, envelope } => {
                if n <= link.cursor() {
                    return;
                }
                if link.is_local() {
                    self.apply_local(envelope);
                } else {
                    self.apply_remote(link, n, envelope);
                }
                link.cursor.store(n, std::sync::atomic::Ordering::SeqCst);
            }
            Frame::Project { n, envelope } => self.apply_project_item(link, n, envelope),
        }
    }

    fn apply_local(&self, envelope: Envelope) {
        let thread = match &envelope.event {
            AgentEvent::Spawned { agent } => agent.root_id.clone(),
            _ => self
                .emitter
                .root_of(&envelope.agent_id)
                .unwrap_or_else(|| envelope.agent_id.clone()),
        };
        self.note_routes(LOCAL_RUNNER, &envelope);
        self.emitter.relay(&thread, envelope);
    }

    /// The thread a remote envelope belongs to, if it's one we mirror (or,
    /// for a new thread, one in a project this desktop has).
    fn mirrored_thread(&self, link: &Link, envelope: &mut Envelope) -> Option<String> {
        match &mut envelope.event {
            AgentEvent::Spawned { agent } => {
                if let Err(problem) = self.check_remote_agent(link, agent) {
                    tracing::error!(
                        "{} sent an agent with {problem} ({:?}); ignoring it",
                        link.name,
                        agent.id
                    );
                    return None;
                }
                // A shared host's threads are in the projects it shares,
                // never in this desktop's own.
                let known = match (agent.id == agent.root_id, link.is_shared()) {
                    (true, true) => link.has_project(&agent.project_id),
                    (true, false) => self.project(&agent.project_id).is_ok(),
                    (false, _) => link.mirrors(&agent.root_id),
                };
                if !known {
                    return None;
                }
                agent.runner = Some(link.id.clone());
                if agent.id == agent.root_id {
                    link.threads
                        .lock()
                        .expect("threads lock")
                        .insert(agent.id.clone());
                }
                Some(agent.root_id.clone())
            }
            _ => self
                .emitter
                .root_of(&envelope.agent_id)
                .filter(|root| link.mirrors(root)),
        }
    }

    /// Whether a remote runner's new agent can be shown. Its ids become
    /// folder and ref names here, so they must have the engine's own shape;
    /// they must not be an agent of this machine or another runner, whose
    /// thread a later `deleted` would then remove; and, for a runner of your
    /// own, its branch must be a `muon/` one no other thread has, since pulls
    /// and deletes write it. A shared host's code is never fetched here, so
    /// its threads may be on any branch, like `main` for a new project's first.
    fn check_remote_agent(&self, link: &Link, agent: &AgentInfo) -> Result<(), &'static str> {
        let ids = [
            Some(&agent.id),
            Some(&agent.root_id),
            agent.parent_id.as_ref(),
        ];
        if !ids.into_iter().flatten().all(|id| is_plain_id(id)) {
            return Err("an id Muon doesn't make");
        }
        let owner = self
            .routes
            .lock()
            .expect("routes lock")
            .get(&agent.id)
            .cloned();
        if self.emitter.info_of(&agent.id).is_some() && owner.as_deref() != Some(&link.id) {
            return Err("the id of an agent it doesn't run");
        }
        if let Some(branch) = &agent.branch
            && !link.is_shared()
        {
            let taken = self.emitter.read(|events| {
                events.iter().any(|e| match &e.event {
                    AgentEvent::Spawned { agent: other } => {
                        other.branch.as_ref() == Some(branch) && other.root_id != agent.root_id
                    }
                    _ => false,
                })
            });
            if !branch.starts_with("muon/") || taken {
                return Err("a branch it can't have");
            }
        }
        Ok(())
    }

    fn apply_remote(self: &Arc<Self>, link: &Arc<Link>, n: u64, mut envelope: Envelope) {
        let Some(thread) = self.mirrored_thread(link, &mut envelope) else {
            return;
        };
        self.note_routes(&link.id, &envelope);
        if link.is_shared() {
            // Pins are each person's: the window keeps its own for a shared
            // host's threads (src/store/personal-pins.ts), never the host's.
            if matches!(envelope.event, AgentEvent::Pinned { .. }) {
                return;
            }
            self.apply_shared_event(link, &thread, &envelope);
            self.emitter.relay(&thread, envelope);
            return;
        }
        let mirror = link.mirror.as_ref().expect("a remote runner has a mirror");
        match &envelope.event {
            AgentEvent::Deleted => {
                mirror.forget(&thread, n);
                self.forget_remote_thread(link, &thread);
            }
            AgentEvent::Checkpoint { .. } if envelope.agent_id == thread => {
                mirror.record(&thread, n, &envelope);
                super::connection::pull_soon(self, link, thread.clone());
            }
            _ => mirror.record(&thread, n, &envelope),
        }
        self.emitter.relay(&thread, envelope);
    }

    /// The thread is gone from its runner: drop its synced branch and
    /// checkpoints too, as deleting a local thread does.
    fn forget_remote_thread(&self, link: &Link, thread: &str) {
        link.threads.lock().expect("threads lock").remove(thread);
        let Some(info) = self.emitter.info_of(thread) else {
            return;
        };
        let Ok(project) = self.project(&info.project_id) else {
            return;
        };
        let thread = thread.to_owned();
        tokio::spawn(async move {
            let repo = PathBuf::from(&project.path);
            if crate::git::is_repo(&repo).await {
                git_sync::forget_thread(&repo, &thread, info.branch.as_deref()).await;
            }
        });
    }

    /// An envelope from a remote runner's mirror, at launch.
    fn apply_recorded(&self, link: &Link, mut envelope: Envelope) {
        let Some(thread) = self.mirrored_thread(link, &mut envelope) else {
            return;
        };
        self.note_routes(&link.id, &envelope);
        self.emitter.relay(&thread, envelope);
    }

    /// Remember which runner owns what this envelope introduces.
    pub(super) fn note_routes(&self, runner: &str, envelope: &Envelope) {
        let id = match &envelope.event {
            AgentEvent::Spawned { agent } => &agent.id,
            AgentEvent::PermissionRequested { request } => &request.id,
            AgentEvent::QuestionAsked { request } => &request.id,
            AgentEvent::ScheduleProposed { proposal } => &proposal.id,
            AgentEvent::McpServerProposed { proposal } => &proposal.id,
            AgentEvent::ProcessUpdated { process } => &process.id,
            _ => return,
        };
        self.note_route(runner, id);
    }

    /// Route `id` to `runner`: the local runner's ids are the default, so
    /// only remote ones are kept, and a runner may only route what it
    /// introduced, never claim another's.
    pub(super) fn note_route(&self, runner: &str, id: &String) {
        if runner == LOCAL_RUNNER {
            return;
        }
        let mut routes = self.routes.lock().expect("routes lock");
        let claimed = routes.get(id).is_some_and(|owner| owner != runner);
        if !is_plain_id(id) || claimed {
            tracing::error!("runner {runner} sent an id it can't have ({id:?}); ignoring it");
            return;
        }
        routes.insert(id.clone(), runner.to_owned());
    }
}

/// The project a new thread or schedule is for.
fn new_thread_project(command: &Command) -> &str {
    match command {
        Command::CreateThread { project_id, .. } | Command::ScheduleThread { project_id, .. } => {
            project_id
        }
        _ => "",
    }
}

pub(super) fn new_runner_id() -> RunnerId {
    format!("r_{}", &uuid::Uuid::new_v4().simple().to_string()[..8])
}
