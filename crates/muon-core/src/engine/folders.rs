//! Folders in the threads sidebar: per project, nestable, optional. The list
//! lives in `projects/<id>/folders.json`; which folder a thread is in is part
//! of the thread (a `MovedToFolder` event and its record), so it replays after
//! a restart. Folders only group threads: deleting one never deletes a thread.

use anyhow::{Context, Result, bail};

use super::agent::Agent;
use super::{Engine, Inner};
use crate::protocol::{AgentEvent, EngineEvent, ProjectId, ThreadFolder};

impl Engine {
    /// A project's folders, in no particular order.
    pub fn folders(&self, project_id: &str) -> Result<Vec<ThreadFolder>> {
        let project = self.inner.project(project_id)?;
        Ok(self.inner.store.folders(&project.id))
    }

    /// Add a folder at the end of `parent_id`'s folders (the top level for `None`).
    pub fn create_folder(
        &self,
        project_id: &str,
        name: &str,
        parent_id: Option<&str>,
    ) -> Result<ThreadFolder> {
        let name = folder_name(name)?;
        self.change_folders(project_id, |folders| {
            if let Some(parent) = parent_id {
                index_of(folders, parent)?;
            }
            let folder = ThreadFolder {
                id: format!("f{}", uuid::Uuid::new_v4().simple()),
                name,
                parent_id: parent_id.map(str::to_owned),
                order: siblings(folders, parent_id).len() as u32,
            };
            folders.push(folder.clone());
            Ok(folder)
        })
    }

    pub fn rename_folder(&self, project_id: &str, folder_id: &str, name: &str) -> Result<()> {
        let name = folder_name(name)?;
        self.change_folders(project_id, |folders| {
            let i = index_of(folders, folder_id)?;
            folders[i].name = name;
            Ok(())
        })
    }

    /// Move a folder into `parent_id` (the top level for `None`), at `index`
    /// among its new siblings. Also how folders are reordered.
    pub fn move_folder(
        &self,
        project_id: &str,
        folder_id: &str,
        parent_id: Option<&str>,
        index: usize,
    ) -> Result<()> {
        self.change_folders(project_id, |folders| {
            place(folders, folder_id, parent_id, index)
        })
    }

    /// Delete a folder. Its threads and subfolders move up to its parent.
    pub async fn delete_folder(&self, project_id: &str, folder_id: &str) -> Result<()> {
        let parent = self.change_folders(project_id, |folders| remove(folders, folder_id))?;
        let threads: Vec<_> = self
            .inner
            .agents
            .lock()
            .expect("agents lock")
            .values()
            .filter(|a| a.inbox().is_some() && a.info.project_id == project_id)
            .cloned()
            .collect();
        for thread in threads {
            let mut conversation = thread.conversation.lock().await;
            if conversation.folder_id.as_deref() != Some(folder_id) {
                continue;
            }
            conversation.folder_id = parent.clone();
            drop(conversation);
            let event = AgentEvent::MovedToFolder {
                folder_id: parent.clone(),
            };
            thread.emit(&self.inner.emitter, event);
            self.inner.save(&thread).await;
        }
        Ok(())
    }

    /// Put a thread in one of its project's folders, or back at the top level (`None`).
    /// Manual moves lock the thread's folder so auto-grouping leaves it where you put it.
    pub async fn move_thread_to_folder(
        &self,
        agent_id: &str,
        folder_id: Option<&str>,
    ) -> Result<()> {
        let thread = self.inner.agent(agent_id)?;
        if thread.inbox().is_none() {
            bail!("Only threads go in folders");
        }
        if let Some(folder) = folder_id {
            index_of(&self.folders(&thread.info.project_id)?, folder)?;
        }
        self.inner
            .apply_folder(&thread, folder_id.map(str::to_owned), true)
            .await;
        Ok(())
    }

    /// Put a thread in the folder at `path`, names from the top level found
    /// (ignoring case) or made, or at the top level with `None`. Locked like a
    /// manual move. For extensions, which name folders rather than know their ids.
    pub async fn move_thread_to_folder_path(
        &self,
        agent_id: &str,
        path: Option<&[String]>,
    ) -> Result<()> {
        let thread = self.inner.agent(agent_id)?;
        if thread.inbox().is_none() {
            bail!("Only threads go in folders");
        }
        let folder = match path {
            Some(path) => Some(
                self.inner
                    .ensure_folder_path(&thread.info.project_id, path)?
                    .0,
            ),
            None => None,
        };
        self.inner.apply_folder(&thread, folder, true).await;
        Ok(())
    }

