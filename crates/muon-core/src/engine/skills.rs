//! Skills in the engine (the folders and format are `muon_harness::skills`):
//! what each agent gets, the Skills panel's listing, making, deleting and
//! turning skills off, and keeping running agents current.
//!
//! An agent's system prompt lists the skills it started with and stays put,
//! for prompt caching. Its `skill` tool reads a [`SkillBook`] instead. Any
//! change (a folder edited on disk, a skill turned off, an extension
//! installed) counts one generation; at each step an agent whose book is
//! from an older generation gets its skills again, and a note when the ones
//! it's offered changed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::json;

use super::agent::Agent;
use super::{Engine, Inner};
use crate::extensions::DevWatcher;
use crate::preferences::keys;
use crate::protocol::{
    EngineEvent, Project, ProjectId, SkillDisabled, SkillInfo, SkillList, SkillOrigin,
};
use crate::skills::{self, Disabled, Listed, Places, SKILL_FILE, Skill, SkillBook};

/// How many times skills changed, and the watcher that counts most of them.
#[derive(Default)]
pub(crate) struct SkillState {
    generation: AtomicU64,
    watcher: Mutex<Option<DevWatcher>>,
}

impl SkillState {
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}

/// Bytes of a skill's file the panel shows, at most.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

impl Engine {
    /// The project's skills, its own, the user's and its extensions', with
    /// the ones that lose a name clash marked.
    pub fn list_skills(&self, project_id: &str) -> Result<SkillList> {
        let project = self.inner.project(project_id)?;
        // A folder made since the last look is watched from now on.
        self.inner.watch_skills();
        Ok(self.inner.skill_list(&project))
    }

    /// The skills a project made from a prompt starts with: the user's own
    /// and those of the extensions on everywhere.
    pub fn skills_for_new_project(&self) -> SkillList {
        let roots = self
            .inner
            .extensions()
            .effective(None)
            .skills_roots()
            .to_vec();
        let places = Places {
            extensions: roots,
            ..self.inner.every_skill_place(None)
        };
        let disabled = Disabled {
            everywhere: self.inner.prefs().strings(keys::DISABLED_SKILLS),
            project: Vec::new(),
        };
        SkillList {
            skills: infos(skills::list(&places), &disabled),
            shared: false,
            project_folder: None,
            personal_folder: self.inner.store.skills_dir().display().to_string(),
        }
    }

    /// The skills a shared project's turns use, for its members: the
    /// project's and its extensions', never this user's own (protocol §9.5).
    pub fn shared_skills(&self, project_id: &str) -> Result<SkillList> {
        let project = self.inner.project(project_id)?;
        let disabled = self.inner.disabled_skills(&project.id);
        let mut places = self.inner.skill_places(&project.id, None);
        places.personal.clear();
        Ok(SkillList {
            skills: infos(skills::list(&places), &disabled),
            shared: true,
            project_folder: None,
            personal_folder: String::new(),
        })
    }

    /// This user's own skills, for a project someone else shares, whose
    /// turns don't use them.
    pub fn personal_skills(&self) -> SkillList {
        let places = self.inner.every_skill_place(None);
        SkillList {
            skills: infos(skills::list(&places), &Disabled::default()),
            shared: true,
            project_folder: None,
            personal_folder: self.inner.store.skills_dir().display().to_string(),
        }
    }

