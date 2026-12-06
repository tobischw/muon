//! Membership commands on a shared host (protocol §2.3–2.7, §12.6): each
//! checked against the role table and §4.1's limits, carried out in the
//! member book, recorded as a project item and in the audit log, and told
//! to the engine so its agents hear about it (§8.3).

use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};

use super::{ChamberHost, visible};
use crate::chamber::audit::AuditEntry;
use crate::chamber::invites::{InviteProject, Terms};
use crate::chamber::keys::Signature;
use crate::chamber::members::WaitingEntry;
use crate::chamber::session::close;
use crate::chamber::{
    ChamberError, DeviceId, Directory, ErrorCode, MemberId, PublicKey, RosterChange,
};
use crate::protocol::ProjectPolicy;
use crate::protocol::{EngineEvent, JoinableProject, LOCAL_RUNNER, ProjectEvent, ProjectId, Role};
use crate::runners::Command;
use crate::runners::auth::{Caller, authorize, forbidden, may_grant, may_set_policy, not_found};
use crate::runners::wire::Action;

/// Most audit entries one `auditLog` call returns.
const AUDIT_PAGE: usize = 500;

/// Run `command` if it's a membership command; `None` when it isn't.
pub(super) async fn run(
    host: &ChamberHost,
    caller: &Caller<'_>,
    member: &MemberId,
    device: &DeviceId,
    command: &Command,
) -> Result<Option<Value>> {
    use Command::*;
    let value = match command {
        ListMembers { project } => {
            authorize(caller, Some(project), command.action())?;
            list_members(host, member, project)
        }
        ListJoinable => json!(joinable(host, member)),
        CreateInvite {
            project,
            role,
            label,
            expires_in,
            uses,
            admit: _,
            member: for_member,
        } => {
            let terms = Terms {
                project: None,
                role: *role,
                label: label.clone(),
                expires_in: expires_in.map(Duration::from_millis),
                uses: *uses,
                member: for_member.clone(),
            };
            create_invite(host, member, project, terms)?
        }
        ListInvites { project } => {
            authorize(caller, Some(project), command.action())?;
            let invites: Vec<Value> = host
                .members
                .invites(Some(project))
                .into_iter()
                .map(|i| {
                    json!({
                        "invite": i.summary(),
                        "used": i.used,
                        "redeemedBy": i.redeemed_by,
                        "revoked": i.revoked,
                        "createdBy": i.created_by,
                    })
                })
                .collect();
            json!(invites)
        }
        RevokeInvite { invite } => {
            let project = host
                .members
                .invite(invite)
                .and_then(|i| i.project)
                .ok_or_else(not_found)?;
            authorize(caller, Some(&project), command.action())?;
            let waiting: Vec<DeviceId> = waiting_on(host, invite);
            host.members.revoke_invite(invite)?;
            host.record(
                &project,
                member,
                ProjectEvent::InviteRevoked {
                    invite: invite.clone(),
                },
            );
            host.audit(
                AuditEntry::new(member, "inviteRevoked")
                    .project(&project)
                    .details(json!({ "invite": invite })),
            );
            for device in waiting {
                host.close_device(
                    &device,
                    close::DENIED,
                    "inviteRevoked",
                    "The invite was revoked.",
                );
            }
            json!({})
        }
        Admit { device: waiting } => admit(host, caller, member, waiting)?,
        Deny { device: waiting } => deny(host, caller, member, waiting)?,
        SetRole {
            project,
            member: target,
            role,
        } => set_role(host, caller, member, project, target, *role)?,
        RemoveMember {
            project,
            member: target,
        } => remove_member(host, caller, member, project, target)?,
        DisconnectMember {
            project,
            member: target,
        } => disconnect_member(host, caller, member, project, target)?,
        RevokeDevice { device: target } => revoke_device(host, member, target)?,
        RotateDeviceKey { new_key, sig } => {
            let bad = || ChamberError::new(ErrorCode::Invalid, "Not a key and signature.");
            let new_key: PublicKey = serde_json::from_value(json!(new_key)).map_err(|_| bad())?;
            let sig: Signature = serde_json::from_value(json!(sig)).map_err(|_| bad())?;
            let rotated = host.members.rotate_device_key(device, &new_key, &sig)?;
            host.audit(
                AuditEntry::new(member, "deviceRotated")
                    .details(json!({ "device": device, "new": rotated })),
            );
            json!({})
        }
        SetProjectPolicy { project, policy } => {
            let role = visible(&host.directory, member, project)?;
            may_set_policy(role, policy)?;
            set_policy(host, member, project, policy.clone())?
        }
        SetBudget {
            project,
            member: for_member,
            daily,
            monthly,
        } => {
            authorize(caller, Some(project), command.action())?;
            let mut policy = host.shared.get(project).ok_or_else(not_found)?.policy;
            match for_member {
                Some(m) => policy.budgets.members.entry(m.clone()).or_default().daily = *daily,
                None => {
                    policy.budgets.member_daily = *daily;
                    policy.budgets.project_monthly = *monthly;
                }
            }
            set_policy(host, member, project, policy)?
        }
        AuditLog {
            project,
            before,
            limit,
        } => {
            authorize(caller, Some(project), command.action())?;
            let limit = limit.map_or(AUDIT_PAGE, |l| (l as usize).min(AUDIT_PAGE));
            json!(host.audit.read(project, *before, limit)?)
        }
        // Usage, comments, editing files and fetching branches come in
        // later milestones (plan.md §4).
        Usage { .. } => return Err(ChamberError::unsupported("Usage").into()),
        AddComment { .. } | RemoveComment { .. } => {
            return Err(ChamberError::unsupported("Comments").into());
        }
        AcquireLease { .. } | RenewLease { .. } | ReleaseLease { .. } | SaveFile { .. } => {
            return Err(ChamberError::unsupported("Editing files").into());
        }
        FetchBranch { .. } => return Err(ChamberError::unsupported("Fetching branches").into()),
        _ => return Ok(None),
    };
    Ok(Some(value))
}

