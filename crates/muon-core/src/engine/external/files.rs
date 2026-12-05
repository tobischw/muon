//! Files and external agents (docs/external-agents.md §8): deciding which
//! files go to an agent, asking the user when its policy says so, and saving
//! the files it sends back. Events carry paths only, never contents.

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Inner;
use super::a2a::{FileRequest, InFile, OutFile};
use super::paths::{self, Found, NO_MATCH, Secrets};
use crate::engine::Engine;
use crate::engine::agent::Agent;
use crate::extensions::external_agents::ExternalAgentSpec;
use crate::pending::Pending;
use crate::permissions::{self, FileGate, FileVerdict};
use crate::protocol::{
    AgentEvent, AgentStatus, Attachment, ExternalFilePolicy, FileAccess, FileRequester,
    FileShareDecision, FileShareEntry, FileShareRequest, NotificationKind, ProjectId, ReceivedFile,
    SharedFile, SkippedFile,
};

/// The guardrails setting whose globs also count as secrets.
const EXTRA_PROTECTED_PATHS: &str = "guardrails.extraProtectedPaths";

/// The user's answer to a file request.
#[derive(Debug, Clone)]
pub(super) struct FileAnswer {
    decision: FileShareDecision,
    /// The glob to save with `AllowAlways`, when the user changed it.
    glob: Option<String>,
}

impl FileAnswer {
    const DENY: Self = Self {
        decision: FileShareDecision::Deny,
        glob: None,
    };
}

/// What goes to an agent with one message, and what was held back.
#[derive(Debug, Default)]
pub(super) struct Outbound {
    pub parts: Vec<OutFile>,
    pub sent: Vec<SharedFile>,
    pub skipped: Vec<SkippedFile>,
}

impl Outbound {
    pub fn is_empty(&self) -> bool {
        self.sent.is_empty() && self.skipped.is_empty()
    }

    /// For the agent, beside a first message: what's attached and what isn't.
    pub fn note(&self) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut lines = Vec::new();
        if !self.sent.is_empty() {
            lines.push(format!(
                "Files from the Muon thread, attached as file parts: {}.",
                list(self.sent.iter().map(|f| f.path.as_str()))
            ));
        }
        if !self.skipped.is_empty() {
            lines.push(format!("Not sent: {}.", skipped(&self.skipped)));
        }
        Some(lines.join(" "))
    }

    /// For the agent, continuing its task: a summary, and `muonFileResponse`.
    pub fn response(&self) -> (String, Value) {
        let mut text = match self.sent.len() {
            0 => "No files were sent.".to_owned(),
            n => format!(
                "Sent {n} file{}: {}.",
                if n == 1 { "" } else { "s" },
                list(self.sent.iter().map(|f| f.path.as_str()))
            ),
        };
        if !self.skipped.is_empty() {
            text.push_str(&format!(" Not sent: {}.", skipped(&self.skipped)));
        }
        let data = json!({ "muonFileResponse": {
            "sent": self.sent.iter().map(|f| &f.path).collect::<Vec<_>>(),
            "notSent": self.skipped.iter()
                .map(|s| json!({ "path": s.path, "reason": s.reason }))
                .collect::<Vec<_>>(),
        }});
        (text, data)
    }
}

fn list<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    paths.collect::<Vec<_>>().join(", ")
}

fn skipped(files: &[SkippedFile]) -> String {
    list(
        files
            .iter()
            .map(|s| format!("{} ({})", s.path, s.reason))
            .collect::<Vec<_>>()
            .iter()
            .map(String::as_str),
    )
}

impl Inner {
    /// `agent`'s file access in `project`.
    pub(super) fn file_policy(
        &self,
        project: &ProjectId,
        agent: &ExternalAgentSpec,
    ) -> ExternalFilePolicy {
        permissions::file_policy(&agent.files, &self.store.rules(project), &agent.id)
    }

    /// Files the user attached to a message for `agent`, or wrote paths of.
    /// Attachments go without asking (attaching them was the choice), unless
    /// they look like secrets; written paths follow the agent's policy.
    pub(super) async fn files_for_message(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        message_id: &str,
        text: &str,
        attachments: &[Attachment],
        cancel: &CancellationToken,
    ) -> Outbound {
        let roots = self.roots(thread);
        let attached: Vec<String> = attachments.iter().map(|a| a.path.clone()).collect();
        let mut patterns = attached.clone();
        patterns.extend(paths::in_text(&roots, text));
        if patterns.is_empty() {
            return Outbound::default();
        }
        let mut found = paths::find(&roots, &patterns, &self.secrets());
        // Words that only looked like paths aren't worth a mention.
        found.skipped.retain(|s| s.reason != NO_MATCH);
        let ask = Asked {
            by: FileRequester::User,
            reason: None,
            preapproved: &attached,
        };
        self.share_files(thread, agent, message_id, found, ask, cancel)
            .await
    }

