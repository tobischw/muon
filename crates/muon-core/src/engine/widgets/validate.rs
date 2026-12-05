//! Checking a `show_widget` input against the widget vocabulary and its limits.
//!
//! Pure: no engine state. Every problem becomes one readable message that
//! names the offending node, so the model can fix the call and retry.

use std::collections::HashSet;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::protocol::{ARTIFACT_PREFIX, WidgetAction, WidgetNode};

pub(crate) const MAX_DEPTH: usize = 4;
pub(crate) const MAX_NODES: usize = 60;
pub(crate) const MAX_BYTES: usize = 16 * 1024;
const MAX_ID_CHARS: usize = 64;

const NODE_TYPES: &[&str] = &[
    "row",
    "column",
    "card",
    "divider",
    "text",
    "stat",
    "badge",
    "list",
    "table",
    "code",
    "progress",
    "image",
    "preview",
    "choice",
    "toggle",
    "slider",
    "select",
    "text_input",
    "button",
];
const CONTAINERS: &[&str] = &["row", "column", "card"];

/// A valid `show_widget` call: show (or update) a widget, or remove one.
#[derive(Debug)]
pub(crate) enum Call {
    Show(ShowInput),
    /// The id of the widget to remove.
    Remove(String),
}

/// A widget to show.
#[derive(Debug)]
pub(crate) struct ShowInput {
    pub id: Option<String>,
    pub title: Option<String>,
    pub pin: bool,
    pub wait: bool,
    pub body: Vec<WidgetNode>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInput {
    id: Option<String>,
    title: Option<String>,
    pin: Option<bool>,
    wait: Option<bool>,
    remove: Option<bool>,
    body: Option<Vec<Value>>,
}

pub(crate) fn parse(input: Value) -> Result<Call, String> {
    let raw: RawInput = serde_json::from_value(input).map_err(|e| format!("Invalid input: {e}"))?;
    if let Some(id) = &raw.id {
        check_widget_id(id)?;
    }
    if raw.remove == Some(true) {
        return removal(raw).map(Call::Remove);
    }
    show(raw).map(Call::Show)
}

fn removal(raw: RawInput) -> Result<String, String> {
    let Some(id) = raw.id else {
        return Err("Pass the `id` of the widget to remove.".into());
    };
    if raw.body.is_some() || raw.title.is_some() || raw.pin.is_some() || raw.wait.is_some() {
        return Err("To remove a widget, pass only `id` and `remove: true`.".into());
    }
    Ok(id)
}

fn show(raw: RawInput) -> Result<ShowInput, String> {
    let Some(body) = raw.body else {
        return Err("`body` is missing. Pass the nodes to show, or `id` with `remove: true` to remove a widget.".into());
    };
    if body.is_empty() {
        return Err("`body` is empty. Add at least one node.".into());
    }
    let bytes = serde_json::to_string(&body).map_or(0, |s| s.len());
    if bytes > MAX_BYTES {
        return Err(format!(
            "The widget is {:.1} KB; the limit is {} KB. Shorten tables, lists and code, or split it into several widgets.",
            bytes as f64 / 1024.0,
            MAX_BYTES / 1024
        ));
    }
    let mut count = 0;
    let body = parse_nodes(&body, "body", 1, &mut count)?;
    let input = ShowInput {
        id: raw.id,
        title: raw
            .title
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty()),
        pin: raw.pin.unwrap_or(false),
        wait: raw.wait.unwrap_or(false),
        body,
    };
    check_semantics(&input)?;
    Ok(input)
}

fn check_widget_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty()
        && id.chars().count() <= MAX_ID_CHARS
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "Widget id \"{id}\" must be 1-{MAX_ID_CHARS} letters, digits, '_', '-' or '.'. Omit it to get one."
        ))
    }
}

// ---- Structure ------------------------------------------------------------

fn parse_nodes(
    raw: &[Value],
    path: &str,
    depth: usize,
    count: &mut usize,
) -> Result<Vec<WidgetNode>, String> {
    raw.iter()
        .enumerate()
        .map(|(i, node)| parse_node(node, &format!("{path}[{i}]"), depth, count))
        .collect()
}