/// Redeem an invite for the device with `key` (§2.4). Its admins hear that
/// someone waits, with the verification code to compare.
pub(super) fn redeem(
    host: &ChamberHost,
    key: &PublicKey,
    invite: &str,
    name: &str,
    handshake_hash: &[u8; 32],
) -> Result<WaitingEntry> {
    let entry = match host.members.redeem(key, invite, name, handshake_hash) {
        Ok(entry) => entry,
        Err(e) => {
            let code = e.downcast_ref::<ChamberError>().map(|c| c.code);
            host.audit(
                AuditEntry::new("host", "refused")
                    .details(json!({ "redeem": code, "device": key.device_id() })),
            );
            return Err(e);
        }
    };
    let project = entry.project.clone().unwrap_or_default();
    host.audit(
        AuditEntry::new("host", "inviteRedeemed")
            .project(&project)
            .details(json!({ "invite": entry.invite, "device": entry.device })),
    );
    announce_waiting(host, &entry);
    Ok(entry)
}

/// `requestJoin` (§12.6): a member of the host asks to join a project
/// listed for the team, or a stranger asks to be let in to the host, which
/// lists at least one. Anything else looks like nothing (`not_found`).
/// Admins hear that someone waits, with the code to compare, as for an
/// invite.
pub(super) fn request_join(
    host: &ChamberHost,
    key: &PublicKey,
    project: Option<&str>,
    name: &str,
    handshake_hash: &[u8; 32],
) -> Result<WaitingEntry> {
    let listed = match project {
        Some(project) => is_listed(host, project),
        None => host.shared.ids().iter().any(|p| is_listed(host, p)),
    };
    if !listed {
        return Err(not_found().into());
    }
    let entry = host.members.request(key, project, name, handshake_hash)?;
    let mut audit = AuditEntry::new("host", "joinRequested")
        .details(json!({ "device": entry.device, "name": entry.name }));
    if let Some(project) = project {
        audit = audit.project(project);
    }
    host.audit(audit);
    announce_waiting(host, &entry);
    Ok(entry)
}

