//! Company sign-in on the host (docs/multiplayer/sso.md, protocol §2.10):
//! redeeming the code a device brings back from the browser and enrolling
//! the device, opening projects a rule covers at once, and asking the
//! provider again whether each signed-in person is still there.
//!
//! The host decides who someone is from the provider's ID token alone,
//! checked against the session's nonce; nothing the device says about the
//! person is read.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::Result;
use reqwest::Url;
use serde_json::{Value, json};

use super::ChamberHost;
use crate::chamber::audit::AuditEntry;
use crate::chamber::members::SsoLink;
use crate::chamber::session::close;
use crate::chamber::sso::config::SsoConfig;
use crate::chamber::sso::provider::Provider;
use crate::chamber::sso::rules::{self, Change, Person};
use crate::chamber::sso::tokens::{self, Client};
use crate::chamber::sso::verify::{Expect, Rejected, verify};
use crate::chamber::sso::{self, nonce};
use crate::chamber::{
    ChamberError, DeviceId, Directory, ErrorCode, Member, MemberId, PublicKey, RosterChange,
};
use crate::http_guard;
use crate::protocol::{ProjectEvent, ProjectId, Role, now_ms};

/// How often the host looks for sign-ins that lapsed and checks that are due.
const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// How long a check when someone connects may hold their session up.
pub(super) const CHECK_ON_CONNECT: Duration = Duration::from_secs(10);

/// The host's company sign-in, beside its member book.
#[derive(Default)]
pub(super) struct SsoState {
    /// The provider of the configured issuer, made on first use.
    provider: Mutex<Option<Arc<Provider>>>,
    /// Members being checked right now, so two checks don't race.
    checking: Mutex<HashSet<MemberId>>,
}

/// What a device brings back from the browser (`signIn`).
pub(super) struct SignInRequest {
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
}

impl SignInRequest {
    pub fn from_message(message: &Value) -> Option<Self> {
        let field = |name: &str| {
            message
                .get(name)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty() && v.len() <= 4096)
                .map(str::to_owned)
        };
        Some(Self {
            code: field("code")?,
            verifier: field("verifier")?,
            redirect_uri: field("redirectUri")?,
        })
    }
}

/// Someone signed in.
pub(super) struct SignedIn {
    pub member: Member,
    pub email: Option<String>,
}

/// What a check with the provider found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// Still there; their projects follow the rules.
    Vouched,
    /// Removed from the host.
    Removed,
    /// Nothing to check with, or the provider couldn't be reached.
    Unchecked,
}

impl ChamberHost {
    /// What this host accepts for sign-in; `None` without it, or with a
    /// setting that's wrong (logged, so the host stays up).
    pub(super) fn sso_config(&self) -> Option<SsoConfig> {
        self.engine.sso_config().unwrap_or_else(|e| {
            tracing::warn!("company sign-in is off: {e:#}");
            None
        })
    }

    /// What `welcome` says about sign-in: the issuer, when there is one.
    pub(super) fn sso_welcome(&self) -> Option<Value> {
        self.sso_config().map(|c| json!({ "issuer": c.issuer }))
    }

    fn provider(&self, config: &SsoConfig) -> Arc<Provider> {
        let mut cached = self.sso.provider.lock().expect("provider lock");
        match &*cached {
            Some(provider) if provider.issuer() == config.issuer => provider.clone(),
            _ => {
                let provider = Arc::new(Provider::new(&config.issuer));
                *cached = Some(provider.clone());
                provider
            }
        }
    }

    fn client_secret(&self) -> Option<String> {
        self.engine.store().config().sso.client_secret
    }

    /// Keep `member`'s refresh token for later checks, or forget it.
    fn keep_refresh_token(&self, member: &MemberId, token: Option<String>) {
        let kept = self.engine.store().update_config(|c| match token {
            Some(token) => {
                c.sso.refresh_tokens.insert(member.clone(), token);
            }
            None => {
                c.sso.refresh_tokens.remove(member);
            }
        });
        if let Err(e) = kept {
            tracing::error!("couldn't keep a sign-in's refresh token: {e:#}");
        }
    }

