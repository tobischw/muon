//! Provider definition files: `<id>.json` describing one model provider.
//!
//! The built-in providers ship as files in exactly the format users write
//! (see docs/providers.md). Files don't list models: the provider's API
//! does. They hold only what the API can't say, as hints matched by glob.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use globset::Glob;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ListedModel;
use crate::protocol::{Effort, ModelPricing, ProviderApi};

/// The provider bare (unqualified) model ids from before providers existed
/// belong to.
pub const DEFAULT_PROVIDER: &str = "anthropic";

/// Shown in the "Add provider" editor.
pub const TEMPLATE: &str = r#"{
  "id": "ollama",
  "name": "Ollama",
  "api": "openai-chat",
  "baseUrl": "http://localhost:11434/v1",
  "auth": null,
  "preferred": ["qwen3-coder*"],
  "modelHints": [
    { "match": "qwen3-coder*", "contextWindow": 262144 }
  ]
}
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderDef {
    pub id: String,
    pub name: String,
    pub api: ProviderApi,
    /// May hold `{region}`, replaced by `region`.
    pub base_url: String,
    /// For providers on AWS: the region requests go to. Defaults to the
    /// region of the AWS environment (`AWS_REGION`, the profile's region).
    #[serde(default)]
    pub region: Option<String>,
    /// `None` for servers that need no key, such as a local Ollama.
    #[serde(default)]
    pub auth: Option<Auth>,
    /// Extra headers sent with every request.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// How to ask the API which models exist. Defaults to the format that
    /// goes with `api`.
    #[serde(default)]
    pub model_list: Option<ModelList>,
    /// Model id globs, best first. The provider's default model is the
    /// newest match of the first glob that matches, and models are listed
    /// in this order.
    #[serde(default)]
    pub preferred: Vec<String>,
    /// Facts the model list doesn't give, for models whose id matches.
    /// Later hints override earlier ones.
    #[serde(default)]
    pub model_hints: Vec<ModelHint>,
    /// Model id globs per tier (see docs/model-routing.md): which models
    /// are the provider's biggest, middle and fast ones.
    #[serde(default)]
    pub tiers: Tiers,
    /// The older name for `tiers.fast`, used when that is empty.
    #[serde(default)]
    pub title_model: Vec<String>,
    /// Model ids to offer when the API can't list models.
    #[serde(default)]
    pub models: Vec<String>,
    /// Rate limits the API reports in the headers of each response.
    #[serde(default)]
    pub rate_limits: Vec<RateLimitHeaders>,
    /// Where to ask how much credit the key has left.
    #[serde(default)]
    pub balance: Option<BalanceEndpoint>,
    /// The provider's own tools behind Muon's generic names (`webSearch`,
    /// `webFetch`), for extensions that ask for them (`providerTools`).
    #[serde(default)]
    pub server_tools: BTreeMap<String, ServerToolDef>,
}

/// Whether a provider's server runs on this machine, from its base URL: a
/// loopback host (`localhost`, `127.0.0.1`, `[::1]`, `*.localhost`). Anything
/// else — a LAN or public address, or a URL that doesn't parse — counts as
/// remote. Used to tell local models from hosted ones.
#[must_use]
pub fn is_local_base_url(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(ip) => ip.is_loopback() || ip.is_unspecified(),
        Err(_) => host == "localhost" || host.ends_with(".localhost"),
    }
}

/// A provider's own tool behind one of Muon's generic names. In a model
/// hint, set fields replace the provider's and the rest are kept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerToolDef {
    /// Added to the request's tools as is, e.g.
    /// `{"type": "web_search_20250305", "name": "web_search"}`.
    #[serde(default)]
    pub tool: Option<Value>,
    /// JSON pointers into `tool` where the per-turn limit and the domain
    /// lists go. Options without a pointer aren't sent.
    #[serde(default)]
    pub max_uses: Option<String>,
    #[serde(default)]
    pub allowed_domains: Option<String>,
    #[serde(default)]
    pub blocked_domains: Option<String>,
    /// Merged into the request body: objects key by key, arrays appended.
    #[serde(default)]
    pub request: Option<Value>,
}