fn parse_node(
    raw: &Value,
    path: &str,
    depth: usize,
    count: &mut usize,
) -> Result<WidgetNode, String> {
    *count += 1;
    if *count > MAX_NODES {
        return Err(format!(
            "Too many nodes: a widget holds at most {MAX_NODES}. Summarize (fewer rows or items) or split it into several widgets."
        ));
    }
    if depth > MAX_DEPTH {
        return Err(format!(
            "{path} is nested {depth} levels deep; the limit is {MAX_DEPTH}. Flatten the rows, columns and cards."
        ));
    }
    let Some(object) = raw.as_object() else {
        return Err(format!("{path} must be an object with a \"type\"."));
    };
    let kind = match object.get("type") {
        Some(Value::String(kind)) => kind.as_str(),
        _ => {
            return Err(format!(
                "{path} needs a \"type\": one of {}.",
                NODE_TYPES.join(", ")
            ));
        }
    };
    if !NODE_TYPES.contains(&kind) {
        return Err(format!(
            "{path}: unknown type \"{kind}\". Use one of {}.",
            NODE_TYPES.join(", ")
        ));
    }

    // Children first, so their errors carry their own path.
    let children = match object.get("children") {
        Some(Value::Array(items)) if CONTAINERS.contains(&kind) => Some(parse_nodes(
            items,
            &format!("{path}.children"),
            depth + 1,
            count,
        )?),
        _ => None,
    };
    let mut shallow = object.clone();
    if children.is_some() {
        shallow.insert("children".into(), Value::Array(Vec::new()));
    }
    let shallow = Value::Object(shallow);
    let label = format!("{path} ({kind})");
    let mut node: WidgetNode =
        serde_json::from_value(shallow.clone()).map_err(|e| format!("{label}: {e}"))?;
    let parsed = serde_json::to_value(&node).map_err(|e| format!("{label}: {e}"))?;
    reject_unknown_fields(&shallow, &parsed, &label)?;

    if let Some(parsed_children) = children {
        match &mut node {
            WidgetNode::Row { children, .. }
            | WidgetNode::Column { children, .. }
            | WidgetNode::Card { children, .. } => *children = parsed_children,
            _ => {}
        }
    }
    Ok(node)
}

/// Fields in `raw` that didn't survive a round trip through the protocol
/// types are unknown (serde would otherwise drop them silently).
fn reject_unknown_fields(raw: &Value, parsed: &Value, at: &str) -> Result<(), String> {
    match (raw, parsed) {
        (Value::Object(raw), Value::Object(parsed)) => {
            for (key, value) in raw {
                let Some(known) = parsed.get(key) else {
                    return Err(format!(
                        "{at}: unknown field \"{key}\". Allowed: {}.",
                        allowed_fields(parsed)
                    ));
                };
                reject_unknown_fields(value, known, &format!("{at}.{key}"))?;
            }
            Ok(())
        }
        (Value::Array(raw), Value::Array(parsed)) => raw
            .iter()
            .zip(parsed)
            .enumerate()
            .try_for_each(|(i, (r, p))| reject_unknown_fields(r, p, &format!("{at}[{i}]"))),
        _ => Ok(()),
    }
}

fn allowed_fields(object: &Map<String, Value>) -> String {
    let fields: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|k| *k != "type" && *k != "kind")
        .collect();
    if fields.is_empty() {
        "none".into()
    } else {
        fields.join(", ")
    }
}

// ---- Meaning --------------------------------------------------------------

/// Every node in the tree, depth first.
pub(crate) fn walk<'a>(nodes: &'a [WidgetNode], visit: &mut impl FnMut(&'a WidgetNode)) {
    for node in nodes {
        visit(node);
        if let WidgetNode::Row { children, .. }
        | WidgetNode::Column { children, .. }
        | WidgetNode::Card { children, .. } = node
        {
            walk(children, visit);
        }
    }
}

/// The id of an input node.
pub(crate) fn input_id(node: &WidgetNode) -> Option<&str> {
    match node {
        WidgetNode::Choice { id, .. }
        | WidgetNode::Toggle { id, .. }
        | WidgetNode::Slider { id, .. }
        | WidgetNode::Select { id, .. }
        | WidgetNode::TextInput { id, .. } => Some(id),
        _ => None,
    }
}

/// The ids of every input in a widget body.
pub(crate) fn input_ids(body: &[WidgetNode]) -> Vec<String> {
    let mut ids = Vec::new();
    walk(body, &mut |node| {
        ids.extend(input_id(node).map(str::to_owned))
    });
    ids
}

/// Whether `command` is the command of one of the body's `run` buttons.
pub(crate) fn has_run_command(body: &[WidgetNode], command: &str) -> bool {
    let mut found = false;
    walk(body, &mut |node| {
        if let WidgetNode::Button {
            action: WidgetAction::Run { command: c },
            ..
        } = node
        {
            found |= c == command;
        }
    });
    found
}