    /// Edit a project's folders and tell the UI. Nothing is saved when `change` fails.
    fn change_folders<T>(
        &self,
        project_id: &str,
        change: impl FnOnce(&mut Vec<ThreadFolder>) -> Result<T>,
    ) -> Result<T> {
        self.inner.change_folders(project_id, change)
    }
}

impl Inner {
    /// Edit a project's folders and tell the UI. Nothing is saved when `change` fails.
    pub(super) fn change_folders<T>(
        &self,
        project_id: &str,
        change: impl FnOnce(&mut Vec<ThreadFolder>) -> Result<T>,
    ) -> Result<T> {
        let project_id: ProjectId = self.project(project_id)?.id;
        let (out, folders) = self.store.update_folders(&project_id, change)?;
        let event = EngineEvent::FoldersChanged {
            project_id,
            folders,
        };
        self.emitter.engine_event(event);
        Ok(out)
    }

    /// Find or create nested folders along `segments` (matching existing sibling
    /// names case-insensitively). Returns the leaf folder id and how many folders
    /// were created.
    pub(super) fn ensure_folder_path(
        &self,
        project_id: &str,
        segments: &[String],
    ) -> Result<(String, usize)> {
        if segments.is_empty() {
            bail!("A folder path needs at least one name");
        }
        let cleaned: Vec<String> = segments
            .iter()
            .map(|s| folder_name(s))
            .collect::<Result<_>>()?;
        let project_id: ProjectId = self.project(project_id)?.id;
        let existing = self.store.folders(&project_id);
        if let Some(id) = find_folder_path(&existing, &cleaned) {
            return Ok((id, 0));
        }
        self.change_folders(&project_id, |folders| {
            let mut parent: Option<String> = None;
            let mut created = 0usize;
            for name in &cleaned {
                if let Some(found) = folders
                    .iter()
                    .find(|f| f.parent_id == parent && f.name.eq_ignore_ascii_case(name))
                {
                    parent = Some(found.id.clone());
                } else {
                    let folder = ThreadFolder {
                        id: format!("f{}", uuid::Uuid::new_v4().simple()),
                        name: name.clone(),
                        parent_id: parent.clone(),
                        order: siblings(folders, parent.as_deref()).len() as u32,
                    };
                    parent = Some(folder.id.clone());
                    folders.push(folder);
                    created += 1;
                }
            }
            Ok((parent.expect("at least one segment"), created))
        })
    }

    /// Update a thread's folder, emit `MovedToFolder` if it changed, and save.
    /// Returns `true` if the folder actually changed.
    pub(super) async fn apply_folder(
        &self,
        thread: &Agent,
        folder_id: Option<String>,
        lock: bool,
    ) -> bool {
        let changed;
        let need_save;
        {
            let mut conversation = thread.conversation.lock().await;
            changed = conversation.folder_id != folder_id;
            let lock_changed = lock && !conversation.folder_locked;
            if !changed && !lock_changed {
                return false;
            }
            conversation.folder_id = folder_id.clone();
            if lock {
                conversation.folder_locked = true;
            }
            need_save = changed || lock_changed;
        }
        if changed {
            thread.emit(&self.emitter, AgentEvent::MovedToFolder { folder_id });
        }
        if need_save {
            self.save(thread).await;
        }
        changed
    }
}

fn find_folder_path(folders: &[ThreadFolder], segments: &[String]) -> Option<String> {
    let mut parent: Option<String> = None;
    for name in segments {
        let found = folders
            .iter()
            .find(|f| f.parent_id == parent && f.name.eq_ignore_ascii_case(name))?;
        parent = Some(found.id.clone());
    }
    parent
}

fn folder_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("A folder needs a name");
    }
    Ok(name.to_owned())
}

fn index_of(folders: &[ThreadFolder], id: &str) -> Result<usize> {
    folders
        .iter()
        .position(|f| f.id == id)
        .context("No such folder")
}

/// Indices of `parent`'s folders, in order.
fn siblings(folders: &[ThreadFolder], parent: Option<&str>) -> Vec<usize> {
    let mut out: Vec<usize> = (0..folders.len())
        .filter(|&i| folders[i].parent_id.as_deref() == parent)
        .collect();
    out.sort_by_key(|&i| folders[i].order);
    out
}

/// Number `order` 0.. in the given sequence.
fn renumber(folders: &mut [ThreadFolder], sequence: &[usize]) {
    for (order, &i) in sequence.iter().enumerate() {
        folders[i].order = order as u32;
    }
}