/// Tells the project's admins that someone waits, with the code to compare.
/// The host's owner is this desktop's person, so their own devices are `yours`.
fn announce_waiting(host: &ChamberHost, entry: &WaitingEntry) {
    host.engine.announce(EngineEvent::Waiting {
        runner: LOCAL_RUNNER.into(),
        project_id: entry.project.clone().unwrap_or_default(),
        device: entry.device.clone(),
        label: entry.label.clone(),
        role: entry.role,
        code: entry.code.clone(),
        expires: entry.expires,
        member: entry.member.clone(),
        yours: entry
            .member
            .as_ref()
            .is_some_and(|m| host.directory.is_owner(m)),
    });
}

/// Tells the project's admins that `device` no longer waits, so every
/// device of theirs drops the request.
fn announce_waiting_ended(host: &ChamberHost, project: Option<&ProjectId>, device: &DeviceId) {
    host.engine.announce(EngineEvent::WaitingEnded {
        runner: LOCAL_RUNNER.into(),
        project_id: project.cloned().unwrap_or_default(),
        device: device.clone(),
    });
}

/// Whether `project` is shared and listed for the members of the host.
fn is_listed(host: &ChamberHost, project: &str) -> bool {
    host.shared
        .get(project)
        .is_some_and(|shared| shared.policy.discoverable)
}

/// The longest description `listJoinable` passes on, in characters.
const MAX_DESCRIPTION: usize = 140;

/// `listJoinable`: the projects listed for the team that `member` isn't in,
/// and those a company sign-in rule lets them open, with the rule's role,
/// by name, with only their name and description (protocol §4.4, §2.10).
fn joinable(host: &ChamberHost, member: &MemberId) -> Vec<JoinableProject> {
    let covered = host.rule_roles(member);
    let mut listed: Vec<JoinableProject> = host
        .shared
        .ids()
        .into_iter()
        .filter(|project| host.directory.role(member, project).is_none())
        .filter_map(|project| {
            let shared = host.shared.get(&project)?;
            let role = covered.get(&project).copied();
            (shared.policy.discoverable || role.is_some()).then(|| JoinableProject {
                description: shared
                    .policy
                    .description
                    .map(|d| d.trim().chars().take(MAX_DESCRIPTION).collect::<String>())
                    .filter(|d| !d.is_empty()),
                id: project,
                name: shared.name,
                role,
            })
        })
        .collect();
    listed.sort_by_key(|p| p.name.to_lowercase());
    listed
}

/// `member` leaves `project` themselves (§2.7).
pub(super) fn leave(host: &ChamberHost, member: &MemberId, project: &str) -> Result<()> {
    visible(&host.directory, member, project)?;
    host.members.remove_from_project(project, member)?;
    host.record(
        project,
        member,
        ProjectEvent::MemberLeft {
            member: member.clone(),
        },
    );
    host.audit(AuditEntry::new(member, "left").project(project));
    tell_engine(host, project, RosterChange::Left(member.clone()));
    host.engine.turn_member_left(member);
    host.left_project(member, project, "left");
    Ok(())
}

fn list_members(host: &ChamberHost, member: &MemberId, project: &str) -> Value {
    let admin = host
        .directory
        .role(member, project)
        .is_some_and(|r| r >= Role::Admin);
    let listed: Vec<Value> = host
        .members
        .list(project)
        .into_iter()
        .map(|listed| {
            let mut entry = json!(listed.info);
            entry["online"] = json!(host.is_online(&listed.info.id));
            if admin {
                let devices: Vec<Value> = listed
                    .devices
                    .iter()
                    .filter(|d| d.revoked.is_none())
                    .map(|d| json!({ "id": d.id, "added": d.added }))
                    .collect();
                entry["devices"] = json!(devices);
            }
            entry
        })
        .collect();
    json!(listed)
}

