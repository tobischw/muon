//! A new skill's `SKILL.md`, from the name and description someone gave it.

/// The most characters a description may have, as in the Agent Skills format.
const MAX_DESCRIPTION_CHARS: usize = 1024;
const MAX_NAME_CHARS: usize = 64;

/// Why `name` can't name a new skill, if it can't: lowercase letters,
/// digits and hyphens, as Claude Code expects, and a folder name everywhere.
pub fn check_name(name: &str) -> Result<(), String> {
    let valid = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if name.is_empty() || name.len() > MAX_NAME_CHARS {
        return Err(format!(
            "A skill's name has 1 to {MAX_NAME_CHARS} characters."
        ));
    }
    if !valid || name.starts_with('-') || name.ends_with('-') {
        return Err("Use lowercase letters, digits and hyphens, like release-notes.".into());
    }
    Ok(())
}

/// The description on one line, or why it can't describe a skill.
pub fn check_description(description: &str) -> Result<String, String> {
    let line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return Err("Say what the skill does and when agents should use it.".into());
    }
    if line.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(format!(
            "Keep the description under {MAX_DESCRIPTION_CHARS} characters."
        ));
    }
    Ok(line)
}

/// A `SKILL.md` with `name` and `description` and a heading to write the
/// instructions under. Both must have passed their checks.
pub fn scaffold(name: &str, description: &str) -> String {
    let quoted = description.replace('\\', "\\\\").replace('"', "\\\"");
    let title = name.replace('-', " ");
    let title = title
        .char_indices()
        .map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c })
        .collect::<String>();
    format!(
        "---\nname: {name}\ndescription: \"{quoted}\"\n---\n\n# {title}\n\nWrite the steps an agent follows when it uses this skill.\n"
    )
}
