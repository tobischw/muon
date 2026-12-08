//! What the engine does differently in shared projects
//! (docs/multiplayer/plan.md §3, WP3): who did what, fenced messages, notes
//! about who's here, the permission floor and `host`-mode budgets.
//!
//! A project with one member (its owner) behaves exactly as an unshared
//! one: messages go in plain and prompts don't change.

mod authorship;
mod budget;
mod fence;
mod floor;
mod roster;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

pub(crate) use self::authorship::{addressees, as_author, mentions, with_addressees};
pub(crate) use self::fence::{MemberRef, answered_by};
pub(crate) use self::floor::{is_network_tool, reads_secret_file};
use super::Inner;
use super::agent::Agent;
use super::emitter::ACTOR;
use crate::chamber::{Roster, RosterChange};
use crate::protocol::{
    AgentEvent, AgentId, AgentKind, AgentStatus, MemberId, ProjectId, ProjectPolicy, Role,
    TurnMode, Usage,
};

/// How often a turn waiting for budget looks again, for a day turning over.
const BUDGET_RECHECK: Duration = Duration::from_secs(60);

/// The engine's shared projects and the people in their turns.
#[derive(Default)]
pub(crate) struct Shared {
    projects: Mutex<HashMap<ProjectId, SharedProject>>,
    /// Who answered each permission request or question, until the agent
    /// that asked records the answer.
    answers: Mutex<HashMap<String, MemberId>>,
    /// The people in each thread's current turn.
    turns: Mutex<HashMap<AgentId, TurnPeople>>,
    /// Pending permission requests of shared projects: whose turn asked.
    asked: Mutex<HashMap<String, (ProjectId, TurnPeople)>>,
    spend: budget::Spend,
    /// Wakes turns waiting for budget when a policy changes.
    policy_changed: Notify,
}

/// A shared project: who's in it, and its policy.
#[derive(Debug, Clone)]
pub(crate) struct SharedProject {
    pub roster: Roster,
    pub policy: ProjectPolicy,
}

impl SharedProject {
    /// More people than the owner: messages are fenced, agents told who's here.
    pub fn has_people(&self) -> bool {
        self.roster.members.len() > 1
    }

    pub fn member<'a>(&'a self, id: &'a str) -> MemberRef<'a> {
        match self.roster.members.iter().find(|m| m.id == id) {
            Some(member) => MemberRef::Known(member),
            None => MemberRef::Unknown(id),
        }
    }

    fn role(&self, id: &str) -> Option<Role> {
        if id == self.roster.owner {
            return Some(Role::Owner);
        }
        self.roster
            .members
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.role)
    }
}

/// Whose a turn is: the author of the message that started it, and whose
/// Muon calls the model for it (absent: this host's own loop).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TurnPeople {
    pub author: Option<MemberId>,
    pub loop_owner: Option<MemberId>,
}

impl Inner {
    /// [`Engine::share_project`](super::Engine::share_project).
    pub(super) fn share_project(
        &self,
        project: &str,
        roster: Roster,
        policy: ProjectPolicy,
    ) -> Result<()> {
        self.project(project)?;
        if !roster.members.iter().any(|m| m.id == roster.owner) {
            bail!("The owner must be a member of the project they share");
        }
        let shared = SharedProject { roster, policy };
        let mut projects = self.shared.projects.lock().expect("shared lock");
        projects.insert(project.to_owned(), shared);
        drop(projects);
        self.shared.policy_changed.notify_waiters();
        Ok(())
    }

    /// [`Engine::update_roster`](super::Engine::update_roster): agents in the
    /// project hear of it at their next step. A removed member's queued
    /// messages are withdrawn and turns running on their messages stop.
    pub(super) fn update_roster(&self, project: &str, change: RosterChange) -> Result<()> {
        let note = {
            let mut projects = self.shared.projects.lock().expect("shared lock");
            let shared = projects
                .get_mut(project)
                .ok_or_else(|| anyhow!("{project} isn't shared"))?;
            let note = roster::change_note(&shared.roster, &change);
            roster::apply(&mut shared.roster, &change);
            note
        };
        for thread in self.threads_of(project) {
            self.leave_note(&thread.info.id, note.clone());
            if let RosterChange::Removed(member) = &change {
                self.drop_work_of(&thread, member);
            }
        }
        Ok(())
    }

