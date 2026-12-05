//! Variables in manifest strings: `${setting:<own key>}`, `${env:NAME}` and
//! `${extensionPath}`. Any other `${…}` is left alone, because hook and
//! MCP command lines are shell text where `${HOME}` means the shell's.

use std::path::Path;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::{Map, Value};

static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\{(?:setting:([A-Za-z0-9._-]+)|env:([A-Za-z_][A-Za-z0-9_]*)|(extensionPath))\}")
        .expect("a valid pattern")
});

/// What variables resolve to for one extension.
pub struct Vars<'a> {
    /// Effective setting values (only the extension's own keys are referenced).
    pub settings: &'a Map<String, Value>,
    pub extension_path: &'a Path,
}

impl Vars<'_> {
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
    }
}
