//! Asking a provider which models it offers.
//!
//! There's no cross-vendor standard, so there is one lister per list format,
//! each producing the same normalized [`ListedModel`]. Filtering happens
//! here once for all of them; merging with the provider file and caching
//! happen in the registry.

use std::collections::HashMap;

use async_trait::async_trait;
use reqwest::Method;
use serde_json::Value;

use super::definition::ModelList;
use super::http::{Endpoint, percent_encode};
use super::{ListedModel, ProviderError, anthropic, bedrock};
use crate::protocol::{Effort, ModelPricing};

/// Pages are requested this large, so most lists take one request.
const PAGE_SIZE: u32 = 1000;
/// A stop against endless pagination from a misbehaving server.
const MAX_PAGES: usize = 20;

/// The provider's chat models that can use tools, as its list reports them.
pub(super) async fn list(endpoint: &Endpoint) -> Result<Vec<ListedModel>, ProviderError> {
    let lister: &dyn ModelLister = match endpoint.def.model_list() {
        ModelList::Openai => &OpenAiCompatible,
        ModelList::Anthropic => &AnthropicModels,
        ModelList::Gemini => &GeminiModels,
        ModelList::Bedrock => &BedrockModels,
        ModelList::None => return Ok(Vec::new()),
    };
    let mut models = lister.list(endpoint).await?;
    models.retain(|model| is_usable(model, lister.reports_kinds()));
    Ok(models)
}

/// One list endpoint format. A new format is one more of these and a
/// `ModelList` variant.
#[async_trait]
trait ModelLister: Sync {
    async fn list(&self, endpoint: &Endpoint) -> Result<Vec<ListedModel>, ProviderError>;

    /// Whether the list leaves out models that aren't for chat itself;
    /// otherwise they're recognized by name.
    fn reports_kinds(&self) -> bool {
        false
    }
}

/// `GET {baseUrl}/models`, the de facto standard. OpenRouter adds context
/// lengths, prices and capabilities, which are used when present.
struct OpenAiCompatible;

#[async_trait]
impl ModelLister for OpenAiCompatible {
    async fn list(&self, endpoint: &Endpoint) -> Result<Vec<ListedModel>, ProviderError> {
        let page = endpoint
            .get_json(endpoint.request(Method::GET, "models").await?)
            .await?;
        Ok(openai_models(&page))
    }
}

/// Plain OpenAI lists carry ids only. OpenRouter adds capabilities and
/// prices; Inception reports the same facts under other names.
fn openai_models(page: &Value) -> Vec<ListedModel> {
    let entries = page["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let has = |list: &Value, item: &str| list.as_array().map(|l| l.iter().any(|v| v == item));
    entries
        .iter()
        // Inception lists models for other endpoints (`decisions`, `edit`) too.
        .filter(|m| has(&m["supported_endpoints"], "chat.completions") != Some(false))
        .filter_map(|m| {
            let modalities = first_present(
                &m["architecture"]["input_modalities"],
                &m["input_modalities"],
            );
            let parameters = &m["supported_parameters"];
            Some(ListedModel {
                id: m["id"].as_str()?.to_owned(),
                label: m["name"].as_str().map(str::to_owned),
                context_window: m["context_length"].as_u64(),
                max_output_tokens: first_present(
                    &m["top_provider"]["max_completion_tokens"],
                    &m["max_output_length"],
                )
                .as_u64()
                .and_then(|n| u32::try_from(n).ok()),
                pricing: per_token_pricing(&m["pricing"]),
                reasoning: has(parameters, "reasoning"),
                images: has(modalities, "image"),
                pdfs: has(modalities, "file"),
                // OpenRouter: highest first, `null` when any effort goes.
                efforts: m["reasoning"]["supported_efforts"]
                    .as_array()
                    .map(|efforts| {
                        efforts
                            .iter()
                            .filter_map(|e| serde_json::from_value(e.clone()).ok())
                            .collect()
                    }),
                tools: has(parameters, "tools").or(has(&m["supported_features"], "tools")),
                compaction: None,
                created: m["created"].as_i64(),
            })
        })
        .collect()
}

fn first_present<'a>(value: &'a Value, fallback: &'a Value) -> &'a Value {
    if value.is_null() { fallback } else { value }
}

/// OpenRouter's prices: USD per token, as strings. Negative means "varies".
/// Inception spells the cache keys in the plural.
fn per_token_pricing(pricing: &Value) -> Option<ModelPricing> {
    let per_million = |key: &str| {
        let price = first_present(&pricing[key], &pricing[format!("{key}s")]);
        let price: f64 = price.as_str()?.parse().ok()?;
        (price >= 0.0).then_some(price * 1_000_000.0)
    };
    let pricing = ModelPricing {
        input: per_million("prompt"),
        output: per_million("completion"),
        cache_read: per_million("input_cache_read"),
        cache_write: per_million("input_cache_write"),
    };
    (pricing.input.is_some() || pricing.output.is_some()).then_some(pricing)
}

/// `GET /v1/models`, paginated with `after_id`.
struct AnthropicModels;

#[async_trait]
impl ModelLister for AnthropicModels {
    async fn list(&self, endpoint: &Endpoint) -> Result<Vec<ListedModel>, ProviderError> {
        let mut models = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut path = format!("models?limit={PAGE_SIZE}");
            if let Some(id) = &after {
                path.push_str(&format!("&after_id={id}"));
            }
            let request = endpoint
                .request(Method::GET, &path)
                .await?
                .header("anthropic-version", anthropic::API_VERSION);
            let page = endpoint.get_json(request).await?;
            models.extend(anthropic_models(&page));
            after = page["last_id"].as_str().map(str::to_owned);
            if page["has_more"] != true || after.is_none() {
                break;
            }
        }
        Ok(models)
    }
}