    /// `signIn`: redeem the code the device that proved `key` brought back,
    /// check the ID token against this session's handshake, and enroll the
    /// device as the person it names (sso.md §3).
    pub(super) async fn sign_in(
        &self,
        key: &PublicKey,
        handshake_hash: &[u8; 32],
        request: &SignInRequest,
    ) -> Result<SignedIn> {
        let Some(config) = self.sso_config() else {
            return Err(ChamberError::unsupported("Company sign-in").into());
        };
        let device = key.device_id();
        let refused = |why: String| -> anyhow::Error {
            self.audit(
                AuditEntry::new("host", "ssoRefused")
                    .details(json!({ "device": device, "why": why })),
            );
            ChamberError::new(
                ErrorCode::Invalid,
                "Signing in didn't check out. Try again.",
            )
            .into()
        };
        if !is_loopback_redirect(&request.redirect_uri) {
            return Err(refused("the redirect isn't to this computer".into()));
        }
        let provider = self.provider(&config);
        let secret = self.client_secret();
        let client = Client {
            id: &config.client_id,
            secret: secret.as_deref(),
        };
        let redeemed = tokens::redeem(
            &provider,
            client,
            &request.code,
            &request.verifier,
            &request.redirect_uri,
        )
        .await
        .map_err(|e| refused(e.to_string()))?;
        let id_token = redeemed
            .id_token
            .ok_or_else(|| refused("the provider sent no ID token".into()))?;
        let session_nonce = nonce(handshake_hash);
        let expect = Expect {
            issuer: &config.issuer,
            client_id: &config.client_id,
            nonce: Some(&session_nonce),
            groups_claim: &config.groups_claim,
        };
        let identity = verify(&provider, &id_token, &expect)
            .await
            .map_err(|e| refused(e.to_string()))?;
        let person = Person::from(&identity);
        if let Err(why) = rules::admits(&config, &person) {
            self.audit(AuditEntry::new("host", "ssoRefused").details(json!({
                "device": device, "subject": identity.subject, "email": identity.email,
                "why": why.to_string(),
            })));
            return Err(ChamberError::new(
                ErrorCode::NotAdmitted,
                format!("Your account can't use {}.", self.name),
            )
            .into());
        }
        let link = SsoLink {
            issuer: identity.issuer.clone(),
            subject: identity.subject.clone(),
            email: identity.email.clone(),
            person,
            checked: now_ms(),
            joined: BTreeMap::new(),
            picture_tried: false,
        };
        let name = identity.display_name().unwrap_or_default();
        let enrolled = self.members.enroll(key, link, &name)?;
        if let (true, Some(address)) = (config.pictures, &identity.picture) {
            self.adopt_account_picture(&enrolled.member.id, address)
                .await;
        }
        if redeemed.refresh_token.is_some() {
            self.keep_refresh_token(&enrolled.member.id, redeemed.refresh_token);
        }
        self.audit(
            AuditEntry::new(&enrolled.member.id, "ssoSignedIn").details(json!({
                "device": device, "issuer": identity.issuer, "subject": identity.subject,
                "email": identity.email, "newMember": enrolled.new_member,
            })),
        );
        Ok(SignedIn {
            // With the picture their account gave them, if it did.
            member: self.members.member_of(&device).unwrap_or(enrolled.member),
            email: identity.email,
        })
    }

    /// `signOut`: forget this device. The person's other devices stay.
    pub(super) fn sign_out(&self, member: &MemberId, device: &DeviceId) -> Result<()> {
        if self.members.sso_link(member).is_none() {
            return Err(ChamberError::new(
                ErrorCode::Invalid,
                "This device didn't sign in with your company.",
            )
            .into());
        }
        self.members.forget_device(device)?;
        if self.members.devices_of(member).is_empty() {
            self.keep_refresh_token(member, None);
        }
        self.audit(AuditEntry::new(member, "ssoSignedOut").details(json!({ "device": device })));
        Ok(())
    }

