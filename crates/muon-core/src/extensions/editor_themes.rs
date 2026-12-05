//! Editor theme files (`contributes.editorThemes`): Monaco's own theme format,
//! or a VS Code color theme so people can bring the themes they already use.
//! The engine only checks them; the UI converts VS Code themes for Monaco.
//!
//! Files may be JSONC, as VS Code themes often are. What reaches the UI is
//! plain JSON reduced to the keys its format uses, so it stays small and
//! every color in it has been checked.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::protocol::{EditorThemeFormat, ThemeAppearance};

/// Real VS Code themes are well under 200 KB; this only stops accidents.
pub const MAX_EDITOR_THEME_BYTES: u64 = 512 * 1024;

/// Monaco's token color pattern (`colorRegExp` in its tokenization support):
/// anything else, three-digit hex included, throws when the theme is set.
static TOKEN_COLOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^#?[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$").expect("valid pattern"));
/// Workbench colors and VS Code token colors: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`.
static HEX_COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^#([0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$").expect("valid pattern")
});

const FONT_STYLES: &[&str] = &["italic", "bold", "underline", "strikethrough"];

/// A valid theme file.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorTheme {
    pub format: EditorThemeFormat,
    /// The file reduced to the keys its format uses.
    pub theme: Value,
}

/// Check a theme file's text against the appearance its manifest entry
/// declares. Problems name the place in the file, e.g.
/// `rules[3].foreground: "#12" isn't a hex color`.
pub fn parse(text: &str, appearance: ThemeAppearance) -> Result<EditorTheme, Vec<String>> {
    let value: Value = serde_json::from_str(&strip_jsonc(text))
        .map_err(|e| vec![format!("isn't valid JSON: {e}")])?;
    let Some(object) = value.as_object() else {
        return Err(vec!["must be a JSON object".into()]);
    };
    let mut check = Problems::default();
    let theme = if object.contains_key("base") {
        check.monaco(object, appearance);
        EditorTheme {
            format: EditorThemeFormat::Monaco,
            theme: pick(object, &["base", "inherit", "rules", "colors"]),
        }
    } else if object.contains_key("tokenColors") || object.contains_key("colors") {
        check.vscode(object, appearance);
        EditorTheme {
            format: EditorThemeFormat::Vscode,
            theme: pick(object, &["type", "colors", "tokenColors"]),
        }
    } else {
        return Err(vec![
            "isn't a Monaco theme (no \"base\") or a VS Code color theme (no \"colors\" or \"tokenColors\")".into(),
        ]);
    };
    if check.0.is_empty() {
        Ok(theme)
    } else {
        Err(check.0)
    }
}

fn pick(object: &Map<String, Value>, keys: &[&str]) -> Value {
    let picked = keys
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), object.get(*key)?.clone())))
        .collect();
    Value::Object(picked)
}

