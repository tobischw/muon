//! Hosts someone shared projects from (docs/multiplayer/plan.md R3): how
//! the hub reaches one and joins it with an invite, and what it knows about
//! each from the host's project items: its projects and their members.
//!
//! The hub never speaks Chamber itself. A [`Connector`] (WP1's Chamber
//! client, or a fake in tests) opens the sessions, and a shared host is a
//! runner of kind `shared` whose transport is a [`SharedTransport`].

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use anyhow::Result;
use async_trait::async_trait;
use bytes::Bytes;

use serde_json::Value;

use super::transport::{Subscription, Transport};
use super::wire::{Command, Hello};
use crate::chamber::client::ChamberConnector;
use crate::chamber::keys::KeyRole;
pub use crate::chamber::link::{
    Admission, Connector, OpenUrl, PinnedHost, SharedTransport, Waiting,
};
use crate::chamber::presence::Report;
use crate::chamber::stored_keys;
use crate::chamber::{ChamberError, PublicKey};
use crate::engine::turns::StreamDelta;
use crate::protocol::{
    MemberId, MemberInfo, ProjectEnvelope, ProjectEvent, ProjectId, ProjectPolicy,
    RecurringSchedule, Role, TeamDirectory, TeamSso, ThreadFolder,
};
use crate::store::Store;

/// The Chamber client with this install's device key, made on first use:
/// an install that never joins a shared project has none.
pub struct DeviceConnector {
    store: Arc<Store>,
    chamber: OnceLock<ChamberConnector>,
}

impl DeviceConnector {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            chamber: OnceLock::new(),
        }
    }

    fn chamber(&self) -> Result<&ChamberConnector> {
        if let Some(chamber) = self.chamber.get() {
            return Ok(chamber);
        }
        let device = stored_keys::load_or_create(&self.store, KeyRole::Device)?;
        Ok(self
            .chamber
            .get_or_init(|| ChamberConnector::new(Arc::new(device), crate::build_info::software())))
    }
}

#[async_trait]
impl Connector for DeviceConnector {
    fn open(&self, host: &PinnedHost) -> Result<Arc<dyn SharedTransport>> {
        match self.chamber() {
            Ok(chamber) => chamber.open(host),
            Err(e) => {
                tracing::error!("couldn't load this device's key: {e:#}");
                Ok(Arc::new(Unconnected))
            }
        }
    }

    async fn join(
        &self,
        invite: &str,
        address: Option<&str>,
        pinned: Option<PublicKey>,
        name: &str,
    ) -> Result<Waiting> {
        self.chamber()?.join(invite, address, pinned, name).await
    }

    async fn directory(&self, host: &PinnedHost) -> Result<TeamDirectory> {
        self.chamber()?.directory(host).await
    }

    async fn request_join(
        &self,
        host: &PinnedHost,
        project: Option<&ProjectId>,
        name: &str,
    ) -> Result<Waiting> {
        self.chamber()?.request_join(host, project, name).await
    }

    async fn sign_in(&self, host: &PinnedHost, sso: &TeamSso, open: OpenUrl) -> Result<Admission> {
        self.chamber()?.sign_in(host, sso, open).await
    }

    async fn open_project(&self, host: &PinnedHost, project: &ProjectId) -> Result<Admission> {
        self.chamber()?.open_project(host, project).await
    }
}

/// A shared host's transport without a device key to reach it with: every
/// attempt fails, so its link shows as unreachable.
pub struct Unconnected;

fn unconnected() -> anyhow::Error {
    ChamberError::unsupported("Connecting without a device key").into()
}

#[async_trait]
impl Transport for Unconnected {
    async fn hello(&self) -> Result<Hello> {
        Err(unconnected())
    }

    async fn call(&self, _: Command) -> Result<Value> {
        Err(unconnected())
    }

    async fn subscribe(&self, _: u64) -> Result<Subscription> {
        Err(unconnected())
    }

    fn shares_disk(&self) -> bool {
        false
    }
}

#[async_trait]
impl SharedTransport for Unconnected {
    async fn leave(&self, _: &ProjectId) -> Result<()> {
        Err(unconnected())
    }

    async fn blob(&self, _: u32) -> Result<Bytes> {
        Err(unconnected())
    }

    fn presence(&self, _: &Report) {}

    fn stream(&self, _: &str, _: StreamDelta) {}
}

/// One project a host shares with this device.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedProject {
    pub name: String,
    pub policy: ProjectPolicy,
    pub members: BTreeMap<MemberId, MemberInfo>,
    /// Its sidebar folders, as the host last said them.
    pub folders: Vec<ThreadFolder>,
    /// Its recurring schedules, as the host last said them.
    pub recurring: Vec<RecurringSchedule>,
}

/// What a host's project items say, folded: the projects it shares with
/// this device, by id. Ids are checked by the hub before they get here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HostDirectory {
    pub projects: BTreeMap<ProjectId, SharedProject>,
}

