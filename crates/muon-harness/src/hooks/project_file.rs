//! A project's own command hooks: `hooks` in `.muon/hooks.json` (Muon's tool
//! names), `.claude/settings.json` and `.claude/settings.local.json` (Claude
//! Code's, mapped to Muon's), all in Claude Code's `hooks.json` shape.
//!
//! Anyone who can commit to the repository can edit these files, so a file's
//! hooks run only after the user approves them for the project. A decision
//! covers the `hooks` value exactly as written, and the repository's scripts
//! its commands name ([`scripts`]): if either changes, Muon asks again.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::scripts::{self, Scripts};
use super::{DEFAULT_TIMEOUT, HookAction, HookOrigin, HookSpec, MAX_TIMEOUT, claude_matcher};
use crate::mcp::project_file::Approval;
use crate::protocol::{HookContribution, HookEvent};

/// Where hooks are read from, relative to the project, in the order they run.
const FILES: &[(&str, ToolNames)] = &[
    (".muon/hooks.json", ToolNames::Muon),
    (".claude/settings.json", ToolNames::ClaudeCode),
    (".claude/settings.local.json", ToolNames::ClaudeCode),
];

#[derive(Debug, Clone, Copy)]
enum ToolNames {
    Muon,
    ClaudeCode,
}

/// The user's answer for one file, kept in the project's rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookFileDecision {
    pub file: String,
    /// The `hooks` value the user saw.
    pub definition: Value,
    /// The scripts its commands name, as they were.
    #[serde(default, skip_serializing_if = "Scripts::is_empty")]
    pub scripts: Scripts,
    pub approved: bool,
}

/// A project file that defines hooks.
#[derive(Debug, Clone)]
pub struct ProjectHookFile {
    /// Relative to the project, e.g. `.claude/settings.json`.
    pub file: String,
    pub definition: Value,
    /// Every script its hooks' commands name.
    pub scripts: Scripts,
    pub specs: Vec<HookSpec>,
}

impl ProjectHookFile {
    pub fn approval(&self, decisions: &[HookFileDecision]) -> Approval {
        match decisions.iter().find(|d| {
            d.file == self.file && d.definition == self.definition && d.scripts == self.scripts
        }) {
            Some(decision) if decision.approved => Approval::Approved,
            Some(_) => Approval::Denied,
            None => Approval::Pending,
        }
    }

    /// The hooks as the approval prompt shows them.
    pub fn contributions(&self) -> Vec<HookContribution> {
        self.specs
            .iter()
            .filter_map(|spec| match &spec.action {
                HookAction::Command { command } => Some(HookContribution {
                    event: spec.event,
                    matcher: spec.matcher.clone(),
                    command: command.clone(),
                    timeout_seconds: spec.timeout.as_secs() as u32,
                }),
                HookAction::Code { .. } => None,
            })
            .collect()
    }
}

/// Record the user's answer for `file`, replacing any earlier one.
pub fn decide(decisions: &mut Vec<HookFileDecision>, file: &ProjectHookFile, approved: bool) {
    decisions.retain(|d| d.file != file.file);
    decisions.push(HookFileDecision {
        file: file.file.clone(),
        definition: file.definition.clone(),
        scripts: file.scripts.clone(),
        approved,
    });
}

/// Every project file that defines at least one hook Muon can run. Files
/// that are missing or aren't JSON are skipped.
pub fn read(project: &Path) -> Vec<ProjectHookFile> {
    FILES
        .iter()
        .filter_map(|(file, names)| {
            let text = std::fs::read_to_string(project.join(file)).ok()?;
            let Ok(Value::Object(mut root)) = serde_json::from_str::<Value>(&text) else {
                tracing::warn!("{file} in {} isn't a JSON object", project.display());
                return None;
            };
            let definition = root.remove("hooks")?;
            let specs = specs(project, &definition, *names);
            let scripts = specs.iter().flat_map(|s| s.scripts.clone()).collect();
            (!specs.is_empty()).then(|| ProjectHookFile {
                file: (*file).to_owned(),
                definition,
                scripts,
                specs,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Group {
    #[serde(default)]
    matcher: Option<String>,
    #[serde(default)]
    hooks: Vec<Value>,
}

/// The command hooks in a `hooks` value, with the scripts in `project` they
/// name. Events and hook types Muon doesn't have (`PreCompact`,
/// `"type": "prompt"`) are left out.
fn specs(project: &Path, definition: &Value, names: ToolNames) -> Vec<HookSpec> {
    let Some(events) = definition.as_object() else {
        return Vec::new();
    };
    let mut specs = Vec::new();
    for (event, groups) in events {
        let Ok(event) = serde_json::from_value::<HookEvent>(Value::String(event.clone())) else {
            continue;
        };
        let Ok(groups) = serde_json::from_value::<Vec<Group>>(groups.clone()) else {
            continue;
        };
        for group in groups {
            let matcher = match names {
                ToolNames::Muon => group.matcher.filter(|m| !m.trim().is_empty()),
                ToolNames::ClaudeCode => group.matcher.as_deref().and_then(claude_matcher),
            };
            for hook in &group.hooks {
                if hook.get("type").and_then(Value::as_str) != Some("command") {
                    continue;
                }
                let Some(command) = hook.get("command").and_then(Value::as_str) else {
                    continue;
                };
                let timeout = hook
                    .get("timeout")
                    .and_then(Value::as_u64)
                    .map_or(DEFAULT_TIMEOUT, |s| Duration::from_secs(s.max(1)))
                    .min(MAX_TIMEOUT);
                specs.push(HookSpec {
                    event,
                    matcher: matcher.clone(),
                    origin: HookOrigin::ProjectFile,
                    action: HookAction::Command {
                        command: command.to_owned(),
                    },
                    extension_dir: None,
                    env: Vec::new(),
                    timeout,
                    fail_closed: None,
                    persistent: false,
                    scripts: scripts::referenced(project, [command]),
                });
            }
        }
    }
    specs
}