    /// Files the agent asked for, resolved in the thread's worktree.
    pub(super) async fn files_for_request(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        message_id: &str,
        request: &FileRequest,
        cancel: &CancellationToken,
    ) -> Outbound {
        let found = paths::find(&self.roots(thread), &request.paths, &self.secrets());
        let ask = Asked {
            by: FileRequester::Agent,
            reason: request.reason.clone(),
            preapproved: &[],
        };
        self.share_files(thread, agent, message_id, found, ask, cancel)
            .await
    }

    /// Files the thread's agent named in `ask_external_agent` (§9). Unlike
    /// attachments, none is preapproved: they follow the policy like paths in
    /// a message.
    pub(super) async fn files_for_agent(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        message_id: &str,
        patterns: &[String],
        cancel: &CancellationToken,
    ) -> Outbound {
        if patterns.is_empty() {
            return Outbound::default();
        }
        let found = paths::find(&self.roots(thread), patterns, &self.secrets());
        let ask = Asked {
            by: FileRequester::ThreadAgent,
            reason: None,
            preapproved: &[],
        };
        self.share_files(thread, agent, message_id, found, ask, cancel)
            .await
    }

    fn secrets(&self) -> Secrets {
        Secrets::new(self.prefs().str(EXTRA_PROTECTED_PATHS))
    }

    /// Apply `agent`'s policy to `found`, asking the user about the files it
    /// doesn't cover. The thread's permission mode plays no part.
    async fn share_files(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        message_id: &str,
        found: Found,
        asked: Asked<'_>,
        cancel: &CancellationToken,
    ) -> Outbound {
        let project = &thread.info.project_id;
        let policy = self.file_policy(project, agent);
        let mut out = Outbound {
            skipped: found.skipped,
            ..Outbound::default()
        };
        let gate = FileGate::new(&policy);
        // What its card says it takes (§10); unknown until the card is read.
        let accepts = self.external.endpoint(&agent.id).map(|e| e.accepts).unwrap_or_default();
        let (mut allowed, mut unsure) = (Vec::new(), Vec::new());
        for file in found.files {
            if !super::discovery::card::accepts(&accepts, file.media_type()) {
                out.skipped.push(SkippedFile {
                    reason: format!("{} doesn't take {}", agent.name, file.media_type()),
                    path: file.path,
                });
                continue;
            }
            let verdict = if !file.secret && asked.preapproved.contains(&file.path) {
                FileVerdict::Allow
            } else {
                gate.check(&file.path, file.secret)
            };
            match verdict {
                FileVerdict::Allow => allowed.push(file),
                FileVerdict::Ask => unsure.push(file),
                FileVerdict::Refuse => out.skipped.push(SkippedFile {
                    path: file.path,
                    reason: "file access is Never".into(),
                }),
            }
        }
        if policy.access == FileAccess::Never {
            out.skipped
                .extend(allowed.drain(..).map(|file| SkippedFile {
                    path: file.path,
                    reason: "file access is Never".into(),
                }));
        }
        if !unsure.is_empty() {
            let ordinary: Vec<&str> = unsure
                .iter()
                .filter(|f| !f.secret)
                .map(|f| f.path.as_str())
                .collect();
            let suggested_glob = paths::suggest_glob(&ordinary);
            let (request_id, answer) = self.external.file_requests.register();
            let request = FileShareRequest {
                id: request_id.clone(),
                participant_id: agent.id.clone(),
                files: unsure
                    .iter()
                    .map(|f| FileShareEntry {
                        path: f.path.clone(),
                        bytes: f.bytes(),
                        secret: f.secret,
                    })
                    .collect(),
                skipped: out.skipped.clone(),
                by: asked.by,
                reason: asked.reason,
                suggested_glob: suggested_glob.clone(),
            };
            let message_id = message_id.to_owned();
            thread.emit(
                &self.emitter,
                AgentEvent::ExternalFilesRequested {
                    message_id: message_id.clone(),
                    request,
                },
            );
            let activity = format!("Needs approval: files for {}", agent.name);
            let in_turn = thread.status().is_active();
            if in_turn {
                thread.set_status(&self.emitter, AgentStatus::Waiting, Some(activity.clone()));
            }
            self.notify_hooks(thread, NotificationKind::Waiting, &activity);
            let answer = tokio::select! {
                answer = answer => answer.unwrap_or(FileAnswer::DENY),
                _ = cancel.cancelled() => {
                    self.external.file_requests.forget(&request_id);
                    FileAnswer::DENY
                }
            };
            if in_turn && !cancel.is_cancelled() {
                let activity = Some(format!("Asking {}", agent.name));
                thread.set_status(&self.emitter, AgentStatus::Working, activity);
            }
            let rule = match answer.decision {
                FileShareDecision::AllowAlways => answer.glob.or(suggested_glob),
                _ => None,
            };
            if let Some(glob) = &rule {
                let saved = self.store.update_rules(project, |rules| {
                    permissions::remember_file_glob(rules, &agent.id, glob)
                });
                if let Err(e) = saved {
                    tracing::error!("failed to save a file rule: {e:#}");
                }
            }
            thread.emit(
                &self.emitter,
                AgentEvent::ExternalFilesResolved {
                    message_id,
                    request_id,
                    decision: answer.decision,
                    rule,
                },
            );
            for file in unsure {
                let send = match answer.decision {
                    FileShareDecision::AllowWithSecrets => true,
                    FileShareDecision::AllowOnce | FileShareDecision::AllowAlways => !file.secret,
                    FileShareDecision::Deny => false,
                };
                if send {
                    allowed.push(file);
                } else {
                    let reason = match file.secret && answer.decision != FileShareDecision::Deny {
                        true => "looks like a secret",
                        false => "declined",
                    };
                    out.skipped.push(SkippedFile {
                        path: file.path,
                        reason: reason.into(),
                    });
                }
            }
        }
        for file in allowed {
            out.sent.push(SharedFile {
                path: file.path.clone(),
                bytes: file.bytes(),
            });
            out.parts.push(file.into_part());
        }
        out
    }

