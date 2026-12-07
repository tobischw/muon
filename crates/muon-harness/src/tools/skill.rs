//! Loading a skill's instructions, or a supporting file from its folder.
//! Skills come from the agent's [`SkillBook`], which Muon keeps current
//! while it runs; the definition names none, so it never changes.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, CallView, Tool, ToolContext, ToolOutput, confine_path, parse_input};
use crate::skills::{SKILL_FILE, Skill, SkillBook, render};

/// Files of a skill's folder listed with its instructions, at most.
const MAX_LISTED_FILES: usize = 40;

pub struct SkillTool {
    book: SkillBook,
}

impl SkillTool {
    pub fn new(book: SkillBook) -> Self {
        Self { book }
    }
}

#[derive(Deserialize)]
struct SkillInput {
    name: String,
    file: Option<String>,
}

#[async_trait]
impl Tool for SkillTool {
    fn name(&self) -> &'static str {
        "skill"
    }
    fn description(&self) -> &'static str {
        "Load a skill listed in your instructions or in a note: its instructions, and the files in its folder. \
         Call this as soon as a task matches a skill's description, before starting the work. Pass `file` to read \
         a supporting file the skill mentions; run its scripts with `bash` from the folder it gives."
    }
    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "The skill's name, as listed"},
                "file": {"type": "string", "description": "A file inside the skill's folder"}
            },
            "required": ["name"]
        })
    }
    fn access(&self, _input: &Value) -> Access {
        Access::Read
    }
    fn view(&self, input: &Value) -> CallView {
        CallView {
            title: format!("Use skill {}", input["name"].as_str().unwrap_or_default()),
            detail: input["file"].as_str().map(str::to_owned),
        }
    }

    async fn run(&self, input: Value, _ctx: &ToolContext) -> ToolOutput {
        let input: SkillInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let Some(skill) = self.book.find(&input.name) else {
            let names: Vec<String> = self
                .book
                .skills()
                .into_iter()
                .filter(Skill::offered)
                .map(|s| s.name)
                .collect();
            return ToolOutput::error(format!(
                "No skill named {}. Skills: {}.",
                input.name,
                if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                }
            ));
        };
        let Some(file) = input.file else {
            if !skill.offered() {
                return ToolOutput::error(format!(
                    "Only the user starts {0}, by typing /{0}.",
                    skill.name
                ));
            }
            return ToolOutput::ok(loaded(&skill), "loaded");
        };
        let path = match confine_path(&skill.dir, &file) {
            Ok(p) => p,
            Err(e) => return ToolOutput::error(e),
        };
        match tokio::fs::read_to_string(&path).await {
            Ok(text) => ToolOutput::ok(text, file),
            Err(e) => ToolOutput::error(format!("Cannot read {file}: {e}")),
        }
    }
}

/// The instructions, after where the skill's files are, so the agent can
/// read them with `file` and run its scripts.
fn loaded(skill: &Skill) -> String {
    let mut files = Vec::new();
    list_files(&skill.dir, &skill.dir, &mut files);
    files.sort();
    let mut text = format!("Skill folder: {}", skill.dir.display());
    if !files.is_empty() {
        text.push_str(&format!("\nFiles: {}", files.join(", ")));
    }
    text.push_str("\n\n");
    text.push_str(&render(skill, None));
    text
}

fn list_files(root: &std::path::Path, dir: &std::path::Path, files: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if files.len() >= MAX_LISTED_FILES {
            return;
        }
        let path = entry.path();
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        if hidden {
            continue;
        }
        if path.is_dir() {
            list_files(root, &path, files);
        } else if let Ok(relative) = path.strip_prefix(root)
            && relative != std::path::Path::new(SKILL_FILE)
        {
            files.push(relative.display().to_string());
        }
    }
}
