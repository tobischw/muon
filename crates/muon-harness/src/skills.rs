//! Skills: folders with a `SKILL.md` (YAML-ish frontmatter + instructions).
//!
//! Compatible with Claude Code's layout, so existing skills work unchanged.
//! Searched, highest precedence first, in the project's `.muon/skills` and
//! `.claude/skills`, then `~/.muon/skills` and `~/.claude/skills`, then
//! extensions, then bundled extensions (§9). A higher skill shadows a lower
//! one with the same name, except that a lower skill from an installed
//! extension stays listed as `<extension>:<skill>`.

use std::path::{Path, PathBuf};

/// A skill folder from one extension.
#[derive(Debug, Clone)]
pub struct SkillRoot {
    /// The part of the id after the dot; a skill that loses a name clash is
    /// listed as `<extension_name>:<skill>`.
    pub extension_name: String,
    /// A bundled skill is a default: a user or project skill of the same
    /// name replaces it instead of pushing it to `<extension_name>:<skill>`.
    pub bundled: bool,
    pub dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
    pub instructions: String,
}

/// The skills an agent in `project` can load. `personal` is Muon's own
/// folder of the user's skills (`~/.muon/skills`).
pub fn discover(project: &Path, personal: &Path, extensions: &[SkillRoot]) -> Vec<Skill> {
    let mut roots = vec![
        project.join(".muon/skills"),
        project.join(".claude/skills"),
        personal.to_path_buf(),
    ];
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".claude/skills"));
    }
    let mut skills: Vec<Skill> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        dirs.sort();
        for dir in dirs {
            if let Some(skill) = load(&dir)
                && !skills.iter().any(|s| s.name == skill.name)
            {
                skills.push(skill);
            }
        }
    }
    for root in extensions {
        let Some(mut skill) = load(&root.dir) else {
            continue;
        };
        // A bundled skill is a default, which the user's own replaces.
        if skills.iter().any(|s| s.name == skill.name) && !root.bundled {
            skill.name = format!("{}:{}", root.extension_name, skill.name);
        }
        if !skills.iter().any(|s| s.name == skill.name) {
            skills.push(skill);
        }
    }
    skills
}

fn load(dir: &Path) -> Option<Skill> {
    let text = std::fs::read_to_string(dir.join("SKILL.md")).ok()?;
    let parsed = parse_skill_md(&text);
    let name = parsed
        .name
        .or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))?;
    Some(Skill {
        name,
        description: parsed.description.unwrap_or_default(),
        dir: dir.to_path_buf(),
        instructions: parsed.body,
    })
}

/// A `SKILL.md` (or Claude Code command file) split into its frontmatter
/// fields and body.
pub struct SkillFile {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Trimmed.
    pub body: String,
}

pub fn parse_skill_md(text: &str) -> SkillFile {
    let (front, body) = split_frontmatter(text);
    let field = |key: &str| {
        front.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            let value = v.trim().trim_matches(['"', '\'']);
            (k.trim() == key && !value.is_empty()).then(|| value.to_owned())
        })
    };
    SkillFile {
        name: field("name"),
        description: field("description"),
        body: body.trim().to_owned(),
    }
}

fn split_frontmatter(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---") else {
        return ("", text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let body = &rest[end + 4..];
            (&rest[..end], body.strip_prefix('\n').unwrap_or(body))
        }
        None => ("", text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_skill(dir: &Path, name: &str, description: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: \"{description}\"\n---\nSteps here.\n"),
        )
        .unwrap();
    }

    #[test]
    fn loads_frontmatter_and_project_skills_win() {
        let project = tempfile::tempdir().unwrap();
        let personal = tempfile::tempdir().unwrap();
        write_skill(
            &project.path().join(".claude/skills/release"),
            "release-notes",
            "Write release notes",
        );
        let skills = discover(project.path(), personal.path(), &[]);
        let skill = skills.iter().find(|s| s.name == "release-notes").unwrap();
        assert_eq!(skill.description, "Write release notes");
        assert_eq!(skill.instructions, "Steps here.");
    }

    #[test]
    fn lower_extension_skills_are_renamed_and_personal_ones_shadowed() {
        let project = tempfile::tempdir().unwrap();
        let personal = tempfile::tempdir().unwrap();
        let ext = tempfile::tempdir().unwrap();
        write_skill(
            &project.path().join(".muon/skills/review"),
            "review",
            "Project review",
        );
        write_skill(&personal.path().join("review"), "review", "Personal review");
        write_skill(&personal.path().join("web-ui"), "web-ui", "My web UI");
        write_skill(&ext.path().join("review"), "review", "Kit review");
        write_skill(&ext.path().join("web-ui"), "web-ui", "Bundled web UI");
        write_skill(&ext.path().join("deploy"), "deploy", "Kit deploy");
        let root = |extension_name: &str, skill: &str| SkillRoot {
            extension_name: extension_name.into(),
            bundled: extension_name == "building",
            dir: ext.path().join(skill),
        };
        let skills = discover(
            project.path(),
            personal.path(),
            &[
                root("kit", "review"),
                root("kit", "deploy"),
                root("building", "web-ui"),
            ],
        );
        let described = |name: &str| {
            skills
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.description.as_str())
        };
        assert_eq!(described("review"), Some("Project review"));
        assert_eq!(described("kit:review"), Some("Kit review"));
        assert_eq!(described("deploy"), Some("Kit deploy"));
        assert_eq!(
            described("web-ui"),
            Some("My web UI"),
            "~/.muon/skills shadows a bundled skill"
        );
        assert_eq!(described("building:web-ui"), None);
        assert!(!skills.iter().any(|s| s.description == "Personal review"));
    }
}
