//! Extension commands and permission presets.
//!
//! Commands run only when the user picks one: they aren't tools, so agents
//! can't invoke them. A `shell` command runs in the active thread's worktree
//! (or the project) under the bash tool's time limit; a `prompt` command sends
//! its text to the active thread, or starts a thread. The UI asks first for
//! commands marked `confirm`, and handles `panel` and `code` commands and
//! prompts the user edits first (`send: false`) itself.

mod shell;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};

use super::agent::Agent;
use super::{Engine, NewMessage, NewThread};
use crate::permissions::{self, ProjectRules, Rule};
use crate::preferences::keys;
use crate::protocol::{
    AgentId, CommandAction, CommandContribution, CommandCwd, ExtensionCommandOutput, MessageMode,
    PresetContribution, Project,
};

/// Where a command was chosen: the active agent's thread, if any, and the project.
struct Origin {
    thread: Option<Arc<Agent>>,
    project: Project,
}

impl Engine {
    /// Run an extension's `shell` command (`command_id` is its own id, not
    /// qualified). `agent_id` is the active agent, if any: the command runs in
    /// its thread's worktree. Without one, `project_id` names the project.
    pub async fn extension_run_command(
        &self,
        id: &str,
        command_id: &str,
        agent_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<ExtensionCommandOutput> {
        let Origin { thread, project } = self.command_origin(agent_id, project_id)?;
        let command = self.find_command(&project, id, command_id)?;
        let CommandAction::Shell {
            command: line, cwd, ..
        } = &command.action
        else {
            bail!("{} isn't a shell command", command.title);
        };
        let thread_cwd = thread.as_ref().map(|t| t.cwd());
        let dir = match (cwd, &thread_cwd) {
            (CommandCwd::Thread, Some(worktree)) => worktree.clone(),
            (CommandCwd::Thread, None) => {
                bail!(
                    "{} runs in a thread's worktree. Select a thread first.",
                    command.title
                )
            }
            (CommandCwd::Project, _) => project.path.clone().into(),
        };
        let worktree = thread_cwd.unwrap_or_else(|| project.path.clone().into());
        // `MUON_EXTENSION_PATH` and the extension's `MUON_SETTING_*` values.
        let extension_env = self
            .inner
            .extensions()
            .extension(id)
            .map(|e| e.shell_env(self.inner.prefs().values()))
            .unwrap_or_default();
        let worktree = worktree.to_string_lossy();
        let env = [
            ("MUON_PROJECT", project.path.as_str()),
            ("MUON_WORKTREE", worktree.as_ref()),
            (
                "MUON_THREAD",
                thread.as_ref().map_or("", |t| t.info.id.as_str()),
            ),
        ];
        // A command that runs `uvx` gets Muon's copy when the user has none.
        let runtimes: Vec<(String, String)> = self
            .inner
            .runtime_env_for(line, Some(id))
            .await
            .map_err(|e| anyhow!("{}: couldn't set up what it needs. {e}", command.title))?
            .into_iter()
            .map(|(k, v)| (k, v.to_string_lossy().into_owned()))
            .collect();
        let env: Vec<(&str, &str)> = env
            .into_iter()
            .chain(extension_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .chain(runtimes.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .collect();
        let timeout = Duration::from_secs(self.inner.prefs().u64(keys::COMMAND_TIMEOUT));
        shell::run(line, &dir, &env, timeout).await
    }

    /// Send an extension's `prompt` command to the active agent's thread, or
    /// start a thread in `project_id` with it when no agent is active.
    /// Returns the thread that got it.
    pub async fn extension_run_prompt(
        &self,
        id: &str,
        command_id: &str,
        agent_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<AgentId> {
        let Origin { thread, project } = self.command_origin(agent_id, project_id)?;
        let command = self.find_command(&project, id, command_id)?;
        let CommandAction::Prompt { text, .. } = &command.action else {
            bail!("{} isn't a prompt command", command.title);
        };
        let text = fill_prompt(text, thread.as_ref().map(|t| t.title()).as_deref());
        match thread {
            Some(thread) => {
                self.send_message(&thread.info.id, NewMessage::new(&text, MessageMode::Queue))?;
                Ok(thread.info.id.clone())
            }
            None => {
                let options = self.inner.project_options(&project);
                self.create_thread(NewThread::new(&project.id, &text, options))
                    .await
            }
        }
    }

    /// Add a preset's patterns to the project's rules, merged as a union.
    pub fn extension_apply_preset(
        &self,
        id: &str,
        preset_id: &str,
        project_id: &str,
    ) -> Result<()> {
        let inner = &self.inner;
        let project = inner.project(project_id)?;
        let extensions = inner.extensions().effective(Some(&project.id));
        let preset = extensions
            .presets()
            .iter()
            .find(|p| p.extension_id == id && p.preset.id == preset_id)
            .ok_or_else(|| anyhow!("{id} has no active preset {preset_id}"))?;
        let mut invalid = None;
        inner.store.update_rules(&project.id, |rules| {
            apply_preset(rules, &preset.preset).unwrap_or_else(|e| {
                invalid = Some(e);
                false
            })
        })?;
        match invalid {
            Some(message) => bail!(message),
            None => Ok(()),
        }
    }

    fn command_origin(&self, agent_id: Option<&str>, project_id: Option<&str>) -> Result<Origin> {
        let thread = agent_id
            .map(|agent| self.inner.thread_of(agent))
            .transpose()?;
        let project_id = match (&thread, project_id) {
            (Some(thread), _) => thread.info.project_id.as_str(),
            (None, Some(project_id)) => project_id,
            (None, None) => bail!("Open a project or a thread to run this command"),
        };
        let project = self.inner.project(project_id)?;
        Ok(Origin { thread, project })
    }

    /// One of the commands active in `project`.
    fn find_command(
        &self,
        project: &Project,
        id: &str,
        command_id: &str,
    ) -> Result<CommandContribution> {
        let qualified = format!("{id}.{command_id}");
        let extensions = self.inner.extensions().effective(Some(&project.id));
        extensions
            .ui()
            .commands
            .iter()
            .find(|c| c.id == qualified)
            .cloned()
            .ok_or_else(|| anyhow!("No active extension has the command {qualified}"))
    }
}

/// A prompt command's text with what it names filled in: `{{thread.title}}`
/// is the thread it goes to (empty when it starts one).
fn fill_prompt(text: &str, thread_title: Option<&str>) -> String {
    text.replace("{{thread.title}}", thread_title.unwrap_or_default())
}

/// Add `preset`'s rules to `rules`. Returns whether anything was new, or an
/// error naming a pattern broader than the user could have allowed themselves.
fn apply_preset(rules: &mut ProjectRules, preset: &PresetContribution) -> Result<bool, String> {
    if let Some(bad) = preset
        .commands
        .iter()
        .find(|p| !permissions::is_offerable_rule(p))
    {
        return Err(format!(
            "The preset {} allows `{bad}`, which is too broad",
            preset.title
        ));
    }
    let mut changed = false;
    for pattern in &preset.commands {
        changed |= permissions::remember(rules, &Rule::Command(pattern.clone()));
    }
    if preset.allow_edits {
        changed |= permissions::remember(rules, &Rule::Edits);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(commands: &[&str], allow_edits: bool, detect: Option<&str>) -> PresetContribution {
        PresetContribution {
            id: "node".into(),
            title: "Node".into(),
            description: "pnpm scripts".into(),
            commands: commands.iter().map(|c| c.to_string()).collect(),
            allow_edits,
            detect_file: detect.map(str::to_owned),
        }
    }

    #[test]
    fn prompts_name_the_thread() {
        let text = "Push it as feature/<the title, \"{{thread.title}}\">";
        assert_eq!(
            fill_prompt(text, Some("Fix login")),
            "Push it as feature/<the title, \"Fix login\">"
        );
        assert_eq!(fill_prompt("{{thread.title}}!", None), "!");
    }

    #[test]
    fn presets_merge_as_a_union() {
        let mut rules = ProjectRules {
            commands: vec!["pnpm test *".into(), "make lint".into()],
            ..Default::default()
        };
        let node = preset(&["pnpm test *", "pnpm build *"], true, None);
        assert_eq!(apply_preset(&mut rules, &node), Ok(true));
        assert_eq!(rules.commands, ["pnpm test *", "make lint", "pnpm build *"]);
        assert!(rules.allow_edits);
        assert_eq!(apply_preset(&mut rules, &node), Ok(false));
    }

    #[test]
    fn presets_with_broad_patterns_are_refused() {
        let mut rules = ProjectRules::default();
        let broad = preset(&["pnpm test *", "bash *"], false, None);
        let error = apply_preset(&mut rules, &broad).unwrap_err();
        assert!(error.contains("`bash *`"), "{error}");
        assert!(rules.commands.is_empty());
    }
}
