//! Who may use a runner, and what they may do there.
//!
//! Two kinds of caller: a paired client of HTTP v1 (docs/remote-runners.md
//! §10), with its own token stored only as a hash and one role everywhere;
//! and a member of a shared host (docs/multiplayer/protocol.md §4), whose
//! role in each project comes from the host's [`Directory`], read fresh at
//! every command. [`authorize`] is the role table of protocol §4.2 for both.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::wire::Action;
use crate::chamber::{ChamberError, Directory, ErrorCode};
pub use crate::protocol::Role;
pub use crate::protocol::runner::Identity;
use crate::protocol::{MemberId, Millis, PermissionMode, ProjectPolicy, now_ms};
use crate::store::{OWNER_ONLY, write_atomic};

/// Who is running a command.
#[derive(Clone, Copy)]
pub enum Caller<'a> {
    /// A paired client or the local user: the same role on every project.
    Client(&'a Identity),
    /// A member of a shared host. Their role in a project is read from
    /// `directory` at every command, never taken from the message (§4.3).
    Member {
        member: &'a MemberId,
        directory: &'a dyn Directory,
    },
}

impl Caller<'_> {
    /// Their role in `project`; `None` when they aren't in it.
    pub fn role_in(&self, project: &str) -> Option<Role> {
        match self {
            Caller::Client(identity) => Some(identity.role),
            Caller::Member { member, directory } => directory.role(member, project),
        }
    }

    /// The id events they cause carry as `by`.
    pub fn actor(&self) -> Option<String> {
        match self {
            Caller::Client(identity) => identity.actor(),
            Caller::Member { member, .. } => Some((*member).clone()),
        }
    }

    /// Their member id on a shared host.
    pub fn member(&self) -> Option<&MemberId> {
        match self {
            Caller::Client(_) => None,
            Caller::Member { member, .. } => Some(member),
        }
    }

    /// Whether they may see `project` at all.
    pub fn sees(&self, project: &str) -> bool {
        self.role_in(project).is_some()
    }
}

/// The lowest role that may do `action` (protocol §4.2).
pub fn lowest_role(action: Action) -> Role {
    match action {
        Action::View => Role::Viewer,
        Action::Comment => Role::Commenter,
        Action::Send => Role::Collaborator,
        Action::Approve => Role::Approver,
        Action::Admin => Role::Admin,
        Action::Shell => Role::Owner,
    }
}

/// Whether `caller` may do `action` in `project`. Called for every command,
/// before it has any effect.
///
/// A member gets `not_found` for a project they aren't in, or for a command
/// whose project is unknown, so they can't probe for what exists elsewhere
/// on the host; `forbidden` is for what they can see but may not do.
pub fn authorize(caller: &Caller, project: Option<&str>, action: Action) -> Result<()> {
    let role = match (caller, project) {
        (_, Some(project)) => caller.role_in(project),
        (Caller::Client(identity), None) => Some(identity.role),
        // Commands about no project (listing threads or processes) only
        // view, and their answers are filtered to the member's projects.
        (Caller::Member { .. }, None) if action == Action::View => Some(Role::Viewer),
        (Caller::Member { .. }, None) => None,
    };
    let Some(role) = role else {
        return Err(not_found().into());
    };
    let needed = match (caller, project) {
        // A project's policy may let admins use terminals on a sandboxed host.
        (Caller::Member { directory, .. }, Some(project)) if action == Action::Shell => {
            directory.shell_role(project)
        }
        _ => lowest_role(action),
    };
    if role >= needed {
        return Ok(());
    }
    if let Caller::Client(_) = caller {
        // Paired clients are all owners today.
        bail!("Only the owner may use this runner.");
    }
    Err(forbidden(needed).into())
}

