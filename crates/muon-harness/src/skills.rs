//! Skills: folders with a `SKILL.md` (frontmatter + instructions).
//!
//! Compatible with Claude Code's layout, so existing skills work unchanged.
//! Searched, highest precedence first, in the project's `.muon/skills` and
//! `.claude/skills`, then the user's `~/.muon/skills` and `~/.claude/skills`,
//! then extensions, then bundled extensions (§9). A higher skill shadows a
//! lower one with the same name, except that a lower skill from an installed
//! extension stays listed as `<extension>:<skill>`. See docs/skills.md.

mod frontmatter;
mod invoke;
mod scaffold;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub use frontmatter::{SkillFile, parse_skill_md};
pub use invoke::{Invocation, invocations, render};
pub use scaffold::{check_description, check_name, scaffold};

use crate::protocol::{SkillDisabled, SkillOrigin};

/// The folder a project keeps its skills in, under its root, first wins.
pub const PROJECT_FOLDERS: [&str; 2] = [".muon/skills", ".claude/skills"];

/// The file that makes a folder a skill.
pub const SKILL_FILE: &str = "SKILL.md";

/// A skill folder from one extension.
#[derive(Debug, Clone)]
pub struct SkillRoot {
    pub extension_id: String,
    /// The part of the id after the dot; a skill that loses a name clash is
    /// listed as `<extension_name>:<skill>`.
    pub extension_name: String,
    /// The extension's display name, for people.
    pub display_name: String,
    /// A bundled skill is a default: a user or project skill of the same
    /// name replaces it instead of pushing it to `<extension_name>:<skill>`.
    pub bundled: bool,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    /// With `when_to_use` appended, as agents see it.
    pub description: String,
    pub dir: PathBuf,
    pub instructions: String,
    pub origin: SkillOrigin,
    /// Where it was found, for people: `.muon/skills`, `~/.claude/skills`,
    /// or the extension's name.
    pub folder: String,
    pub extension_id: Option<String>,
    /// `disable-model-invocation`: only people start it, with `/name`.
    pub user_only: bool,
    /// `user-invocable` (default on): offered and accepted after `/`.
    pub slash: bool,
    pub argument_hint: Option<String>,
    pub has_scripts: bool,
}

impl Skill {
    pub fn path(&self) -> PathBuf {
        self.dir.join(SKILL_FILE)
    }

    /// Whether agents are told about it and may load it on their own.
    pub fn offered(&self) -> bool {
        !self.user_only
    }
}

/// Where to look for skills, highest precedence first.
#[derive(Debug, Clone, Default)]
pub struct Places {
    /// Project roots, each searched in [`PROJECT_FOLDERS`]: an agent's
    /// worktree, then its project's checkout, where skills made in the
    /// Skills panel are before they're committed.
    pub projects: Vec<PathBuf>,
    /// The user's skill folders (see [`personal_folders`]). Left empty in a
    /// shared project, whose turns work for several people.
    pub personal: Vec<PathBuf>,
    pub extensions: Vec<SkillRoot>,
}

/// `~/.muon/skills` (`own`), then Claude Code's `~/.claude/skills`.
pub fn personal_folders(own: &Path) -> Vec<PathBuf> {
    let mut folders = vec![own.to_path_buf()];
    if let Some(home) = dirs::home_dir() {
        folders.push(home.join(".claude/skills"));
    }
    folders
}

/// The skill names turned off, by name as agents see them.
#[derive(Debug, Clone, Default)]
pub struct Disabled {
    pub everywhere: Vec<String>,
    pub project: Vec<String>,
}

impl Disabled {
    pub fn of(&self, name: &str) -> Option<SkillDisabled> {
        if self.everywhere.iter().any(|n| n == name) {
            Some(SkillDisabled::Everywhere)
        } else if self.project.iter().any(|n| n == name) {
            Some(SkillDisabled::Project)
        } else {
            None
        }
    }
}