/// Anthropic reports capabilities per model, each as `{"supported": bool}`.
fn anthropic_models(page: &Value) -> Vec<ListedModel> {
    let entries = page["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    entries
        .iter()
        .filter_map(|m| {
            let capabilities = &m["capabilities"];
            let supported = |path: &[&str]| {
                let node = path.iter().fold(capabilities, |node, key| &node[*key]);
                node["supported"].as_bool()
            };
            let efforts: Vec<Effort> = [
                ("low", Effort::Low),
                ("medium", Effort::Medium),
                ("high", Effort::High),
                ("xhigh", Effort::Xhigh),
                ("max", Effort::Max),
            ]
            .into_iter()
            .filter(|(key, _)| supported(&["effort", key]) == Some(true))
            .map(|(_, effort)| effort)
            .collect();
            // Muon asks for adaptive thinking with an effort; models that
            // take only other kinds of thinking run without.
            let reasoning = capabilities.is_object().then(|| {
                supported(&["thinking", "types", "adaptive"]) == Some(true)
                    && supported(&["effort"]) == Some(true)
            });
            Some(ListedModel {
                id: m["id"].as_str()?.to_owned(),
                label: m["display_name"].as_str().map(str::to_owned),
                context_window: m["max_input_tokens"].as_u64(),
                max_output_tokens: m["max_tokens"].as_u64().and_then(|n| u32::try_from(n).ok()),
                reasoning,
                efforts: (!efforts.is_empty()).then_some(efforts),
                images: supported(&["image_input"]),
                pdfs: supported(&["pdf_input"]),
                tools: Some(true),
                compaction: supported(&["context_management", "compact_20260112"]),
                created: m["created_at"].as_str().and_then(unix_seconds),
                ..ListedModel::default()
            })
        })
        .collect()
}

/// Seconds since 1970 for an RFC 3339 timestamp such as
/// `2026-03-01T12:00:00Z`; only the date counts, which orders releases.
fn unix_seconds(timestamp: &str) -> Option<i64> {
    let date = timestamp.get(..10)?;
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // Days from civil, after Howard Hinnant's algorithm.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some((era * 146_097 + day_of_era - 719_468) * 86_400)
}

/// `GET /v1beta/models`, paginated with `pageToken`.
struct GeminiModels;

#[async_trait]
impl ModelLister for GeminiModels {
    async fn list(&self, endpoint: &Endpoint) -> Result<Vec<ListedModel>, ProviderError> {
        let mut models = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut path = format!("models?pageSize={PAGE_SIZE}");
            if let Some(token) = &token {
                path.push_str(&format!("&pageToken={token}"));
            }
            let page = endpoint
                .get_json(endpoint.request(Method::GET, &path).await?)
                .await?;
            models.extend(gemini_models(&page));
            token = page["nextPageToken"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned);
            if token.is_none() {
                break;
            }
        }
        Ok(models)
    }
}