/// Whether `granter` may give someone `role` in a project with `policy`
/// (§4.1): admins up to approver (or the policy's lower limit), only the
/// owner makes admins, and nobody is ever made owner.
pub fn may_grant(granter: Role, role: Role, policy: &ProjectPolicy) -> Result<()> {
    if granter < Role::Admin {
        return Err(forbidden(Role::Admin).into());
    }
    let refusal = if role == Role::Owner {
        Some("Nobody can be made owner.")
    } else if role == Role::Admin && granter < Role::Owner {
        Some("Only the owner can make someone an admin.")
    } else if granter < Role::Owner && role > policy.invite_max_role {
        Some("This project's policy doesn't allow giving that role.")
    } else {
        None
    };
    match refusal {
        Some(message) => Err(ChamberError::new(ErrorCode::Forbidden, message).into()),
        None => Ok(()),
    }
}

/// Whether someone with `role` may set `policy` (§12.6): admins, except that the
/// loosest floor and admin terminals need the owner.
pub fn may_set_policy(role: Role, policy: &ProjectPolicy) -> Result<()> {
    if role < Role::Admin {
        return Err(forbidden(Role::Admin).into());
    }
    let owner_only = policy.floor == PermissionMode::FullAuto || policy.shell < Role::Owner;
    if owner_only && role < Role::Owner {
        return Err(ChamberError::new(
            ErrorCode::Forbidden,
            "Only the owner can allow Full auto or terminals for admins.",
        )
        .into());
    }
    Ok(())
}

/// How loose a permission mode is: `Ask` is the strictest.
pub fn looseness(mode: PermissionMode) -> u8 {
    match mode {
        PermissionMode::Ask => 0,
        PermissionMode::AutoEdit => 1,
        PermissionMode::FullAuto => 2,
    }
}

/// What a member gets for what they can't see, or what doesn't exist.
pub fn not_found() -> ChamberError {
    ChamberError::new(ErrorCode::NotFound, "Not found.")
}

/// What a member gets for what they see but may not do; names the role needed.
pub fn forbidden(needed: Role) -> ChamberError {
    let role = match needed {
        Role::Viewer => "viewer",
        Role::Commenter => "commenter",
        Role::Collaborator => "collaborator",
        Role::Approver => "approver",
        Role::Admin => "admin",
        Role::Owner => "owner",
    };
    ChamberError::new(
        ErrorCode::Forbidden,
        format!("This needs the {role} role in this project."),
    )
}

/// A paired client as `clients.json` keeps it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// SHA-256 of the token, hex.
    token_hash: String,
    pub created_at: Millis,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<Millis>,
}

impl Client {
    fn identity(&self) -> Identity {
        Identity {
            id: self.id.clone(),
            name: self.name.clone(),
            role: self.role,
            avatar: None,
        }
    }
}

/// The runner's paired clients, in `<data>/clients.json` (owner-only).
/// `muon-runner pair` and `revoke` change the file while the runner
/// serves, so it's read again whenever it changed.
pub struct Clients {
    path: PathBuf,
    clients: Mutex<Loaded>,
}

struct Loaded {
    clients: Vec<Client>,
    modified: Option<SystemTime>,
}

impl Clients {
    pub fn open(path: PathBuf) -> Result<Self> {
        let loaded = load(&path)?;
        Ok(Self {
            path,
            clients: Mutex::new(loaded),
        })
    }