#[derive(Default)]
struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, at: &str, message: impl std::fmt::Display) {
        self.0.push(format!("{at}: {message}"));
    }

    fn monaco(&mut self, theme: &Map<String, Value>, appearance: ThemeAppearance) {
        let base_appearance = match theme["base"].as_str() {
            Some("vs" | "hc-light") => Some(ThemeAppearance::Light),
            Some("vs-dark" | "hc-black") => Some(ThemeAppearance::Dark),
            _ => {
                self.add("base", "must be vs, vs-dark, hc-black or hc-light");
                None
            }
        };
        if let Some(base) = base_appearance
            && base != appearance
        {
            self.add("base", mismatch(appearance, base));
        }
        if theme.get("inherit").is_some_and(|v| !v.is_boolean()) {
            self.add("inherit", "must be true or false");
        }
        if let Some(rules) = theme.get("rules") {
            let Some(rules) = rules.as_array() else {
                return self.add("rules", "must be a list");
            };
            for (i, rule) in rules.iter().enumerate() {
                let at = format!("rules[{i}]");
                let Some(rule) = rule.as_object() else {
                    self.add(&at, "must be an object");
                    continue;
                };
                if !rule.get("token").is_some_and(Value::is_string) {
                    self.add(&format!("{at}.token"), "must be a string");
                }
                for key in ["foreground", "background"] {
                    self.color(&format!("{at}.{key}"), rule.get(key), &TOKEN_COLOR, false);
                }
                self.font_style(&format!("{at}.fontStyle"), rule.get("fontStyle"));
            }
        }
        self.colors(theme.get("colors"), false);
    }

    fn vscode(&mut self, theme: &Map<String, Value>, appearance: ThemeAppearance) {
        if theme.contains_key("include") {
            self.add(
                "include",
                "isn't supported; merge the included theme into this file",
            );
        }
        let declared = match theme.get("type").and_then(Value::as_str) {
            Some("light") => Some(ThemeAppearance::Light),
            Some("dark") => Some(ThemeAppearance::Dark),
            // High-contrast types (hc, hcLight, …) say nothing we check.
            _ => None,
        };
        if let Some(declared) = declared
            && declared != appearance
        {
            self.add("type", mismatch(appearance, declared));
        }
        self.colors(theme.get("colors"), true);
        match theme.get("tokenColors") {
            None => {}
            Some(Value::String(_)) => self.add(
                "tokenColors",
                "a path to a .tmTheme file isn't supported; put the rules in this file",
            ),
            Some(Value::Array(rules)) => {
                for (i, rule) in rules.iter().enumerate() {
                    self.token_color(&format!("tokenColors[{i}]"), rule);
                }
            }
            Some(_) => self.add("tokenColors", "must be a list"),
        }
    }

    fn token_color(&mut self, at: &str, rule: &Value) {
        let Some(rule) = rule.as_object() else {
            return self.add(at, "must be an object");
        };
        if rule.get("name").is_some_and(|v| !v.is_string()) {
            self.add(&format!("{at}.name"), "must be a string");
        }
        match rule.get("scope") {
            None | Some(Value::String(_)) => {}
            Some(Value::Array(scopes)) if scopes.iter().all(Value::is_string) => {}
            Some(_) => self.add(
                &format!("{at}.scope"),
                "must be a string or a list of strings",
            ),
        }
        let Some(settings) = rule.get("settings") else {
            return;
        };
        let Some(settings) = settings.as_object() else {
            return self.add(&format!("{at}.settings"), "must be an object");
        };
        for key in ["foreground", "background"] {
            self.color(
                &format!("{at}.settings.{key}"),
                settings.get(key),
                &HEX_COLOR,
                false,
            );
        }
        self.font_style(
            &format!("{at}.settings.fontStyle"),
            settings.get("fontStyle"),
        );
    }

    /// Workbench colors (`editor.background`, …). VS Code reads null as unset.
    fn colors(&mut self, colors: Option<&Value>, null_allowed: bool) {
        let Some(colors) = colors else { return };
        let Some(colors) = colors.as_object() else {
            return self.add("colors", "must be an object");
        };
        for (key, value) in colors {
            self.color(
                &format!("colors.{key}"),
                Some(value),
                &HEX_COLOR,
                null_allowed,
            );
        }
    }

    fn color(&mut self, at: &str, value: Option<&Value>, pattern: &Regex, null_allowed: bool) {
        match value {
            None => {}
            Some(Value::Null) if null_allowed => {}
            Some(Value::String(color)) if pattern.is_match(color) => {}
            Some(Value::String(color)) => self.add(at, format!("\"{color}\" isn't a hex color")),
            Some(other) => self.add(at, format!("{other} isn't a hex color")),
        }
    }

    fn font_style(&mut self, at: &str, value: Option<&Value>) {
        match value {
            None => {}
            Some(Value::String(style))
                if style.split_whitespace().all(|w| FONT_STYLES.contains(&w)) => {}
            Some(_) => self.add(
                at,
                "use italic, bold, underline and strikethrough, separated by spaces",
            ),
        }
    }
}

fn mismatch(declared: ThemeAppearance, file: ThemeAppearance) -> String {
    let name = |a: ThemeAppearance| match a {
        ThemeAppearance::Light => "light",
        ThemeAppearance::Dark => "dark",
    };
    format!(
        "the file is a {} theme, but the manifest says \"{}\"",
        name(file),
        name(declared)
    )
}

/// JSONC to JSON: drops `//` and `/* */` comments and trailing commas,
/// leaving strings (and the `//` in URLs inside them) alone. Malformed input
/// passes through for the JSON parser to report.
pub fn strip_jsonc(text: &str) -> String {
    let mut without_comments = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            without_comments.push(c);
            match c {
                '\\' => without_comments.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                without_comments.push(c);
            }
            ('/', Some('/')) => {
                // Up to the newline, which is kept so error lines stay right.
                while chars.next_if(|&next| next != '\n').is_some() {}
            }
            ('/', Some('*')) => {
                chars.next();
                let mut previous = ' ';
                for next in chars.by_ref() {
                    if next == '\n' {
                        without_comments.push('\n');
                    }
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
            }
            _ => without_comments.push(c),
        }
    }
    drop_trailing_commas(&without_comments)
}