impl ServerToolDef {
    fn merged(&self, over: &ServerToolDef) -> ServerToolDef {
        let pick = |a: &Option<String>, b: &Option<String>| a.clone().or_else(|| b.clone());
        ServerToolDef {
            tool: over.tool.clone().or_else(|| self.tool.clone()),
            max_uses: pick(&over.max_uses, &self.max_uses),
            allowed_domains: pick(&over.allowed_domains, &self.allowed_domains),
            blocked_domains: pick(&over.blocked_domains, &self.blocked_domains),
            request: over.request.clone().or_else(|| self.request.clone()),
        }
    }
}

/// How big a job a model is for. Ordered smallest first, so tiers compare
/// by size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    /// Cheap and quick: mechanical, repetitive or easy work, and side calls.
    Fast,
    Standard,
    /// The biggest models: orchestration and hard reasoning.
    Frontier,
}

impl Tier {
    /// Largest first, the order a model's tier is looked up in.
    pub const LARGEST_FIRST: [Tier; 3] = [Tier::Frontier, Tier::Standard, Tier::Fast];

    pub fn name(self) -> &'static str {
        match self {
            Tier::Fast => "fast",
            Tier::Standard => "standard",
            Tier::Frontier => "frontier",
        }
    }
}

/// Model id globs for each tier, best first within a tier.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiers {
    #[serde(default)]
    pub frontier: Vec<String>,
    #[serde(default)]
    pub standard: Vec<String>,
    #[serde(default)]
    pub fast: Vec<String>,
}

/// Replaced in `RateLimitHeaders::headers` by `limit`, `remaining` and `reset`.
pub const FIELD_PLACEHOLDER: &str = "{field}";

/// One rate limit, read from three response headers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateLimitHeaders {
    /// Shown in Settings, e.g. "Tokens".
    pub name: String,
    /// The header names, with `{field}` where they differ, e.g.
    /// `"x-ratelimit-{field}-tokens"`.
    pub headers: String,
}

impl RateLimitHeaders {
    /// The header that holds `field` (`limit`, `remaining` or `reset`).
    pub fn header(&self, field: &str) -> String {
        self.headers.replace(FIELD_PLACEHOLDER, field)
    }
}