/// `createInvite`: admins invite people up to their limit; any member may
/// invite another device of their own, which joins every project they're
/// in with their roles (§2.7).
fn create_invite(
    host: &ChamberHost,
    member: &MemberId,
    project: &str,
    mut terms: Terms,
) -> Result<Value> {
    let role = visible(&host.directory, member, project)?;
    match &terms.member {
        Some(theirs) if theirs == member => terms.role = role,
        Some(_) => {
            return Err(ChamberError::new(
                ErrorCode::Forbidden,
                "Only a member can add their own devices.",
            )
            .into());
        }
        None => {
            let shared = host.shared.get(project).ok_or_else(not_found)?;
            may_grant(role, terms.role, &shared.policy)?;
            terms.project = Some(InviteProject {
                id: project.to_owned(),
                name: shared.name,
            });
        }
    }
    let addrs = host.addrs.lock().expect("addrs lock").clone();
    let created = host
        .members
        .create_invite(&host.key, &host.name, addrs, member, terms)?;
    host.record(
        project,
        member,
        ProjectEvent::InviteCreated {
            invite: created.invite.clone(),
        },
    );
    host.audit(
        AuditEntry::new(member, "inviteCreated")
            .project(project)
            .details(json!({ "invite": created.invite.id, "role": created.invite.role })),
    );
    Ok(json!({ "link": created.link, "code": created.code, "invite": created.invite }))
}

/// What a waiting device asked for.
enum Asked {
    /// To join a project, which its admins decide.
    Join(String),
    /// To be another device of a member, which that member decides.
    Device(MemberId),
    /// To be a member of the host itself (a team invite, or asking), which
    /// only the owner decides.
    Host,
}

/// What waiting `device` asked for, if `caller` may decide it: an admin
/// of the project it asks to join, the member (or owner) it would be a
/// device of, or the owner for the host itself.
fn asked(
    host: &ChamberHost,
    caller: &Caller,
    member: &MemberId,
    device: &DeviceId,
) -> Result<Asked> {
    let entry = host
        .members
        .waiting(None)
        .into_iter()
        .find(|w| &w.device == device)
        .ok_or_else(not_found)?;
    match (entry.project, entry.member) {
        (Some(project), _) => {
            authorize(caller, Some(&project), Action::Admin)?;
            Ok(Asked::Join(project))
        }
        (None, Some(theirs)) if &theirs == member || host.directory.is_owner(member) => {
            Ok(Asked::Device(theirs))
        }
        (None, None) if host.directory.is_owner(member) => Ok(Asked::Host),
        _ => Err(not_found().into()),
    }
}

/// `admit`: let a waiting device in after the codes matched (§2.5).
fn admit(
    host: &ChamberHost,
    caller: &Caller,
    member: &MemberId,
    device: &DeviceId,
) -> Result<Value> {
    let asked = asked(host, caller, member, device)?;
    let admitted = host.members.admit(device)?;
    announce_waiting_ended(host, admitted.project.as_ref(), device);
    match &asked {
        Asked::Join(project) => {
            let event = ProjectEvent::MemberJoined {
                member: admitted.member.clone(),
                invite: admitted.invite.clone(),
            };
            host.record(project, member, event);
            tell_engine(host, project, RosterChange::Joined(admitted.member.clone()));
        }
        Asked::Device(theirs) => {
            for project in host.directory.projects_of(theirs) {
                let event = ProjectEvent::DeviceAdded {
                    member: theirs.clone(),
                    device: device.clone(),
                };
                host.record(&project, member, event);
            }
        }
        // In no project yet: nothing to record in any project's stream.
        Asked::Host => {}
    }
    let mut entry = AuditEntry::new(member, "admitted");
    if let Asked::Join(project) = &asked {
        entry = entry.project(project);
    }
    host.audit(entry.details(json!({ "member": admitted.member.id, "device": device })));
    if let Some(joined) = host.members.member_of(device) {
        host.let_in(device, &joined);
    }
    Ok(json!({ "member": admitted.member }))
}