    /// The clients, read again first if the file changed.
    fn current(&self) -> std::sync::MutexGuard<'_, Loaded> {
        let mut loaded = self.clients.lock().expect("clients lock");
        if modified(&self.path) != loaded.modified {
            match load(&self.path) {
                Ok(fresh) => *loaded = fresh,
                Err(e) => tracing::error!("{e:#}"),
            }
        }
        loaded
    }

    /// Pair a new client. Returns it and its token, which isn't kept.
    pub fn pair(&self, name: &str) -> Result<(Client, String)> {
        let token = random_token()?;
        let client = Client {
            id: format!("c_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
            name: name.trim().to_owned(),
            role: Role::Owner,
            token_hash: hash(&token),
            created_at: now_ms(),
            revoked_at: None,
        };
        let mut loaded = self.current();
        loaded.clients.push(client.clone());
        save(&self.path, &mut loaded)?;
        Ok((client, token))
    }

    /// Revoke a client; its token stops working at once.
    pub fn revoke(&self, id: &str) -> Result<()> {
        let mut loaded = self.current();
        let Some(client) = loaded
            .clients
            .iter_mut()
            .find(|c| c.id == id && c.revoked_at.is_none())
        else {
            bail!("No paired client {id}");
        };
        client.revoked_at = Some(now_ms());
        save(&self.path, &mut loaded)
    }

    pub fn list(&self) -> Vec<Client> {
        self.current().clients.clone()
    }

    /// Who holds `token`, if anyone does. Every live client is compared, in
    /// constant time, so timing says nothing about which one nearly matched.
    pub fn identify(&self, token: &str) -> Option<Identity> {
        let presented = hash(token);
        let loaded = self.current();
        let mut found = None;
        for client in loaded.clients.iter().filter(|c| c.revoked_at.is_none()) {
            let same = aws_lc_rs::constant_time::verify_slices_are_equal(
                presented.as_bytes(),
                client.token_hash.as_bytes(),
            )
            .is_ok();
            if same {
                found = Some(client.identity());
            }
        }
        found
    }
}

fn load(path: &Path) -> Result<Loaded> {
    let clients = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("{} isn't valid", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.into()),
    };
    Ok(Loaded {
        clients,
        modified: modified(path),
    })
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn save(path: &Path, loaded: &mut Loaded) -> Result<()> {
    write_atomic(
        path,
        &serde_json::to_vec_pretty(&loaded.clients)?,
        OWNER_ONLY,
    )?;
    loaded.modified = modified(path);
    Ok(())
}

/// 256 random bits, hex.
fn random_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| anyhow::anyhow!("no randomness available"))?;
    Ok(hex(&bytes))
}

fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chamber::{DeviceId, Member, ProjectId};

    /// Ana is an approver in `shop` and a viewer in `blog`; Tobi owns the host.
    struct Fixed;

    impl Directory for Fixed {
        fn member_of(&self, _: &DeviceId) -> Option<Member> {
            None
        }
        fn role(&self, member: &MemberId, project: &str) -> Option<Role> {
            match (member.as_str(), project) {
                ("m_tobi", _) => Some(Role::Owner),
                ("m_ana", "shop") => Some(Role::Approver),
                ("m_ana", "blog") => Some(Role::Viewer),
                _ => None,
            }
        }
        fn projects_of(&self, _: &MemberId) -> Vec<ProjectId> {
            Vec::new()
        }
    }

    fn code(result: Result<()>) -> Option<ErrorCode> {
        result.err().map(|e| {
            e.downcast_ref::<ChamberError>()
                .expect("a chamber error")
                .code
        })
    }

    #[test]
    fn members_get_the_role_table_with_not_found_for_other_projects() {
        let ana = "m_ana".to_owned();
        let ana = Caller::Member {
            member: &ana,
            directory: &Fixed,
        };
        assert_eq!(code(authorize(&ana, Some("shop"), Action::Approve)), None);
        assert_eq!(
            code(authorize(&ana, Some("shop"), Action::Admin)),
            Some(ErrorCode::Forbidden)
        );
        assert_eq!(code(authorize(&ana, Some("blog"), Action::View)), None);
        assert_eq!(
            code(authorize(&ana, Some("blog"), Action::Comment)),
            Some(ErrorCode::Forbidden)
        );
        assert_eq!(
            code(authorize(&ana, Some("secret"), Action::View)),
            Some(ErrorCode::NotFound)
        );
        // Unknown things look like hidden things.
        assert_eq!(
            code(authorize(&ana, None, Action::Send)),
            Some(ErrorCode::NotFound)
        );
        assert_eq!(code(authorize(&ana, None, Action::View)), None);

        let tobi = "m_tobi".to_owned();
        let tobi = Caller::Member {
            member: &tobi,
            directory: &Fixed,
        };
        assert_eq!(code(authorize(&tobi, Some("secret"), Action::Shell)), None);
        assert_eq!(
            code(authorize(&ana, Some("shop"), Action::Shell)),
            Some(ErrorCode::Forbidden)
        );
    }

    /// Kim is an admin and Ana an approver in `shop`, whose policy lets
    /// admins use terminals on this sandboxed host.
    struct Sandboxed;

    impl Directory for Sandboxed {
        fn member_of(&self, _: &DeviceId) -> Option<Member> {
            None
        }
        fn role(&self, member: &MemberId, project: &str) -> Option<Role> {
            match (member.as_str(), project) {
                ("m_kim", "shop") => Some(Role::Admin),
                ("m_ana", "shop") => Some(Role::Approver),
                _ => None,
            }
        }
        fn projects_of(&self, _: &MemberId) -> Vec<ProjectId> {
            Vec::new()
        }
        fn shell_role(&self, project: &str) -> Role {
            if project == "shop" {
                Role::Admin
            } else {
                Role::Owner
            }
        }
    }

    #[test]
    fn admins_use_terminals_only_where_the_host_lets_them() {
        let shell = |member: &str, directory: &dyn Directory| {
            let member = member.to_owned();
            let caller = Caller::Member {
                member: &member,
                directory,
            };
            code(authorize(&caller, Some("shop"), Action::Shell))
        };
        assert_eq!(shell("m_kim", &Sandboxed), None);
        assert_eq!(shell("m_ana", &Sandboxed), Some(ErrorCode::Forbidden));
        // Elsewhere terminals are the owner's alone.
        assert_eq!(shell("m_ana", &Fixed), Some(ErrorCode::Forbidden));
    }

    #[test]
    fn only_the_owner_makes_admins_and_nobody_makes_owners() {
        let policy = ProjectPolicy::default();
        assert!(may_grant(Role::Admin, Role::Approver, &policy).is_ok());
        assert!(may_grant(Role::Admin, Role::Admin, &policy).is_err());
        assert!(may_grant(Role::Owner, Role::Admin, &policy).is_ok());
        assert!(may_grant(Role::Owner, Role::Owner, &policy).is_err());
        assert!(may_grant(Role::Approver, Role::Viewer, &policy).is_err());
        let strict = ProjectPolicy {
            invite_max_role: Role::Commenter,
            ..ProjectPolicy::default()
        };
        assert!(may_grant(Role::Admin, Role::Collaborator, &strict).is_err());
        assert!(may_grant(Role::Owner, Role::Collaborator, &strict).is_ok());
    }

    #[test]
    fn the_loosest_floor_and_admin_terminals_need_the_owner() {
        let loose = ProjectPolicy {
            floor: PermissionMode::FullAuto,
            ..ProjectPolicy::default()
        };
        assert!(may_set_policy(Role::Admin, &ProjectPolicy::default()).is_ok());
        assert!(may_set_policy(Role::Admin, &loose).is_err());
        assert!(may_set_policy(Role::Owner, &loose).is_ok());
        assert!(may_set_policy(Role::Approver, &ProjectPolicy::default()).is_err());
    }

    #[test]
    fn tokens_identify_their_client_until_revoked() {
        let dir = tempfile::tempdir().unwrap();
        let clients = Clients::open(dir.path().join("clients.json")).unwrap();
        let (laptop, laptop_token) = clients.pair("Laptop").unwrap();
        let (_, phone_token) = clients.pair("Phone").unwrap();
        assert_eq!(laptop_token.len(), 64);
        assert_eq!(clients.identify(&laptop_token).unwrap().name, "Laptop");
        assert!(clients.identify("not a token").is_none());

        clients.revoke(&laptop.id).unwrap();
        assert!(clients.identify(&laptop_token).is_none());
        assert_eq!(clients.identify(&phone_token).unwrap().name, "Phone");

        // Only hashes are on disk, and they survive a reopen.
        let text = std::fs::read_to_string(dir.path().join("clients.json")).unwrap();
        assert!(!text.contains(&phone_token));
        let reopened = Clients::open(dir.path().join("clients.json")).unwrap();
        assert!(reopened.identify(&phone_token).is_some());
    }
}