    /// What the rules let `member` open without asking: the shared
    /// projects they aren't in, each with its role.
    pub(super) fn rule_roles(&self, member: &MemberId) -> BTreeMap<ProjectId, Role> {
        let (Some(config), Some(link)) = (self.sso_config(), self.members.sso_link(member)) else {
            return BTreeMap::new();
        };
        if link.issuer != config.issuer {
            return BTreeMap::new();
        }
        rules::entitlements(&config, &link.person, &self.shared.ids())
            .into_iter()
            .filter(|(project, _)| self.directory.role(member, project).is_none())
            .map(|(project, e)| (project, e.role))
            .collect()
    }

    /// `requestJoin` for a project a rule covers: in at once, with the
    /// rule's role. `None` when no rule covers it, so they ask as usual.
    pub(super) fn join_by_rule(&self, member: &Member, project: &str) -> Result<Option<Value>> {
        let Some(role) = self.rule_roles(&member.id).get(project).copied() else {
            return Ok(None);
        };
        let info = self.members.join_by_rule(&member.id, project, role)?;
        self.record(
            project,
            &member.id,
            ProjectEvent::MemberJoined {
                member: info.clone(),
                invite: None,
            },
        );
        self.tell_roster(project, RosterChange::Joined(info));
        let rule = self
            .sso_config()
            .and_then(|c| {
                let link = self.members.sso_link(&member.id)?;
                rules::entitlements(&c, &link.person, &[project.to_owned()])
                    .get(project)
                    .map(|e| c.rules[e.rule].describe())
            })
            .unwrap_or_default();
        self.audit(
            AuditEntry::new(&member.id, "ssoJoined")
                .project(project)
                .details(json!({ "role": role, "rule": rule })),
        );
        Ok(Some(self.member_card(member)))
    }

    /// Whether `device`'s sign-in ran out: it signs in again to go on.
    pub(super) fn sign_in_lapsed(&self, device: &DeviceId) -> bool {
        let Some(at) = self.members.signed_in(device) else {
            return false;
        };
        self.sso_config()
            .is_some_and(|c| now_ms().saturating_sub(at) > c.session().as_millis() as u64)
    }

    /// Whether `member` signed in and is due a check with the provider.
    pub(super) fn check_due(&self, member: &MemberId) -> bool {
        let (Some(config), Some(link)) = (self.sso_config(), self.members.sso_link(member)) else {
            return false;
        };
        now_ms().saturating_sub(link.checked) >= config.recheck().as_millis() as u64
    }

    /// End the sessions whose sign-in ran out, and ask the provider about
    /// everyone who signed in, due or not.
    pub async fn check_signed_in_now(&self) -> Vec<(MemberId, Checked)> {
        self.end_lapsed_sessions();
        let mut found = Vec::new();
        for member in self.members.sso_members() {
            found.push((member.clone(), self.recheck(&member).await));
        }
        found
    }

    /// Ask the provider whether `member` is still there (sso.md §6), and
    /// bring their projects in line with the rules.
    pub(super) async fn recheck(&self, member: &MemberId) -> Checked {
        if !self
            .sso
            .checking
            .lock()
            .expect("checking lock")
            .insert(member.clone())
        {
            return Checked::Unchecked;
        }
        let checked = self.check(member).await;
        self.sso
            .checking
            .lock()
            .expect("checking lock")
            .remove(member);
        checked
    }

