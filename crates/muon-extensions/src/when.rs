//! `when` clauses on commands and menu items: a few context keys, each tested
//! alone (`thread.hasBranch`), negated (`!project.shared`) or compared with a
//! plain value (`thread.status == idle`), joined by `&&` and `||`. There are no
//! parentheses or calls, and nothing is evaluated here: Muon's UI evaluates
//! them (`src/features/extensions/contributions/when.ts`). The same rule is
//! the `when` pattern in `docs/schemas/muon-extension.schema.json` and in the
//! marketplace packer; `docs/schemas/when-clauses.json` holds the cases every
//! copy is tested against.

use std::sync::LazyLock;

use regex::Regex;

/// What a clause can test. `src/features/extensions/contributions/when.ts`
/// fills them in.
pub const CONTEXT_KEYS: &[&str] = &[
    "thread.hasBranch",
    "thread.status",
    "thread.archived",
    "file.ext",
    "file.isFolder",
    "tab.kind",
    "project.shared",
];

/// Clauses are short; a longer one is a sign of logic that belongs in code.
pub const MAX_LENGTH: usize = 200;

/// The whole grammar as one pattern, so the schema and the packer can use it as is.
pub fn pattern() -> String {
    let keys = CONTEXT_KEYS
        .iter()
        .map(|k| regex::escape(k))
        .collect::<Vec<_>>()
        .join("|");
    let key = format!("(?:{keys})");
    let term = format!(r"\s*(?:!\s*{key}|{key}\s*(?:==|!=)\s*[A-Za-z0-9_.-]+|{key})\s*");
    format!(r"^{term}(?:(?:&&|\|\|){term})*$")
}

static WHEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(&pattern()).expect("a valid pattern"));

/// Whether `text` is a clause Muon can evaluate; the error says what's allowed.
pub fn check(text: &str) -> Result<(), String> {
    if text.len() > MAX_LENGTH {
        return Err(format!("is longer than {MAX_LENGTH} characters"));
    }
    if WHEN.is_match(text) {
        return Ok(());
    }
    Err(format!(
        "\"{text}\" isn't a when clause: test {} alone, with ! or with == and != against a plain value, joined by && and ||",
        CONTEXT_KEYS.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::Value;

    use super::*;

    /// The cases the UI's evaluator and the packer are tested against too.
    fn cases() -> Value {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schemas/when-clauses.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn the_shared_cases_hold() {
        let cases = cases();
        let keys: Vec<&str> = cases["keys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap())
            .collect();
        assert_eq!(keys, CONTEXT_KEYS);
        for valid in cases["valid"].as_array().unwrap() {
            let text = valid.as_str().unwrap();
            assert!(check(text).is_ok(), "{text}: {:?}", check(text));
        }
        for invalid in cases["invalid"].as_array().unwrap() {
            let text = invalid.as_str().unwrap();
            assert!(check(text).is_err(), "{text} passed");
        }
    }

    #[test]
    fn the_schema_carries_the_same_pattern() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/schemas/muon-extension.schema.json");
        let schema: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let when = &schema["$defs"]["when"];
        assert_eq!(
            when["pattern"],
            pattern(),
            "regenerate it from when::pattern()"
        );
        assert_eq!(when["maxLength"], MAX_LENGTH);
    }

    #[test]
    fn errors_name_the_keys() {
        let error = check("thread.branch").unwrap_err();
        assert!(error.contains("thread.hasBranch"), "{error}");
        assert!(check(&"thread.archived && ".repeat(20)).is_err());
    }
}