/// A JSON document that reports the key's credit, in USD.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BalanceEndpoint {
    /// Fetched with GET, relative to `baseUrl`.
    pub path: String,
    /// JSON pointers (RFC 6901) to the numbers in the reply. Each is
    /// optional, and a value that is `null` or missing is not known.
    #[serde(default)]
    pub remaining: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub used: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Auth {
    /// Environment variable to read the key from when none is saved.
    #[serde(default)]
    pub env: Option<String>,
    pub header: String,
    /// Written before the key, e.g. `"Bearer "`.
    #[serde(default)]
    pub prefix: String,
    /// Without a key, sign requests with AWS Signature V4 using credentials
    /// from the standard AWS credential chain.
    #[serde(default)]
    pub aws: Option<AwsAuth>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AwsAuth {
    /// The SigV4 signing name, e.g. `"bedrock"`.
    pub service: String,
    /// A profile from `~/.aws/config`; by default `AWS_PROFILE`, then `default`.
    #[serde(default)]
    pub profile: Option<String>,
}

/// A model list endpoint format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelList {
    /// `GET {baseUrl}/models` returning `{"data": [{"id": …}]}`: OpenAI and
    /// every OpenAI-compatible server (OpenRouter, Ollama, LM Studio, vLLM…).
    Openai,
    Anthropic,
    Gemini,
    /// Bedrock's foundation models, called through inference profiles
    /// where the region has them.
    Bedrock,
    /// Only the file's `models`.
    None,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelHint {
    /// A glob over model ids, e.g. `"claude-opus-*"`.
    #[serde(rename = "match")]
    pub pattern: String,
    pub label: Option<String>,
    /// A word for the picker, such as "Best" or "Fast".
    pub note: Option<String>,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u32>,
    /// Takes a reasoning effort (and streams reasoning summaries).
    pub reasoning: Option<bool>,
    /// Efforts the model accepts; others are clamped to the nearest one.
    pub efforts: Option<Vec<Effort>>,
    /// The effort the model is tuned for, which new threads use unless the
    /// user chose a default effort.
    pub default_effort: Option<Effort>,
    pub images: Option<bool>,
    pub pdfs: Option<bool>,
    /// Anthropic only: server-side refusal fallbacks.
    pub fallbacks: Option<bool>,
    /// Anthropic only: server-side context compaction.
    pub compaction: Option<bool>,
    /// Anthropic only: writes short progress updates between tool calls,
    /// which are shown instead of reasoning summaries
    /// (`display: "updates"`).
    pub progress_updates: Option<bool>,
    pub pricing: Option<ModelPricing>,
    /// Changes to the provider's `serverTools` for these models; `null`
    /// removes one they don't offer.
    pub server_tools: Option<BTreeMap<String, Option<ServerToolDef>>>,
}

/// Everything known about one model: what the list said, then the hints.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelDef {
    pub id: String,
    pub label: Option<String>,
    pub note: String,
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u32>,
    pub reasoning: bool,
    /// All efforts when `None`.
    pub efforts: Option<Vec<Effort>>,
    /// Its own default effort, when its provider says.
    pub default_effort: Option<Effort>,
    pub images: bool,
    pub pdfs: bool,
    pub fallbacks: bool,
    pub compaction: bool,
    pub progress_updates: bool,
    pub pricing: Option<ModelPricing>,
    /// Unix seconds.
    pub created: Option<i64>,
    /// The provider tools this model offers, by generic name.
    pub server_tools: BTreeMap<String, ServerToolDef>,
}

impl ModelDef {
    /// A model nothing is known about: only what every model of the API
    /// handles is assumed, so old models keep working.
    pub fn unlisted(api: ProviderApi, id: &str) -> Self {
        // Every model these APIs serve reads images and PDFs; OpenAI-compatible
        // servers and Bedrock host anything, so nothing is assumed there.
        let media = !matches!(api, ProviderApi::OpenaiChat | ProviderApi::Bedrock);
        Self {
            id: id.to_owned(),
            label: None,
            note: String::new(),
            context_window: None,
            max_output_tokens: None,
            reasoning: false,
            efforts: None,
            default_effort: None,
            images: media,
            pdfs: media,
            fallbacks: false,
            compaction: false,
            progress_updates: false,
            pricing: None,
            created: None,
            server_tools: BTreeMap::new(),
        }
    }

    pub fn label(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.id)
    }

    /// `requested`, or the strongest supported effort below it (the weakest
    /// supported one if there is none below).
    pub fn effort(&self, requested: Effort) -> Effort {
        let Some(efforts) = self.efforts.as_deref().filter(|e| !e.is_empty()) else {
            return requested;
        };
        let rank = |e: &Effort| *e as u8;
        efforts
            .iter()
            .filter(|e| rank(e) <= rank(&requested))
            .max_by_key(|e| rank(e))
            .or_else(|| efforts.iter().min_by_key(|e| rank(e)))
            .copied()
            .unwrap_or(requested)
    }

    fn apply(&mut self, hint: &ModelHint) {
        let ModelHint {
            pattern: _,
            label,
            note,
            context_window,
            max_output_tokens,
            reasoning,
            efforts,
            default_effort,
            images,
            pdfs,
            fallbacks,
            compaction,
            progress_updates,
            pricing,
            server_tools,
        } = hint.clone();
        self.label = label.or(self.label.take());
        self.note = note.unwrap_or(std::mem::take(&mut self.note));
        self.context_window = context_window.or(self.context_window);
        self.max_output_tokens = max_output_tokens.or(self.max_output_tokens);
        self.reasoning = reasoning.unwrap_or(self.reasoning);
        self.efforts = efforts.or(self.efforts.take());
        self.default_effort = default_effort.or(self.default_effort);
        self.images = images.unwrap_or(self.images);
        self.pdfs = pdfs.unwrap_or(self.pdfs);
        self.fallbacks = fallbacks.unwrap_or(self.fallbacks);
        self.compaction = compaction.unwrap_or(self.compaction);
        self.progress_updates = progress_updates.unwrap_or(self.progress_updates);
        self.pricing = pricing.or(self.pricing.take());
        for (name, over) in server_tools.unwrap_or_default() {
            match over {
                None => {
                    self.server_tools.remove(&name);
                }
                Some(over) => {
                    let merged = match self.server_tools.get(&name) {
                        Some(base) => base.merged(&over),
                        None => over,
                    };
                    self.server_tools.insert(name, merged);
                }
            }
        }
    }
}

