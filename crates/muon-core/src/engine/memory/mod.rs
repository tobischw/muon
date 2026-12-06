//! Project memory (the files are `crate::memory`): both scopes for system
//! prompts and the Project panel, entry changes from agents and the user,
//! and telling threads what changed.
//!
//! A thread's system prompt is fixed when it starts, for prompt caching, so
//! a change reaches running threads as a note at their next step. Muon
//! remembers the memory it last saw per project; hand edits to the files are
//! noticed against it whenever memory is read and at each thread's turn.

mod tool;

pub(crate) use tool::{definitions, is_tool, offered, run};

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Result, anyhow};

use super::{Engine, Inner};
use crate::memory::{self, MemoryFile, SHARED_FILE};
use crate::protocol::{
    AgentId, AgentKind, EngineEvent, MemoryScope, Project, ProjectId, ProjectMemory,
};

/// The memory each project had when Muon last read or wrote it. The lock is
/// held while a change reads and writes the files, so changes don't interleave.
#[derive(Default)]
pub(crate) struct MemoryState(Mutex<HashMap<ProjectId, ProjectMemory>>);

impl MemoryState {
    fn lock(&self) -> MutexGuard<'_, HashMap<ProjectId, ProjectMemory>> {
        self.0.lock().expect("memory lock")
    }
}

/// A change to one entry, as an agent or the user asks for it.
#[derive(Debug, Clone)]
pub(crate) enum Change {
    /// Add `text`, or put it in place of the entry `replaces`.
    Save {
        text: String,
        replaces: Option<String>,
    },
    Remove {
        text: String,
    },
}

/// What a change did to one entry: what it says now (`None` when removed)
/// and what it said before (`None` when new).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub scope: MemoryScope,
    pub text: Option<String>,
    pub previous: Option<String>,
}

impl Engine {
    /// Both scopes of a project's memory, as the files say now.
    pub fn project_memory(&self, project_id: &str) -> Result<ProjectMemory> {
        let project = self.inner.project(project_id)?;
        Ok(self.inner.current_memory(&project))
    }

    /// Add `text` to a scope, or put it in place of the entry `replaces`.
    /// The user's own change: shared memory is written without asking.
    pub fn save_memory(
        &self,
        project_id: &str,
        scope: MemoryScope,
        text: &str,
        replaces: Option<&str>,
    ) -> Result<ProjectMemory> {
        let text = memory::clean_entry(text).map_err(anyhow::Error::msg)?;
        let change = Change::Save {
            text,
            replaces: replaces.map(str::to_owned),
        };
        self.change_memory_for_user(project_id, scope, change)
    }

    /// Remove the entry saying `text` from a scope.
    pub fn remove_memory(
        &self,
        project_id: &str,
        scope: MemoryScope,
        text: &str,
    ) -> Result<ProjectMemory> {
        let change = Change::Remove {
            text: text.to_owned(),
        };
        self.change_memory_for_user(project_id, scope, change)
    }

    fn change_memory_for_user(
        &self,
        project_id: &str,
        scope: MemoryScope,
        change: Change,
    ) -> Result<ProjectMemory> {
        let project = self.inner.project(project_id)?;
        self.inner
            .change_memory(&project, scope, &change, None)
            .map_err(anyhow::Error::msg)?;
        Ok(self.inner.current_memory(&project))
    }
}

impl Inner {
    /// The project's memory now. Changes made by hand since Muon last
    /// looked are passed on to its threads.
    pub(super) fn current_memory(&self, project: &Project) -> ProjectMemory {
        let mut known = self.memory.lock();
        let now = self.read_memory(project);
        let edits = known
            .insert(project.id.clone(), now.clone())
            .map(|before| diff(&before, &now))
            .unwrap_or_default();
        drop(known);
        self.memory_changed(&project.id, &edits, None);
        now
    }

    /// The memory agents in `project` are told about. A shared project's
    /// agents work for several people, so nobody's private memory is theirs
    /// to use there: only `MEMORY.md`.
    pub(super) fn memory_for_agents(&self, project: &Project) -> ProjectMemory {
        let mut memory = self.current_memory(project);
        if self.shared_project(&project.id).is_some() {
            memory.private.clear();
        }
        memory
    }