impl HostDirectory {
    /// Fold one project item. `you` is this device's member: when they are
    /// removed or leave, the project is gone from here.
    pub fn apply(&mut self, envelope: &ProjectEnvelope, you: Option<&MemberId>) {
        let id = &envelope.project_id;
        let gone_self = |member: &MemberId| you == Some(member);
        match &envelope.event {
            ProjectEvent::Shared { name, policy } => {
                let project = self
                    .projects
                    .entry(id.clone())
                    .or_insert_with(|| SharedProject {
                        name: name.clone(),
                        policy: policy.clone(),
                        members: BTreeMap::new(),
                        folders: Vec::new(),
                        recurring: Vec::new(),
                    });
                project.name = name.clone();
                project.policy = policy.clone();
            }
            ProjectEvent::Unshared => {
                self.projects.remove(id);
            }
            ProjectEvent::MemberLeft { member } | ProjectEvent::MemberRemoved { member }
                if gone_self(member) =>
            {
                self.projects.remove(id);
            }
            ProjectEvent::MemberLeft { member } | ProjectEvent::MemberRemoved { member } => {
                if let Some(project) = self.projects.get_mut(id) {
                    project.members.remove(member);
                }
            }
            ProjectEvent::MemberJoined { member, .. } => {
                if let Some(project) = self.projects.get_mut(id) {
                    project.members.insert(member.id.clone(), member.clone());
                }
            }
            ProjectEvent::RoleChanged { member, role } => {
                if let Some(info) = self
                    .projects
                    .get_mut(id)
                    .and_then(|p| p.members.get_mut(member))
                {
                    info.role = *role;
                }
            }
            ProjectEvent::PolicyChanged { policy } => {
                if let Some(project) = self.projects.get_mut(id) {
                    project.policy = policy.clone();
                }
            }
            ProjectEvent::AvatarChanged { member, avatar } => {
                if let Some(info) = self
                    .projects
                    .get_mut(id)
                    .and_then(|p| p.members.get_mut(member))
                {
                    info.avatar = avatar.clone();
                }
            }
            ProjectEvent::FoldersChanged { folders } => {
                if let Some(project) = self.projects.get_mut(id) {
                    project.folders = folders.clone();
                }
            }
            ProjectEvent::RecurringSchedulesChanged { schedules } => {
                if let Some(project) = self.projects.get_mut(id) {
                    project.recurring = schedules.clone();
                }
            }
            ProjectEvent::DeviceAdded { .. }
            | ProjectEvent::DeviceRevoked { .. }
            | ProjectEvent::InviteCreated { .. }
            | ProjectEvent::InviteRevoked { .. }
            | ProjectEvent::HostRenamed { .. } => {}
        }
    }

    pub fn has(&self, project: &str) -> bool {
        self.projects.contains_key(project)
    }

    /// `member`'s role in `project`, if they're in it.
    pub fn role(&self, project: &str, member: &str) -> Option<Role> {
        Some(self.projects.get(project)?.members.get(member)?.role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YOU: &str = "m_4kqzv7hx2w6pe3na";
    const ANA: &str = "m_anaqzv7hx2w6pe3n";

    fn item(project: &str, event: ProjectEvent) -> ProjectEnvelope {
        ProjectEnvelope {
            seq: 1,
            project_id: project.into(),
            at: 0,
            by: None,
            event,
        }
    }

    fn member(id: &str, role: Role) -> MemberInfo {
        MemberInfo {
            id: id.into(),
            label: id.into(),
            name: id.into(),
            color: 1,
            role,
            avatar: None,
        }
    }

    fn shared(name: &str) -> ProjectEvent {
        ProjectEvent::Shared {
            name: name.into(),
            policy: ProjectPolicy::default(),
        }
    }

    #[test]
    fn folds_projects_members_and_roles() {
        let mut dir = HostDirectory::default();
        let you = YOU.to_owned();
        dir.apply(&item("p_shop", shared("shop-app")), Some(&you));
        dir.apply(
            &item(
                "p_shop",
                ProjectEvent::MemberJoined {
                    member: member(ANA, Role::Collaborator),
                    invite: None,
                },
            ),
            Some(&you),
        );
        dir.apply(
            &item(
                "p_shop",
                ProjectEvent::RoleChanged {
                    member: ANA.into(),
                    role: Role::Approver,
                },
            ),
            Some(&you),
        );
        assert_eq!(dir.role("p_shop", ANA), Some(Role::Approver));
        dir.apply(
            &item("p_shop", ProjectEvent::MemberLeft { member: ANA.into() }),
            Some(&you),
        );
        assert_eq!(dir.role("p_shop", ANA), None);
        assert!(dir.has("p_shop"));
    }

    #[test]
    fn a_project_goes_when_you_are_removed_or_it_is_unshared() {
        let mut dir = HostDirectory::default();
        let you = YOU.to_owned();
        dir.apply(&item("p_a", shared("a")), Some(&you));
        dir.apply(&item("p_b", shared("b")), Some(&you));
        dir.apply(
            &item("p_a", ProjectEvent::MemberRemoved { member: YOU.into() }),
            Some(&you),
        );
        dir.apply(&item("p_b", ProjectEvent::Unshared), Some(&you));
        assert!(dir.projects.is_empty());
    }

    #[test]
    fn folds_the_latest_folders() {
        let mut dir = HostDirectory::default();
        let folder = |name: &str| ThreadFolder {
            id: format!("f_{name}"),
            name: name.into(),
            parent_id: None,
            order: 0,
        };
        let folders = |list: Vec<ThreadFolder>| ProjectEvent::FoldersChanged { folders: list };
        dir.apply(&item("p_shop", shared("shop-app")), None);
        dir.apply(&item("p_shop", folders(vec![folder("UI")])), None);
        dir.apply(&item("p_shop", folders(vec![folder("Tests")])), None);
        assert_eq!(dir.projects["p_shop"].folders, [folder("Tests")]);
        // Sharing it again keeps them.
        dir.apply(&item("p_shop", shared("shop")), None);
        assert_eq!(dir.projects["p_shop"].folders, [folder("Tests")]);
    }

    #[test]
    fn items_for_unknown_projects_change_nothing() {
        let mut dir = HostDirectory::default();
        dir.apply(
            &item(
                "p_x",
                ProjectEvent::MemberJoined {
                    member: member(ANA, Role::Admin),
                    invite: None,
                },
            ),
            None,
        );
        assert_eq!(dir, HostDirectory::default());
    }
}