/// A skill found in [`Places`], with the one of the same name that agents
/// get instead, if any.
#[derive(Debug, Clone)]
pub struct Listed {
    pub skill: Skill,
    pub shadowed_by: Option<PathBuf>,
}

/// Every skill in `places`, in precedence order, shadowed ones included.
pub fn list(places: &Places) -> Vec<Listed> {
    let mut found: Vec<Listed> = Vec::new();
    let add = |skill: Skill, found: &mut Vec<Listed>| {
        let shadowed_by = found
            .iter()
            .find(|l| l.shadowed_by.is_none() && l.skill.name == skill.name)
            .map(|l| l.skill.path());
        found.push(Listed { skill, shadowed_by });
    };
    for project in &places.projects {
        for folder in PROJECT_FOLDERS {
            for skill in load_folder(&project.join(folder), SkillOrigin::Project, folder) {
                add(skill, &mut found);
            }
        }
    }
    for root in &places.personal {
        for skill in load_folder(root, SkillOrigin::Personal, &shown(root)) {
            add(skill, &mut found);
        }
    }
    for root in &places.extensions {
        let Some(mut skill) = load(&root.dir, SkillOrigin::Extension, &root.display_name) else {
            continue;
        };
        skill.extension_id = Some(root.extension_id.clone());
        // A bundled skill is a default, which the user's own replaces.
        let clashes = found.iter().any(|l| l.skill.name == skill.name);
        if clashes && !root.bundled {
            skill.name = format!("{}:{}", root.extension_name, skill.name);
        }
        add(skill, &mut found);
    }
    found
}

/// The skills agents get: the ones that win their name, minus those
/// turned off.
pub fn discover(places: &Places, disabled: &Disabled) -> Vec<Skill> {
    list(places)
        .into_iter()
        .filter(|l| l.shadowed_by.is_none() && disabled.of(&l.skill.name).is_none())
        .map(|l| l.skill)
        .collect()
}

/// The skill folders in `root`, by folder name.
fn load_folder(root: &Path, origin: SkillOrigin, folder: &str) -> Vec<Skill> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    dirs.sort();
    dirs.iter()
        .filter_map(|dir| load(dir, origin, folder))
        .collect()
}

fn load(dir: &Path, origin: SkillOrigin, folder: &str) -> Option<Skill> {
    let text = std::fs::read_to_string(dir.join(SKILL_FILE)).ok()?;
    let parsed = parse_skill_md(&text);
    let name = parsed
        .name
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))?;
    let description = match (parsed.description, parsed.when_to_use) {
        (Some(what), Some(when)) => format!("{what} {when}"),
        (what, when) => what.or(when).unwrap_or_default(),
    };
    Some(Skill {
        name,
        description: frontmatter::listing(&description),
        dir: dir.to_path_buf(),
        instructions: parsed.body,
        origin,
        folder: folder.to_owned(),
        extension_id: None,
        user_only: parsed.user_only,
        slash: parsed.slash,
        argument_hint: parsed.argument_hint,
        has_scripts: has_scripts(dir),
    })
}

