//! Checking a setting's value against its kind, for Muon's own settings and the ones extensions
//! declare alike.

use serde_json::Value;

use crate::protocol::SettingKind;

/// Why `value` isn't acceptable for `kind`, if it isn't.
pub fn check(kind: &SettingKind, value: &Value) -> Result<(), String> {
    let in_range = |n: f64, min: Option<f64>, max: Option<f64>| {
        min.is_none_or(|m| n >= m) && max.is_none_or(|m| n <= m)
    };
    let ok = match kind {
        SettingKind::Boolean => value.is_boolean(),
        SettingKind::Integer { min, max } => value
            .as_i64()
            .is_some_and(|n| in_range(n as f64, min.map(|m| m as f64), max.map(|m| m as f64))),
        SettingKind::Number { min, max } => value.as_f64().is_some_and(|n| in_range(n, *min, *max)),
        SettingKind::String { .. } => value.is_string(),
        SettingKind::Enum { options, open } => value
            .as_str()
            .is_some_and(|v| *open || options.iter().any(|o| o.value == v)),
        SettingKind::StringList => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        // Shapes are checked per key, in `check_setting`.
        SettingKind::Json => true,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("expected {}", describe(kind)))
    }
}

fn describe(kind: &SettingKind) -> String {
    let range = |min: Option<String>, max: Option<String>| match (min, max) {
        (Some(min), Some(max)) => format!(" from {min} to {max}"),
        _ => String::new(),
    };
    match kind {
        SettingKind::Boolean => "true or false".into(),
        SettingKind::Integer { min, max } => {
            format!(
                "a whole number{}",
                range(min.map(|n| n.to_string()), max.map(|n| n.to_string()))
            )
        }
        SettingKind::Number { min, max } => {
            format!(
                "a number{}",
                range(min.map(|n| n.to_string()), max.map(|n| n.to_string()))
            )
        }
        SettingKind::String { .. } => "text".into(),
        SettingKind::Enum { open: true, .. } => "text".into(),
        SettingKind::Enum { options, .. } => {
            let values: Vec<String> = options.iter().map(|o| format!("\"{}\"", o.value)).collect();
            format!("one of {}", values.join(", "))
        }
        SettingKind::StringList => "a list of strings".into(),
        SettingKind::Json => "JSON".into(),
    }
}
