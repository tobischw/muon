//! What Muon's macOS Dock icon shows: the right-click menu and the badge.
//!
//! The desktop shell folds every event into a [`DockState`] and renders
//! [`DockState::menu`] natively when macOS asks for the menu. Which items
//! appear, in what order and with what labels is decided here, so the shell
//! only draws them.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::protocol::{
    AgentEvent, AgentId, AgentStatus, DeviceId, EngineEvent, Envelope, Millis, Project, ProjectId,
};

/// The setting that turns the badge (the number of threads waiting on you) on or off.
pub use crate::preferences::keys::DOCK_BADGE as BADGE_SETTING;

const WAITING_LIMIT: usize = 5;
const RUNNING_LIMIT: usize = 3;
const PROJECT_LIMIT: usize = 5;
/// Longer thread titles are cut, since one long title widens the whole menu.
const TITLE_CHARS: usize = 48;
/// Prefixes the menu item ids, so the shell can tell Dock items from its other menus'.
const ID_PREFIX: &str = "dock:";

/// What a Dock menu item asks the app to do. Sent to the UI as is, so its
/// JSON shape must match `DockCommand` in src/features/dock/dock-commands.ts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DockAction {
    NewThread,
    NewProject,
    OpenThread { thread_id: AgentId },
    OpenProject { project_id: ProjectId },
    Settings,
}

impl DockAction {
    /// The menu item id that stands for this action.
    pub fn id(&self) -> String {
        let rest = match self {
            Self::NewThread => "newThread".to_owned(),
            Self::NewProject => "newProject".to_owned(),
            Self::OpenThread { thread_id } => format!("thread:{thread_id}"),
            Self::OpenProject { project_id } => format!("project:{project_id}"),
            Self::Settings => "settings".to_owned(),
        };
        format!("{ID_PREFIX}{rest}")
    }