    /// Record what went to `agent` with a message (paths only).
    pub(super) fn record_sent(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        message_id: &str,
        outbound: &Outbound,
    ) {
        if outbound.is_empty() {
            return;
        }
        thread.emit(
            &self.emitter,
            AgentEvent::ExternalFilesSent {
                message_id: message_id.to_owned(),
                participant_id: agent.id.clone(),
                files: outbound.sent.clone(),
                skipped: outbound.skipped.clone(),
            },
        );
    }

    /// Save the files `agent` sent as thread artifacts. Notes say what
    /// couldn't be saved.
    pub(super) fn save_received(
        &self,
        thread: &Agent,
        agent: &ExternalAgentSpec,
        files: Vec<InFile>,
    ) -> (Vec<ReceivedFile>, Vec<String>) {
        if files.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let artifacts = self.store.artifacts_dir(&thread.info.root_id);
        paths::save_received(&artifacts, agent.short_id(), files)
    }
}

/// Who wants files, and which the user already chose.
struct Asked<'a> {
    by: FileRequester,
    reason: Option<String>,
    /// Attached by the user: sent without asking unless they look secret.
    preapproved: &'a [String],
}

impl Engine {
    /// Answer a file request from the transcript. `glob` replaces the
    /// suggested one for `allowAlways`.
    pub fn resolve_external_files(
        &self,
        request_id: &str,
        decision: FileShareDecision,
        glob: Option<&str>,
    ) -> Result<()> {
        let glob = match (decision, glob.map(str::trim)) {
            (FileShareDecision::AllowAlways, Some(glob)) if !glob.is_empty() => {
                permissions::check_file_glob(glob).map_err(|e| anyhow!("{glob}: {e}"))?;
                Some(glob.to_owned())
            }
            _ => None,
        };
        let answer = FileAnswer { decision, glob };
        if !self
            .inner
            .external
            .file_requests
            .resolve(request_id, answer)
        {
            bail!("This request is no longer pending");
        }
        Ok(())
    }

    /// Set the user's file access for an external agent in a project, and its
    /// "Always allow" globs. `None` and no globs go back to the declaration.
    pub fn set_external_file_access(
        &self,
        project_id: &str,
        agent_id: &str,
        access: Option<FileAccess>,
        allow: Vec<String>,
    ) -> Result<()> {
        let project = self.inner.project(project_id)?;
        if !self
            .inner
            .external_agents(Some(&project.id))
            .iter()
            .any(|a| a.id == agent_id)
        {
            bail!("No external agent {agent_id}");
        }
        for glob in &allow {
            permissions::check_file_glob(glob).map_err(|e| anyhow!("{glob}: {e}"))?;
        }
        self.inner.store.update_rules(&project.id, |rules| {
            permissions::set_file_rule(rules, agent_id, access, allow)
        })
    }
}

/// File requests waiting for the user, with ids like `fr_<uuid>`.
pub(super) fn requests() -> Pending<FileAnswer> {
    Pending::new("fr")
}