fn gemini_models(page: &Value) -> Vec<ListedModel> {
    let entries = page["models"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    entries
        .iter()
        .filter(|m| {
            m["supportedGenerationMethods"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|v| v == "generateContent"))
        })
        .filter_map(|m| {
            let name = m["name"].as_str()?;
            Some(ListedModel {
                id: name.strip_prefix("models/").unwrap_or(name).to_owned(),
                label: m["displayName"].as_str().map(str::to_owned),
                context_window: m["inputTokenLimit"].as_u64(),
                max_output_tokens: m["outputTokenLimit"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok()),
                // `thinking` doesn't say which thinking settings the model
                // takes, and the wrong ones fail; the provider file hints them.
                tools: Some(true),
                ..ListedModel::default()
            })
        })
        .collect()
}

/// Bedrock's control plane: `ListFoundationModels` says what each model is,
/// `ListInferenceProfiles` how to call it. Most current models can be called
/// only through a cross-region inference profile (`us.anthropic.claude-…`).
struct BedrockModels;

#[async_trait]
impl ModelLister for BedrockModels {
    async fn list(&self, endpoint: &Endpoint) -> Result<Vec<ListedModel>, ProviderError> {
        let control_plane = bedrock::control_plane_url(&endpoint.base_url().await?);
        let url = format!("{control_plane}/foundation-models?byOutputModality=TEXT");
        let foundation = endpoint
            .get_json(endpoint.request_url(Method::GET, &url)?)
            .await?;
        let mut profiles = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut url = format!(
                "{control_plane}/inference-profiles?maxResults={PAGE_SIZE}&type=SYSTEM_DEFINED"
            );
            if let Some(token) = &token {
                url.push_str(&format!("&nextToken={}", percent_encode(token)));
            }
            let page = endpoint
                .get_json(endpoint.request_url(Method::GET, &url)?)
                .await?;
            let summaries = page["inferenceProfileSummaries"].as_array();
            profiles.extend(summaries.into_iter().flatten().cloned());
            token = page["nextToken"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned);
            if token.is_none() {
                break;
            }
        }
        Ok(bedrock_models(&foundation, &profiles))
    }

    fn reports_kinds(&self) -> bool {
        true
    }
}