    async fn check(&self, member: &MemberId) -> Checked {
        let (Some(config), Some(link)) = (self.sso_config(), self.members.sso_link(member)) else {
            return Checked::Unchecked;
        };
        if link.issuer != config.issuer {
            self.deprovision(member, "the host trusts another provider now");
            return Checked::Removed;
        }
        let Some(refresh_token) = self
            .engine
            .store()
            .config()
            .sso
            .refresh_tokens
            .get(member)
            .cloned()
        else {
            return Checked::Unchecked;
        };
        let provider = self.provider(&config);
        let secret = self.client_secret();
        let client = Client {
            id: &config.client_id,
            secret: secret.as_deref(),
        };
        let refreshed = match tokens::refresh(&provider, client, &refresh_token).await {
            Ok(refreshed) => refreshed,
            Err(e) if e.is_invalid_grant() => {
                self.deprovision(member, "the provider no longer vouches for them");
                return Checked::Removed;
            }
            Err(e) => {
                tracing::info!("couldn't check {member} with the provider: {e}");
                return Checked::Unchecked;
            }
        };
        if refreshed.refresh_token.is_some() {
            self.keep_refresh_token(member, refreshed.refresh_token);
        }
        let (person, email) = match refreshed.id_token {
            // Some providers answer a refresh without a new ID token: the
            // refresh itself says they're still there.
            None => (link.person.clone(), link.email.clone()),
            Some(id_token) => {
                let expect = Expect {
                    issuer: &config.issuer,
                    client_id: &config.client_id,
                    nonce: None,
                    groups_claim: &config.groups_claim,
                };
                match verify(&provider, &id_token, &expect).await {
                    Ok(identity) if identity.subject == link.subject => {
                        (Person::from(&identity), identity.email)
                    }
                    Ok(_) => {
                        self.deprovision(member, "the provider named someone else");
                        return Checked::Removed;
                    }
                    Err(Rejected::Provider(e)) => {
                        tracing::info!("couldn't check {member} with the provider: {e}");
                        return Checked::Unchecked;
                    }
                    Err(e) => {
                        tracing::warn!(
                            "the provider's refreshed token for {member} didn't check out: {e}"
                        );
                        return Checked::Unchecked;
                    }
                }
            }
        };
        if let Err(why) = rules::admits(&config, &person) {
            self.deprovision(member, &why.to_string());
            return Checked::Removed;
        }
        let entitled: BTreeMap<ProjectId, Role> =
            rules::entitlements(&config, &person, &self.shared.ids())
                .into_iter()
                .map(|(p, e)| (p, e.role))
                .collect();
        let (changes, still) =
            rules::reconcile(&link.joined, &self.members.roles_of(member), &entitled);
        let updated = self.members.update_sso(member, |l| {
            l.person = person;
            l.email = email;
            l.checked = now_ms();
            l.joined = still;
        });
        if let Err(e) = updated {
            tracing::error!("couldn't save a check of {member}: {e:#}");
        }
        for change in &changes {
            self.apply(member, change);
        }
        if !changes.is_empty() {
            let changed: Vec<Value> = changes.iter().map(describe).collect();
            self.audit(
                AuditEntry::new("host", "ssoRechecked")
                    .details(json!({ "member": member, "changes": changed })),
            );
        }
        Checked::Vouched
    }

    /// Carry out one change a check found.
    fn apply(&self, member: &MemberId, change: &Change) {
        let owner = self.owner().id;
        match change {
            Change::Leave(project) => {
                if let Err(e) = self.members.remove_from_project(project, member) {
                    tracing::error!("couldn't take {member} out of {project}: {e:#}");
                    return;
                }
                let event = ProjectEvent::MemberRemoved {
                    member: member.clone(),
                };
                self.record(project, &owner, event);
                self.tell_roster(project, RosterChange::Removed(member.clone()));
                self.engine.turn_member_left(member);
                self.left_project(member, project, "removed");
            }
            Change::SetRole(project, role) => {
                if let Err(e) = self.members.set_role(project, member, *role) {
                    tracing::error!("couldn't change {member}'s role in {project}: {e:#}");
                    return;
                }
                let event = ProjectEvent::RoleChanged {
                    member: member.clone(),
                    role: *role,
                };
                self.record(project, &owner, event);
                self.tell_roster(
                    project,
                    RosterChange::RoleChanged {
                        member: member.clone(),
                        role: *role,
                    },
                );
                let notice = json!({ "t": "notice", "code": "roleChanged", "message": "Your role changed.", "project": project, "role": role });
                self.to_member(member, notice);
            }
        }
    }