impl ProviderDef {
    pub fn model_list(&self) -> ModelList {
        self.model_list.unwrap_or(match self.api {
            ProviderApi::AnthropicMessages => ModelList::Anthropic,
            ProviderApi::OpenaiResponses | ProviderApi::OpenaiChat => ModelList::Openai,
            ProviderApi::Gemini => ModelList::Gemini,
            ProviderApi::Bedrock => ModelList::Bedrock,
        })
    }

    /// What's known about a model: conservative defaults, then what the
    /// model list reported, then the file's hints.
    pub fn describe(&self, listed: &ListedModel) -> ModelDef {
        let mut model = ModelDef::unlisted(self.api, &listed.id);
        model.label = listed.label.clone();
        model.context_window = listed.context_window;
        model.max_output_tokens = listed.max_output_tokens;
        model.images = listed.images.unwrap_or(model.images);
        model.pdfs = listed.pdfs.unwrap_or(model.pdfs);
        model.reasoning = listed.reasoning.unwrap_or(false);
        model.efforts = listed.efforts.clone();
        model.compaction = listed.compaction.unwrap_or(false);
        model.pricing = listed.pricing.clone();
        model.created = listed.created;
        model.server_tools = self.server_tools.clone();
        for hint in self
            .model_hints
            .iter()
            .filter(|h| matches(&h.pattern, &listed.id))
        {
            model.apply(hint);
        }
        model
    }

    /// The globs of `tier`; for `fast`, the older `titleModel` when `tiers.fast` is empty.
    pub fn tier_globs(&self, tier: Tier) -> &[String] {
        match tier {
            Tier::Frontier => &self.tiers.frontier,
            Tier::Standard => &self.tiers.standard,
            Tier::Fast if self.tiers.fast.is_empty() => &self.title_model,
            Tier::Fast => &self.tiers.fast,
        }
    }

    /// The largest tier with a glob `id` matches.
    pub fn tier_of(&self, id: &str) -> Option<Tier> {
        Tier::LARGEST_FIRST
            .into_iter()
            .find(|&tier| self.tier_preference(tier, id).is_some())
    }

    /// Index of the first glob of `tier` that `id` matches.
    pub fn tier_preference(&self, tier: Tier, id: &str) -> Option<usize> {
        self.tier_globs(tier)
            .iter()
            .position(|glob| matches(glob, id))
    }

    /// Index of the first `preferred` glob `id` matches.
    pub fn preference(&self, id: &str) -> Option<usize> {
        self.preferred.iter().position(|glob| matches(glob, id))
    }
}

pub(super) fn matches(glob: &str, id: &str) -> bool {
    Glob::new(glob).is_ok_and(|g| g.compile_matcher().is_match(id))
}

/// Parse and validate a definition. Errors name the offending field.
pub fn parse(text: &str) -> Result<ProviderDef, String> {
    let deserializer = &mut serde_json::Deserializer::from_str(text);
    let def: ProviderDef = serde_path_to_error::deserialize(deserializer).map_err(|e| {
        let path = e.path().to_string();
        let inner = e.into_inner();
        if path == "." {
            inner.to_string()
        } else {
            format!("{path}: {inner}")
        }
    })?;
    validate(&def)?;
    Ok(def)
}