    /// Write a new skill's `SKILL.md` into the project's `.muon/skills` or
    /// the user's `~/.muon/skills`. `project` is needed for a project skill
    /// only: a project someone else shares isn't on this computer.
    pub fn create_skill(
        &self,
        project: Option<&str>,
        origin: SkillOrigin,
        name: &str,
        description: &str,
    ) -> Result<SkillInfo> {
        skills::check_name(name).map_err(|e| anyhow!(e))?;
        let description = skills::check_description(description).map_err(|e| anyhow!(e))?;
        let project = project.map(|id| self.inner.project(id)).transpose()?;
        let folder = match (origin, &project) {
            (SkillOrigin::Project, Some(project)) => project_folder(project),
            (SkillOrigin::Project, None) => bail!("A project skill needs its project."),
            (SkillOrigin::Personal, _) => self.inner.store.skills_dir(),
            (SkillOrigin::Extension, _) => bail!("Extension skills come with their extension."),
        };
        let dir = folder.join(name);
        if dir.exists() {
            bail!("There's already a skill named {name} in {}.", dir.display());
        }
        std::fs::create_dir_all(&dir).with_context(|| format!("Can't create {}", dir.display()))?;
        std::fs::write(dir.join(SKILL_FILE), skills::scaffold(name, &description))
            .with_context(|| format!("Can't write {}", dir.display()))?;
        let project_id = project.as_ref().map(|p| &p.id);
        self.inner.skills_changed(project_id);
        let path = dir.join(SKILL_FILE);
        self.inner
            .listed(project_id, &path)
            .map(|listed| info(listed, &Disabled::default()))
    }

    /// Delete a project or personal skill's folder. An extension's skills
    /// come and go with the extension.
    pub fn delete_skill(&self, project: Option<&str>, path: &str) -> Result<()> {
        let project = project.map(|id| self.inner.project(id)).transpose()?;
        let project_id = project.as_ref().map(|p| &p.id);
        let listed = self.inner.listed(project_id, Path::new(path))?;
        if listed.skill.origin == SkillOrigin::Extension {
            bail!("Extension skills come and go with their extension.");
        }
        std::fs::remove_dir_all(&listed.skill.dir)
            .with_context(|| format!("Can't delete {}", listed.skill.dir.display()))?;
        self.inner.skills_changed(project_id);
        Ok(())
    }

    /// Turn the skill called `name` on (`None`), or off in this project or
    /// everywhere. Agents running now hear about it at their next step.
    pub fn set_skill_disabled(
        &self,
        project_id: &str,
        name: &str,
        disabled: Option<SkillDisabled>,
    ) -> Result<SkillList> {
        let project = self.inner.project(project_id)?;
        let prefs = self.inner.prefs();
        let mut everywhere = prefs.strings(keys::DISABLED_SKILLS);
        let mut by_project: BTreeMap<String, Vec<String>> = prefs
            .get(keys::DISABLED_SKILLS_IN_PROJECTS)
            .unwrap_or_default();
        everywhere.retain(|n| n != name);
        let here = by_project.entry(project.id.clone()).or_default();
        here.retain(|n| n != name);
        match disabled {
            Some(SkillDisabled::Everywhere) => everywhere.push(name.to_owned()),
            Some(SkillDisabled::Project) => here.push(name.to_owned()),
            None => {}
        }
        by_project.retain(|_, names| !names.is_empty());
        self.set_preference(keys::DISABLED_SKILLS, Some(json!(everywhere)))?;
        self.set_preference(keys::DISABLED_SKILLS_IN_PROJECTS, Some(json!(by_project)))?;
        self.inner.skills_changed(Some(&project.id));
        Ok(self.inner.skill_list(&project))
    }

    /// A file inside one of the project's skills (or with no project, the
    /// user's own), for the panel to show.
    pub fn read_skill_file(&self, project: Option<&str>, path: &str) -> Result<String> {
        let file = self.skill_file(project, path)?;
        if std::fs::metadata(&file)?.len() > MAX_FILE_BYTES {
            bail!("{path} is too large to show.");
        }
        std::fs::read_to_string(&file).with_context(|| format!("Can't read {path}"))
    }