    /// Remove `member` from the host: the provider no longer vouches for
    /// them, or the host's rules no longer let them in (sso.md §6).
    fn deprovision(&self, member: &MemberId, why: &str) {
        let projects = self.directory.projects_of(member);
        if let Err(e) = self.members.remove_from_host(member) {
            tracing::error!("couldn't remove {member}: {e:#}");
            return;
        }
        let owner = self.owner().id;
        for project in projects {
            let event = ProjectEvent::MemberRemoved {
                member: member.clone(),
            };
            self.record(&project, &owner, event);
            self.tell_roster(&project, RosterChange::Removed(member.clone()));
        }
        self.engine.turn_member_left(member);
        self.keep_refresh_token(member, None);
        self.audit(
            AuditEntry::new("host", "ssoDeprovisioned")
                .details(json!({ "member": member, "why": why })),
        );
        let message = format!("Your account no longer has access to {}.", self.name);
        self.close_member(member, close::REVOKED, "removed", &message);
    }

    fn tell_roster(&self, project: &str, change: RosterChange) {
        if let Err(e) = self.engine.update_roster(project, change) {
            tracing::debug!("the engine didn't take a roster change: {e:#}");
        }
    }

    /// End sessions whose sign-in lapsed, and check the people connected
    /// whose check is due.
    async fn sweep(&self) {
        self.end_lapsed_sessions();
        let mut due: Vec<MemberId> = self
            .open_sessions()
            .into_iter()
            .filter_map(|(_, member)| member)
            .filter(|member| self.check_due(member))
            .collect();
        due.sort();
        due.dedup();
        for member in due {
            self.recheck(&member).await;
        }
    }

    /// End the sessions of devices whose sign-in ran out. Ended, not
    /// refused: the device reconnects, hears it should sign in again, and
    /// is back once it has.
    fn end_lapsed_sessions(&self) {
        for (device, member) in self.open_sessions() {
            if member.is_some() && self.sign_in_lapsed(&device) {
                let message = format!("Sign in again to keep using {}.", self.name);
                self.close_device(&device, close::NORMAL, "signInAgain", &message);
            }
        }
    }

    fn open_sessions(&self) -> Vec<(DeviceId, Option<MemberId>)> {
        let sessions = self.sessions.lock().expect("sessions lock");
        sessions
            .values()
            .map(|s| (s.device.clone(), s.member.clone()))
            .collect()
    }
}

/// Sweep for lapsed sign-ins and due checks while the host is open.
pub(super) async fn keep_checking(host: Weak<ChamberHost>) {
    let mut every = tokio::time::interval(SWEEP_EVERY);
    every.tick().await;
    loop {
        every.tick().await;
        let Some(host) = host.upgrade() else { return };
        host.sweep().await;
    }
}

/// A redirect URI the client's own listener answers: plain http to this
/// computer (RFC 8252 §7.3).
fn is_loopback_redirect(uri: &str) -> bool {
    Url::parse(uri).is_ok_and(|u| u.scheme() == "http" && http_guard::is_loopback_url(&u))
        && sso::secure_url(uri).is_ok()
}

fn describe(change: &Change) -> Value {
    match change {
        Change::Leave(project) => json!({ "left": project }),
        Change::SetRole(project, role) => json!({ "project": project, "role": role }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_redirect_to_this_computer_is_taken() {
        assert!(is_loopback_redirect("http://127.0.0.1:53682/callback"));
        assert!(is_loopback_redirect("http://localhost:8765/callback"));
        assert!(!is_loopback_redirect("https://evil.example/callback"));
        assert!(!is_loopback_redirect(
            "http://localhost.evil.example/callback"
        ));
        assert!(!is_loopback_redirect("muon://callback"));
    }

    #[test]
    fn a_sign_in_needs_code_verifier_and_redirect() {
        let full = json!({ "t": "signIn", "id": 1, "code": "c", "verifier": "v", "redirectUri": "http://127.0.0.1:1/callback" });
        assert!(SignInRequest::from_message(&full).is_some());
        let missing = json!({ "t": "signIn", "id": 1, "code": "c", "verifier": "" });
        assert!(SignInRequest::from_message(&missing).is_none());
    }
}