fn validate(def: &ProviderDef) -> Result<(), String> {
    let id_ok = def
        .id
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric())
        && def
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.".contains(c));
    if !id_ok {
        return Err(
            "id: use lowercase letters, digits, '-', '_' or '.', starting with a letter or digit"
                .into(),
        );
    }
    if def.name.trim().is_empty() {
        return Err("name: must not be empty".into());
    }
    if !(def.base_url.starts_with("https://") || def.base_url.starts_with("http://")) {
        return Err("baseUrl: must start with https:// or http://".into());
    }
    let region_ok = |r: &String| {
        !r.is_empty()
            && r.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    if def.region.as_ref().is_some_and(|r| !region_ok(r)) {
        return Err("region: use an AWS region code such as \"us-west-2\"".into());
    }
    if let Some(auth) = &def.auth {
        check_header("auth.header", &auth.header, &auth.prefix)?;
        if auth
            .aws
            .as_ref()
            .is_some_and(|aws| aws.service.trim().is_empty())
        {
            return Err("auth.aws.service: must not be empty".into());
        }
    }
    for (name, value) in &def.headers {
        check_header(&format!("headers.{name}"), name, value)?;
    }
    for (i, glob) in def.preferred.iter().enumerate() {
        check_glob(&format!("preferred[{i}]"), glob)?;
    }
    for tier in Tier::LARGEST_FIRST {
        let path = if tier == Tier::Fast && def.tiers.fast.is_empty() {
            "titleModel".to_owned()
        } else {
            format!("tiers.{}", tier.name())
        };
        for (i, glob) in def.tier_globs(tier).iter().enumerate() {
            check_glob(&format!("{path}[{i}]"), glob)?;
        }
    }
    for (i, hint) in def.model_hints.iter().enumerate() {
        check_glob(&format!("modelHints[{i}].match"), &hint.pattern)?;
        let prices = hint.pricing.iter().flat_map(|p| {
            [p.input, p.output, p.cache_read, p.cache_write]
                .into_iter()
                .flatten()
        });
        if prices.into_iter().any(|p| p < 0.0 || !p.is_finite()) {
            return Err(format!("modelHints[{i}].pricing: prices can't be negative"));
        }
    }
    for (name, tool) in &def.server_tools {
        check_server_tool(&format!("serverTools.{name}"), name, tool, true)?;
    }
    for (i, hint) in def.model_hints.iter().enumerate() {
        for (name, tool) in hint.server_tools.iter().flatten() {
            if let Some(tool) = tool {
                let path = format!("modelHints[{i}].serverTools.{name}");
                check_server_tool(&path, name, tool, false)?;
            }
        }
    }
    let mut seen = HashSet::new();
    for (i, id) in def.models.iter().enumerate() {
        if id.trim().is_empty() || !seen.insert(id.as_str()) {
            return Err(format!("models[{i}]: empty or listed twice"));
        }
    }
    for (i, limit) in def.rate_limits.iter().enumerate() {
        let path = format!("rateLimits[{i}].headers");
        if !limit.headers.contains(FIELD_PLACEHOLDER) {
            return Err(format!("{path}: must contain {FIELD_PLACEHOLDER}"));
        }
        check_header(&path, &limit.header("remaining"), "")?;
    }
    if let Some(balance) = &def.balance {
        if balance.path.contains("://") || balance.path.starts_with('/') {
            return Err("balance.path: give a path relative to baseUrl, e.g. \"key\"".into());
        }
        let pointers = [
            ("remaining", &balance.remaining),
            ("limit", &balance.limit),
            ("used", &balance.used),
        ];
        for (field, pointer) in pointers {
            if pointer.as_ref().is_some_and(|p| !p.starts_with('/')) {
                return Err(format!(
                    "balance.{field}: use a JSON pointer such as \"/data/usage\""
                ));
            }
        }
    }
    Ok(())
}