/// `deny`: turn a waiting device away; its session closes.
fn deny(
    host: &ChamberHost,
    caller: &Caller,
    member: &MemberId,
    device: &DeviceId,
) -> Result<Value> {
    let asked = asked(host, caller, member, device)?;
    let denied = host.members.deny(device)?;
    announce_waiting_ended(host, denied.project.as_ref(), device);
    let mut entry = AuditEntry::new(member, "denied");
    if let Asked::Join(project) = &asked {
        entry = entry.project(project);
    }
    host.audit(entry.details(json!({ "device": device })));
    host.close_device(device, close::DENIED, "denied", "You weren't let in.");
    Ok(json!({}))
}

/// `setRole` (§4.1): never one's own, never the owner's; admins give up to
/// approver and can't change another admin; only the owner makes admins.
fn set_role(
    host: &ChamberHost,
    caller: &Caller,
    member: &MemberId,
    project: &str,
    target: &MemberId,
    role: Role,
) -> Result<Value> {
    authorize(caller, Some(project), Action::Admin)?;
    let mine = visible(&host.directory, member, project)?;
    if target == member {
        return Err(
            ChamberError::new(ErrorCode::Forbidden, "Nobody can change their own role.").into(),
        );
    }
    let theirs = host.directory.role(target, project).ok_or_else(not_found)?;
    outranks(mine, theirs)?;
    let policy = host.shared.get(project).ok_or_else(not_found)?.policy;
    may_grant(mine, role, &policy)?;
    host.members.set_role(project, target, role)?;
    host.record(
        project,
        member,
        ProjectEvent::RoleChanged {
            member: target.clone(),
            role,
        },
    );
    host.audit(
        AuditEntry::new(member, "roleChanged")
            .project(project)
            .details(json!({ "member": target, "role": role })),
    );
    tell_engine(
        host,
        project,
        RosterChange::RoleChanged {
            member: target.clone(),
            role,
        },
    );
    let notice = json!({ "t": "notice", "code": "roleChanged", "message": "Your role changed.", "project": project, "role": role });
    host.to_member(target, notice);
    Ok(json!({}))
}

/// `removeMember`: their sessions close at once (§2.7).
fn remove_member(
    host: &ChamberHost,
    caller: &Caller,
    member: &MemberId,
    project: &str,
    target: &MemberId,
) -> Result<Value> {
    authorize(caller, Some(project), Action::Admin)?;
    let mine = visible(&host.directory, member, project)?;
    if target == member {
        return Err(ChamberError::new(ErrorCode::Forbidden, "Leave the project instead.").into());
    }
    let theirs = host.directory.role(target, project).ok_or_else(not_found)?;
    outranks(mine, theirs)?;
    host.members.remove_from_project(project, target)?;
    host.record(
        project,
        member,
        ProjectEvent::MemberRemoved {
            member: target.clone(),
        },
    );
    host.audit(
        AuditEntry::new(member, "memberRemoved")
            .project(project)
            .details(json!({ "member": target })),
    );
    tell_engine(host, project, RosterChange::Removed(target.clone()));
    host.out_of_project(target, project, "removed", Some(member));
    Ok(json!({}))
}

/// `disconnectMember`: their sessions close now, and they stay a member, to
/// come back when they reconnect. Who may is as for removing (§4.1).
fn disconnect_member(
    host: &ChamberHost,
    caller: &Caller,
    member: &MemberId,
    project: &str,
    target: &MemberId,
) -> Result<Value> {
    authorize(caller, Some(project), Action::Admin)?;
    let mine = visible(&host.directory, member, project)?;
    if target == member {
        return Err(
            ChamberError::new(ErrorCode::Forbidden, "Nobody can disconnect themselves.").into(),
        );
    }
    let theirs = host.directory.role(target, project).ok_or_else(not_found)?;
    outranks(mine, theirs)?;
    host.audit(
        AuditEntry::new(member, "memberDisconnected")
            .project(project)
            .details(json!({ "member": target })),
    );
    host.disconnect(target, member);
    Ok(json!({}))
}

