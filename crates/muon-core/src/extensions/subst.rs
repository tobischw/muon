//! Variables in manifest strings: `${setting:<own key>}`, `${env:NAME}` and
//! `${extensionPath}`.
//!
//! They're substituted only where the result is data: provider files, MCP
//! server commands, arguments, URLs, headers and env, and external agents.
//! Shell command lines (hooks and `shell` commands) never get substituted
//! text, because a value would then be parsed as shell syntax: a setting
//! holding `'; rm -rf ~ #` would run. They get the values as environment
//! variables instead ([`shell_env`]), which the shell expands as data, and
//! validation refuses the `${…}` forms in them ([`in_shell_text`]).

use std::path::Path;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::{Map, Value};

static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\{(?:setting:([A-Za-z0-9._-]+)|env:([A-Za-z_][A-Za-z0-9_]*)|(extensionPath))\}")
        .expect("a valid pattern")
});

/// The extension's folder, for shell commands.
pub const EXTENSION_PATH_ENV: &str = "MUON_EXTENSION_PATH";
const SETTING_ENV_PREFIX: &str = "MUON_SETTING_";

/// What variables resolve to for one extension.
pub struct Vars<'a> {
    /// Effective setting values (only the extension's own keys are referenced).
    pub settings: &'a Map<String, Value>,
    pub extension_path: &'a Path,
}

impl Vars<'_> {
    /// Substitute in text that is used as data, never as shell syntax.
    pub fn apply(&self, text: &str) -> String {
        VARIABLE
            .replace_all(text, |caps: &Captures| {
                if let Some(key) = caps.get(1) {
                    self.settings
                        .get(key.as_str())
                        .map(as_text)
                        .unwrap_or_default()
                } else if let Some(name) = caps.get(2) {
                    std::env::var(name.as_str()).unwrap_or_default()
                } else {
                    self.extension_path.to_string_lossy().into_owned()
                }
            })
            .into_owned()
    }

    /// Substitute inside every string of a JSON document, so values with
    /// quotes can't break its syntax.
    pub fn apply_json(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.apply(text),
            Value::Array(items) => items.iter_mut().for_each(|v| self.apply_json(v)),
            Value::Object(map) => map.values_mut().for_each(|v| self.apply_json(v)),
            _ => {}
        }
    }
}

/// What a shell command of one extension gets on top of Muon's environment:
/// `MUON_EXTENSION_PATH` and `MUON_SETTING_<KEY>` for each of `own_keys`
/// (see [`setting_env_name`]), with `settings` values or else `defaults`.
pub fn shell_env<'k>(
    own_keys: impl IntoIterator<Item = (&'k str, &'k Value)>,
    settings: &Map<String, Value>,
    extension_path: &Path,
) -> Vec<(String, String)> {
    let mut env = vec![(
        EXTENSION_PATH_ENV.to_owned(),
        extension_path.to_string_lossy().into_owned(),
    )];
    for (key, default) in own_keys {
        let value = settings.get(key).unwrap_or(default);
        // The OS can't pass a NUL in an environment value; it would fail the spawn.
        env.push((setting_env_name(key), as_text(value).replace('\0', "")));
    }
    env
}

/// `guardrails.extraBlockedCommands` → `MUON_SETTING_GUARDRAILS_EXTRA_BLOCKED_COMMANDS`:
/// camelCase words split, everything else not alphanumeric becomes `_`.
pub fn setting_env_name(key: &str) -> String {
    let mut name = SETTING_ENV_PREFIX.to_owned();
    let mut previous: Option<char> = None;
    for c in key.chars() {
        if c.is_ascii_uppercase()
            && previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
        {
            name.push('_');
        }
        name.push(if c.is_ascii_alphanumeric() {
            c.to_ascii_uppercase()
        } else {
            '_'
        });
        previous = Some(c);
    }
    name
}

/// A setting value as it appears inside a string.
fn as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(as_text).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

/// The setting keys `text` refers to.
pub fn setting_references(text: &str) -> impl Iterator<Item = &str> {
    VARIABLE
        .captures_iter(text)
        .filter_map(|caps| caps.get(1).map(|m| m.as_str()))
}