fn check_server_tool(
    path: &str,
    name: &str,
    tool: &ServerToolDef,
    whole: bool,
) -> Result<(), String> {
    if !super::server_tools::NAMES.contains(&name) {
        let names = super::server_tools::NAMES.join(", ");
        return Err(format!("{path}: unknown provider tool; use one of {names}"));
    }
    if whole && tool.tool.is_none() && tool.request.is_none() {
        return Err(format!("{path}: give a tool, a request or both"));
    }
    if tool.tool.as_ref().is_some_and(|t| !t.is_object()) {
        return Err(format!("{path}.tool: must be an object"));
    }
    if tool.request.as_ref().is_some_and(|r| !r.is_object()) {
        return Err(format!("{path}.request: must be an object"));
    }
    let pointers = [
        ("maxUses", &tool.max_uses),
        ("allowedDomains", &tool.allowed_domains),
        ("blockedDomains", &tool.blocked_domains),
    ];
    for (field, pointer) in pointers {
        if pointer.as_ref().is_some_and(|p| !p.starts_with('/')) {
            return Err(format!(
                "{path}.{field}: use a JSON pointer into the tool, such as \"/max_uses\""
            ));
        }
    }
    Ok(())
}

fn check_glob(path: &str, glob: &str) -> Result<(), String> {
    Glob::new(glob)
        .map(drop)
        .map_err(|e| format!("{path}: {e}"))
}

fn check_header(path: &str, name: &str, value: &str) -> Result<(), String> {
    reqwest::header::HeaderName::from_bytes(name.as_bytes())
        .map_err(|_| format!("{path}: \"{name}\" isn't a valid header name"))?;
    reqwest::header::HeaderValue::from_str(value)
        .map_err(|_| format!("{path}: the value isn't a valid header value"))?;
    Ok(())
}

/// Provider files and what parsing each one gave.
pub type Loaded = Vec<(PathBuf, Result<ProviderDef, String>)>;

/// Every `*.json` file in `dir`, parsed, sorted by file name. Taking a
/// directory keeps where built-ins live (resources, an extension) open.
pub fn load_dir(dir: &Path) -> std::io::Result<Loaded> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    Ok(paths
        .into_iter()
        .map(|path| {
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| format!("can't read the file: {e}"))
                .and_then(|text| parse(&text));
            (path, parsed)
        })
        .collect())
}

/// The built-in provider files (in the bundled `muon.providers`
/// extension), for tests.
#[cfg(any(test, feature = "testing"))]
pub fn repo_builtins_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../src-tauri/resources/extensions/muon.providers/providers")
}