    /// Notice hand edits to the memory of `project_id`, if it's still open.
    pub(super) fn notice_memory_edits(&self, project_id: &str) {
        if let Ok(project) = self.project(project_id) {
            self.current_memory(&project);
        }
    }

    /// Apply `change` to one scope's file and tell the project's threads,
    /// except `by`, which made it. `Ok(None)` when it changes nothing (the
    /// entry is already there); the error says why it can't be made.
    pub(super) fn change_memory(
        &self,
        project: &Project,
        scope: MemoryScope,
        change: &Change,
        by: Option<&AgentId>,
    ) -> Result<Option<Edit>, String> {
        let mut known = self.memory.lock();
        let before = self.read_memory(project);
        // Hand edits since Muon last looked are news of their own.
        let hand_edits = known
            .get(&project.id)
            .map(|seen| diff(seen, &before))
            .unwrap_or_default();
        let mut file = MemoryFile::parse(&self.memory_text(project, scope));
        let applied = apply(&mut file, change)?;
        if applied.is_some() {
            self.write_memory(project, scope, &file.render())
                .map_err(|e| format!("Couldn't save the memory: {e:#}"))?;
        }
        known.insert(project.id.clone(), self.read_memory(project));
        drop(known);
        let edit = applied.map(|(text, previous)| Edit {
            scope,
            text,
            previous,
        });
        self.memory_changed(&project.id, &hand_edits, None);
        if let Some(edit) = &edit {
            self.memory_changed(&project.id, std::slice::from_ref(edit), by);
        }
        Ok(edit)
    }

    /// Would `change` change anything? Checked before asking the user.
    pub(super) fn try_memory_change(
        &self,
        project: &Project,
        scope: MemoryScope,
        change: &Change,
    ) -> Result<bool, String> {
        let mut file = MemoryFile::parse(&self.memory_text(project, scope));
        Ok(apply(&mut file, change)?.is_some())
    }

    /// Leave each of the project's threads (except `by`) a note about
    /// `edits`, and tell the UI. A shared project's threads hear only of
    /// shared memory, as their prompts hold only that.
    fn memory_changed(&self, project: &ProjectId, edits: &[Edit], by: Option<&AgentId>) {
        if edits.is_empty() {
            return;
        }
        self.emitter.engine_event(EngineEvent::MemoryChanged {
            project_id: project.clone(),
        });
        let shared = self.shared_project(project).is_some();
        let told: Vec<Edit> = edits
            .iter()
            .filter(|e| !shared || e.scope == MemoryScope::Shared)
            .cloned()
            .collect();
        if told.is_empty() {
            return;
        }
        let note = note(&told);
        let threads: Vec<AgentId> = self
            .agents
            .lock()
            .expect("agents lock")
            .values()
            .filter(|a| &a.info.project_id == project && Some(&a.info.id) != by)
            .filter(|a| matches!(a.info.kind, AgentKind::Thread | AgentKind::Fork))
            .map(|a| a.info.id.clone())
            .collect();
        for thread in threads {
            self.leave_note(&thread, note.clone());
        }
    }

    fn read_memory(&self, project: &Project) -> ProjectMemory {
        let entries = |scope| MemoryFile::parse(&self.memory_text(project, scope)).entries();
        ProjectMemory {
            shared: entries(MemoryScope::Shared),
            private: entries(MemoryScope::Private),
        }
    }

    fn memory_text(&self, project: &Project, scope: MemoryScope) -> String {
        match scope {
            MemoryScope::Shared => {
                std::fs::read_to_string(shared_path(project)).unwrap_or_default()
            }
            MemoryScope::Private => self.store.private_memory(&project.id),
        }
    }

    /// Shared memory goes into the project's checkout, never its worktrees,
    /// and is only written: committing it is the user's call.
    fn write_memory(&self, project: &Project, scope: MemoryScope, text: &str) -> Result<()> {
        match scope {
            MemoryScope::Shared => {
                let path = shared_path(project);
                std::fs::write(&path, text)
                    .map_err(|e| anyhow!("Can't write {}: {e}", path.display()))
            }
            MemoryScope::Private => self.store.save_private_memory(&project.id, text),
        }
    }
}

fn shared_path(project: &Project) -> std::path::PathBuf {
    Path::new(&project.path).join(SHARED_FILE)
}

/// Apply `change` to `file`: the entry's text now and before, or `None`
/// when it changes nothing.
type Applied = Option<(Option<String>, Option<String>)>;