/// A short name for the widget: its title, else its first input or button label.
pub(crate) fn display_name(title: Option<&str>, body: &[WidgetNode]) -> Option<String> {
    if let Some(title) = title {
        return Some(title.to_owned());
    }
    let mut first = None;
    walk(body, &mut |node| {
        let label = match node {
            WidgetNode::Toggle { label, .. }
            | WidgetNode::Slider { label, .. }
            | WidgetNode::Select { label, .. }
            | WidgetNode::TextInput { label, .. }
            | WidgetNode::Button { label, .. } => Some(label.as_str()),
            WidgetNode::Choice { label, .. } => label.as_deref(),
            _ => None,
        };
        if first.is_none() {
            first = label.map(str::to_owned);
        }
    });
    first
}

fn check_semantics(input: &ShowInput) -> Result<(), String> {
    let mut problems = Vec::new();
    let mut ids = HashSet::new();
    let mut has_inputs = false;
    let mut has_submit = false;
    walk(&input.body, &mut |node| {
        if let Some(id) = input_id(node) {
            has_inputs = true;
            if id.trim().is_empty() {
                problems.push("Every input needs a non-empty \"id\".".to_owned());
            } else if !ids.insert(id) {
                problems.push(format!(
                    "Input id \"{id}\" is used twice; ids must be unique."
                ));
            }
        }
        if matches!(
            node,
            WidgetNode::Button {
                action: WidgetAction::Submit,
                ..
            }
        ) {
            has_submit = true;
        }
        if let Err(problem) = check_node(node) {
            problems.push(problem);
        }
    });
    if let Some(problem) = problems.into_iter().next() {
        return Err(problem);
    }
    if input.wait && !has_submit {
        return Err(
            "wait: true needs a button with action {\"kind\": \"submit\"}, or the user can't answer."
                .into(),
        );
    }
    if has_inputs && !has_submit {
        return Err(
            "This widget has inputs but no way to send them. Add a button with action {\"kind\": \"submit\"} \
             (and wait: true if you need the values before continuing)."
                .into(),
        );
    }
    Ok(())
}

fn check_node(node: &WidgetNode) -> Result<(), String> {
    match node {
        WidgetNode::Slider {
            id,
            min,
            max,
            step,
            value,
            ..
        } => {
            let numbers = [Some(*min), Some(*max), *step, *value];
            if numbers.iter().flatten().any(|n| !n.is_finite()) {
                return Err(format!("Slider \"{id}\": numbers must be finite."));
            }
            if min >= max {
                return Err(format!(
                    "Slider \"{id}\": min ({min}) must be less than max ({max})."
                ));
            }
            if let Some(step) = step
                && (*step <= 0.0 || *step > max - min)
            {
                return Err(format!(
                    "Slider \"{id}\": step ({step}) must be above 0 and at most max - min."
                ));
            }
            if let Some(value) = value
                && !(min..=max).contains(&value)
            {
                return Err(format!(
                    "Slider \"{id}\": value ({value}) must be between min ({min}) and max ({max})."
                ));
            }
            Ok(())
        }
        WidgetNode::Progress { value, .. } if !(0.0..=1.0).contains(value) => Err(format!(
            "Progress value {value} is out of range: use a fraction from 0 to 1 (e.g. 0.4 for 40%)."
        )),
        WidgetNode::Table { columns, rows } => {
            if columns.is_empty() {
                return Err("A table needs at least one column.".into());
            }
            match rows.iter().position(|r| r.len() != columns.len()) {
                Some(i) => Err(format!(
                    "Table row {} has {} cells but there are {} columns ({}).",
                    i + 1,
                    rows[i].len(),
                    columns.len(),
                    columns.join(", ")
                )),
                None => Ok(()),
            }
        }
        WidgetNode::Choice {
            id,
            options,
            multiple,
            value,
            ..
        } => {
            if options.len() < 2 {
                return Err(format!("Choice \"{id}\" needs at least 2 options."));
            }
            let chosen = value.as_deref().unwrap_or_default();
            if let Some(unknown) = chosen
                .iter()
                .find(|v| !options.iter().any(|o| &o.label == *v))
            {
                return Err(format!(
                    "Choice \"{id}\": value \"{unknown}\" isn't one of its option labels."
                ));
            }
            if chosen.len() > 1 && multiple != &Some(true) {
                return Err(format!(
                    "Choice \"{id}\" has several values; set \"multiple\": true or pick one."
                ));
            }
            Ok(())
        }
        WidgetNode::Select {
            id, options, value, ..
        } => {
            if options.len() < 2 {
                return Err(format!("Select \"{id}\" needs at least 2 options."));
            }
            match value {
                Some(value) if !options.contains(value) => Err(format!(
                    "Select \"{id}\": value \"{value}\" isn't one of its options."
                )),
                _ => Ok(()),
            }
        }
        WidgetNode::Image { src, .. } => check_source("Image src", src),
        WidgetNode::Preview { target, .. } => check_source("Preview target", target),
        WidgetNode::Button { label, action, .. } => {
            if label.trim().is_empty() {
                return Err("Every button needs a label.".into());
            }
            check_action(label, action)
        }
        _ => Ok(()),
    }
}