/// Removes a `,` followed only by whitespace before `}` or `]`.
fn drop_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if in_string {
            in_string = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if c == '"' {
            in_string = true;
        } else if c == ',' && text[i + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use ThemeAppearance::{Dark, Light};

    fn problems(text: &str, appearance: ThemeAppearance) -> Vec<String> {
        parse(text, appearance).expect_err("problems")
    }

    #[test]
    fn jsonc_loses_comments_and_trailing_commas_but_not_strings() {
        let text = r#"{
            // a line comment
            "url": "https://example.com/a//b", /* block
            comment */ "s": "not // a comment, /* nor this */",
            "q": "escaped \" quote, // still a string",
            "list": [1, 2, ],
            "trailing": { "a": "}", },
        }"#;
        let value: Value = serde_json::from_str(&strip_jsonc(text)).unwrap();
        assert_eq!(
            value,
            json!({
                "url": "https://example.com/a//b",
                "s": "not // a comment, /* nor this */",
                "q": "escaped \" quote, // still a string",
                "list": [1, 2],
                "trailing": { "a": "}" },
            })
        );
    }

    #[test]
    fn jsonc_keeps_line_numbers() {
        let text = "{\n// one\n/* two\nthree */\n\"a\": 1 }";
        assert_eq!(strip_jsonc(text).lines().count(), text.lines().count());
    }

    #[test]
    fn a_monaco_theme_is_detected_and_reduced() {
        let text = r##"{ "name": "Dusk", "base": "vs-dark", "inherit": true,
            "rules": [{ "token": "comment", "foreground": "6a737d", "fontStyle": "italic" },
                      { "token": "keyword", "foreground": "#ff7b72aa" }],
            "colors": { "editor.background": "#0d1117", "editor.foreground": "#ccc" } }"##;
        let theme = parse(text, Dark).unwrap();
        assert_eq!(theme.format, EditorThemeFormat::Monaco);
        assert_eq!(
            theme.theme.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["base", "inherit", "rules", "colors"]
        );
    }

    #[test]
    fn a_vscode_theme_is_detected_and_reduced() {
        let text = r##"{
            "$schema": "vscode://schemas/color-theme",
            "name": "Meadow", "type": "light",
            "colors": { "editor.background": "#fbfaf5", "editor.lineHighlightBackground": null },
            "tokenColors": [
                { "name": "Comments", "scope": ["comment", "punctuation.definition.comment"],
                  "settings": { "foreground": "#8a8", "fontStyle": "italic" } },
                { "scope": "keyword", "settings": { "fontStyle": "" } },
                { "settings": { "foreground": "#333333" } }
            ],
            "semanticTokenColors": { "variable": "#000000" },
        }"##;
        let theme = parse(text, Light).unwrap();
        assert_eq!(theme.format, EditorThemeFormat::Vscode);
        assert_eq!(
            theme.theme.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["type", "colors", "tokenColors"]
        );
    }

    #[test]
    fn neither_format_or_not_json_is_a_problem() {
        assert!(problems(r#"{ "name": "x" }"#, Light)[0].contains("isn't a Monaco theme"));
        assert!(problems("[1]", Light)[0].contains("JSON object"));
        assert!(problems("{ nope", Light)[0].starts_with("isn't valid JSON"));
    }

    #[test]
    fn monaco_problems_name_their_place() {
        let text = r##"{ "base": "vs-darkest", "inherit": "yes",
            "rules": [{ "token": "a", "foreground": "#fff" }, { "foreground": "123456" },
                      { "token": "b", "fontStyle": "oblique" }, 7],
            "colors": { "editor.background": "red" } }"##;
        assert_eq!(
            problems(text, Dark),
            [
                "base: must be vs, vs-dark, hc-black or hc-light",
                "inherit: must be true or false",
                "rules[0].foreground: \"#fff\" isn't a hex color",
                "rules[1].token: must be a string",
                "rules[2].fontStyle: use italic, bold, underline and strikethrough, separated by spaces",
                "rules[3]: must be an object",
                "colors.editor.background: \"red\" isn't a hex color",
            ]
        );
    }

    #[test]
    fn the_file_must_match_the_declared_appearance() {
        let monaco = problems(r#"{ "base": "vs" }"#, Dark);
        assert_eq!(
            monaco,
            ["base: the file is a light theme, but the manifest says \"dark\""]
        );
        let vscode = problems(r#"{ "type": "dark", "colors": {} }"#, Light);
        assert_eq!(
            vscode,
            ["type: the file is a dark theme, but the manifest says \"light\""]
        );
        assert!(parse(r#"{ "base": "hc-black" }"#, Dark).is_ok());
        assert!(parse(r#"{ "type": "hc", "colors": {} }"#, Light).is_ok());
    }

    #[test]
    fn vscode_problems_name_their_place() {
        let text = r##"{ "include": "./base.json", "colors": { "editor.foreground": "rgb(0,0,0)", "x": 3 },
            "tokenColors": [{ "scope": 1, "settings": { "foreground": "#12", "fontStyle": "heavy" } },
                            { "name": 2, "settings": [] }, "comment"] }"##;
        assert_eq!(
            problems(text, Light),
            [
                "include: isn't supported; merge the included theme into this file",
                "colors.editor.foreground: \"rgb(0,0,0)\" isn't a hex color",
                "colors.x: 3 isn't a hex color",
                "tokenColors[0].scope: must be a string or a list of strings",
                "tokenColors[0].settings.foreground: \"#12\" isn't a hex color",
                "tokenColors[0].settings.fontStyle: use italic, bold, underline and strikethrough, separated by spaces",
                "tokenColors[1].name: must be a string",
                "tokenColors[1].settings: must be an object",
                "tokenColors[2]: must be an object",
            ]
        );
        assert!(
            problems(r#"{ "tokenColors": "./theme.tmTheme" }"#, Light)[0]
                .starts_with("tokenColors: a path to a .tmTheme file")
        );
    }
}
