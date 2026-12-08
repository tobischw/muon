//! What each member may see of a shared host (protocol §3.6, §4.4): only
//! the projects they're in that are shared, and of those, admin-only items
//! only for admins. A terminal is its opener's alone, and pins are each
//! person's, so neither goes to anyone else. Everything here is read fresh
//! for every frame, so a removed member stops receiving items at once.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::shared::SharedProjects;
use crate::chamber::members::Members;
use crate::chamber::{DeviceId, Directory, Member, MemberId, ProjectId, Role};
use crate::protocol::{AgentEvent, EngineEvent, ProjectEnvelope, ProjectEvent};
use crate::runners::journal::{Filter, Journal};
use crate::runners::wire::Frame;

/// The host's members as commands see them: a project that isn't shared is
/// the owner's alone.
pub struct SharedDirectory {
    pub members: Arc<Members>,
    pub shared: Arc<SharedProjects>,
    /// The host runs in a container or VM used for nothing else, so a
    /// project's policy may let admins use terminals (§4.5 `shell`).
    sandboxed: AtomicBool,
}

impl SharedDirectory {
    pub fn new(members: Arc<Members>, shared: Arc<SharedProjects>) -> Self {
        Self {
            members,
            shared,
            sandboxed: AtomicBool::new(false),
        }
    }

    pub fn set_sandboxed(&self, sandboxed: bool) {
        self.sandboxed.store(sandboxed, Ordering::Relaxed);
    }

    pub fn is_owner(&self, member: &MemberId) -> bool {
        self.members
            .owner()
            .is_some_and(|owner| &owner.id == member)
    }
}

impl Directory for SharedDirectory {
    fn member_of(&self, device: &DeviceId) -> Option<Member> {
        self.members.member_of(device)
    }

    fn role(&self, member: &MemberId, project: &str) -> Option<Role> {
        if !self.shared.is_shared(project) && !self.is_owner(member) {
            return None;
        }
        self.members.role(member, project)
    }

    fn projects_of(&self, member: &MemberId) -> Vec<ProjectId> {
        self.members
            .projects_of(member)
            .into_iter()
            .filter(|p| self.shared.is_shared(p))
            .collect()
    }

    fn shell_role(&self, project: &str) -> Role {
        let allowed = self.shared.get(project).map(|p| p.policy.shell);
        match allowed {
            Some(Role::Admin) if self.sandboxed.load(Ordering::Relaxed) => Role::Admin,
            _ => Role::Owner,
        }
    }
}

/// The frames `member` may receive. The owner gets everything but the
/// presence their window hears, which their devices get as `presence`, and
/// pins, which stay on each person's own computer.
pub fn filter(directory: Arc<SharedDirectory>, journal: Arc<Journal>, member: MemberId) -> Filter {
    if directory.is_owner(&member) {
        return Box::new(|frame| match frame {
            Frame::Event { envelope, .. } => !matches!(envelope.event, AgentEvent::Pinned { .. }),
            Frame::Engine { event } => !matches!(event, EngineEvent::Presence { .. }),
            Frame::Project { .. } => true,
        });
    }
    Box::new(move |frame| {
        let role = |project: &str| directory.role(&member, project);
        match frame {
            Frame::Event { envelope, .. } => {
                journal
                    .project_of(&envelope.agent_id)
                    .is_some_and(|project| role(&project).is_some())
                    && !kept_from(&journal, &member, &envelope.event)
            }
            Frame::Project { envelope, .. } => {
                let needed = if admins_only(&envelope.event) {
                    Role::Admin
                } else {
                    Role::Viewer
                };
                role(&envelope.project_id).is_some_and(|r| r >= needed)
                    || tells_them_they_are_out(&directory, &member, envelope)
            }
            Frame::Engine { event } => match event {
                EngineEvent::ProcessOutput {
                    thread_id,
                    process_id,
                    ..
                } => {
                    journal
                        .project_of(thread_id)
                        .is_some_and(|project| role(&project).is_some())
                        && !journal.is_terminal_of_another(process_id, &member)
                }
                EngineEvent::Waiting { project_id, .. }
                | EngineEvent::WaitingEnded { project_id, .. } => {
                    role(project_id).is_some_and(|r| r >= Role::Admin)
                }
                // Only that it changed: members read the text with a command,
                // which checks their role and redacts it.
                EngineEvent::ContextChanged { project_id }
                | EngineEvent::MemoryChanged { project_id } => role(project_id).is_some(),
                // A thread's files, as its worktree's file list shows them.
                // The owner's own checkout stays the owner's.
                EngineEvent::FilesChanged {
                    thread_id: Some(thread_id),
                    ..
                } => journal
                    .project_of(thread_id)
                    .is_some_and(|project| role(&project).is_some()),
                // The rest describes the host's own settings, extensions and
                // models, which members never see (§4.4); offers go to their
                // devices directly.
                _ => false,
            },
        }
    })
}

/// Whether `event` is someone else's own, kept from `member` though it's in
/// a thread they see: a terminal, and whether it's shared with the agent,
/// are its opener's (§4.4); pins are each person's (§4.2).
fn kept_from(journal: &Journal, member: &MemberId, event: &AgentEvent) -> bool {
    match event {
        AgentEvent::ProcessUpdated { process } => {
            process.terminal && process.opened_by.as_ref() != Some(member)
        }
        AgentEvent::TerminalShared { process_id, .. } => {
            journal.is_terminal_of_another(process_id, member)
        }
        AgentEvent::Pinned { .. } => true,
        _ => false,
    }
}

/// An item that ends `member`'s place in a project, which they hear though
/// they're no longer in it: their own removal, or the project no longer
/// shared while they stay in the book for it. It tells them nothing new.
fn tells_them_they_are_out(
    directory: &SharedDirectory,
    member: &MemberId,
    item: &ProjectEnvelope,
) -> bool {
    match &item.event {
        ProjectEvent::MemberRemoved { member: removed } => removed == member,
        ProjectEvent::Unshared => directory.members.role(member, &item.project_id).is_some(),
        _ => false,
    }
}

/// Project items only admins see (§12.5).
fn admins_only(event: &ProjectEvent) -> bool {
    matches!(
        event,
        ProjectEvent::InviteCreated { .. } | ProjectEvent::InviteRevoked { .. }
    )
}