fn apply(file: &mut MemoryFile, change: &Change) -> Result<Applied, String> {
    match change {
        Change::Save {
            text,
            replaces: None,
        } => {
            if file.contains(text) {
                return Ok(None);
            }
            file.add(text);
            Ok(Some((Some(text.clone()), None)))
        }
        Change::Save {
            text,
            replaces: Some(old),
        } => {
            if !file.contains(old) {
                return Err(missing(old));
            }
            if memory::same_entry(old, text) && file.entries().iter().any(|e| e == text) {
                return Ok(None);
            }
            // Saying what another entry already says merges the two.
            let previous = if file.contains(text) && !memory::same_entry(old, text) {
                file.remove(old)
            } else {
                file.replace(old, text)
            };
            Ok(Some((Some(text.clone()), previous)))
        }
        Change::Remove { text } => match file.remove(text) {
            Some(previous) => Ok(Some((None, Some(previous)))),
            None => Err(missing(text)),
        },
    }
}

fn missing(text: &str) -> String {
    format!(
        "There's no memory entry “{text}”. Use an entry's exact text, as listed in your instructions."
    )
}

/// What changed between two readings: entries that are gone and new ones.
fn diff(before: &ProjectMemory, after: &ProjectMemory) -> Vec<Edit> {
    let mut edits = Vec::new();
    for (scope, old, new) in [
        (MemoryScope::Shared, &before.shared, &after.shared),
        (MemoryScope::Private, &before.private, &after.private),
    ] {
        for gone in old.iter().filter(|e| !new.contains(e)) {
            edits.push(Edit {
                scope,
                text: None,
                previous: Some(gone.clone()),
            });
        }
        for added in new.iter().filter(|e| !old.contains(e)) {
            edits.push(Edit {
                scope,
                text: Some(added.clone()),
                previous: None,
            });
        }
    }
    edits
}

const NOTE_PREFIX: &str = "[Muon] Project memory changed";

/// The note threads read: one line per edit.
fn note(edits: &[Edit]) -> String {
    let mut note = format!("{NOTE_PREFIX}:");
    for edit in edits {
        let scope = match edit.scope {
            MemoryScope::Shared => "shared",
            MemoryScope::Private => "private",
        };
        let line = match (&edit.text, &edit.previous) {
            (Some(text), None) => format!("Added ({scope}): {text}"),
            (Some(text), Some(previous)) => format!("Updated ({scope}): {text} (was: {previous})"),
            (None, Some(previous)) => format!("Removed ({scope}): {previous}"),
            (None, None) => continue,
        };
        note.push_str(&format!("\n- {line}"));
    }
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(text: &str, replaces: Option<&str>) -> Change {
        Change::Save {
            text: text.into(),
            replaces: replaces.map(Into::into),
        }
    }

    #[test]
    fn saving_dedupes_replaces_and_merges() {
        let mut file = MemoryFile::parse("- We deploy with heroku\n- Use tabs\n");
        assert_eq!(apply(&mut file, &save("use TABS", None)), Ok(None));
        assert_eq!(
            apply(
                &mut file,
                &save("We deploy with fly", Some("we deploy with heroku"))
            ),
            Ok(Some((
                Some("We deploy with fly".into()),
                Some("We deploy with heroku".into())
            )))
        );
        assert_eq!(file.entries(), ["We deploy with fly", "Use tabs"]);
        // Replacing one entry with what another says leaves one of them.
        assert!(apply(&mut file, &save("Use tabs", Some("We deploy with fly"))).is_ok());
        assert_eq!(file.entries(), ["Use tabs"]);
        assert!(apply(&mut file, &save("x", Some("Not there"))).is_err());
        assert!(
            apply(
                &mut file,
                &Change::Remove {
                    text: "Not there".into()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn hand_edits_show_as_removed_and_added() {
        let before = ProjectMemory {
            shared: vec!["a".into(), "b".into()],
            private: vec![],
        };
        let after = ProjectMemory {
            shared: vec!["b".into()],
            private: vec!["c".into()],
        };
        let note = note(&diff(&before, &after));
        assert_eq!(
            note,
            format!("{NOTE_PREFIX}:\n- Removed (shared): a\n- Added (private): c")
        );
        assert!(diff(&after, &after).is_empty());
    }
}
