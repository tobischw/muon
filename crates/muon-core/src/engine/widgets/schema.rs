//! The `show_widget` tool definition. The description is how agents learn the
//! widget vocabulary, and it is sent (cached) with every request: keep it a
//! compact, exact reference. The schema mirrors `protocol::WidgetNode`.

use serde_json::{Value, json};

use crate::tools;

pub(crate) const TOOL_NAME: &str = "show_widget";

const DESCRIPTION: &str = r#"Show interactive UI in the thread, built from the nodes below and rendered natively. Use it when the user would click, adjust, watch or look at something:
- After starting a dev server or anything runnable: a pinned launch bar (pin: true) with open_url and run buttons.
- To collect settings: slider/toggle/choice/select/text_input plus a submit button, with wait: true. You get the values back as JSON keyed by input id.
- Summaries and long work: stat, badge, table, progress. Re-send the same id to update a widget in place.
- Visual results: image or preview.
- Once a widget is stale (a launch bar for a stopped server, progress for finished work, an answered form), remove it with {"id":"...","remove":true}, or re-send it with pin: false to unpin it and leave it in the transcript.
A widget stands in for prose: don't also restate it in your reply, and collect inputs with one rather than asking in prose.

Nodes (`type`; ? = optional):
row, column {children, gap?} · card {children, title?} · divider
text {text, size?, tone?} · badge {text, tone?} · stat {label, value, change?} (change like "+12%")
list {items: string[], ordered?} · table {columns: string[], rows: string[][]} · code {text, language?}
progress {value: 0 to 1, label?} · image {src, alt?} · preview {target, height?}: live view of a localhost URL or an HTML file (other pages show an open button)
choice {id, options: [{label, description?}], label?, multiple?, value?: label[]}
toggle {id, label, value?: bool} · slider {id, label, min, max, step?, value?, unit?}
select {id, label, options: string[], value?} · text_input {id, label, placeholder?, multiline?, value?}
button {label, action, style?: primary|secondary|ghost, icon?}
size: sm|md|lg · tone: default|muted|success|warning|danger
Actions (`kind`):
open_url {url} · open_file {path, line?} · open_artifact {path} · copy {text}
run {command}: the user starts it in the worktree as a background process (under their permission rules), which they can watch and stop. Write the plain command, e.g. `npm run dev`, with no `&`
send {message}: sent to you as if the user typed it · submit: sends you the input values

Rules: src, target and url are http(s) URLs, artifact: paths or worktree-relative paths. At most 4 levels deep, 60 nodes, 16 KB. Input ids are unique. Slider min < max. choice and select need 2+ options. Table rows match the columns. Inputs need a submit button, and so does wait: true. Without wait, a later submit reaches you as a note.

Examples:
{"title":"Dev server","pin":true,"body":[{"type":"row","children":[{"type":"button","label":"Open app","style":"primary","action":{"kind":"open_url","url":"http://localhost:5173"}},{"type":"button","label":"Start","action":{"kind":"run","command":"npm run dev"}}]}]}
{"title":"Particles","wait":true,"body":[{"type":"slider","id":"count","label":"Count","min":100,"max":5000,"step":100,"value":1000},{"type":"toggle","id":"trails","label":"Trails","value":true},{"type":"button","label":"Apply","style":"primary","action":{"kind":"submit"}}]}
{"id":"migrate","body":[{"type":"row","children":[{"type":"stat","label":"Tables","value":"12/40"},{"type":"stat","label":"Errors","value":"0"}]},{"type":"progress","value":0.3,"label":"Migrating"}]}"#;

pub(crate) fn definition() -> Value {
    tools::definition(TOOL_NAME, DESCRIPTION, input_schema())
}