/// `path` with the home folder written `~`, as people know it.
fn shown(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// File extensions of scripts an agent could run from a skill's folder.
const SCRIPT_EXTENSIONS: &[&str] = &[
    "sh", "bash", "zsh", "fish", "py", "js", "mjs", "cjs", "ts", "rb", "pl", "php", "ps1", "lua",
    "swift",
];

/// Whether a skill's folder holds scripts: files with a script's extension,
/// or executable ones. Consent relies on it, so a folder too large or too
/// deep to look through counts as having some.
pub fn has_scripts(dir: &Path) -> bool {
    const MAX_DEPTH: usize = 4;
    const MAX_ENTRIES: usize = 500;
    let mut seen = 0;
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((folder, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            seen += 1;
            if seen > MAX_ENTRIES {
                return true;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                if depth == MAX_DEPTH {
                    return true;
                }
                stack.push((path, depth + 1));
            } else if kind.is_file() && is_script(&path, &entry) {
                return true;
            }
        }
    }
    false
}

fn is_script(path: &Path, entry: &std::fs::DirEntry) -> bool {
    let by_name = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SCRIPT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
    by_name || is_executable(entry)
}

#[cfg(unix)]
fn is_executable(entry: &std::fs::DirEntry) -> bool {
    use std::os::unix::fs::PermissionsExt;
    entry
        .metadata()
        .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_entry: &std::fs::DirEntry) -> bool {
    false
}

/// An agent's skills, which change while it runs: Muon notices skills
/// added, edited, removed or turned off and tells the agent with a note.
/// Its system prompt keeps the skills it started with (prompt caching).
#[derive(Debug, Clone, Default)]
pub struct SkillBook(Arc<RwLock<Book>>);

#[derive(Debug, Default)]
struct Book {
    skills: Vec<Skill>,
    /// The host's count of skill changes when these were found, so it can
    /// tell whether they may be out of date.
    generation: u64,
}

impl SkillBook {
    pub fn new(skills: Vec<Skill>, generation: u64) -> Self {
        Self(Arc::new(RwLock::new(Book { skills, generation })))
    }

    pub fn find(&self, name: &str) -> Option<Skill> {
        self.read().skills.iter().find(|s| s.name == name).cloned()
    }

    pub fn skills(&self) -> Vec<Skill> {
        self.read().skills.clone()
    }

    pub fn generation(&self) -> u64 {
        self.read().generation
    }

    /// Put `skills`, found at `generation`, in place of the book's; what
    /// changed among the ones agents are offered.
    pub fn replace(&self, skills: Vec<Skill>, generation: u64) -> SkillChanges {
        let mut book = self.0.write().expect("skill book lock");
        let changes = SkillChanges::between(&book.skills, &skills);
        *book = Book { skills, generation };
        changes
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Book> {
        self.0.read().expect("skill book lock")
    }
}

/// What changed between two sets of an agent's skills, among those it's
/// offered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillChanges {
    /// Name and description.
    pub added: Vec<(String, String)>,
    pub updated: Vec<(String, String)>,
    pub removed: Vec<String>,
}

/// The start of the note an agent gets when its skills change.
pub const CHANGES_NOTE: &str = "[Muon] Skills changed";

impl SkillChanges {
    fn between(before: &[Skill], after: &[Skill]) -> Self {
        let offered = |skills: &[Skill]| -> BTreeMap<String, Skill> {
            skills
                .iter()
                .filter(|s| s.offered())
                .map(|s| (s.name.clone(), s.clone()))
                .collect()
        };
        let (before, after) = (offered(before), offered(after));
        let mut changes = Self::default();
        for (name, skill) in &after {
            let entry = (name.clone(), skill.description.clone());
            match before.get(name) {
                None => changes.added.push(entry),
                Some(old) if old != skill => changes.updated.push(entry),
                Some(_) => {}
            }
        }
        changes.removed = before
            .keys()
            .filter(|name| !after.contains_key(*name))
            .cloned()
            .collect();
        changes
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.removed.is_empty()
    }

    /// The note for the agent, one line per change.
    pub fn note(&self) -> String {
        let mut note = format!(
            "{CHANGES_NOTE} since your instructions listed them. Load one with the `skill` tool when a task matches:"
        );
        for (name, description) in &self.added {
            note.push_str(&format!("\n- Added: {name}: {description}"));
        }
        for (name, description) in &self.updated {
            note.push_str(&format!(
                "\n- Updated: {name}: {description} (load it again before using it)"
            ));
        }
        for name in &self.removed {
            note.push_str(&format!("\n- Removed: {name} (don't use it any more)"));
        }
        note
    }
}

#[cfg(test)]
mod tests;