/// The environment variables `text` reads with `${env:NAME}`.
pub fn env_references(text: &str) -> impl Iterator<Item = &str> {
    VARIABLE
        .captures_iter(text)
        .filter_map(|caps| caps.get(2).map(|m| m.as_str()))
}

/// Each `${…}` variable in a shell command line, as `(the variable, the
/// environment reference to write instead)`. Shell text is never
/// substituted, so these are validation problems.
pub fn in_shell_text(text: &str) -> impl Iterator<Item = (&str, String)> {
    VARIABLE.captures_iter(text).map(|caps| {
        let instead = if let Some(key) = caps.get(1) {
            setting_env_name(key.as_str())
        } else if let Some(name) = caps.get(2) {
            name.as_str().to_owned()
        } else {
            EXTENSION_PATH_ENV.to_owned()
        };
        (
            caps.get(0).expect("the whole match").as_str(),
            format!("\"${instead}\""),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn substitutes_known_variables_and_leaves_shell_ones() {
        let settings = json!({ "webKit.agent": "kit \"1\"", "webKit.on": true });
        let vars = Vars {
            settings: settings.as_object().unwrap(),
            extension_path: Path::new("/ext"),
        };
        assert_eq!(
            vars.apply(
                "${extensionPath}/run --ua=${setting:webKit.agent} ${setting:webKit.on} ${HOME}"
            ),
            "/ext/run --ua=kit \"1\" true ${HOME}"
        );
        let mut doc = json!({ "baseUrl": "${setting:webKit.agent}/v1" });
        vars.apply_json(&mut doc);
        assert_eq!(doc["baseUrl"], "kit \"1\"/v1");
        assert_eq!(
            setting_references("${setting:a.b} ${env:X} ${setting:c.d}").collect::<Vec<_>>(),
            ["a.b", "c.d"]
        );
        assert_eq!(
            env_references("${setting:a.b} ${env:X} ${HOME} ${env:Y}").collect::<Vec<_>>(),
            ["X", "Y"]
        );
    }

    #[test]
    fn setting_env_names_split_camel_case() {
        assert_eq!(
            setting_env_name("guardrails.extraBlockedCommands"),
            "MUON_SETTING_GUARDRAILS_EXTRA_BLOCKED_COMMANDS"
        );
        assert_eq!(
            setting_env_name("testGate.maxAttempts"),
            "MUON_SETTING_TEST_GATE_MAX_ATTEMPTS"
        );
        assert_eq!(setting_env_name("kit.v2Url-x"), "MUON_SETTING_KIT_V2_URL_X");
    }

    #[test]
    fn shell_env_carries_values_and_defaults() {
        let settings = json!({ "kit.on": true, "kit.list": ["a", "b"], "kit.text": "a\0b" });
        let declared = [
            ("kit.on", json!(false)),
            ("kit.list", json!([])),
            ("kit.text", json!("")),
            ("kit.unset", json!(3)),
        ];
        let env = shell_env(
            declared.iter().map(|(k, v)| (*k, v)),
            settings.as_object().unwrap(),
            Path::new("/ext"),
        );
        assert_eq!(
            env,
            [
                ("MUON_EXTENSION_PATH", "/ext"),
                ("MUON_SETTING_KIT_ON", "true"),
                ("MUON_SETTING_KIT_LIST", "a,b"),
                ("MUON_SETTING_KIT_TEXT", "ab"),
                ("MUON_SETTING_KIT_UNSET", "3"),
            ]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
        );
    }

    #[test]
    fn shell_text_variables_are_named_with_their_replacement() {
        let found: Vec<_> = in_shell_text(
            "node \"${extensionPath}/x.mjs\" --a '${setting:kit.someKey}' ${env:TOKEN} ${HOME}",
        )
        .collect();
        assert_eq!(
            found,
            [
                ("${extensionPath}", "\"$MUON_EXTENSION_PATH\"".to_owned()),
                (
                    "${setting:kit.someKey}",
                    "\"$MUON_SETTING_KIT_SOME_KEY\"".to_owned()
                ),
                ("${env:TOKEN}", "\"$TOKEN\"".to_owned()),
            ]
        );
    }
}
