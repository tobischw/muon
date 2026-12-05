//! The building defaults moved into the bundled `muon.building` extension
//! (§13). Settings written before that are carried over once, so nobody's
//! edits are lost. Each step removes the key it reads, which makes running
//! it again harmless.

use std::path::Path;

use anyhow::Result;
use serde_json::{Map, Value};

use crate::preferences::{self, DEFAULT_WRITING_STYLE, keys};

/// Turning these off now means disabling `muon.building`.
const LEGACY_USE_DEFAULTS: &str = "building.useDefaults";
/// Edited web UI defaults become the user's own `web-ui` skill.
const LEGACY_WEB_UI: &str = "building.webUi";
pub const BUILDING_EXTENSION: &str = "muon.building";

#[derive(Debug, Default, PartialEq)]
pub struct Migration {
    /// The new settings.json text, when anything moved.
    pub settings: Option<String>,
    pub disable_building: bool,
    /// The `SKILL.md` to write to `~/.muon/skills/web-ui/`.
    pub web_ui_skill: Option<String>,
}

/// What to change, given settings.json and the bundled plain style's text
/// (a writing style equal to it was never edited).
pub fn plan(settings_text: &str, plain_style: Option<&str>) -> Migration {
    let Ok(mut file) = preferences::parse_object(settings_text) else {
        return Migration::default();
    };
    let mut migration = Migration::default();
    let mut changed = false;
    if let Some(value) = file.shift_remove(LEGACY_USE_DEFAULTS) {
        migration.disable_building = value == Value::Bool(false);
        changed = true;
    }
    if let Some(value) = file.shift_remove(LEGACY_WEB_UI) {
        if let Some(text) = value.as_str().filter(|t| !t.trim().is_empty()) {
            migration.web_ui_skill = Some(format!(
                "---\nname: web-ui\ndescription: My defaults for building or changing a web interface: stack, look, forms, copy.\n---\n{}\n",
                text.trim()
            ));
        }
        changed = true;
    }
    if let Some(text) = file
        .get(keys::WRITING_STYLE)
        .and_then(Value::as_str)
        .map(str::to_owned)
        && !is_style_choice(&text)
    {
        if plain_style.is_none_or(|plain| plain.trim() != text.trim()) && !text.trim().is_empty() {
            append_custom_instructions(&mut file, &format!("Writing style:\n{}", text.trim()));
        }
        file.insert(
            keys::WRITING_STYLE.into(),
            Value::String(DEFAULT_WRITING_STYLE.into()),
        );
        changed = true;
    }
    if changed {
        let mut text =
            serde_json::to_string_pretty(&Value::Object(file)).expect("a JSON object serializes");
        text.push('\n');
        migration.settings = Some(text);
    }
    migration
}

/// `none` or `<extensionId>/<styleId>`, as opposed to the free text of old.
fn is_style_choice(value: &str) -> bool {
    value == "none"
        || value.split_once('/').is_some_and(|(extension, style)| {
            extension.contains('.') && !style.is_empty() && !value.contains(char::is_whitespace)
        })
}

fn append_custom_instructions(file: &mut Map<String, Value>, block: &str) {
    let existing = file
        .get(keys::CUSTOM_INSTRUCTIONS)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let combined = if existing.is_empty() {
        block.to_owned()
    } else {
        format!("{existing}\n\n{block}")
    };
    file.insert(keys::CUSTOM_INSTRUCTIONS.into(), Value::String(combined));
}

/// Write the user's `web-ui` skill, unless they already have one.
pub fn write_web_ui_skill(skills_dir: &Path, text: &str) -> Result<()> {
    let dir = skills_dir.join("web-ui");
    if dir.join("SKILL.md").exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("SKILL.md"), text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str = "Write plainly.";

    #[test]
    fn edited_writing_style_moves_into_custom_instructions() {
        let migration = plan(
            r#"{ "building.writingStyle": "Talk like a pirate.", "instructions.custom": "Use tabs." }"#,
            Some(PLAIN),
        );
        let file = preferences::parse_object(&migration.settings.unwrap()).unwrap();
        assert_eq!(file[keys::WRITING_STYLE], DEFAULT_WRITING_STYLE);
        assert_eq!(
            file[keys::CUSTOM_INSTRUCTIONS],
            "Use tabs.\n\nWriting style:\nTalk like a pirate."
        );
        assert!(!migration.disable_building);
    }

    #[test]
    fn an_unedited_style_just_becomes_the_plain_choice() {
        let migration = plan(
            r#"{ "building.writingStyle": " Write plainly. " }"#,
            Some(PLAIN),
        );
        let file = preferences::parse_object(&migration.settings.unwrap()).unwrap();
        assert_eq!(file[keys::WRITING_STYLE], DEFAULT_WRITING_STYLE);
        assert!(!file.contains_key(keys::CUSTOM_INSTRUCTIONS));
    }

    #[test]
    fn defaults_off_disables_building_and_web_ui_becomes_a_skill() {
        let migration = plan(
            r#"{ "building.useDefaults": false, "building.webUi": "Use Svelte." }"#,
            Some(PLAIN),
        );
        assert!(migration.disable_building);
        assert!(
            migration
                .web_ui_skill
                .unwrap()
                .ends_with("---\nUse Svelte.\n")
        );
        let file = preferences::parse_object(&migration.settings.unwrap()).unwrap();
        assert!(file.is_empty());
    }

    #[test]
    fn current_settings_need_nothing() {
        assert_eq!(
            plan(
                r#"{ "building.writingStyle": "acme.kit/terse" }"#,
                Some(PLAIN)
            ),
            Migration::default()
        );
        assert_eq!(
            plan(r#"{ "building.writingStyle": "none" }"#, Some(PLAIN)),
            Migration::default()
        );
        assert_eq!(plan("", Some(PLAIN)), Migration::default());
    }
}
