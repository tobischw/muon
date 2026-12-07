//! Provider tools: tools a model provider runs itself, such as web search,
//! asked for by a generic name (`webSearch`, `webFetch`) and mapped to the
//! provider's native tool by the `serverTools` of its definition file.
//!
//! The mapping is data: a native tool definition, JSON pointers saying where
//! the options go in it, and an optional patch to the request body. Each
//! translator adds the resolved tools to its own tool list, so a provider
//! without a mapping simply doesn't get the tool.

use serde_json::{Map, Value, json};

use super::definition::{ModelDef, ServerToolDef};

pub const WEB_SEARCH: &str = "webSearch";
pub const WEB_FETCH: &str = "webFetch";
/// Every generic name an extension may ask for.
pub const NAMES: [&str; 2] = [WEB_SEARCH, WEB_FETCH];

/// One provider tool a request asks for, with its options.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerToolRequest {
    /// A generic name from [`NAMES`].
    pub name: String,
    /// At most this many uses per turn, where the provider takes a limit.
    pub max_uses: Option<u32>,
    /// Only these sites. Wins over `blocked_domains`, since some providers
    /// reject both at once.
    pub allowed_domains: Vec<String>,
    pub blocked_domains: Vec<String>,
}

/// What a request adds for its provider tools.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Native {
    /// Native tool definitions, for the translator's tool list.
    pub tools: Vec<Value>,
    /// Merged into the request body with [`merge`].
    pub patch: Value,
}

/// The native tools `model` offers for `requested`; names it has no
/// mapping for are left out.
pub(super) fn native(model: &ModelDef, requested: &[ServerToolRequest]) -> Native {
    let mut native = Native {
        tools: Vec::new(),
        patch: Value::Object(Map::new()),
    };
    for request in requested {
        let Some(def) = model.server_tools.get(&request.name) else {
            continue;
        };
        if let Some(tool) = tool(def, request) {
            native.tools.push(tool);
        }
        if let Some(patch) = &def.request {
            merge(&mut native.patch, patch);
        }
    }
    native
}

/// Adds the native tools to `body[key]` (created when missing) and merges
/// the patch into the body.
pub(super) fn add_to(body: &mut Value, key: &str, native: Native) {
    if !native.tools.is_empty() {
        if !body[key].is_array() {
            body[key] = json!([]);
        }
        if let Some(tools) = body[key].as_array_mut() {
            tools.extend(native.tools);
        }
    }
    merge(body, &native.patch);
}

fn tool(def: &ServerToolDef, request: &ServerToolRequest) -> Option<Value> {
    let mut tool = def.tool.clone()?;
    if let (Some(pointer), Some(max)) = (&def.max_uses, request.max_uses) {
        set(&mut tool, pointer, json!(max));
    }
    if let (Some(pointer), false) = (&def.allowed_domains, request.allowed_domains.is_empty()) {
        set(&mut tool, pointer, json!(request.allowed_domains));
    } else if let (Some(pointer), false) =
        (&def.blocked_domains, request.blocked_domains.is_empty())
    {
        set(&mut tool, pointer, json!(request.blocked_domains));
    }
    Some(tool)
}

/// Sets the value at a JSON pointer, creating the objects on the way.
fn set(target: &mut Value, pointer: &str, value: Value) {
    let mut at = target;
    let keys: Vec<String> = pointer
        .split('/')
        .skip(1)
        .map(|k| k.replace("~1", "/").replace("~0", "~"))
        .collect();
    let Some((last, path)) = keys.split_last() else {
        return;
    };
    for key in path {
        if !at[key.as_str()].is_object() {
            at[key.as_str()] = json!({});
        }
        at = &mut at[key.as_str()];
    }
    at[last.as_str()] = value;
}

