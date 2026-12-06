//! Checking a remote tool call's input against its tool's schema before
//! the host runs it (protocol §9.5).
//!
//! A client can send any input it likes, so the host refuses what doesn't
//! fit before the tool sees it. This covers the part of JSON Schema tool
//! definitions use for their shape (types, required and unknown properties,
//! enums and constants, items, alternatives, numeric bounds). Keywords it
//! doesn't know pass: each tool still parses its own input strictly.

use serde_json::Value;

/// Why `input` doesn't fit `schema`, naming where.
pub(crate) fn check(schema: &Value, input: &Value) -> Result<(), String> {
    check_at(schema, input, "input")
}

fn check_at(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let Some(schema) = schema.as_object() else {
        return Ok(());
    };
    if let Some(expected) = schema.get("type")
        && !fits_type(expected, value)
    {
        return Err(format!("{at} should be {}", describe_type(expected)));
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        return Err(format!("{at} isn't one of the allowed values"));
    }
    if let Some(constant) = schema.get("const")
        && constant != value
    {
        return Err(format!("{at} should be {constant}"));
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(branches) = schema.get(key).and_then(Value::as_array)
            && !branches.iter().any(|b| check_at(b, value, at).is_ok())
        {
            return Err(format!("{at} doesn't match any of its allowed shapes"));
        }
    }
    if let Some(number) = value.as_f64() {
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
            && number < min
        {
            return Err(format!("{at} should be at least {min}"));
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
            && number > max
        {
            return Err(format!("{at} should be at most {max}"));
        }
    }
    if let Some(object) = value.as_object() {
        let properties = schema.get("properties").and_then(Value::as_object);
        for name in schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !object.contains_key(name) {
                return Err(format!("{at}.{name} is missing"));
            }
        }
        for (name, field) in object {
            match properties.and_then(|p| p.get(name)) {
                Some(property) => check_at(property, field, &format!("{at}.{name}"))?,
                None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                    return Err(format!("{at}.{name} isn't a known property"));
                }
                None => {
                    if let Some(extra) = schema.get("additionalProperties") {
                        check_at(extra, field, &format!("{at}.{name}"))?;
                    }
                }
            }
        }
    }
    if let (Some(items), Some(array)) = (schema.get("items"), value.as_array()) {
        for (i, item) in array.iter().enumerate() {
            check_at(items, item, &format!("{at}[{i}]"))?;
        }
    }
    Ok(())
}

fn fits_type(expected: &Value, value: &Value) -> bool {
    match expected {
        Value::String(kind) => fits_one(kind, value),
        Value::Array(kinds) => kinds
            .iter()
            .filter_map(Value::as_str)
            .any(|kind| fits_one(kind, value)),
        _ => true,
    }
}

fn fits_one(kind: &str, value: &Value) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => true,
    }
}

fn describe_type(expected: &Value) -> String {
    match expected {
        Value::Array(kinds) => {
            let kinds: Vec<&str> = kinds.iter().filter_map(Value::as_str).collect();
            format!("one of {}", kinds.join(", "))
        }
        other => {
            let kind = other.as_str().unwrap_or("value");
            let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!("{article} {kind}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bash() -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": { "type": "string" },
                "timeout": { "type": "integer", "minimum": 1 },
                "mode": { "enum": ["run", "background"] },
                "files": { "type": "array", "items": { "type": "string" } },
                "target": { "oneOf": [{ "type": "string" }, { "type": "object" }] }
            },
            "required": ["command"],
            "additionalProperties": false
        })
    }

    #[test]
    fn inputs_that_fit_pass() {
        let input = json!({
            "command": "ls", "timeout": 5, "mode": "run", "files": ["a"], "target": {}
        });
        assert_eq!(check(&bash(), &input), Ok(()));
        // Keywords it doesn't know don't refuse anything.
        let schema = json!({ "type": "object", "properties": { "id": { "$ref": "#/x" } } });
        assert_eq!(check(&schema, &json!({ "id": 3, "other": true })), Ok(()));
    }

    #[test]
    fn inputs_that_dont_fit_are_refused_with_where() {
        let cases = [
            (json!("ls"), "input should be an object"),
            (json!({}), "input.command is missing"),
            (json!({ "command": 1 }), "input.command should be a string"),
            (
                json!({ "command": "ls", "timeout": 0 }),
                "input.timeout should be at least 1",
            ),
            (
                json!({ "command": "ls", "timeout": 1.5 }),
                "input.timeout should be an integer",
            ),
            (
                json!({ "command": "ls", "mode": "nohup" }),
                "input.mode isn't one of the allowed values",
            ),
            (
                json!({ "command": "ls", "files": ["a", 2] }),
                "input.files[1] should be a string",
            ),
            (
                json!({ "command": "ls", "target": 3 }),
                "input.target doesn't match any of its allowed shapes",
            ),
            (
                json!({ "command": "ls", "sudo": true }),
                "input.sudo isn't a known property",
            ),
        ];
        for (input, error) in cases {
            assert_eq!(check(&bash(), &input), Err(error.to_owned()), "{input}");
        }
    }
}