    /// `project` isn't shared any more: its turns run as a single person's again.
    pub(crate) fn unshare_project(&self, project: &str) {
        let mut projects = self.shared.projects.lock().expect("shared lock");
        projects.remove(project);
        drop(projects);
        self.shared.policy_changed.notify_waiters();
    }

    /// Whether an agent of a shared project is thinking or running a tool.
    pub(crate) fn shared_agents_running(&self) -> bool {
        let shared: Vec<ProjectId> = {
            let projects = self.shared.projects.lock().expect("shared lock");
            projects.keys().cloned().collect()
        };
        let agents = self.agents.lock().expect("agents lock");
        agents.values().any(|agent| {
            shared.contains(&agent.info.project_id)
                && matches!(agent.status(), AgentStatus::Thinking | AgentStatus::Working)
        })
    }

    pub(crate) fn shared_project(&self, project: &str) -> Option<SharedProject> {
        let projects = self.shared.projects.lock().expect("shared lock");
        projects.get(project).cloned()
    }

    /// The shared project, when it has more people than its owner.
    pub(crate) fn project_with_people(&self, project: &str) -> Option<SharedProject> {
        self.shared_project(project)
            .filter(SharedProject::has_people)
    }

    /// Who's acting right now in `project`: the member a command runs for,
    /// or in a shared project the owner, for this machine's own user.
    pub(crate) fn author(&self, project: &str) -> Option<MemberId> {
        let actor = ACTOR.try_with(Clone::clone).ok();
        actor.or_else(|| self.shared_project(project).map(|p| p.roster.owner))
    }

    /// The members `text` mentions, in a shared project.
    pub(crate) fn mentions(&self, project: &str, text: &str) -> Vec<MemberId> {
        self.shared_project(project)
            .map(|p| mentions(text, &p.roster))
            .unwrap_or_default()
    }

    /// `text` from `by` as the model sees it: fenced when the project has
    /// more people than its owner, else `None` (plain, as today).
    pub(crate) fn fenced(
        &self,
        project: &str,
        by: Option<&MemberId>,
        text: &str,
    ) -> Option<String> {
        let shared = self.project_with_people(project)?;
        let by = by?;
        Some(fence::fence(&shared.member(by), text))
    }

    /// The note telling `agent` who's here, if its project has people and
    /// its history doesn't have one yet.
    pub(crate) fn roster_intro(
        &self,
        agent: &Agent,
        messages: &[serde_json::Value],
    ) -> Option<String> {
        if agent.info.kind == AgentKind::Context {
            return None;
        }
        let shared = self.project_with_people(&agent.info.project_id)?;
        let told = messages.iter().any(|m| {
            m["content"].as_array().is_some_and(|blocks| {
                blocks.iter().any(|b| {
                    b["text"]
                        .as_str()
                        .is_some_and(|t| t.starts_with(roster::INTRO_START))
                })
            })
        });
        if told {
            return None;
        }
        let started_by = self.emitter.info_of(&agent.info.root_id)?.started_by;
        Some(roster::intro(&shared.roster, started_by.as_ref()))
    }

    // ---- Turns --------------------------------------------------------------

    /// A turn of `thread` starts, on `author`'s message.
    pub(crate) fn begin_turn(&self, thread: &str, author: Option<MemberId>) {
        let people = TurnPeople {
            author,
            loop_owner: None,
        };
        let mut turns = self.shared.turns.lock().expect("turns lock");
        turns.insert(thread.to_owned(), people);
    }