    /// The action a menu item id stands for; `None` for ids of other menus.
    pub fn from_id(id: &str) -> Option<Self> {
        let rest = id.strip_prefix(ID_PREFIX)?;
        match rest {
            "newThread" => Some(Self::NewThread),
            "newProject" => Some(Self::NewProject),
            "settings" => Some(Self::Settings),
            _ => {
                if let Some(thread_id) = rest.strip_prefix("thread:") {
                    Some(Self::OpenThread {
                        thread_id: thread_id.to_owned(),
                    })
                } else {
                    let project_id = rest.strip_prefix("project:")?;
                    Some(Self::OpenProject {
                        project_id: project_id.to_owned(),
                    })
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockItem {
    Action {
        action: DockAction,
        label: String,
    },
    /// Text that can't be clicked: a section's heading, or how many more there are.
    Note(String),
    Separator,
}

/// The threads, their agents' statuses, when each project was last active
/// and who waits to be let in, folded from the event streams.
#[derive(Debug, Default)]
pub struct DockState {
    agents: HashMap<AgentId, AgentEntry>,
    threads: HashMap<AgentId, ThreadEntry>,
    /// When anything last happened in each project, for "Recent projects".
    project_activity: HashMap<ProjectId, Millis>,
    /// People waiting to be let in to a shared project, by device, with
    /// when each request lapses.
    join_requests: HashMap<DeviceId, Millis>,
    /// The waiting threads that wait on this person, as the window works
    /// them out from their role in each shared project and whom each
    /// question is for (src/features/agents/for-you.ts). Until it says,
    /// every waiting thread does.
    yours: Option<HashSet<AgentId>>,
}

#[derive(Debug)]
struct AgentEntry {
    thread: AgentId,
    status: AgentStatus,
    /// When `status` was set.
    since: Millis,
}

#[derive(Debug)]
struct ThreadEntry {
    title: String,
    project_id: ProjectId,
}

/// A thread as one of the menu's sections lists it.
struct Listed<'a> {
    id: &'a AgentId,
    thread: &'a ThreadEntry,
    since: Millis,
}

impl DockState {
    /// Fold in one event. Returns whether the number of threads waiting on
    /// you may have changed, which is what the badge shows.
    pub fn apply(&mut self, envelope: &Envelope) -> bool {
        let at = envelope.at;
        let agent_id = &envelope.agent_id;
        match &envelope.event {
            AgentEvent::Spawned { agent } => {
                if agent.root_id == agent.id {
                    self.threads.insert(
                        agent.id.clone(),
                        ThreadEntry {
                            title: agent.title.clone(),
                            project_id: agent.project_id.clone(),
                        },
                    );
                }
                self.agents.insert(
                    agent.id.clone(),
                    AgentEntry {
                        thread: agent.root_id.clone(),
                        status: AgentStatus::Idle,
                        since: at,
                    },
                );
            }
            AgentEvent::Status { status, .. } => {
                if let Some(agent) = self.agents.get_mut(agent_id) {
                    agent.status = *status;
                    agent.since = at;
                }
            }
            AgentEvent::Retitled { title, .. } => {
                if let Some(thread) = self.threads.get_mut(agent_id) {
                    thread.title.clone_from(title);
                }
            }
            AgentEvent::Deleted => {
                self.threads.remove(agent_id);
                self.agents.retain(|_, agent| &agent.thread != agent_id);
            }
            _ => {}
        }
        if let Some(thread) = self
            .agents
            .get(agent_id)
            .and_then(|agent| self.threads.get(&agent.thread))
        {
            let last = self
                .project_activity
                .entry(thread.project_id.clone())
                .or_default();
            *last = (*last).max(at);
        }
        matches!(
            envelope.event,
            AgentEvent::Spawned { .. } | AgentEvent::Status { .. } | AgentEvent::Deleted
        )
    }

    /// Fold in engine news: someone waiting to be let in, or no longer.
    /// Returns whether the badge may have changed.
    pub fn apply_engine(&mut self, event: &EngineEvent) -> bool {
        match event {
            EngineEvent::Waiting {
                device, expires, ..
            } => {
                self.join_requests.insert(device.clone(), *expires);
                true
            }
            EngineEvent::WaitingEnded { device, .. } => self.join_requests.remove(device).is_some(),
            _ => false,
        }
    }

    /// Which of the waiting threads wait on you, as the window says.
    /// Returns whether that changed the badge's threads.
    pub fn set_waiting_on_you(&mut self, threads: HashSet<AgentId>) -> bool {
        let changed = self.yours.as_ref() != Some(&threads);
        self.yours = Some(threads);
        changed
    }

    /// How many threads wait on you: one of their agents is blocked on a
    /// permission prompt or a question you may answer.
    pub fn waiting_count(&self) -> usize {
        self.waiting().len()
    }

    /// What the badge counts at `now`: threads waiting on you and people
    /// waiting to be let in.
    pub fn badge_count(&self, now: Millis) -> usize {
        let requests = self
            .join_requests
            .values()
            .filter(|&&expires| expires > now);
        self.waiting_count() + requests.count()
    }

    /// When the next join request lapses after `now`, so the badge drops it then.
    pub fn next_lapse(&self, now: Millis) -> Option<Millis> {
        self.join_requests
            .values()
            .copied()
            .filter(|&expires| expires > now)
            .min()
    }

    /// The Dock menu's items, top to bottom. macOS appends its own items
    /// (Options, Show All Windows, Hide, Quit) below them.
    pub fn menu(&self, projects: &[Project]) -> Vec<DockItem> {
        let project_name = |id: &ProjectId| {
            projects
                .iter()
                .find(|p| &p.id == id)
                .map(|p| p.name.as_str())
        };
        let thread_item = |listed: &Listed| DockItem::Action {
            action: DockAction::OpenThread {
                thread_id: listed.id.clone(),
            },
            label: thread_label(listed.thread, project_name(&listed.thread.project_id)),
        };

        let mut threads = Vec::new();
        let waiting = self.waiting();
        if !waiting.is_empty() {
            threads.push(DockItem::Note("Waiting on you".into()));
            threads.extend(waiting.iter().take(WAITING_LIMIT).map(thread_item));
        }
        let running = self.running();
        if !running.is_empty() {
            threads.push(DockItem::Note("Running".into()));
            threads.extend(running.iter().take(RUNNING_LIMIT).map(thread_item));
            if running.len() > RUNNING_LIMIT {
                let more = running.len() - RUNNING_LIMIT;
                threads.push(DockItem::Note(format!("{more} more")));
            }
        }

        let recent: Vec<DockItem> = self
            .recent_projects(projects)
            .into_iter()
            .map(|project| DockItem::Action {
                action: DockAction::OpenProject {
                    project_id: project.id.clone(),
                },
                label: project.name.clone(),
            })
            .collect();
        let recent = if recent.is_empty() {
            recent
        } else {
            [vec![DockItem::Note("Recent projects".into())], recent].concat()
        };

        let groups = [
            vec![
                action(DockAction::NewThread, "New Thread"),
                action(DockAction::NewProject, "New Project…"),
            ],
            threads,
            recent,
            vec![action(DockAction::Settings, "Settings…")],
        ];
        let mut items = Vec::new();
        for group in groups.into_iter().filter(|g| !g.is_empty()) {
            if !items.is_empty() {
                items.push(DockItem::Separator);
            }
            items.extend(group);
        }
        items
    }

    /// Threads with an agent whose status passes `test`, the latest change first.
    fn listed(&self, test: impl Fn(AgentStatus) -> bool) -> Vec<Listed<'_>> {
        let mut since: HashMap<&AgentId, Millis> = HashMap::new();
        for agent in self.agents.values().filter(|a| test(a.status)) {
            let latest = since.entry(&agent.thread).or_default();
            *latest = (*latest).max(agent.since);
        }
        let mut listed: Vec<Listed> = since
            .into_iter()
            .filter_map(|(id, since)| {
                let thread = self.threads.get(id)?;
                Some(Listed { id, thread, since })
            })
            .collect();
        listed.sort_by(|a, b| b.since.cmp(&a.since).then_with(|| a.id.cmp(b.id)));
        listed
    }

    fn waiting(&self) -> Vec<Listed<'_>> {
        let mut waiting = self.listed(|status| status == AgentStatus::Waiting);
        if let Some(yours) = &self.yours {
            waiting.retain(|l| yours.contains(l.id));
        }
        waiting
    }

    /// Threads with an agent at work that aren't waiting on you.
    fn running(&self) -> Vec<Listed<'_>> {
        let waiting: HashSet<&AgentId> = self.waiting().into_iter().map(|l| l.id).collect();
        let mut running =
            self.listed(|status| matches!(status, AgentStatus::Thinking | AgentStatus::Working));
        running.retain(|l| !waiting.contains(l.id));
        running
    }

    /// Projects with the latest activity first, then those without any, newest added first.
    fn recent_projects<'p>(&self, projects: &'p [Project]) -> Vec<&'p Project> {
        let mut recent: Vec<(usize, &Project)> = projects.iter().enumerate().collect();
        recent.sort_by_key(|(added, project)| {
            let active = self.project_activity.get(&project.id).copied();
            std::cmp::Reverse((active, *added))
        });
        recent
            .into_iter()
            .map(|(_, project)| project)
            .take(PROJECT_LIMIT)
            .collect()
    }
}