fn check_action(label: &str, action: &WidgetAction) -> Result<(), String> {
    match action {
        WidgetAction::OpenUrl { url } => check_source(&format!("Button \"{label}\" url"), url),
        WidgetAction::OpenFile { path, .. } => {
            check_relative(&format!("Button \"{label}\" path"), path, path)
        }
        WidgetAction::OpenArtifact { path } => {
            let rest = path.strip_prefix(ARTIFACT_PREFIX).unwrap_or(path);
            check_relative(&format!("Button \"{label}\" artifact path"), path, rest)
        }
        WidgetAction::Run { command } if command.trim().is_empty() => {
            Err(format!("Button \"{label}\": the run command is empty."))
        }
        WidgetAction::Send { message } if message.trim().is_empty() => {
            Err(format!("Button \"{label}\": the message to send is empty."))
        }
        _ => Ok(()),
    }
}

/// An http(s) URL, an `artifact:` path, or a path inside the worktree.
fn check_source(what: &str, source: &str) -> Result<(), String> {
    let trimmed = source.trim();
    let lower = trimmed.to_ascii_lowercase();
    for scheme in ["https://", "http://"] {
        if lower.starts_with(scheme) {
            return if trimmed.len() > scheme.len() {
                Ok(())
            } else {
                Err(format!("{what} \"{source}\" has no host."))
            };
        }
    }
    let path = trimmed.strip_prefix(ARTIFACT_PREFIX).unwrap_or(trimmed);
    check_relative(what, source, path)
}