    /// `member`'s Muon calls the model for `thread`'s current turn.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn set_loop_owner(&self, thread: &str, member: &MemberId) {
        let mut turns = self.shared.turns.lock().expect("turns lock");
        turns.entry(thread.to_owned()).or_default().loop_owner = Some(member.clone());
    }

    /// The people in the current turn of `agent`'s thread.
    pub(crate) fn turn_people(&self, agent: &Agent) -> TurnPeople {
        let turns = self.shared.turns.lock().expect("turns lock");
        turns.get(&agent.info.root_id).cloned().unwrap_or_default()
    }

    /// The shared project of `agent`'s turn, when the turn is shared-input
    /// (protocol §8.5): its thread got a message from someone other than the
    /// owner, or someone else's Muon runs the turn.
    pub(crate) fn shared_input(&self, agent: &Agent) -> Option<SharedProject> {
        let shared = self.shared_project(&agent.info.project_id)?;
        let owner = &shared.roster.owner;
        let people = self.turn_people(agent);
        let others_loop = people.loop_owner.as_ref().is_some_and(|m| m != owner);
        let root = &agent.info.root_id;
        let others_message = || {
            self.emitter.read(|events| {
                events.iter().any(|e| {
                    &e.agent_id == root
                        && matches!(e.event, AgentEvent::UserMessage { .. })
                        && e.by.as_ref().is_some_and(|by| by != owner)
                })
            })
        };
        (others_loop || others_message()).then_some(shared)
    }

    // ---- Answers --------------------------------------------------------------

    /// A permission request of `agent`'s turn: remembered, so whoever's turn
    /// it is can't answer it alone (`selfApprove`).
    pub(crate) fn asked_permission(&self, request_id: &str, agent: &Agent) {
        if self.shared_project(&agent.info.project_id).is_none() {
            return;
        }
        let entry = (agent.info.project_id.clone(), self.turn_people(agent));
        let mut asked = self.shared.asked.lock().expect("asked lock");
        asked.insert(request_id.to_owned(), entry);
    }

    /// Before someone answers permission request `request_id`: refuse an
    /// approver answering for their own turn unless the policy allows it
    /// (the owner's own turns are exempt), and remember who answered.
    pub(crate) fn answering_permission(&self, request_id: &str) -> Result<()> {
        let asked = {
            let asked = self.shared.asked.lock().expect("asked lock");
            asked.get(request_id).cloned()
        };
        let Some((project, people)) = asked else {
            return Ok(());
        };
        let Some(shared) = self.shared_project(&project) else {
            return Ok(());
        };
        let Some(answerer) = self.author(&project) else {
            return Ok(());
        };
        let own_turn = [&people.author, &people.loop_owner]
            .iter()
            .any(|m| m.as_ref() == Some(&answerer));
        if own_turn && answerer != shared.roster.owner && !shared.policy.self_approve {
            bail!("Your own turn asked for this, so another approver answers it");
        }
        self.answered(request_id, answerer);
        Ok(())
    }

    /// Remember that `by` answered `request_id`.
    pub(crate) fn answered(&self, request_id: &str, by: MemberId) {
        let mut answers = self.shared.answers.lock().expect("answers lock");
        answers.insert(request_id.to_owned(), by);
    }

    /// Who answered `request_id`, once; and forget the request.
    pub(crate) fn take_answer(&self, request_id: &str) -> Option<MemberId> {
        self.shared
            .asked
            .lock()
            .expect("asked lock")
            .remove(request_id);
        let mut answers = self.shared.answers.lock().expect("answers lock");
        answers.remove(request_id)
    }

    /// Whether `member` may save an "Always allow" rule in `project`: in a
    /// shared project that changes everyone's rules, so it takes an admin.
    pub(crate) fn may_save_rules(&self, project: &str, member: Option<&MemberId>) -> bool {
        let Some(shared) = self.shared_project(project) else {
            return true;
        };
        member
            .and_then(|m| shared.role(m))
            .is_some_and(|role| role >= Role::Admin)
    }

    /// Whether `member` may merge (and update) threads in `project`: anyone
    /// in a project that isn't shared, an approver or up in one that is.
    pub(crate) fn may_merge(&self, project: &str, member: Option<&MemberId>) -> bool {
        let Some(shared) = self.shared_project(project) else {
            return true;
        };
        member
            .and_then(|m| shared.role(m))
            .is_some_and(|role| role >= Role::Approver)
    }

    // ---- Budgets --------------------------------------------------------------

    /// Count a step's `usage` towards whoever pays for it on the host's keys:
    /// in `host` mode, the author of the message that started the turn.
    pub(crate) fn charge(&self, agent: &Agent, model: &str, usage: &Usage) {
        let Some(payer) = self.payer(agent) else {
            return;
        };
        let pricing = self.providers().pricing(model);
        let dollars = budget::cost(usage, pricing.as_ref());
        self.shared
            .spend
            .add(&agent.info.project_id, &payer, dollars);
    }

    /// What `member` spent today on the host's keys in `project`.
    pub(crate) fn spent_today(&self, project: &str, member: &MemberId) -> f64 {
        self.shared.spend.today(project, member)
    }

    /// Whether `member` is past their daily limit in `project`'s `host` mode.
    /// The owner has no limit.
    pub(crate) fn over_budget(&self, project: &str, member: &MemberId) -> bool {
        let Some(shared) = self.shared_project(project) else {
            return false;
        };
        shared.policy.turns == TurnMode::Host
            && member != &shared.roster.owner
            && budget::daily_limit(&shared.policy, member)
                .is_some_and(|limit| self.spent_today(project, member) >= limit)
    }

    /// Wait while the payer of `agent`'s turn is past their budget: it
    /// finished its step and goes on once an admin raises the limit or the
    /// day turns over. Returns at once when cancelled.
    pub(crate) async fn wait_for_budget(&self, agent: &Agent, cancel: &CancellationToken) {
        let mut told = false;
        loop {
            // Listening before looking: a limit raised in between still wakes it.
            let changed = self.shared.policy_changed.notified();
            let Some(payer) = self.payer(agent) else {
                return;
            };
            if !self.over_budget(&agent.info.project_id, &payer) {
                return;
            }
            if !std::mem::replace(&mut told, true) {
                let event = AgentEvent::WaitingForBudget { member: payer };
                agent.emit(&self.emitter, event);
            }
            tokio::select! {
                _ = changed => {}
                _ = tokio::time::sleep(BUDGET_RECHECK) => {}
                _ = cancel.cancelled() => return,
            }
        }
    }

    /// Who pays for `agent`'s turn on the host's keys, in a `host`-mode project.
    fn payer(&self, agent: &Agent) -> Option<MemberId> {
        let shared = self.shared_project(&agent.info.project_id)?;
        if shared.policy.turns != TurnMode::Host {
            return None;
        }
        let author = self.turn_people(agent).author;
        Some(author.unwrap_or(shared.roster.owner))
    }

    // ---- Removal --------------------------------------------------------------

    /// The threads of `project` running now.
    fn threads_of(&self, project: &str) -> Vec<std::sync::Arc<Agent>> {
        let agents = self.agents.lock().expect("agents lock");
        agents
            .values()
            .filter(|a| a.info.project_id == project && a.inbox().is_some())
            .cloned()
            .collect()
    }

    /// `member` was removed: withdraw what they sent `thread` that hasn't
    /// been delivered, and stop its turn if it runs on their message.
    fn drop_work_of(&self, thread: &Agent, member: &MemberId) {
        let theirs: Vec<String> = self.emitter.read(|events| {
            events
                .iter()
                .filter(|e| e.agent_id == thread.info.id && e.by.as_ref() == Some(member))
                .filter_map(|e| match &e.event {
                    AgentEvent::MessageQueued { message_id, .. } => Some(message_id.clone()),
                    _ => None,
                })
                .collect()
        });
        for message_id in theirs {
            if thread.withdraw(&message_id) {
                let event = AgentEvent::MessageCancelled { message_id };
                thread.emit(&self.emitter, event);
            }
        }
        if self.turn_people(thread).author.as_ref() == Some(member) {
            thread.turn_token().cancel();
        }
    }
}