fn action(action: DockAction, label: &str) -> DockItem {
    DockItem::Action {
        action,
        label: label.into(),
    }
}

/// "Title — Project", with a long title cut short.
fn thread_label(thread: &ThreadEntry, project: Option<&str>) -> String {
    let title = thread.title.trim();
    let title = if title.is_empty() {
        "Untitled".to_owned()
    } else if title.chars().count() > TITLE_CHARS {
        let cut: String = title.chars().take(TITLE_CHARS - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        title.to_owned()
    };
    match project {
        Some(project) => format!("{title} — {project}"),
        None => title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AgentInfo, AgentKind, AgentOptions, Effort, PermissionMode};

    fn project(id: &str, name: &str) -> Project {
        Project {
            id: id.into(),
            name: name.into(),
            path: format!("/code/{name}"),
            is_git: true,
            default_model: None,
        }
    }

    fn envelope(agent: &str, at: Millis, event: AgentEvent) -> Envelope {
        Envelope {
            seq: at,
            agent_id: agent.into(),
            at,
            by: None,
            loop_owner: None,
            event,
        }
    }

    fn spawn(id: &str, root: &str, project: &str, title: &str, at: Millis) -> Envelope {
        let agent = AgentInfo {
            id: id.into(),
            parent_id: (id != root).then(|| root.into()),
            root_id: root.into(),
            project_id: project.into(),
            kind: if id == root {
                AgentKind::Thread
            } else {
                AgentKind::Subagent
            },
            title: title.into(),
            color: 0,
            options: AgentOptions {
                model: "test:model".into(),
                effort: Effort::Medium,
                mode: PermissionMode::Ask,
            },
            cwd: "/code".into(),
            branch: None,
            forked_from: None,
            created_at: at,
            updates_context: false,
            runner: None,
            started_by: None,
        };
        envelope(id, at, AgentEvent::Spawned { agent })
    }

    fn status(agent: &str, status: AgentStatus, at: Millis) -> Envelope {
        envelope(
            agent,
            at,
            AgentEvent::Status {
                status,
                activity: None,
            },
        )
    }

    fn fold(events: &[Envelope]) -> DockState {
        let mut state = DockState::default();
        for e in events {
            state.apply(e);
        }
        state
    }

    fn labels(items: &[DockItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                DockItem::Action { label, .. } => label.clone(),
                DockItem::Note(text) => format!("({text})"),
                DockItem::Separator => "---".into(),
            })
            .collect()
    }

    fn waiting(device: &str, expires: Millis) -> EngineEvent {
        EngineEvent::Waiting {
            runner: "local".into(),
            project_id: "p1".into(),
            device: device.into(),
            label: "Mom".into(),
            role: crate::protocol::Role::Collaborator,
            code: "482 913".into(),
            expires,
            member: None,
            yours: false,
        }
    }

    #[test]
    fn the_badge_counts_people_waiting_to_join_until_they_are_let_in_or_lapse() {
        let mut state = fold(&[
            spawn("t1", "t1", "p1", "Fix the login", 1),
            status("t1", AgentStatus::Waiting, 2),
        ]);
        assert!(state.apply_engine(&waiting("d1", 100)));
        assert!(state.apply_engine(&waiting("d2", 50)));
        // Asking again replaces the request.
        assert!(state.apply_engine(&waiting("d1", 120)));
        assert_eq!(state.badge_count(10), 3);
        assert_eq!(state.next_lapse(10), Some(50));
        assert_eq!(state.badge_count(60), 2);
        assert_eq!(state.next_lapse(60), Some(120));

        let ended = EngineEvent::WaitingEnded {
            runner: "local".into(),
            project_id: "p1".into(),
            device: "d1".into(),
        };
        assert!(state.apply_engine(&ended));
        assert!(!state.apply_engine(&ended));
        assert_eq!(state.badge_count(60), 1);
        assert_eq!(state.next_lapse(60), None);
    }

    #[test]
    fn with_nothing_going_on_it_offers_new_work_and_settings() {
        let menu = DockState::default().menu(&[]);
        assert_eq!(
            labels(&menu),
            ["New Thread", "New Project…", "---", "Settings…"]
        );
    }

    #[test]
    fn lists_waiting_then_running_threads_then_recent_projects() {
        let projects = [project("p1", "muon"), project("p2", "site")];
        let state = fold(&[
            spawn("t1", "t1", "p1", "Fix the login", 1),
            spawn("t2", "t2", "p2", "Write the docs", 2),
            spawn("t3", "t3", "p1", "Idle thread", 3),
            status("t1", AgentStatus::Waiting, 4),
            status("t2", AgentStatus::Working, 5),
        ]);
        assert_eq!(
            labels(&state.menu(&projects)),
            [
                "New Thread",
                "New Project…",
                "---",
                "(Waiting on you)",
                "Fix the login — muon",
                "(Running)",
                "Write the docs — site",
                "---",
                "(Recent projects)",
                "site",
                "muon",
                "---",
                "Settings…",
            ]
        );
        assert_eq!(state.waiting_count(), 1);
    }

    #[test]
    fn a_thread_waits_when_one_of_its_subagents_does() {
        let state = fold(&[
            spawn("t1", "t1", "p1", "Refactor", 1),
            spawn("s1", "t1", "p1", "Explore", 2),
            status("t1", AgentStatus::Working, 3),
            status("s1", AgentStatus::Waiting, 4),
        ]);
        let menu = state.menu(&[project("p1", "muon")]);
        assert!(menu.contains(&DockItem::Action {
            action: DockAction::OpenThread {
                thread_id: "t1".into()
            },
            label: "Refactor — muon".into(),
        }));
        assert!(!labels(&menu).contains(&"(Running)".to_owned()));
        assert_eq!(state.waiting_count(), 1);
    }

    #[test]
    fn once_the_window_says_whom_threads_wait_on_only_yours_count() {
        let mut state = fold(&[
            spawn("t1", "t1", "p1", "Fix the login", 1),
            spawn("t2", "t2", "p1", "Ana's question", 2),
            status("t1", AgentStatus::Waiting, 3),
            status("t2", AgentStatus::Waiting, 4),
        ]);
        assert_eq!(state.waiting_count(), 2);
        assert!(state.set_waiting_on_you(HashSet::from(["t1".to_owned()])));
        assert!(!state.set_waiting_on_you(HashSet::from(["t1".to_owned()])));
        assert_eq!(state.waiting_count(), 1);
        let menu = labels(&state.menu(&[project("p1", "muon")]));
        assert!(menu.contains(&"Fix the login — muon".to_owned()));
        assert!(!menu.contains(&"Ana's question — muon".to_owned()));
    }

    #[test]
    fn caps_each_section_newest_first() {
        let mut events = Vec::new();
        for i in 0..7 {
            let id = format!("w{i}");
            events.push(spawn(&id, &id, "p1", &format!("Wait {i}"), i));
            events.push(status(&id, AgentStatus::Waiting, 100 + i));
        }
        for i in 0..5 {
            let id = format!("r{i}");
            events.push(spawn(&id, &id, "p1", &format!("Run {i}"), i));
            events.push(status(&id, AgentStatus::Thinking, 200 + i));
        }
        let projects: Vec<Project> = (0..7)
            .map(|i| project(&format!("x{i}"), &format!("proj{i}")))
            .collect();
        let state = fold(&events);
        let labels = labels(&state.menu(&projects));
        let waiting: Vec<_> = labels.iter().filter(|l| l.starts_with("Wait")).collect();
        assert_eq!(waiting.len(), WAITING_LIMIT);
        assert_eq!(waiting[0], "Wait 6");
        let running: Vec<_> = labels.iter().filter(|l| l.starts_with("Run")).collect();
        assert_eq!(running, ["Run 4", "Run 3", "Run 2"]);
        assert!(labels.contains(&"(2 more)".to_owned()));
        let recent: Vec<_> = labels.iter().filter(|l| l.starts_with("proj")).collect();
        // None has activity, so the newest added come first.
        assert_eq!(recent, ["proj6", "proj5", "proj4", "proj3", "proj2"]);
        assert_eq!(state.waiting_count(), 7);
    }

    #[test]
    fn follows_renames_answers_and_deletions() {
        let mut state = fold(&[
            spawn("t1", "t1", "p1", "New thread", 1),
            status("t1", AgentStatus::Waiting, 2),
        ]);
        let renamed = envelope(
            "t1",
            3,
            AgentEvent::Retitled {
                title: "Add dark mode".into(),
                automatic: true,
            },
        );
        assert!(
            !state.apply(&renamed),
            "a new title doesn't change the badge"
        );
        let projects = [project("p1", "muon")];
        assert!(labels(&state.menu(&projects)).contains(&"Add dark mode — muon".to_owned()));

        assert!(state.apply(&status("t1", AgentStatus::Working, 4)));
        assert_eq!(state.waiting_count(), 0);

        assert!(state.apply(&envelope("t1", 5, AgentEvent::Deleted)));
        assert_eq!(
            labels(&state.menu(&projects)),
            [
                "New Thread",
                "New Project…",
                "---",
                "(Recent projects)",
                "muon",
                "---",
                "Settings…",
            ]
        );
    }

    #[test]
    fn cuts_long_titles_and_names_untitled_threads() {
        let long = "a".repeat(80);
        let state = fold(&[
            spawn("t1", "t1", "gone", &long, 1),
            spawn("t2", "t2", "gone", "  ", 2),
            status("t1", AgentStatus::Waiting, 3),
            status("t2", AgentStatus::Waiting, 4),
        ]);
        let labels = labels(&state.menu(&[]));
        assert!(labels.contains(&"Untitled".to_owned()));
        let cut = format!("{}…", "a".repeat(TITLE_CHARS - 1));
        assert!(labels.contains(&cut), "{labels:?}");
    }

    #[test]
    fn action_ids_round_trip_and_ignore_other_menus() {
        let actions = [
            DockAction::NewThread,
            DockAction::NewProject,
            DockAction::OpenThread {
                thread_id: "t_1".into(),
            },
            DockAction::OpenProject {
                project_id: "p_1".into(),
            },
            DockAction::Settings,
        ];
        for action in actions {
            assert_eq!(DockAction::from_id(&action.id()), Some(action));
        }
        assert_eq!(DockAction::from_id("settings"), None);
        assert_eq!(DockAction::from_id("dock:unknown"), None);
    }

    #[test]
    fn actions_reach_the_ui_as_tagged_json() {
        let json = serde_json::to_value(DockAction::OpenThread {
            thread_id: "t1".into(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "openThread", "threadId": "t1"})
        );
    }
}