/// One variant of a tagged union: `tag` = `name`, plus `fields`.
fn variant(tag: &str, name: &str, fields: Value, required: &[&str]) -> Value {
    let mut properties = json!({ tag: { "const": name } });
    if let (Some(all), Value::Object(fields)) = (properties.as_object_mut(), fields) {
        all.extend(fields);
    }
    let mut required: Vec<&str> = required.to_vec();
    required.insert(0, tag);
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

fn input_schema() -> Value {
    let node =
        |name: &str, fields: Value, required: &[&str]| variant("type", name, fields, required);
    let action =
        |name: &str, fields: Value, required: &[&str]| variant("kind", name, fields, required);
    let string = json!({"type": "string"});
    let strings = json!({"type": "array", "items": {"type": "string"}});
    let number = json!({"type": "number"});
    let boolean = json!({"type": "boolean"});
    let children = json!({"type": "array", "items": {"$ref": "#/$defs/node"}});
    let size = json!({"$ref": "#/$defs/size"});
    let tone = json!({"$ref": "#/$defs/tone"});

    let nodes = vec![
        node(
            "row",
            json!({"gap": size, "children": children}),
            &["children"],
        ),
        node(
            "column",
            json!({"gap": size, "children": children}),
            &["children"],
        ),
        node(
            "card",
            json!({"title": string, "children": children}),
            &["children"],
        ),
        node("divider", json!({}), &[]),
        node(
            "text",
            json!({"text": string, "size": size, "tone": tone}),
            &["text"],
        ),
        node(
            "stat",
            json!({"label": string, "value": string, "change": string}),
            &["label", "value"],
        ),
        node("badge", json!({"text": string, "tone": tone}), &["text"]),
        node(
            "list",
            json!({"items": strings, "ordered": boolean}),
            &["items"],
        ),
        node(
            "table",
            json!({"columns": strings, "rows": {"type": "array", "items": strings}}),
            &["columns", "rows"],
        ),
        node(
            "code",
            json!({"text": string, "language": string}),
            &["text"],
        ),
        node(
            "progress",
            json!({"value": {"type": "number", "minimum": 0, "maximum": 1}, "label": string}),
            &["value"],
        ),
        node("image", json!({"src": string, "alt": string}), &["src"]),
        node(
            "preview",
            json!({"target": string, "height": {"type": "integer", "minimum": 0}}),
            &["target"],
        ),
        node(
            "choice",
            json!({
                "id": string,
                "label": string,
                "options": {"type": "array", "items": {
                    "type": "object",
                    "properties": {"label": string, "description": string},
                    "required": ["label"],
                    "additionalProperties": false
                }},
                "multiple": boolean,
                "value": strings
            }),
            &["id", "options"],
        ),
        node(
            "toggle",
            json!({"id": string, "label": string, "value": boolean}),
            &["id", "label"],
        ),
        node(
            "slider",
            json!({"id": string, "label": string, "min": number, "max": number, "step": number, "value": number, "unit": string}),
            &["id", "label", "min", "max"],
        ),
        node(
            "select",
            json!({"id": string, "label": string, "options": strings, "value": string}),
            &["id", "label", "options"],
        ),
        node(
            "text_input",
            json!({"id": string, "label": string, "placeholder": string, "multiline": boolean, "value": string}),
            &["id", "label"],
        ),
        node(
            "button",
            json!({
                "label": string,
                "style": {"enum": ["primary", "secondary", "ghost"]},
                "icon": string,
                "action": {"$ref": "#/$defs/action"}
            }),
            &["label", "action"],
        ),
    ];
    let actions = vec![
        action("open_url", json!({"url": string}), &["url"]),
        action(
            "open_file",
            json!({"path": string, "line": {"type": "integer", "minimum": 1}}),
            &["path"],
        ),
        action("open_artifact", json!({"path": string}), &["path"]),
        action("run", json!({"command": string}), &["command"]),
        action("copy", json!({"text": string}), &["text"]),
        action("send", json!({"message": string}), &["message"]),
        action("submit", json!({}), &[]),
    ];

    json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "description": "Reuse a widget's id to update it in place"},
            "title": string,
            "pin": {"type": "boolean", "description": "Keep it in the thread's pinned bar; false on an update unpins it"},
            "wait": {"type": "boolean", "description": "Wait until the user submits; returns the values"},
            "remove": {"type": "boolean", "description": "Remove the widget with this id; pass only id"},
            "body": {"type": "array", "items": {"$ref": "#/$defs/node"}, "description": "Required unless removing"}
        },
        "additionalProperties": false,
        "$defs": {
            "size": {"enum": ["sm", "md", "lg"]},
            "tone": {"enum": ["default", "muted", "success", "warning", "danger"]},
            "node": {"oneOf": nodes},
            "action": {"oneOf": actions}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::WidgetNode;

    /// Every node and action the protocol has is in the schema, and nothing else.
    #[test]
    fn schema_matches_the_protocol() {
        let schema = input_schema();
        let tags = |def: &str, tag: &str| -> Vec<String> {
            schema["$defs"][def]["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["properties"][tag]["const"].as_str().unwrap().to_owned())
                .collect()
        };
        let nodes = tags("node", "type");
        assert_eq!(nodes.len(), 19);
        for name in &nodes {
            // Each declared variant's properties deserialize into the protocol type.
            let variant = schema["$defs"]["node"]["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["properties"]["type"]["const"] == name.as_str())
                .unwrap();
            let declared: Vec<&String> =
                variant["properties"].as_object().unwrap().keys().collect();
            let example = examples()
                .into_iter()
                .find(|e| e["type"] == name.as_str())
                .unwrap();
            let parsed: WidgetNode = serde_json::from_value(example).unwrap();
            let round_trip = serde_json::to_value(parsed).unwrap();
            let mut expected: Vec<&String> = round_trip.as_object().unwrap().keys().collect();
            let mut declared = declared;
            expected.sort();
            declared.sort();
            assert_eq!(declared, expected, "fields of {name}");
        }
        assert_eq!(
            tags("action", "kind"),
            [
                "open_url",
                "open_file",
                "open_artifact",
                "run",
                "copy",
                "send",
                "submit"
            ]
        );
        assert!(DESCRIPTION.len() < 4000, "keep the description compact");
    }

    fn examples() -> Vec<Value> {
        let submit = json!({"kind": "submit"});
        vec![
            json!({"type": "row", "children": []}),
            json!({"type": "column", "children": []}),
            json!({"type": "card", "children": []}),
            json!({"type": "divider"}),
            json!({"type": "text", "text": "a"}),
            json!({"type": "stat", "label": "a", "value": "1"}),
            json!({"type": "badge", "text": "a"}),
            json!({"type": "list", "items": []}),
            json!({"type": "table", "columns": [], "rows": []}),
            json!({"type": "code", "text": "a"}),
            json!({"type": "progress", "value": 0.5}),
            json!({"type": "image", "src": "a.png"}),
            json!({"type": "preview", "target": "a.html"}),
            json!({"type": "choice", "id": "a", "options": []}),
            json!({"type": "toggle", "id": "a", "label": "a"}),
            json!({"type": "slider", "id": "a", "label": "a", "min": 0, "max": 1}),
            json!({"type": "select", "id": "a", "label": "a", "options": []}),
            json!({"type": "text_input", "id": "a", "label": "a"}),
            json!({"type": "button", "label": "a", "action": submit}),
        ]
    }
}