/// Revoke `project`'s open invites as it stops being shared; whoever waits
/// on one is turned away. Answers their ids, for the audit log.
pub(super) fn revoke_open_invites(host: &ChamberHost, project: &str) -> Result<Vec<String>> {
    let open: Vec<String> = host
        .members
        .invites(Some(project))
        .into_iter()
        .filter(|i| i.revoked.is_none())
        .map(|i| i.id)
        .collect();
    let project_id = project.to_owned();
    for invite in &open {
        let waiting = waiting_on(host, invite);
        host.members.revoke_invite(invite)?;
        for device in waiting {
            announce_waiting_ended(host, Some(&project_id), &device);
            host.close_device(
                &device,
                close::DENIED,
                "inviteRevoked",
                "The invite was revoked.",
            );
        }
    }
    Ok(open)
}

/// `revokeDevice`: one's own, or as an admin of a project its member is in
/// (never the owner's). Its sessions close at once (§2.7).
fn revoke_device(host: &ChamberHost, member: &MemberId, device: &DeviceId) -> Result<Value> {
    let owner = host.members.member_of(device).ok_or_else(not_found)?;
    if &owner.id != member {
        let projects = host.directory.projects_of(&owner.id);
        let shared: Vec<String> = projects
            .iter()
            .filter(|p| host.directory.role(member, p).is_some())
            .cloned()
            .collect();
        if shared.is_empty() {
            return Err(not_found().into());
        }
        let admin = shared.iter().any(|p| {
            let (mine, theirs) = (host.directory.role(member, p), host.directory.role(&owner.id, p));
            matches!((mine, theirs), (Some(m), Some(t)) if m >= Role::Admin && outranks(m, t).is_ok())
        });
        if !admin {
            return Err(forbidden(Role::Admin).into());
        }
    }
    host.members.revoke_device(device)?;
    for project in host.directory.projects_of(&owner.id) {
        let event = ProjectEvent::DeviceRevoked {
            member: owner.id.clone(),
            device: device.clone(),
        };
        host.record(&project, member, event);
    }
    host.audit(
        AuditEntry::new(member, "deviceRevoked")
            .details(json!({ "member": owner.id, "device": device })),
    );
    host.close_device(
        device,
        close::REVOKED,
        "revoked",
        "This device was revoked.",
    );
    Ok(json!({}))
}

fn set_policy(
    host: &ChamberHost,
    member: &MemberId,
    project: &str,
    policy: ProjectPolicy,
) -> Result<Value> {
    if host.shared.set_policy(project, policy.clone())?.is_none() {
        return Err(not_found().into());
    }
    host.record(
        project,
        member,
        ProjectEvent::PolicyChanged {
            policy: policy.clone(),
        },
    );
    host.audit(AuditEntry::new(member, "policyChanged").project(project));
    if let Err(e) = host
        .engine
        .share_project(project, host.roster(project), policy)
    {
        tracing::debug!("the engine didn't take the new policy: {e:#}");
    }
    Ok(json!({}))
}

/// Admins act only on people below admin; the owner on anyone but themselves.
fn outranks(mine: Role, theirs: Role) -> Result<()> {
    if theirs == Role::Owner {
        return Err(ChamberError::new(
            ErrorCode::Forbidden,
            "Nobody can change or remove the owner.",
        )
        .into());
    }
    if theirs >= Role::Admin && mine < Role::Owner {
        return Err(
            ChamberError::new(ErrorCode::Forbidden, "Only the owner can change an admin.").into(),
        );
    }
    Ok(())
}

/// Devices waiting on `invite`.
fn waiting_on(host: &ChamberHost, invite: &str) -> Vec<DeviceId> {
    host.members
        .waiting(None)
        .into_iter()
        .filter(|w| w.invite.as_deref() == Some(invite))
        .map(|w| w.device)
        .collect()
}

/// Tell the engine, so agents hear about it at their next step (§8.3).
fn tell_engine(host: &ChamberHost, project: &str, change: RosterChange) {
    if let Err(e) = host.engine.update_roster(project, change) {
        tracing::debug!("the engine didn't take a roster change: {e:#}");
    }
}