fn check_relative(what: &str, original: &str, path: &str) -> Result<(), String> {
    let has_scheme = path.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    let escapes =
        path.starts_with(['/', '\\', '~']) || path.split(['/', '\\']).any(|part| part == "..");
    if path.trim().is_empty() || has_scheme || escapes {
        return Err(format!(
            "{what} \"{original}\" isn't allowed. Use an http(s) URL (e.g. http://localhost:3000), \
             an artifact: path, or a path relative to the worktree."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn submit() -> Value {
        json!({"type": "button", "label": "Apply", "action": {"kind": "submit"}})
    }

    fn shown(input: Value) -> Result<ShowInput, String> {
        match parse(input)? {
            Call::Show(input) => Ok(input),
            Call::Remove(id) => panic!("parsed as removing {id}"),
        }
    }

    fn with_body(body: Value) -> Result<ShowInput, String> {
        shown(json!({ "body": body }))
    }

    fn error(input: Value) -> String {
        parse(input).expect_err("should be rejected")
    }

    fn body_error(body: Value) -> String {
        with_body(body).expect_err("should be rejected")
    }

    #[test]
    fn a_rich_widget_passes() {
        let input = shown(json!({
            "id": "settings",
            "title": "Particles",
            "pin": true,
            "wait": true,
            "body": [
                {"type": "row", "gap": "md", "children": [
                    {"type": "stat", "label": "FPS", "value": "60", "change": "+5"},
                    {"type": "badge", "text": "ok", "tone": "success"}
                ]},
                {"type": "card", "title": "Look", "children": [
                    {"type": "column", "children": [
                        {"type": "slider", "id": "count", "label": "Count", "min": 0, "max": 100, "step": 5, "value": 50},
                        {"type": "toggle", "id": "trails", "label": "Trails"}
                    ]}
                ]},
                {"type": "choice", "id": "mode", "options": [{"label": "Fast"}, {"label": "Pretty", "description": "slower"}], "value": ["Fast"]},
                {"type": "select", "id": "theme", "label": "Theme", "options": ["Dark", "Light"], "value": "Dark"},
                {"type": "text_input", "id": "name", "label": "Name", "multiline": false},
                {"type": "table", "columns": ["a", "b"], "rows": [["1", "2"]]},
                {"type": "progress", "value": 1, "label": "done"},
                {"type": "image", "src": "artifact:shot.png"},
                {"type": "preview", "target": "http://localhost:5173", "height": 400},
                {"type": "divider"},
                {"type": "code", "text": "x", "language": "rust"},
                {"type": "list", "items": ["a"], "ordered": true},
                {"type": "text", "text": "hi", "size": "sm", "tone": "muted"},
                {"type": "button", "label": "Open", "style": "secondary", "action": {"kind": "open_url", "url": "https://example.com"}},
                {"type": "button", "label": "File", "action": {"kind": "open_file", "path": "src/main.rs", "line": 3}},
                {"type": "button", "label": "Run", "action": {"kind": "run", "command": "npm test"}},
                submit()
            ]
        }))
        .unwrap();
        assert_eq!(input.id.as_deref(), Some("settings"));
        assert!(input.pin && input.wait);
        assert_eq!(input.body.len(), 17);
        assert_eq!(
            input_ids(&input.body),
            ["count", "trails", "mode", "theme", "name"]
        );
        assert!(has_run_command(&input.body, "npm test"));
        assert!(!has_run_command(&input.body, "rm -rf /"));
        assert_eq!(display_name(None, &input.body).as_deref(), Some("Count"));
    }

    #[test]
    fn unknown_types_fields_and_input_keys_are_named() {
        let e = body_error(json!([{"type": "row", "children": [{"type": "chart"}]}]));
        assert!(
            e.contains("body[0].children[0]: unknown type \"chart\""),
            "{e}"
        );
        assert!(e.contains("slider"), "{e}");

        let e = body_error(json!([{"type": "text", "text": "x", "color": "red"}]));
        assert!(e.contains("body[0] (text): unknown field \"color\""), "{e}");
        assert!(e.contains("size") && e.contains("tone"), "{e}");

        let e = body_error(
            json!([{"type": "button", "label": "x", "action": {"kind": "open_url", "url": "https://a.b", "target": "_blank"}}]),
        );
        assert!(e.contains("unknown field \"target\""), "{e}");

        let e =
            body_error(json!([{"type": "button", "label": "x", "action": {"kind": "navigate"}}]));
        assert!(
            e.contains("body[0] (button)") && e.contains("navigate"),
            "{e}"
        );

        let e =
            body_error(json!([{"type": "slider", "id": "a", "label": "A", "max": 1}, submit()]));
        assert!(e.contains("missing field `min`"), "{e}");

        let e = body_error(json!([{"text": "no type"}]));
        assert!(e.contains("needs a \"type\""), "{e}");

        let e = error(json!({"body": [{"type": "divider"}], "pinned": true}));
        assert!(e.contains("unknown field `pinned`"), "{e}");
    }

    #[test]
    fn size_limits() {
        let deep = json!([{"type": "row", "children": [{"type": "column", "children": [
            {"type": "card", "children": [{"type": "row", "children": [{"type": "text", "text": "too deep"}]}]}
        ]}]}]);
        let e = body_error(deep);
        assert!(e.contains("nested 5 levels deep; the limit is 4"), "{e}");

        let many: Vec<Value> = (0..61).map(|_| json!({"type": "divider"})).collect();
        assert!(body_error(json!(many)).contains("at most 60"));

        let big = "x".repeat(17 * 1024);
        let e = body_error(json!([{"type": "code", "text": big}]));
        assert!(e.contains("limit is 16 KB"), "{e}");

        assert!(body_error(json!([])).contains("empty"));
    }

    #[test]
    fn inputs_need_unique_ids_and_a_way_to_submit() {
        let e = body_error(json!([
            {"type": "toggle", "id": "a", "label": "A"},
            {"type": "toggle", "id": "a", "label": "B"},
            submit()
        ]));
        assert!(e.contains("\"a\" is used twice"), "{e}");

        let e = body_error(json!([{"type": "toggle", "id": " ", "label": "A"}, submit()]));
        assert!(e.contains("non-empty \"id\""), "{e}");

        let e = body_error(json!([{"type": "toggle", "id": "a", "label": "A"}]));
        assert!(
            e.contains("Add a button with action {\"kind\": \"submit\"}"),
            "{e}"
        );

        let e = error(json!({"wait": true, "body": [{"type": "text", "text": "Ready?"}]}));
        assert!(e.contains("wait: true needs a button"), "{e}");

        // A waiting confirmation with no inputs is fine.
        assert!(parse(json!({"wait": true, "body": [submit()]})).is_ok());
    }

    #[test]
    fn value_ranges_and_shapes() {
        let slider = |min: f64, max: f64, value: f64| {
            body_error(
                json!([{"type": "slider", "id": "s", "label": "S", "min": min, "max": max, "value": value}, submit()]),
            )
        };
        assert!(slider(5.0, 5.0, 5.0).contains("min (5) must be less than max (5)"));
        assert!(slider(0.0, 10.0, 11.0).contains("value (11) must be between"));
        let e = body_error(
            json!([{"type": "slider", "id": "s", "label": "S", "min": 0, "max": 1, "step": 0}, submit()]),
        );
        assert!(e.contains("step"), "{e}");

        let e = body_error(json!([{"type": "progress", "value": 40}]));
        assert!(e.contains("from 0 to 1"), "{e}");

        let e = body_error(
            json!([{"type": "table", "columns": ["a", "b"], "rows": [["1", "2"], ["3"]]}]),
        );
        assert!(
            e.contains("row 2 has 1 cells but there are 2 columns"),
            "{e}"
        );

        let e = body_error(
            json!([{"type": "choice", "id": "c", "options": [{"label": "Only"}]}, submit()]),
        );
        assert!(e.contains("at least 2 options"), "{e}");
        let e = body_error(
            json!([{"type": "select", "id": "s", "label": "S", "options": ["a"]}, submit()]),
        );
        assert!(e.contains("at least 2 options"), "{e}");
        let e = body_error(
            json!([{"type": "select", "id": "s", "label": "S", "options": ["a", "b"], "value": "c"}, submit()]),
        );
        assert!(e.contains("isn't one of its options"), "{e}");
        let e = body_error(
            json!([{"type": "choice", "id": "c", "options": [{"label": "a"}, {"label": "b"}], "value": ["a", "b"]}, submit()]),
        );
        assert!(e.contains("\"multiple\": true"), "{e}");
    }

    #[test]
    fn sources_are_web_urls_artifacts_or_worktree_paths() {
        let image = |src: &str| with_body(json!([{"type": "image", "src": src}]));
        for ok in [
            "https://example.com/a.png",
            "HTTP://localhost:3000",
            "artifact:shots/a.png",
            "docs/a.png",
            "a.png",
        ] {
            assert!(image(ok).is_ok(), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "/etc/passwd",
            "../secret.png",
            "artifact:../x.png",
            "~/x.png",
            "//evil.com/x.png",
            "localhost:3000",
            "https://",
            "",
        ] {
            let e = image(bad).expect_err(bad);
            assert!(
                e.contains("Image src") && (e.contains("isn't allowed") || e.contains("no host")),
                "{bad}: {e}"
            );
        }
        let e = body_error(json!([{"type": "preview", "target": "javascript:x"}]));
        assert!(e.contains("Preview target"), "{e}");
        let e = body_error(
            json!([{"type": "button", "label": "Go", "action": {"kind": "open_url", "url": "file:///x"}}]),
        );
        assert!(e.contains("Button \"Go\" url"), "{e}");
        let e = body_error(
            json!([{"type": "button", "label": "Go", "action": {"kind": "open_file", "path": "/etc/hosts"}}]),
        );
        assert!(e.contains("isn't allowed"), "{e}");
    }

    #[test]
    fn removing_takes_an_id_only() {
        let call = parse(json!({"id": "launch", "remove": true})).unwrap();
        assert!(matches!(call, Call::Remove(id) if id == "launch"));
        assert!(error(json!({"remove": true})).contains("Pass the `id`"));
        let e = error(json!({"id": "launch", "remove": true, "pin": false}));
        assert!(e.contains("pass only `id`"), "{e}");
        // `remove: false` is an ordinary show.
        assert!(shown(json!({"remove": false, "body": [{"type": "divider"}]})).is_ok());
        assert!(error(json!({"id": "launch"})).contains("`body` is missing"));
    }

    #[test]
    fn widget_ids_are_simple() {
        assert!(parse(json!({"id": "dev-server_1", "body": [{"type": "divider"}]})).is_ok());
        assert!(error(json!({"id": "a b", "body": [{"type": "divider"}]})).contains("Widget id"));
        assert!(error(json!({"id": "", "body": [{"type": "divider"}]})).contains("Widget id"));
    }
}