/// Whether `id` is `ancestor` or inside it.
fn is_within(folders: &[ThreadFolder], ancestor: &str, id: &str) -> bool {
    let mut current = Some(id.to_owned());
    // Bounded, so a corrupted file with a cycle can't hang the engine.
    for _ in 0..=folders.len() {
        let Some(id) = current else { return false };
        if id == ancestor {
            return true;
        }
        current = folders
            .iter()
            .find(|f| f.id == id)
            .and_then(|f| f.parent_id.clone());
    }
    false
}

fn place(folders: &mut [ThreadFolder], id: &str, parent: Option<&str>, index: usize) -> Result<()> {
    let i = index_of(folders, id)?;
    if let Some(parent) = parent {
        index_of(folders, parent)?;
        if is_within(folders, id, parent) {
            bail!("A folder can't go inside itself");
        }
    }
    let old_parent = folders[i].parent_id.take();
    let mut old_siblings = siblings(folders, old_parent.as_deref());
    old_siblings.retain(|&j| j != i);
    renumber(folders, &old_siblings);

    let mut new_siblings = siblings(folders, parent);
    new_siblings.retain(|&j| j != i);
    new_siblings.insert(index.min(new_siblings.len()), i);
    folders[i].parent_id = parent.map(str::to_owned);
    renumber(folders, &new_siblings);
    Ok(())
}

/// Remove a folder, putting its subfolders where it was. Returns its parent.
fn remove(folders: &mut Vec<ThreadFolder>, id: &str) -> Result<Option<String>> {
    let i = index_of(folders, id)?;
    let parent = folders[i].parent_id.clone();
    let children = siblings(folders, Some(id));
    let mut sequence = Vec::new();
    for j in siblings(folders, parent.as_deref()) {
        if j == i {
            sequence.extend(&children);
        } else {
            sequence.push(j);
        }
    }
    for &j in &children {
        folders[j].parent_id = parent.clone();
    }
    renumber(folders, &sequence);
    folders.remove(i);
    Ok(parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(id: &str, parent: Option<&str>, order: u32) -> ThreadFolder {
        ThreadFolder {
            id: id.into(),
            name: id.into(),
            parent_id: parent.map(str::to_owned),
            order,
        }
    }

    fn names(folders: &[ThreadFolder], parent: Option<&str>) -> Vec<String> {
        siblings(folders, parent)
            .into_iter()
            .map(|i| folders[i].id.clone())
            .collect()
    }

    #[test]
    fn reorders_among_siblings() {
        let mut folders = vec![
            folder("a", None, 0),
            folder("b", None, 1),
            folder("c", None, 2),
        ];
        place(&mut folders, "c", None, 0).unwrap();
        assert_eq!(names(&folders, None), ["c", "a", "b"]);
        place(&mut folders, "c", None, 9).unwrap();
        assert_eq!(names(&folders, None), ["a", "b", "c"]);
    }

    #[test]
    fn nests_but_never_inside_itself() {
        let mut folders = vec![folder("a", None, 0), folder("b", None, 1)];
        place(&mut folders, "b", Some("a"), 0).unwrap();
        assert_eq!(names(&folders, None), ["a"]);
        assert_eq!(names(&folders, Some("a")), ["b"]);
        assert!(place(&mut folders, "a", Some("b"), 0).is_err());
        assert!(place(&mut folders, "a", Some("a"), 0).is_err());
        assert!(place(&mut folders, "a", Some("missing"), 0).is_err());
    }

    #[test]
    fn removing_puts_subfolders_where_it_was() {
        let mut folders = vec![
            folder("a", None, 0),
            folder("b", None, 1),
            folder("c", None, 2),
            folder("b1", Some("b"), 0),
            folder("b2", Some("b"), 1),
        ];
        assert_eq!(remove(&mut folders, "b").unwrap(), None);
        assert_eq!(names(&folders, None), ["a", "b1", "b2", "c"]);
        assert_eq!(remove(&mut folders, "b1").unwrap(), None);
        place(&mut folders, "c", Some("a"), 0).unwrap();
        assert_eq!(remove(&mut folders, "c").unwrap(), Some("a".into()));
        assert!(remove(&mut folders, "missing").is_err());
    }

    #[test]
    fn names_are_trimmed_and_required() {
        assert_eq!(folder_name("  Docs ").unwrap(), "Docs");
        assert!(folder_name("   ").is_err());
    }
}
