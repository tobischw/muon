//! Starting a brand-new project from a prompt: a folder, a git repository, a
//! seed context, and a first thread working directly in the new folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::{Engine, FirstMessage, InPlace, Workspace, new_id, slugify, title_from};
use crate::git;
use crate::preferences::{Prefs, keys};
use crate::protocol::{AgentOptions, AttachmentUpload, NewProject, ProjectContext, now_ms};

impl Engine {
    /// Create a project folder under the projects root, named after `name` or
    /// the prompt, and start a thread on it. Its context is seeded from the
    /// prompt and rebuilt from the real code once the first turn ends.
    ///
    /// The prompt may mention external agents, routed as in
    /// [`Self::create_thread_sharing`]: `share_with` names those the user
    /// agreed to share the thread with. When it mentions only them, they
    /// answer and the thread's agent waits until it's addressed, so the
    /// context is rebuilt after its first turn, whenever that is.
    ///
    /// `attachments` go with the first message, saved into the thread's
    /// artifacts as in [`Self::create_thread`].
    pub async fn create_project(
        &self,
        prompt: &str,
        options: AgentOptions,
        name: Option<&str>,
        share_with: &[String],
        attachments: &[AttachmentUpload],
    ) -> Result<NewProject> {
        // Checked first, so a refused mention leaves no folder behind. A new
        // project has no settings of its own: the global agents apply.
        let routing =
            self.inner
                .plan_mentions(None, None, prompt, !attachments.is_empty(), share_with)?;
        // Saved before the folder exists, so a file that can't be read leaves
        // no half-made project behind. The thread's artifacts live under its
        // id in the store, not in the project, so they don't need it yet.
        let thread_id = new_id("t");
        let message = self.inner.user_message(&thread_id, prompt, attachments)?;
        let title = match attachments.first() {
            Some(file) if prompt.trim().is_empty() => title_from(&file.name),
            _ => title_from(prompt),
        };
        let folder = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(name) => checked_folder_name(name)?,
            None => slugify(&title_from(&without_mentions(prompt))),
        };
        let path = create_unique_dir(&projects_root(&self.inner.prefs()), &folder)?;

        // The first thread works in the new folder itself, on `main`, so the
        // code lands where the user expects it. Without git it works in place.
        let workspace = match git::init_with_commit(&path).await {
            Ok(base) => Workspace {
                cwd: path.clone(),
                branch: Some("main".into()),
                base_sha: Some(base),
                in_place: None,
            },
            Err(e) => {
                tracing::warn!("couldn't initialize git in {}: {e:#}", path.display());
                Workspace {
                    cwd: path.clone(),
                    branch: None,
                    base_sha: None,
                    in_place: Some(InPlace::NotGit),
                }
            }
        };
        let (project, _) = self.register_project(&path).await?;
        self.inner
            .store
            .save_project_context(&project.id, &seed_context(prompt))?;
        self.inner
            .seed_context_after_first_turn
            .lock()
            .expect("seed lock")
            .insert(project.id.clone());

        let first = FirstMessage {
            routing,
            ..message.into()
        };
        let thread_id = self
            .start_thread_in(&project, thread_id, title, first, options, workspace)
            .await?;
        Ok(NewProject { project, thread_id })
    }
}

/// The projects root from settings, with `~` expanded.
fn projects_root(prefs: &Prefs) -> PathBuf {
    let raw = prefs.str(keys::PROJECTS_ROOT);
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    match raw.strip_prefix('~') {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None if raw.is_empty() => home.join("Projects"),
        None => PathBuf::from(raw),
    }
}

/// The prompt without its @-mentions: they say who it's for, not what the
/// project is, so they stay out of its folder name.
fn without_mentions(prompt: &str) -> String {
    prompt
        .lines()
        .map(|line| {
            let words: Vec<&str> = line
                .split_whitespace()
                .filter(|w| !w.starts_with('@'))
                .collect();
            words.join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A folder name the user typed must be a single path component.
fn checked_folder_name(name: &str) -> Result<String> {
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        bail!("\"{name}\" isn't a valid folder name");
    }
    Ok(name.to_owned())
}

/// Create `root/name`, or `root/name-2`, `-3`… if taken. Returns the canonical path.
fn create_unique_dir(root: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(root).with_context(|| format!("Cannot create {}", root.display()))?;
    for n in 1.. {
        let candidate = if n == 1 {
            root.join(name)
        } else {
            root.join(format!("{name}-{n}"))
        };
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate.canonicalize()?),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(e).with_context(|| format!("Cannot create {}", candidate.display()));
            }
        }
    }
    unreachable!("an unbounded range always yields")
}

fn seed_context(prompt: &str) -> ProjectContext {
    let quoted: Vec<String> = prompt
        .trim()
        .lines()
        .map(|line| format!("> {line}"))
        .collect();
    let text = format!(
        "## What this is\n\nA new project, started from this request:\n\n{}\n\n\
         Nothing has been built yet. This document is rebuilt from the code after the first turn.",
        quoted.join("\n")
    );
    ProjectContext {
        text,
        updated_at: now_ms(),
        agent_id: None,
        base_sha: None,
        reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_dirs_get_a_numeric_suffix() {
        let root = tempfile::tempdir().unwrap();
        let first = create_unique_dir(root.path(), "habit-tracker").unwrap();
        let second = create_unique_dir(root.path(), "habit-tracker").unwrap();
        assert!(first.ends_with("habit-tracker"));
        assert!(second.ends_with("habit-tracker-2"));
    }

    #[test]
    fn mentions_stay_out_of_folder_names() {
        let prompt = "@Mika what should we call this?\nA habit tracker";
        assert_eq!(
            slugify(&title_from(&without_mentions(prompt))),
            "what-should-we-call-this"
        );
        assert_eq!(
            slugify(&title_from(&without_mentions("@Mika"))),
            "new-thread"
        );
    }

    #[test]
    fn folder_names_must_be_one_component() {
        assert!(checked_folder_name("my-app").is_ok());
        assert!(checked_folder_name("../escape").is_err());
        assert!(checked_folder_name("a/b").is_err());
    }
}
