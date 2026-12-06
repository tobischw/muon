//! Starting a brand-new project from a prompt: a folder, a git repository, a
//! seed context, and a first thread working directly in the new folder.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use super::short_answer::ShortQuestion;
use super::{Engine, FirstMessage, InPlace, Inner, Workspace, new_id, title_from};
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
            None => self.inner.name_new_project(prompt, &options.model).await,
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

/// The system prompt of the call that names a new project's folder. Tests
/// recognize the call by it.
pub(crate) const NAME_SYSTEM: &str = "You name the folder of a new software project from the \
request that starts it. Reply with only the name: 1 to 3 lowercase words joined by hyphens that \
name what is being built, like habit-tracker, recipe-api or pixel-editor. No filler such as \
lets, create, build, new or my.";

/// A name takes a moment; past this, the folder is named from the prompt's own words.
const NAME_TIMEOUT: Duration = Duration::from_secs(8);
/// Room for a short reasoning pass on models that always reason; a name is a few tokens.
const NAME_MAX_TOKENS: u32 = 512;

impl Inner {
    /// A folder name for a project started from `prompt`: a cheap model's
    /// short name for what's being built, else the prompt's subject words.
    /// The cheap model is the title model, and it's asked only while
    /// automatic titles are on.
    async fn name_new_project(&self, prompt: &str, model: &str) -> String {
        let request = without_mentions(prompt);
        let fallback = folder_name_from(&request);
        if !self.prefs().bool(keys::AUTO_TITLE) || request.trim().is_empty() {
            return fallback;
        }
        let chosen = self.prefs().str(keys::TITLE_MODEL).trim().to_owned();
        let model = if chosen.is_empty() {
            self.providers()
                .title_model(model)
                .unwrap_or_else(|| model.to_owned())
        } else {
            chosen
        };
        let question = ShortQuestion {
            model: &model,
            system: NAME_SYSTEM,
            prompt: &crate::tools::truncate_middle(&request, 2_000),
            max_tokens: NAME_MAX_TOKENS,
            charge_to: None,
        };
        match tokio::time::timeout(NAME_TIMEOUT, self.ask_short(question)).await {
            Ok(Ok(reply)) => clean_folder_name(&reply).unwrap_or(fallback),
            Ok(Err(e)) => {
                tracing::info!("naming a new project with {model}: {e}");
                fallback
            }
            Err(_) => fallback,
        }
    }
}

/// Words that say how a request is phrased, not what it's about.
const FILLER: &[&str] = &[
    "a", "an", "the", "lets", "let", "us", "please", "can", "could", "would", "will", "you", "i",
    "im", "id", "we", "want", "wanna", "need", "like", "to", "create", "build", "make", "write",
    "start", "set", "setup", "up", "spin", "kick", "off", "help", "me", "my", "our", "new",
    "simple", "small", "quick", "basic", "some", "just", "that", "which", "this", "for", "of",
    "with", "in", "on", "and", "is", "it", "be", "should", "project",
];

/// The request's subject as a folder name: its first line's words without
/// filler, up to three, e.g. "Let's create a habit tracker" → `habit-tracker`.
fn folder_name_from(request: &str) -> String {
    let line = request
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default()
        .replace(['\'', '’'], "")
        .to_ascii_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let subject: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !FILLER.contains(w))
        .take(3)
        .collect();
    let chosen = if subject.is_empty() {
        words.into_iter().take(3).collect::<Vec<_>>()
    } else {
        subject
    };
    if chosen.is_empty() {
        "new-project".into()
    } else {
        chosen.join("-")
    }
}

/// A model's reply as a folder name, if it is one: lowercase words joined by
/// hyphens, at most four and 40 characters, with quotes and stray text gone.
fn clean_folder_name(reply: &str) -> Option<String> {
    let line = reply.lines().map(str::trim).find(|l| !l.is_empty())?;
    let words: Vec<String> = line
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let name = words.join("-");
    (!words.is_empty() && words.len() <= 4 && name.len() <= 40).then_some(name)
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
        by: None,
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
        assert_eq!(
            folder_name_from(&without_mentions("@Mika @agent build a todo app")),
            "todo-app"
        );
        assert_eq!(folder_name_from(&without_mentions("@Mika")), "new-project");
    }

    #[test]
    fn folder_names_keep_the_subject_and_drop_the_filler() {
        assert_eq!(
            folder_name_from("Let's create a habit tracker"),
            "habit-tracker"
        );
        assert_eq!(
            folder_name_from("Build me a simple recipe API with auth"),
            "recipe-api-auth"
        );
        assert_eq!(
            folder_name_from("Can you write a CLI that renames photos?"),
            "cli-renames-photos"
        );
        assert_eq!(
            folder_name_from("Build a habit tracker\nwith streaks"),
            "habit-tracker"
        );
        // Nothing but filler: its own words, rather than an empty name.
        assert_eq!(folder_name_from("Let's build this"), "lets-build-this");
    }

    #[test]
    fn model_names_are_cleaned_or_refused() {
        assert_eq!(
            clean_folder_name("habit-tracker").as_deref(),
            Some("habit-tracker")
        );
        assert_eq!(
            clean_folder_name("`Recipe API`\n").as_deref(),
            Some("recipe-api")
        );
        assert_eq!(clean_folder_name("Sure! Here is a good name for it"), None);
        assert_eq!(clean_folder_name("   "), None);
    }

    #[test]
    fn folder_names_must_be_one_component() {
        assert!(checked_folder_name("my-app").is_ok());
        assert!(checked_folder_name("../escape").is_err());
        assert!(checked_folder_name("a/b").is_err());
    }
}