/// Each text model that streams, under the id it can be called by here: its
/// inference profile for the region's geography (`us.`, `eu.`, `apac.`…),
/// else the global profile, else its own id if it takes on-demand calls.
fn bedrock_models(foundation: &Value, profiles: &[Value]) -> Vec<ListedModel> {
    let has =
        |list: &Value, item: &str| list.as_array().is_some_and(|l| l.iter().any(|v| v == item));
    // A geographic profile keeps requests in the region's geography; the
    // global one (cheaper for Claude) sends them anywhere.
    let rank = |profile: &Value| {
        let id = profile["inferenceProfileId"].as_str().unwrap_or_default();
        u8::from(id.starts_with("global."))
    };
    let mut best_profiles: HashMap<&str, &Value> = HashMap::new();
    for profile in profiles.iter().filter(|p| p["status"] == "ACTIVE") {
        let models = profile["models"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        // Profiles name their model by ARN in each region they route to.
        let base_ids = models
            .iter()
            .filter_map(|m| m["modelArn"].as_str()?.rsplit_once("foundation-model/"))
            .map(|(_, id)| id);
        for base_id in base_ids {
            let best = best_profiles.entry(base_id).or_insert(profile);
            if rank(profile) < rank(best) {
                *best = profile;
            }
        }
    }
    let entries = foundation["modelSummaries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    entries
        .iter()
        .filter(|m| {
            has(&m["outputModalities"], "TEXT")
                && m["responseStreamingSupported"] == true
                && m["modelLifecycle"]["status"]
                    .as_str()
                    .is_none_or(|s| s == "ACTIVE")
        })
        .filter_map(|m| {
            let base_id = m["modelId"].as_str()?;
            let profile = best_profiles.get(base_id);
            let id = match profile {
                Some(profile) => profile["inferenceProfileId"].as_str()?,
                None if has(&m["inferenceTypesSupported"], "ON_DEMAND") => base_id,
                None => return None,
            };
            Some(ListedModel {
                id: id.to_owned(),
                label: m["modelName"].as_str().map(str::to_owned),
                images: Some(has(&m["inputModalities"], "IMAGE")),
                created: profile
                    .and_then(|p| p["createdAt"].as_str())
                    .and_then(unix_seconds),
                ..ListedModel::default()
            })
        })
        .collect()
}

/// Muon's agents need tools, and lists mix in models for embeddings,
/// speech, images and moderation, which only some lists leave out.
fn is_usable(model: &ListedModel, kinds_reported: bool) -> bool {
    model.tools != Some(false) && (kinds_reported || is_chat_model(&model.id))
}

/// Whether a model id is for chat. Most lists don't say, so it's by name.
fn is_chat_model(id: &str) -> bool {
    const NOT_CHAT: [&str; 22] = [
        "embed",
        "tts",
        "whisper",
        "transcribe",
        "realtime",
        "audio",
        "live",
        "image",
        "imagen",
        "dall-e",
        "sora",
        "veo",
        "moderation",
        "search",
        "deep-research",
        "computer-use",
        "davinci",
        "babbage",
        "instruct",
        "robotics",
        "lyria",
        "aqa",
    ];
    let id = id.to_ascii_lowercase();
    // Dated snapshots (`…-2026-10-01`) duplicate the model they pin.
    let dated = id.len() > 11
        && id[id.len() - 11..].starts_with('-')
        && id[id.len() - 10..]
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'-');
    !dated && !NOT_CHAT.iter().any(|word| id.contains(word))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn filters_non_chat_models_by_name() {
        for id in [
            "gpt-6.2-sol",
            "gpt-6-luna",
            "llama3:8b",
            "gemini-4-neon",
            "o4-mini",
        ] {
            assert!(is_chat_model(id), "{id}");
        }
        for id in [
            "text-embedding-3-large",
            "gpt-4o-mini-tts",
            "gpt-image-2",
            "whisper-1",
            "gpt-realtime",
            "omni-moderation-latest",
            "gpt-6.2-sol-2026-10-01",
            "gemini-4-hydrogen-live",
            "imagen-5",
        ] {
            assert!(!is_chat_model(id), "{id}");
        }
    }

    #[test]
    fn reads_openai_compatible_lists_with_and_without_openrouter_metadata() {
        let page = json!({"object": "list", "data": [
            {"id": "gpt-6.2-sol", "object": "model", "created": 1790000000, "owned_by": "openai"},
            {"id": "acme/coder", "name": "Acme: Coder", "created": 1795000000, "context_length": 200000,
             "architecture": {"input_modalities": ["text", "image", "file"]},
             "pricing": {"prompt": "0.000002", "completion": "0.00001", "input_cache_read": "0.0000002"},
             "top_provider": {"max_completion_tokens": 64000},
             "supported_parameters": ["tools", "tool_choice", "reasoning", "max_tokens"]},
            {"id": "acme/chatty", "name": "Acme: Chatty", "pricing": {"prompt": "-1", "completion": "-1"},
             "supported_parameters": ["max_tokens"]},
        ]});
        let mut models = openai_models(&page);
        let plain = &models[0];
        assert_eq!(
            (plain.created, plain.tools, plain.label.as_deref()),
            (Some(1790000000), None, None)
        );
        let rich = &models[1];
        assert_eq!(rich.label.as_deref(), Some("Acme: Coder"));
        assert_eq!(rich.context_window, Some(200000));
        assert_eq!(rich.max_output_tokens, Some(64000));
        assert_eq!(
            (rich.reasoning, rich.images, rich.pdfs, rich.tools),
            (Some(true), Some(true), Some(true), Some(true))
        );
        let pricing = rich.pricing.as_ref().unwrap();
        assert!((pricing.input.unwrap() - 2.0).abs() < 1e-9);
        assert!((pricing.output.unwrap() - 10.0).abs() < 1e-9);
        assert!((pricing.cache_read.unwrap() - 0.2).abs() < 1e-9);
        assert!(models[2].pricing.is_none());
        models.retain(|m| is_usable(m, false));
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["gpt-6.2-sol", "acme/coder"],
            "models without tools are hidden"
        );
    }

    #[test]
    fn reads_inception_lists_and_skips_models_for_other_endpoints() {
        let page = json!({"data": [
            {"id": "mercury-3", "name": "Inception: Mercury 3", "created": 1743465660,
             "input_modalities": ["text"], "context_length": 1000000, "max_output_length": 131072,
             "pricing": {"prompt": "0.0000001", "completion": "0.00000035",
                         "input_cache_reads": "0.00000001", "input_cache_writes": "0"},
             "supported_features": ["tools", "json_mode", "structured_outputs"],
             "supported_endpoints": ["chat.completions"]},
            {"id": "mercury-decide", "name": "Inception: Mercury Decide",
             "supported_features": [], "supported_endpoints": ["decisions"]},
        ]});
        let models = openai_models(&page);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["mercury-3"]);
        let mercury = &models[0];
        assert_eq!(
            (mercury.context_window, mercury.max_output_tokens),
            (Some(1_000_000), Some(131_072))
        );
        assert_eq!(
            (mercury.images, mercury.pdfs, mercury.tools),
            (Some(false), Some(false), Some(true))
        );
        let pricing = mercury.pricing.as_ref().unwrap();
        assert!((pricing.input.unwrap() - 0.1).abs() < 1e-9);
        assert!((pricing.output.unwrap() - 0.35).abs() < 1e-9);
        assert!((pricing.cache_read.unwrap() - 0.01).abs() < 1e-9);
        assert_eq!(pricing.cache_write, Some(0.0));
    }

    #[test]
    fn reads_anthropic_and_gemini_lists() {
        let anthropic = anthropic_models(&json!({"data": [
            {"type": "model", "id": "claude-opus-4-8", "display_name": "Claude Opus 4.8",
             "created_at": "2026-03-01T00:00:00Z", "max_input_tokens": 1000000, "max_tokens": 128000},
        ], "has_more": false, "last_id": "claude-opus-4-8"}));
        assert_eq!(anthropic[0].label.as_deref(), Some("Claude Opus 4.8"));
        assert_eq!(anthropic[0].context_window, Some(1000000));
        assert_eq!(anthropic[0].created, Some(1772323200));
        assert_eq!(anthropic[0].reasoning, None, "no capabilities, no claims");

        let yes = json!({"supported": true});
        let no = json!({"supported": false});
        let listed = anthropic_models(&json!({"data": [{"id": "claude-opus-6", "capabilities": {
            "image_input": yes, "pdf_input": yes,
            "thinking": {"supported": true, "types": {"adaptive": yes, "enabled": no}},
            "effort": {"supported": true, "low": yes, "medium": yes, "high": yes, "xhigh": no, "max": yes},
            "context_management": {"supported": true, "compact_20260112": yes},
        }}, {"id": "claude-haiku-4-5", "capabilities": {
            "image_input": yes, "pdf_input": yes,
            "thinking": {"supported": true, "types": {"adaptive": no, "enabled": yes}},
            "effort": {"supported": false},
        }}]}));
        assert_eq!(listed[0].reasoning, Some(true));
        assert_eq!(
            listed[0].efforts,
            Some(vec![Effort::Low, Effort::Medium, Effort::High, Effort::Max])
        );
        assert_eq!(
            (listed[0].images, listed[0].compaction),
            (Some(true), Some(true))
        );
        assert_eq!(listed[1].reasoning, Some(false));

        let gemini = gemini_models(&json!({"models": [
            {"name": "models/gemini-4-neon", "displayName": "Gemini 4 Neon", "inputTokenLimit": 1048576,
             "outputTokenLimit": 65536, "supportedGenerationMethods": ["generateContent", "countTokens"], "thinking": true},
            {"name": "models/gemini-embedding-002", "supportedGenerationMethods": ["embedContent"]},
        ]}));
        assert_eq!(gemini.len(), 1);
        assert_eq!(gemini[0].id, "gemini-4-neon");
        assert_eq!(gemini[0].context_window, Some(1048576));
    }

    /// As `ListFoundationModels` and `ListInferenceProfiles` answer in us-west-2.
    #[test]
    fn offers_bedrock_models_under_the_profile_for_the_region() {
        let model = |id: &str, name: &str, inference: &[&str], status: &str| {
            json!({"modelId": id, "modelName": name, "providerName": "x",
                   "modelArn": format!("arn:aws:bedrock:us-west-2::foundation-model/{id}"),
                   "inputModalities": ["TEXT", "IMAGE"], "outputModalities": ["TEXT"],
                   "responseStreamingSupported": true, "inferenceTypesSupported": inference,
                   "modelLifecycle": {"status": status}})
        };
        let foundation = json!({"modelSummaries": [
            model("anthropic.claude-opus-5-5", "Claude Opus 5.5", &["INFERENCE_PROFILE"], "ACTIVE"),
            model("anthropic.claude-haiku-5-5", "Claude Haiku 5.5", &["INFERENCE_PROFILE"], "ACTIVE"),
            model("anthropic.claude-fable-5-2", "Claude Fable 5.2", &["INFERENCE_PROFILE"], "ACTIVE"),
            model("amazon.nova-pro-v1:0", "Nova Pro", &["ON_DEMAND"], "ACTIVE"),
            model("anthropic.claude-3-5-sonnet-20240620-v1:0", "Claude 3.5 Sonnet", &["ON_DEMAND"], "LEGACY"),
            model("anthropic.claude-3-5-sonnet-20240620-v1:0:200k", "Claude 3.5 Sonnet", &["PROVISIONED"], "ACTIVE"),
            {"modelId": "cohere.embed-v4:0", "outputModalities": ["EMBEDDING"], "inferenceTypesSupported": ["ON_DEMAND"]},
        ]});
        let profile = |id: &str, base: &str, regions: &[&str], created: &str| {
            let models: Vec<Value> = regions
                .iter()
                .map(|r| json!({"modelArn": format!("arn:aws:bedrock:{r}::foundation-model/{base}")}))
                .collect();
            json!({"inferenceProfileId": id, "inferenceProfileName": id, "status": "ACTIVE",
                   "type": "SYSTEM_DEFINED", "models": models, "createdAt": created})
        };
        let profiles = [
            profile(
                "global.anthropic.claude-opus-5-5",
                "anthropic.claude-opus-5-5",
                &["us-west-2", "eu-west-1"],
                "2026-11-01T00:00:00Z",
            ),
            profile(
                "us.anthropic.claude-opus-5-5",
                "anthropic.claude-opus-5-5",
                &["us-west-2", "us-east-1"],
                "2026-11-01T00:00:00Z",
            ),
            profile(
                "global.anthropic.claude-haiku-5-5",
                "anthropic.claude-haiku-5-5",
                &["us-west-2"],
                "2026-10-01T00:00:00Z",
            ),
            profile(
                "us.amazon.nova-pro-v1:0",
                "amazon.nova-pro-v1:0",
                &["us-west-2"],
                "2024-12-03T00:00:00Z",
            ),
        ];
        let mut models = bedrock_models(&foundation, &profiles);
        models.retain(|m| is_usable(m, BedrockModels.reports_kinds()));
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "us.anthropic.claude-opus-5-5",
                "global.anthropic.claude-haiku-5-5",
                "us.amazon.nova-pro-v1:0",
            ],
            "the region's profile first, then global; without a profile or on-demand calls (Fable here), \
             legacy and provisioned-only models, and embeddings are left out"
        );
        let opus = &models[0];
        assert_eq!(opus.label.as_deref(), Some("Claude Opus 5.5"));
        assert_eq!(opus.images, Some(true));
        assert_eq!(opus.created, Some(1793491200));
        assert_eq!(
            opus.pdfs, None,
            "the provider file says which models read PDFs"
        );

        let on_demand_only = bedrock_models(
            &json!({"modelSummaries": [
                model("meta.llama3-3-70b-instruct-v1:0", "Llama 3.3 70B Instruct", &["ON_DEMAND"], "ACTIVE"),
            ]}),
            &[],
        );
        assert_eq!(on_demand_only[0].id, "meta.llama3-3-70b-instruct-v1:0");
        assert!(
            is_usable(&on_demand_only[0], true),
            "\"instruct\" is a chat model here, the list says so"
        );
    }
}