#[cfg(test)]
pub fn builtin(id: &str) -> ProviderDef {
    let path = repo_builtins_dir().join(format!("{id}.json"));
    parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_parse() {
        let loaded = load_dir(&repo_builtins_dir()).unwrap();
        let ids: Vec<String> = loaded.into_iter().map(|(_, def)| def.unwrap().id).collect();
        assert_eq!(
            ids,
            [
                "anthropic",
                "bedrock",
                "gemini",
                "inception",
                "openai",
                "openrouter"
            ]
        );
        assert!(parse(TEMPLATE).is_ok());
    }

    #[test]
    fn minimal_definition_gets_defaults() {
        let def = parse(
            r#"{"id":"local","name":"Local","api":"openai-chat","baseUrl":"http://localhost:1234/v1"}"#,
        )
        .unwrap();
        assert!(def.auth.is_none());
        assert_eq!(def.model_list(), ModelList::Openai);
    }

    #[test]
    fn errors_name_the_field() {
        let base = r#""name":"X","api":"gemini","baseUrl":"http://a""#;
        let cases = [
            (
                r#"{"id":"x","name":"X","api":"soap","baseUrl":"http://a"}"#.to_owned(),
                "api: unknown variant",
            ),
            (
                format!(
                    r#"{{"id":"x",{base},"modelHints":[{{"match":"m*","pricing":{{"input":"1"}}}}]}}"#
                ),
                "modelHints[0].pricing.input: invalid type",
            ),
            (
                format!(r#"{{"id":"x",{base},"modelHints":[{{"match":"a[","note":"x"}}]}}"#),
                "modelHints[0].match:",
            ),
            (
                format!(r#"{{"id":"x",{base},"preferred":["{{"]}}"#),
                "preferred[0]:",
            ),
            (
                format!(r#"{{"id":"x",{base},"tiers":{{"fast":["a["]}}}}"#),
                "tiers.fast[0]:",
            ),
            (
                format!(r#"{{"id":"x",{base},"tiers":{{"huge":["a"]}}}}"#),
                "tiers.huge: unknown field",
            ),
            (format!(r#"{{"id":"X Y",{base}}}"#), "id: use lowercase"),
            (
                r#"{"id":"x","name":"X","api":"gemini","baseUrl":"ftp://a"}"#.to_owned(),
                "baseUrl:",
            ),
            (
                format!(r#"{{"id":"x",{base},"auth":{{"header":"bad header"}}}}"#),
                "auth.header:",
            ),
            (
                format!(r#"{{"id":"x",{base},"region":"US West"}}"#),
                "region:",
            ),
            (
                format!(r#"{{"id":"x",{base},"auth":{{"header":"a","aws":{{"service":""}}}}}}"#),
                "auth.aws.service:",
            ),
            (
                format!(r#"{{"id":"x",{base},"rateLimits":[{{"name":"T","headers":"x-limit"}}]}}"#),
                "rateLimits[0].headers: must contain",
            ),
            (
                format!(r#"{{"id":"x",{base},"balance":{{"path":"key","used":"data.usage"}}}}"#),
                "balance.used:",
            ),
            (
                format!(r#"{{"id":"x",{base},"balance":{{"path":"https://a/key"}}}}"#),
                "balance.path:",
            ),
            (
                format!(r#"{{"id":"x",{base},"serverTools":{{"webSerach":{{"tool":{{}}}}}}}}"#),
                "serverTools.webSerach: unknown provider tool",
            ),
            (
                format!(
                    r#"{{"id":"x",{base},"serverTools":{{"webSearch":{{"maxUses":"max_uses"}}}}}}"#
                ),
                "serverTools.webSearch: give a tool",
            ),
            (
                format!(
                    r#"{{"id":"x",{base},"serverTools":{{"webSearch":{{"tool":{{}},"maxUses":"max_uses"}}}}}}"#
                ),
                "serverTools.webSearch.maxUses: use a JSON pointer",
            ),
            (
                format!(
                    r#"{{"id":"x",{base},"modelHints":[{{"match":"m*","serverTools":{{"webSearch":{{"tool":"t"}}}}}}]}}"#
                ),
                "modelHints[0].serverTools.webSearch.tool: must be an object",
            ),
            (format!(r#"{{"id":"x",{base},"colour":1}}"#), "colour"),
            (r#"{"id":"x","#.to_owned(), "EOF"),
        ];
        for (text, expected) in cases {
            let error = parse(&text).unwrap_err();
            assert!(
                error.contains(expected),
                "{error:?} should contain {expected:?}"
            );
        }
    }

    #[test]
    fn hints_apply_over_listed_facts_in_file_order() {
        let def = parse(
            r#"{"id":"x","name":"X","api":"anthropic-messages","baseUrl":"http://a",
                "modelHints":[
                  {"match":"claude-*","note":"Old","fallbacks":true},
                  {"match":"claude-opus-*","note":"Best","pricing":{"input":4}}
                ]}"#,
        )
        .unwrap();
        let listed = ListedModel {
            id: "claude-opus-6".into(),
            label: Some("Claude Opus 6".into()),
            reasoning: Some(true),
            context_window: Some(1000),
            ..ListedModel::default()
        };
        let model = def.describe(&listed);
        assert_eq!(model.note, "Best");
        assert_eq!(model.label(), "Claude Opus 6");
        assert!(model.reasoning && model.fallbacks);
        assert_eq!(model.pricing.unwrap().input, Some(4.0));

        let other = def.describe(&ListedModel {
            id: "gpt-x".into(),
            ..ListedModel::default()
        });
        assert!(!other.reasoning && !other.fallbacks && other.note.is_empty());
    }

    #[test]
    fn hints_change_server_tools_field_by_field_or_remove_them() {
        let def = parse(
            r#"{"id":"x","name":"X","api":"anthropic-messages","baseUrl":"http://a",
                "serverTools":{
                  "webSearch":{"tool":{"type":"basic"},"maxUses":"/max_uses"},
                  "webFetch":{"tool":{"type":"fetch"}}
                },
                "modelHints":[
                  {"match":"new-*","serverTools":{"webSearch":{"tool":{"type":"newest"}}}},
                  {"match":"old-*","serverTools":{"webFetch":null}}
                ]}"#,
        )
        .unwrap();
        let describe = |id: &str| {
            def.describe(&ListedModel {
                id: id.into(),
                ..ListedModel::default()
            })
        };
        let new = describe("new-1");
        let search = &new.server_tools["webSearch"];
        assert_eq!(search.tool, Some(serde_json::json!({"type": "newest"})));
        assert_eq!(
            search.max_uses.as_deref(),
            Some("/max_uses"),
            "kept from the provider"
        );
        assert!(new.server_tools.contains_key("webFetch"));
        let old = describe("old-1");
        assert!(!old.server_tools.contains_key("webFetch"));
        assert_eq!(
            old.server_tools["webSearch"].tool,
            Some(serde_json::json!({"type": "basic"}))
        );
        assert!(
            ModelDef::unlisted(ProviderApi::Gemini, "m")
                .server_tools
                .is_empty()
        );
    }

    #[test]
    fn models_get_the_largest_tier_they_match() {
        let def = parse(
            r#"{"id":"x","name":"X","api":"anthropic-messages","baseUrl":"http://a",
                "tiers":{"frontier":["big-*"],"standard":["mid-*","big-old"],"fast":["small-*"]}}"#,
        )
        .unwrap();
        assert_eq!(def.tier_of("big-2"), Some(Tier::Frontier));
        assert_eq!(def.tier_of("mid-1"), Some(Tier::Standard));
        assert_eq!(def.tier_of("small-1"), Some(Tier::Fast));
        assert_eq!(def.tier_of("other"), None);
        assert!(Tier::Fast < Tier::Standard && Tier::Standard < Tier::Frontier);

        // `titleModel` is the fast tier of files without one.
        let legacy = parse(
            r#"{"id":"x","name":"X","api":"gemini","baseUrl":"http://a","titleModel":["lite-*"]}"#,
        )
        .unwrap();
        assert_eq!(legacy.tier_of("lite-1"), Some(Tier::Fast));
    }

    #[test]
    fn built_ins_declare_every_tier() {
        for id in ["anthropic", "bedrock", "gemini", "openai", "openrouter"] {
            let def = builtin(id);
            for tier in Tier::LARGEST_FIRST {
                assert!(
                    !def.tier_globs(tier).is_empty(),
                    "{id} has no {tier:?} tier"
                );
            }
            assert!(def.title_model.is_empty(), "{id}: use tiers.fast");
        }
    }

    #[test]
    fn efforts_clamp_to_the_nearest_supported() {
        let mut model = ModelDef::unlisted(ProviderApi::Gemini, "m");
        assert_eq!(model.effort(Effort::Max), Effort::Max);
        model.efforts = Some(vec![Effort::Medium, Effort::High]);
        assert_eq!(model.effort(Effort::Max), Effort::High);
        assert_eq!(model.effort(Effort::Low), Effort::Medium);
        assert_eq!(model.effort(Effort::Medium), Effort::Medium);
    }
}