    /// `path`, resolved, when it's inside one of the project's skills or
    /// the user's own; to read or open it.
    pub fn skill_file(&self, project: Option<&str>, path: &str) -> Result<PathBuf> {
        let project = project.map(|id| self.inner.project(id)).transpose()?;
        let wanted = Path::new(path)
            .canonicalize()
            .with_context(|| format!("Can't open {path}"))?;
        let inside = |skill: &Skill| {
            skill
                .dir
                .canonicalize()
                .is_ok_and(|dir| wanted.starts_with(dir))
        };
        let places = self
            .inner
            .every_skill_place(project.as_ref().map(|p| &p.id));
        if !skills::list(&places).iter().any(|l| inside(&l.skill)) {
            bail!("{path} isn't in one of this project's skills.");
        }
        Ok(wanted)
    }
}

impl Inner {
    /// Where agents of `project` find skills: an agent's own worktree
    /// (`cwd`) first, then the project's checkout, the user's folders unless
    /// the project is shared, and the project's extensions.
    pub(super) fn skill_places(&self, project: &ProjectId, cwd: Option<&Path>) -> Places {
        let mut projects: Vec<PathBuf> = cwd.map(Path::to_path_buf).into_iter().collect();
        if let Ok(checkout) = self.project(project).map(|p| PathBuf::from(p.path))
            && !projects.contains(&checkout)
        {
            projects.push(checkout);
        }
        // A shared project's agents work for several people, so nobody's
        // own skills are theirs to use (as with private memory).
        let personal = if self.shared_project(project).is_some() {
            Vec::new()
        } else {
            skills::personal_folders(&self.store.skills_dir())
        };
        let extensions = self
            .extensions()
            .effective(Some(project))
            .skills_roots()
            .to_vec();
        Places {
            projects,
            personal,
            extensions,
        }
    }

    pub(super) fn disabled_skills(&self, project: &str) -> Disabled {
        let prefs = self.prefs();
        let by_project: BTreeMap<String, Vec<String>> = prefs
            .get(keys::DISABLED_SKILLS_IN_PROJECTS)
            .unwrap_or_default();
        Disabled {
            everywhere: prefs.strings(keys::DISABLED_SKILLS),
            project: by_project.get(project).cloned().unwrap_or_default(),
        }
    }

    /// The skills an agent of `project` working in `cwd` gets now, in a
    /// book of the current generation.
    pub(super) fn skill_book(&self, project: &ProjectId, cwd: &Path) -> SkillBook {
        let generation = self.skills.generation();
        let places = self.skill_places(project, Some(cwd));
        let found = skills::discover(&places, &self.disabled_skills(project));
        SkillBook::new(found, generation)
    }

    /// Skills changed: count a generation, so agents get theirs again at
    /// their next step, and tell the UI.
    pub(super) fn skills_changed(&self, project: Option<&ProjectId>) {
        self.skills.generation.fetch_add(1, Ordering::SeqCst);
        self.emitter.engine_event(EngineEvent::SkillsChanged {
            project_id: project.cloned(),
        });
    }

    /// Before an agent's step: if skills changed since its book was made,
    /// make it again, and leave a note when what it's offered changed.
    pub(super) fn refresh_skills(&self, agent: &Agent) {
        let Some(book) = agent.tools.skills() else {
            return;
        };
        let generation = self.skills.generation();
        if book.generation() == generation {
            return;
        }
        let places = self.skill_places(&agent.info.project_id, Some(&agent.cwd()));
        let found = skills::discover(&places, &self.disabled_skills(&agent.info.project_id));
        let changes = book.replace(found, generation);
        if !changes.is_empty() {
            self.leave_note(&agent.info.id, changes.note());
        }
    }

