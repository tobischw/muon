//! Watching the folders the UI shows, so file views follow changes made
//! anywhere: another editor, the user's terminal, git, builds and dev
//! servers, other threads' merges, as well as agents' tools. Each window
//! says which threads and projects it shows (`watch_files`); on a host that
//! shares projects, the threads people look at are watched too, from their
//! presence. Each folder gets one recursive watch however many threads work
//! in it, and each burst of changes becomes one `FilesChanged` for each.

mod folder;
mod relevant;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use self::folder::FolderWatch;
use super::{Engine, Inner};
use crate::protocol::{AgentId, EngineEvent, ProjectId};

#[derive(Default)]
pub(super) struct FileWatches {
    state: Mutex<State>,
}

#[cfg(test)]
impl FileWatches {
    /// How many folders are watched now.
    pub(super) fn folders(&self) -> usize {
        self.state.lock().expect("watch lock").folders.len()
    }
}

#[derive(Default)]
struct State {
    /// What each of this computer's windows shows, by its label.
    windows: HashMap<String, Shown>,
    /// The threads people in shared projects are looking at.
    members: BTreeSet<AgentId>,
    folders: HashMap<PathBuf, Watched>,
}

#[derive(Default)]
struct Shown {
    threads: BTreeSet<AgentId>,
    projects: BTreeSet<ProjectId>,
}

/// A folder being watched, and who works in it.
struct Watched {
    /// Shared with its reports, which name them.
    working: Arc<Mutex<Vec<Working>>>,
    _watch: FolderWatch,
}

/// Whose files a folder holds: a thread's worktree or a project's checkout
/// (also the folder of the threads that work in it in place).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Working {
    Thread(AgentId),
    Project(ProjectId),
}

impl Engine {
    /// Watch the files of what `window` shows, instead of what it showed
    /// before: these threads' worktrees and these projects' checkouts.
    /// Changes arrive as `FilesChanged`. Threads that aren't on this
    /// computer are left out; their hosts tell what changes there. A window
    /// that closes shows nothing.
    pub fn watch_files(&self, window: &str, threads: Vec<AgentId>, projects: Vec<ProjectId>) {
        {
            let mut state = self.inner.file_watches.state.lock().expect("watch lock");
            if threads.is_empty() && projects.is_empty() {
                state.windows.remove(window);
            } else {
                let shown = Shown {
                    threads: threads.into_iter().collect(),
                    projects: projects.into_iter().collect(),
                };
                state.windows.insert(window.to_owned(), shown);
            }
        }
        // Even an unchanged list is looked at again: a folder missing before
        // (a thread back from Done) may be there now.
        self.inner.rewatch_files();
    }

    /// The threads people in shared projects are looking at, from their
    /// presence: changes there reach the members who may see them.
    pub fn watch_files_for_members(&self, threads: Vec<AgentId>) {
        let threads: BTreeSet<AgentId> = threads.into_iter().collect();
        {
            let mut state = self.inner.file_watches.state.lock().expect("watch lock");
            if state.members == threads {
                return;
            }
            state.members = threads;
        }
        self.inner.rewatch_files();
    }
}

impl Inner {
    /// Watch exactly the folders of what's shown: stop watching the rest
    /// and those deleted, and start on new ones (a missing folder is left
    /// until asked again).
    fn rewatch_files(self: &Arc<Self>) {
        let mut state = self.file_watches.state.lock().expect("watch lock");
        let wanted = self.folders_to_watch(&state);
        state
            .folders
            .retain(|folder, _| wanted.contains_key(folder) && folder.is_dir());
        for (folder, working) in wanted {
            if let Some(watched) = state.folders.get(&folder) {
                *watched.working.lock().expect("working lock") = working;
                continue;
            }
            let working = Arc::new(Mutex::new(working));
            match self.watch_folder(&folder, working.clone()) {
                Ok(watch) => {
                    let watched = Watched {
                        working,
                        _watch: watch,
                    };
                    state.folders.insert(folder, watched);
                }
                Err(e) => tracing::debug!("not watching {}: {e}", folder.display()),
            }
        }
    }

    /// Each folder to watch, with who works in it.
    fn folders_to_watch(&self, state: &State) -> HashMap<PathBuf, Vec<Working>> {
        let shown = state.windows.values();
        let threads: BTreeSet<&AgentId> = shown
            .clone()
            .flat_map(|w| &w.threads)
            .chain(&state.members)
            .collect();
        let projects: BTreeSet<&ProjectId> = shown.flat_map(|w| &w.projects).collect();
        let threads = threads.into_iter().filter_map(|id| {
            let thread = self.thread_of(id).ok()?;
            Some((thread.cwd(), Working::Thread(thread.info.id.clone())))
        });
        let projects = projects.into_iter().filter_map(|id| {
            let project = self.project(id).ok()?;
            Some((PathBuf::from(project.path), Working::Project(project.id)))
        });
        let mut folders: HashMap<PathBuf, Vec<Working>> = HashMap::new();
        for (folder, working) in threads.chain(projects) {
            let here = folders.entry(folder).or_default();
            if !here.contains(&working) {
                here.push(working);
            }
        }
        folders
    }

    fn watch_folder(
        self: &Arc<Self>,
        folder: &Path,
        working: Arc<Mutex<Vec<Working>>>,
    ) -> notify::Result<FolderWatch> {
        let inner = Arc::downgrade(self);
        FolderWatch::start(folder, &self.runtime, move |paths| {
            let inner = inner.clone();
            let working = working.lock().expect("working lock").clone();
            async move {
                if let Some(inner) = inner.upgrade() {
                    inner.files_changed(&working, paths).await;
                }
            }
        })
    }

    /// Tell the UI, then compare branches again where that may have changed
    /// the merge bar: files edited in an idle thread's worktree (what's
    /// uncommitted), or a branch that moved (what's ahead and behind).
    async fn files_changed(&self, working: &[Working], paths: Option<Vec<String>>) {
        for who in working {
            let (thread_id, project_id) = match who {
                Working::Thread(id) => (Some(id.clone()), None),
                Working::Project(id) => (None, Some(id.clone())),
            };
            self.emitter.engine_event(EngineEvent::FilesChanged {
                thread_id,
                project_id,
                paths: paths.clone(),
            });
        }
        let branch_moved = paths
            .as_ref()
            .is_none_or(|paths| paths.iter().any(|p| p.starts_with(".git/")));
        for who in working {
            match who {
                Working::Project(id) if branch_moved => {
                    if let Ok(project) = self.project(id) {
                        self.check_merges_if_moved(&project).await;
                    }
                }
                Working::Thread(id) => {
                    let Ok(thread) = self.agent(id) else { continue };
                    if thread.info.branch.is_none() {
                        // In place, its branch is the project's.
                        if branch_moved && let Ok(project) = self.project(&thread.info.project_id) {
                            self.check_merges_if_moved(&project).await;
                        }
                    } else if !thread.status().is_active() {
                        // A working agent's changes are compared when its turn ends.
                        self.check_merge(&thread).await;
                    }
                }
                Working::Project(_) => {}
            }
        }
    }
}
