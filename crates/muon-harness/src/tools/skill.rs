//! Loading a skill's instructions, or a supporting file from its folder.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, CallView, Tool, ToolContext, ToolOutput, confine_path, parse_input};
use crate::skills::Skill;

pub struct SkillTool {
    skills: Vec<Skill>,
}

impl SkillTool {
    pub fn new(skills: Vec<Skill>) -> Self {
        Self { skills }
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
        "Load a skill listed in the system prompt. Call this as soon as a task matches a skill's \
         description, before starting the work. Pass `file` to read a supporting file the skill mentions."
    }
    fn input_schema(&self) -> Value {
        let names: Vec<&str> = self.skills.iter().map(|s| s.name.as_str()).collect();
        json!({
            "type": "object",
            "properties": {
                "name": {"type": "string", "enum": names},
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
            detail: None,
        }
    }

    async fn run(&self, input: Value, _ctx: &ToolContext) -> ToolOutput {
        let input: SkillInput = match parse_input(input) {
            Ok(i) => i,
            Err(e) => return e,
        };
        let Some(skill) = self.skills.iter().find(|s| s.name == input.name) else {
            return ToolOutput::error(format!("No skill named {}.", input.name));
        };
        let Some(file) = input.file else {
            return ToolOutput::ok(skill.instructions.clone(), "loaded");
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