    /// Watch the skill folders of every project and the user's, so changes
    /// on disk count. A folder that doesn't exist yet is watched once it
    /// does: this runs again when skills are listed and at each turn.
    pub(super) fn watch_skills(self: &std::sync::Arc<Self>) {
        let paths = self.skill_folders_to_watch();
        let mut watcher = self.skills.watcher.lock().expect("skills watcher lock");
        if watcher.as_ref().is_some_and(|w| w.paths() == paths) {
            return;
        }
        let started_before = watcher.is_some();
        *watcher = None;
        let inner = std::sync::Arc::downgrade(self);
        let started = DevWatcher::start(paths, &self.runtime, move || {
            if let Some(inner) = inner.upgrade() {
                inner.skills_changed(None);
                inner.watch_skills();
            }
        });
        match started {
            Ok(started) => *watcher = Some(started),
            Err(e) => tracing::warn!("can't watch skill folders: {e}"),
        }
        drop(watcher);
        // A folder that appeared may hold skills nobody has counted yet.
        if started_before {
            self.skills_changed(None);
        }
    }

    /// The skill folders that exist, or for a project the `.muon` or
    /// `.claude` folder a skills folder would be made in.
    fn skill_folders_to_watch(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let projects = self.projects.lock().expect("projects lock").clone();
        for project in projects {
            for folder in skills::PROJECT_FOLDERS {
                let skills = Path::new(&project.path).join(folder);
                let parent = skills.parent().map(Path::to_path_buf);
                if skills.is_dir() {
                    paths.push(skills);
                } else if let Some(parent) = parent.filter(|p| p.is_dir()) {
                    paths.push(parent);
                }
            }
        }
        // Never `~/.claude` itself: Claude Code writes there all the time.
        for folder in skills::personal_folders(&self.store.skills_dir()) {
            if folder.is_dir() {
                paths.push(folder);
            }
        }
        paths
    }

    fn skill_list(&self, project: &Project) -> SkillList {
        let disabled = self.disabled_skills(&project.id);
        let shared = self.shared_project(&project.id).is_some();
        let places = self.skill_places(&project.id, None);
        let mut listed = infos(skills::list(&places), &disabled);
        if shared {
            // Shown, though its turns don't use them; they shadow nothing.
            let own = self.every_skill_place(None);
            listed.extend(infos(skills::list(&own), &Disabled::default()));
        }
        SkillList {
            skills: listed,
            shared,
            project_folder: Some(project_folder(project).display().to_string()),
            personal_folder: self.store.skills_dir().display().to_string(),
        }
    }

    /// Every place the Skills panel shows for `project`, the user's own
    /// folders included even when its turns don't use them; with no
    /// project, the user's own only.
    fn every_skill_place(&self, project: Option<&ProjectId>) -> Places {
        let personal = skills::personal_folders(&self.store.skills_dir());
        match project {
            Some(project) => Places {
                personal,
                ..self.skill_places(project, None)
            },
            None => Places {
                personal,
                ..Places::default()
            },
        }
    }

    /// One of the skills the panel shows, by its `SKILL.md`.
    fn listed(&self, project: Option<&ProjectId>, path: &Path) -> Result<Listed> {
        skills::list(&self.every_skill_place(project))
            .into_iter()
            .find(|l| l.skill.path() == path)
            .ok_or_else(|| anyhow!("There's no skill at {}.", path.display()))
    }
}

/// Where the panel puts a project's new skills: `.muon/skills` in its
/// checkout, Muon's own folder, which wins over `.claude/skills`.
fn project_folder(project: &Project) -> PathBuf {
    Path::new(&project.path).join(skills::PROJECT_FOLDERS[0])
}

fn infos(listed: Vec<Listed>, disabled: &Disabled) -> Vec<SkillInfo> {
    listed.into_iter().map(|l| info(l, disabled)).collect()
}

fn info(Listed { skill, shadowed_by }: Listed, disabled: &Disabled) -> SkillInfo {
    SkillInfo {
        disabled: disabled.of(&skill.name),
        path: skill.path().display().to_string(),
        shadowed_by: shadowed_by.map(|p| p.display().to_string()),
        name: skill.name,
        description: skill.description,
        origin: skill.origin,
        folder: skill.folder,
        extension_id: skill.extension_id,
        has_scripts: skill.has_scripts,
        user_only: skill.user_only,
        slash: skill.slash,
        argument_hint: skill.argument_hint,
    }
}