/// Deep-merges `patch` into `body`: objects key by key, arrays appended
/// (without repeating items), anything else replaced.
pub(super) fn merge(body: &mut Value, patch: &Value) {
    match (body, patch) {
        (Value::Object(body), Value::Object(patch)) => {
            for (key, value) in patch {
                match body.get_mut(key) {
                    Some(existing) => merge(existing, value),
                    None => {
                        body.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (Value::Array(body), Value::Array(patch)) => {
            for item in patch {
                if !body.contains(item) {
                    body.push(item.clone());
                }
            }
        }
        (body, patch) => *body = patch.clone(),
    }
}

/// Whether a canonical content block is a provider tool's call or result
/// (`server_tool_use`, `web_search_tool_result`, code execution results…),
/// as opposed to Muon's own `tool_use` / `tool_result`.
pub(crate) fn is_server_block(block: &Value) -> bool {
    let kind = block["type"].as_str().unwrap_or_default();
    kind == "server_tool_use" || (kind.ends_with("_tool_result") && kind != "tool_result")
}

#[cfg(test)]
mod tests {
    use super::super::ListedModel;
    use super::super::definition::builtin;
    use super::*;

    fn model(provider: &str, id: &str) -> ModelDef {
        builtin(provider).describe(&ListedModel {
            id: id.into(),
            ..Default::default()
        })
    }

    fn both(max_uses: Option<u32>, allowed: &[&str], blocked: &[&str]) -> Vec<ServerToolRequest> {
        NAMES
            .iter()
            .map(|name| ServerToolRequest {
                name: (*name).into(),
                max_uses,
                allowed_domains: allowed.iter().map(|d| d.to_string()).collect(),
                blocked_domains: blocked.iter().map(|d| d.to_string()).collect(),
            })
            .collect()
    }

    #[test]
    fn anthropic_gets_the_newest_versions_on_current_models_and_basic_ones_before() {
        let requested = both(Some(5), &[], &["spam.example"]);
        let current = native(&model("anthropic", "claude-opus-5-5"), &requested);
        assert_eq!(
            current.tools,
            [
                json!({"type": "web_search_20260318", "name": "web_search", "max_uses": 5, "blocked_domains": ["spam.example"]}),
                json!({"type": "web_fetch_20260318", "name": "web_fetch", "max_uses": 5, "blocked_domains": ["spam.example"]}),
            ]
        );
        assert_eq!(current.patch, json!({}));

        let older = native(&model("anthropic", "claude-haiku-4-5"), &requested);
        assert_eq!(older.tools[0]["type"], "web_search_20250305");
        assert_eq!(older.tools[1]["type"], "web_fetch_20250910");
        let sonnet_46 = native(&model("anthropic", "claude-sonnet-4-6"), &requested);
        assert_eq!(sonnet_46.tools[0]["type"], "web_search_20260318");
    }

    #[test]
    fn allowed_domains_win_over_blocked_ones() {
        let requested = both(None, &["docs.rs"], &["spam.example"]);
        let tools = native(&model("anthropic", "claude-opus-5-5"), &requested).tools;
        assert_eq!(tools[0]["allowed_domains"], json!(["docs.rs"]));
        assert!(tools[0].get("blocked_domains").is_none());
        assert!(tools[0].get("max_uses").is_none(), "no limit, none sent");
    }

    #[test]
    fn openai_maps_search_with_nested_filters_and_has_no_fetch() {
        let requested = both(Some(5), &["docs.rs"], &[]);
        let openai = native(&model("openai", "gpt-6.2-sol"), &requested);
        assert_eq!(
            openai.tools,
            [json!({"type": "web_search", "filters": {"allowed_domains": ["docs.rs"]}})]
        );
        assert_eq!(
            openai.patch,
            json!({"include": ["web_search_call.action.sources"]})
        );
    }

    #[test]
    fn gemini_maps_search_and_url_context_and_turns_on_tool_combination() {
        let gemini = native(
            &model("gemini", "gemini-4-carbon"),
            &both(Some(5), &[], &[]),
        );
        assert_eq!(
            gemini.tools,
            [json!({"google_search": {}}), json!({"url_context": {}})]
        );
        assert_eq!(
            gemini.patch,
            json!({"toolConfig": {"includeServerSideToolInvocations": true}})
        );
        let old = native(&model("gemini", "gemini-2.0-flash"), &both(None, &[], &[]));
        assert_eq!(
            old,
            Native {
                tools: vec![],
                patch: json!({})
            },
            "only Gemini 3 and later combine tools"
        );
    }

    #[test]
    fn providers_without_a_mapping_get_nothing() {
        for (provider, id) in [
            ("bedrock", "us.anthropic.claude-opus-5-5"),
            ("openrouter", "anthropic/claude-opus-5-5"),
        ] {
            let none = native(&model(provider, id), &both(Some(5), &[], &[]));
            assert!(
                none.tools.is_empty() && none.patch == json!({}),
                "{provider}"
            );
        }
    }

    #[test]
    fn merges_objects_and_appends_arrays_once() {
        let mut body = json!({"include": ["reasoning.encrypted_content"], "toolConfig": {"a": 1}});
        merge(
            &mut body,
            &json!({"include": ["x", "reasoning.encrypted_content"], "toolConfig": {"b": true}}),
        );
        assert_eq!(
            body,
            json!({"include": ["reasoning.encrypted_content", "x"], "toolConfig": {"a": 1, "b": true}})
        );
        let mut tool = json!({"type": "t"});
        set(&mut tool, "/filters/allowed_domains", json!(["a"]));
        assert_eq!(
            tool,
            json!({"type": "t", "filters": {"allowed_domains": ["a"]}})
        );
    }

    #[test]
    fn tells_server_blocks_from_muons_own() {
        for kind in [
            "server_tool_use",
            "web_search_tool_result",
            "bash_code_execution_tool_result",
        ] {
            assert!(is_server_block(&json!({"type": kind})), "{kind}");
        }
        for kind in ["tool_use", "tool_result", "text"] {
            assert!(!is_server_block(&json!({"type": kind})), "{kind}");
        }
    }
}
