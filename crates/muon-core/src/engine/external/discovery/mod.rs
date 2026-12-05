//! Finding and reading an external agent's Agent Card (A2A 1.0 §8,
//! docs/external-agents.md §10): from a base URL (the well-known path, then
//! legacy ones) or a direct card URL; kept on disk under HTTP caching rules
//! and used when the agent can't be reached; with its extended card, icon
//! and signature status alongside.

pub(super) mod card;
mod icon;
pub(super) mod security;
mod signature;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use reqwest::header::{
    CACHE_CONTROL, ETAG, HeaderMap, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use self::card::{Card, accepts, can_show};
use super::a2a::{self, Dialect, Endpoint};
use super::auth::Credentials;
use super::{Inner, auth};
use crate::engine::Engine;
use crate::extensions::external_agents::{ExternalAgentDecl, ExternalAgentSpec, ExternalAuth};
use crate::http_guard;
use crate::protocol::{
    AgentCardInfo, AgentExtensionInfo, AgentInterfaceInfo, AgentProviderInfo, AgentSkillInfo,
    CardSignature, DiscoveredAgent, ExtendedCardState,
};

const WELL_KNOWN: &str = "/.well-known/agent-card.json";
/// Where A2A 0.2 agents published their card.
const LEGACY_WELL_KNOWN: &str = "/.well-known/agent.json";
const CARD_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CARD_BYTES: usize = 1024 * 1024;
/// How long a card is fresh when its response doesn't say.
const DEFAULT_MAX_AGE: u64 = 60 * 60;
/// Re-read at least daily, whatever the response says, to notice new versions.
const MAX_MAX_AGE: u64 = 24 * 60 * 60;
/// Skills listed per agent in `ask_external_agent`'s description.
const SKILLS_IN_TOOL: usize = 6;
/// The most of each piece of card text that goes into that description.
const MAX_SKILL_NAME_CHARS: usize = 60;
const MAX_SKILL_ABOUT_CHARS: usize = 160;
const MAX_EXAMPLE_CHARS: usize = 120;

/// Cards read this session, by participant id (`None`: none on disk).
pub(super) type Memo = Mutex<HashMap<String, Option<CachedCard>>>;

/// A card as last read, with what Muon learned from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CachedCard {
    /// Where it was found.
    pub url: String,
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    /// Milliseconds since the epoch.
    pub fetched_at: u64,
    /// Seconds it stays fresh after `fetched_at`.
    pub max_age: u64,
    /// The public card, as served.
    pub card: Value,
    /// The extended card, from `GetExtendedAgentCard` with credentials.
    #[serde(default)]
    pub extended: Option<Value>,
    #[serde(default)]
    pub extended_error: Option<String>,
    /// The icon URL last fetched, even when that failed, so it isn't retried.
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub signature: CardSignature,
    /// Why this copy is in use: the last read failed.
    #[serde(default)]
    pub stale: Option<String>,
    /// The origin of the endpoint the user agreed to (when adding the
    /// agent, or on first use): a card that moves it elsewhere, or to plain
    /// http, gets no messages or credentials until the user accepts the move.
    #[serde(default)]
    pub endpoint_origin: Option<String>,
}

impl CachedCard {
    fn is_fresh(&self, now: u64) -> bool {
        now < self.fetched_at + self.max_age * 1000
    }

    /// The extended card when Muon has a valid one, else the public card.
    pub fn effective(&self) -> (Option<Card>, Vec<crate::protocol::CardProblem>) {
        if let Some(extended) = &self.extended
            && let (Some(card), problems) = card::parse(extended)
        {
            return (Some(card), problems);
        }
        card::parse(&self.card)
    }
}

/// Where a card may be, from what the user gave: a card URL as is, or for a
/// base or endpoint URL, the well-known path at its origin and under its
/// path, then the legacy path.
pub(super) fn candidates(input: &str) -> Result<Vec<String>, String> {
    let input = input.trim();
    let url = match input.contains("://") {
        true => input.to_owned(),
        false => format!("https://{input}"),
    };
    let Some(after_scheme) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return Err(format!("\"{input}\" isn't an http(s) URL"));
    };
    let host = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if host.is_empty() {
        return Err(format!("\"{input}\" has no host"));
    }
    let origin = &url[..url.len() - after_scheme.len() + host.len()];
    let path = after_scheme[host.len()..]
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .trim_end_matches('/');
    if path.ends_with(".json") {
        return Ok(vec![url.clone()]);
    }
    let mut found = vec![format!("{origin}{WELL_KNOWN}")];
    if !path.is_empty() && !path.contains("/.well-known") {
        found.push(format!("{origin}{path}{WELL_KNOWN}"));
    }
    found.push(format!("{origin}{LEGACY_WELL_KNOWN}"));
    Ok(found)
}

/// What one GET of a card got.
enum Got {
    Card {
        body: Value,
        etag: Option<String>,
        last_modified: Option<String>,
        max_age: u64,
    },
    NotModified {
        max_age: u64,
    },
    /// 404 or 410: try the next place.
    Missing(u16),
}

async fn get(url: &str, creds: &Credentials, cached: Option<&CachedCard>) -> Result<Got, String> {
    let mut request = a2a::client()
        .get(url)
        .timeout(CARD_TIMEOUT)
        .header("Accept", "application/json");
    for (name, value) in &creds.headers {
        request = request.header(name, value);
    }
    if let Some(cached) = cached.filter(|c| c.url == url) {
        if let Some(etag) = &cached.etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(date) = &cached.last_modified {
            request = request.header(IF_MODIFIED_SINCE, date);
        }
    }
    let response = request.send().await.map_err(|e| a2a::describe(&e))?;
    let status = response.status().as_u16();
    let max_age = lifetime(response.headers());
    match status {
        304 => return Ok(Got::NotModified { max_age }),
        404 | 410 => return Ok(Got::Missing(status)),
        200..=299 => {}
        401 | 403 => return Err(format!("it refused the credentials (HTTP {status})")),
        _ => return Err(format!("HTTP {status}")),
    }
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let (etag, last_modified) = (header(ETAG), header(LAST_MODIFIED));
    let bytes = http_guard::read_capped(response, MAX_CARD_BYTES).await?;
    let body = serde_json::from_slice(&bytes).map_err(|_| "it isn't JSON".to_owned())?;
    Ok(Got::Card {
        body,
        etag,
        last_modified,
        max_age,
    })
}

/// Seconds a response stays fresh, from `Cache-Control` (A2A §8.6).
fn lifetime(headers: &HeaderMap) -> u64 {
    let Some(value) = headers.get(CACHE_CONTROL).and_then(|v| v.to_str().ok()) else {
        return DEFAULT_MAX_AGE;
    };
    let mut max_age = DEFAULT_MAX_AGE;
    for directive in value.split(',').map(|d| d.trim().to_ascii_lowercase()) {
        if directive == "no-store" || directive == "no-cache" {
            return 0;
        }
        if let Some(seconds) = directive.strip_prefix("max-age=") {
            max_age = seconds.trim_matches('"').parse().unwrap_or(0);
        }
    }
    max_age.min(MAX_MAX_AGE)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Read the card at the first of `candidates` that has one, revalidating
/// `cached` when it's stale (or `force`). When none can be read, `cached`
/// is used, marked stale. Then the extended card (with credentials), the
/// icon and the signature status are brought up to date.
pub(super) async fn refresh(
    candidates: &[String],
    creds: &Credentials,
    declared_url: Option<&str>,
    cached: Option<CachedCard>,
    force: bool,
) -> Result<CachedCard, String> {
    let now = now_ms();
    let cached = cached.filter(|c| candidates.contains(&c.url));
    if let Some(cached) = cached
        .as_ref()
        .filter(|c| !force && c.is_fresh(now) && c.stale.is_none())
    {
        return Ok(cached.clone());
    }
    let mut tried = Vec::new();
    let mut found = None;
    // The place it was found last time first.
    let mut order: Vec<&String> = cached.iter().map(|c| &c.url).collect();
    order.extend(
        candidates
            .iter()
            .filter(|c| cached.as_ref().is_none_or(|k| &k.url != *c)),
    );
    for url in order {
        match get(url, creds, cached.as_ref()).await {
            Ok(Got::Missing(status)) => tried.push(format!("{url} (HTTP {status})")),
            Ok(got) => {
                found = Some((url.clone(), got));
                break;
            }
            Err(e) => tried.push(format!("{url} ({e})")),
        }
    }
    let record = match (found, cached) {
        (Some((_, Got::NotModified { max_age })), Some(cached)) => CachedCard {
            fetched_at: now,
            max_age,
            stale: None,
            ..cached
        },
        (
            Some((
                url,
                Got::Card {
                    body,
                    etag,
                    last_modified,
                    max_age,
                },
            )),
            cached,
        ) => {
            let endpoint_origin = cached.as_ref().and_then(|c| c.endpoint_origin.clone());
            let previous = cached.filter(|c| c.card == body);
            let signature = match &previous {
                Some(previous) => previous.signature.clone(),
                None => signature::check(&body, &url).await,
            };
            CachedCard {
                url,
                etag,
                last_modified,
                fetched_at: now,
                max_age,
                // A new card (a new version, say) reads its extended card again.
                extended: previous.as_ref().and_then(|p| p.extended.clone()),
                extended_error: previous.as_ref().and_then(|p| p.extended_error.clone()),
                icon_url: previous.as_ref().and_then(|p| p.icon_url.clone()),
                icon: previous.as_ref().and_then(|p| p.icon.clone()),
                signature,
                stale: None,
                card: body,
                endpoint_origin,
            }
        }
        (_, Some(cached)) => {
            return Ok(CachedCard {
                stale: Some(tried.join("; ")),
                ..cached
            });
        }
        (_, None) => {
            return Err(format!(
                "couldn't find its agent card: tried {}",
                tried.join(", ")
            ));
        }
    };
    Ok(complete(record, creds, declared_url, force).await)
}

/// Bring the extended card and the icon up to date.
async fn complete(
    mut record: CachedCard,
    creds: &Credentials,
    declared_url: Option<&str>,
    force: bool,
) -> CachedCard {
    let public = card::parse(&record.card).0;
    let Some(public) = public else {
        return record;
    };
    let wants_extended = public.capabilities.extended_card && !creds.is_empty();
    if !wants_extended {
        record.extended = None;
        record.extended_error = None;
    } else if force || (record.extended.is_none() && record.extended_error.is_none()) {
        let endpoint =
            endpoint_for(&public, declared_url, &record.url).and_then(
                |endpoint| match declared_url.is_none() && moved(&record, &endpoint).is_some() {
                    true => Err("its endpoint moved; accept the new address first".to_owned()),
                    false => Ok(endpoint),
                },
            );
        let fetched = match endpoint {
            Ok(endpoint) => {
                let endpoint = Endpoint {
                    url: creds.apply_to(&endpoint.url),
                    ..endpoint
                };
                a2a::extended_card(&endpoint, &creds.headers).await
            }
            Err(e) => Err(e),
        };
        let checked = fetched.and_then(|value| match card::parse(&value) {
            (Some(_), _) => Ok(value),
            (None, problems) => Err(format!(
                "it isn't a valid card: {}",
                problems.first().map(describe_problem).unwrap_or_default()
            )),
        });
        (record.extended, record.extended_error) = match checked {
            Ok(value) => (Some(value), None),
            Err(e) => (None, Some(e)),
        };
    }
    if let Some(url) = public.icon_url.as_deref()
        && (record.icon_url.as_deref() != Some(url) || (force && record.icon.is_none()))
    {
        record.icon = icon::fetch(&record.url, url)
            .await
            .inspect_err(|e| tracing::info!("couldn't read the icon of {}: {e}", public.name))
            .ok();
        record.icon_url = Some(url.to_owned());
    }
    record
}

/// The client for a URL the card at `card_url` names: the usual one on the
/// card's own host, which the user chose, else one that reaches only public
/// addresses (a card mustn't point Muon at this computer or its network).
pub(super) fn client_for(card_url: &str, url: &str) -> Result<&'static reqwest::Client, String> {
    match same_host(card_url, url) {
        true => Ok(a2a::client()),
        false => http_guard::check_public_url(url).map(|_| a2a::public_client()),
    }
}

fn same_host(a: &str, b: &str) -> bool {
    let host = |url: &str| {
        reqwest::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
    };
    host(a).is_some_and(|a| Some(a) == host(b))
}

/// `scheme://host:port` of `url`, as pinned in [`CachedCard::endpoint_origin`].
fn origin(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| url.to_owned())
}

/// Where the card moved the endpoint to, when it's no longer the origin the
/// user agreed to.
fn moved(record: &CachedCard, endpoint: &Endpoint) -> Option<String> {
    let now = origin(&endpoint.url);
    record
        .endpoint_origin
        .as_ref()
        .filter(|pinned| **pinned != now)
        .map(|_| now)
}

/// Where and how Muon talks to the agent: its declared URL wins, as before
/// cards were read; otherwise the card's preferred interface Muon speaks.
/// `card_url` is where the card was read: an interface on another host must
/// be on a public address.
pub(super) fn endpoint_for(
    card: &Card,
    declared_url: Option<&str>,
    card_url: &str,
) -> Result<Endpoint, String> {
    let chosen = match (card.choose(), declared_url) {
        (Ok(chosen), declared) => {
            // The declared URL may be another of its interfaces.
            let same = declared.and_then(|url| {
                card.interfaces
                    .iter()
                    .find(|i| i.url == url && i.is_json_rpc() && i.dialect().is_some())
            });
            Some(same.unwrap_or(chosen))
        }
        (Err(_), Some(_)) => None,
        (Err(e), None) => return Err(e),
    };
    let url = declared_url
        .or(chosen.map(|i| i.url.as_str()))
        .unwrap_or_default()
        .to_owned();
    let public_only = declared_url.is_none() && !same_host(card_url, &url);
    if public_only {
        http_guard::check_public_url(&url)
            .map_err(|why| format!("its card's endpoint can't be used: {why}"))?;
    }
    Ok(Endpoint {
        url,
        dialect: chosen.and_then(|i| i.dialect()).unwrap_or(Dialect::V1),
        streaming: card.capabilities.streaming,
        tenant: chosen.and_then(|i| i.tenant.clone()),
        accepts: card.accepted_inputs(),
        public_only,
    })
}

/// An agent declared with only a URL, whose card can't be read: assume
/// A2A 1.0 with streaming there.
fn assumed(url: &str) -> Endpoint {
    Endpoint {
        url: url.to_owned(),
        dialect: Dialect::V1,
        streaming: true,
        tenant: None,
        accepts: Vec::new(),
        public_only: false,
    }
}

fn describe_problem(problem: &crate::protocol::CardProblem) -> String {
    match problem.path.is_empty() {
        true => format!("the card {}", problem.message),
        false => format!("{} {}", problem.path, problem.message),
    }
}

/// What the card says and what Muon makes of it, for Settings and Add.
pub(super) fn info(record: &CachedCard, agent: Option<&ExternalAgentSpec>) -> AgentCardInfo {
    let (card, mut problems) = record.effective();
    if record.extended.is_some() && card.as_ref().is_some() {
        // Problems of the public card still matter to whoever publishes it.
        problems = card::parse(&record.card).1;
    }
    let mut notes = Vec::new();
    let raw = |key: &str| record.card[key].as_str().unwrap_or_default().to_owned();
    let Some(card) = card else {
        let fatal: Vec<String> = problems
            .iter()
            .filter(|p| p.fatal)
            .map(describe_problem)
            .collect();
        notes.push(format!("Muon can't use this card: {}.", fatal.join("; ")));
        return AgentCardInfo {
            card_url: record.url.clone(),
            name: raw("name"),
            description: raw("description"),
            version: raw("version"),
            provider: None,
            documentation_url: None,
            icon_url: None,
            endpoint: None,
            interfaces: Vec::new(),
            streaming: false,
            push_notifications: false,
            extended_card: ExtendedCardState::None,
            extensions: Vec::new(),
            input_modes: Vec::new(),
            output_modes: Vec::new(),
            skills: Vec::new(),
            auth: Default::default(),
            signature: record.signature.clone(),
            problems,
            notes,
            fetched_at: record.fetched_at,
            stale: record.stale.clone(),
            moved_endpoint: None,
        };
    };
    let interface = |i: &card::Interface| AgentInterfaceInfo {
        url: i.url.clone(),
        binding: i.binding.clone(),
        protocol_version: i.version.clone(),
        tenant: i.tenant.clone(),
    };
    let declared_url = agent.and_then(|a| a.url.as_deref());
    let mut moved_endpoint = None;
    let endpoint = match endpoint_for(&card, declared_url, &record.url) {
        Ok(endpoint) => {
            if let Err(why) = card.choose() {
                notes.push(format!("{why}. Muon uses the URL it was given."));
            }
            if declared_url.is_none()
                && let Some(now) = moved(record, &endpoint)
            {
                notes.push(format!(
                    "Its card moved its endpoint from {} to {now}. Muon sends nothing there until you accept the new address.",
                    record.endpoint_origin.as_deref().unwrap_or_default()
                ));
                moved_endpoint = Some(endpoint.url.clone());
            }
            let chosen = card
                .interfaces
                .iter()
                .find(|i| i.url == endpoint.url)
                .map(interface);
            Some(chosen.unwrap_or_else(|| AgentInterfaceInfo {
                url: endpoint.url,
                binding: "JSONRPC".into(),
                protocol_version: match endpoint.dialect {
                    Dialect::V1 => "1.0".into(),
                    Dialect::V03 => "0.3".into(),
                },
                tenant: endpoint.tenant,
            }))
        }
        Err(why) => {
            notes.push(format!("{why}."));
            None
        }
    };
    let caps = &card.capabilities;
    let extended_card = match (caps.extended_card, &record.extended, &record.extended_error) {
        (false, ..) => ExtendedCardState::None,
        (true, Some(_), _) => ExtendedCardState::Fetched,
        (true, None, Some(e)) => {
            notes.push(format!("Its extended card couldn't be read: {e}."));
            ExtendedCardState::Failed
        }
        (true, None, None) => ExtendedCardState::NeedsCredentials,
    };
    for extension in caps.extensions.iter().filter(|e| e.required) {
        notes.push(format!(
            "It requires the A2A extension {}, which Muon doesn't support; requests may fail.",
            extension.uri
        ));
    }
    let outputs = &card.output_modes;
    if !outputs.is_empty() && !outputs.iter().any(|m| can_show(m)) {
        notes.push(format!(
            "It replies in {}, which Muon can't show.",
            outputs.join(", ")
        ));
    }
    let inputs = card.accepted_inputs();
    if !accepts(&inputs, "text/plain") {
        notes.push("Its card doesn't list text input; Muon sends text anyway.".into());
    }
    let plan = security::plan(&card);
    notes.extend(plan.unsupported.clone());
    if let Some(agent) = agent
        && let Some(mismatch) = security::mismatch(&agent.auth, &plan, &agent.name)
    {
        notes.push(mismatch);
    }
    AgentCardInfo {
        card_url: record.url.clone(),
        name: card.name.clone(),
        description: card.description.clone(),
        version: card.version.clone(),
        provider: card.provider.as_ref().map(|p| AgentProviderInfo {
            organization: p.organization.clone(),
            url: p.url.clone(),
        }),
        documentation_url: card.documentation_url.clone(),
        icon_url: card.icon_url.clone(),
        endpoint,
        interfaces: card.interfaces.iter().map(interface).collect(),
        streaming: caps.streaming,
        push_notifications: caps.push_notifications,
        extended_card,
        extensions: caps
            .extensions
            .iter()
            .map(|e| AgentExtensionInfo {
                uri: e.uri.clone(),
                required: e.required,
            })
            .collect(),
        input_modes: inputs,
        output_modes: outputs.clone(),
        skills: card
            .skills
            .iter()
            .map(|s| AgentSkillInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                description: s.description.clone(),
                tags: s.tags.clone(),
                examples: s.examples.clone(),
                input_modes: s.input_modes.clone(),
                output_modes: s.output_modes.clone(),
            })
            .collect(),
        auth: plan.info,
        signature: record.signature.clone(),
        problems,
        notes,
        fetched_at: record.fetched_at,
        stale: record.stale.clone(),
        moved_endpoint,
    }
}

/// The skills line of `ask_external_agent`'s description, so the agent
/// knows what each external agent is good at.
/// The card is the agent's own text, so it's quoted, capped and flattened:
/// it can describe skills but can't add lines or markup to the description.
fn skills_line(card: &Card) -> Option<String> {
    let skills: Vec<String> = card
        .skills
        .iter()
        .take(SKILLS_IN_TOOL)
        .map(|s| {
            let name = card_text(&s.name, MAX_SKILL_NAME_CHARS);
            let about = card_text(first_sentence(&s.description), MAX_SKILL_ABOUT_CHARS);
            let mut line = match about.is_empty() {
                true => name,
                false => format!("{name} ({about})"),
            };
            if let Some(example) = s.examples.first() {
                let example = card_text(example, MAX_EXAMPLE_CHARS);
                line.push_str(&format!(", e.g. '{example}'"));
            }
            format!("\"{line}\"")
        })
        .collect();
    (!skills.is_empty()).then(|| format!("skills, from its card: {}", skills.join("; ")))
}

/// Text from an Agent Card as one plain line of at most `max` characters:
/// no control or invisible formatting characters, no newlines, and none of
/// the quote and markup characters that could close a quote or start a
/// heading, list, link, tag or code block.
pub(in crate::engine) fn card_text(text: &str, max: usize) -> String {
    let plain: String = text
        .chars()
        .map(|c| match c {
            '"' | '`' => '\'',
            '<' | '>' | '[' | ']' | '{' | '}' | '|' | '#' | '*' | '\\' => ' ',
            c if c.is_control() || is_invisible(c) => ' ',
            c => c,
        })
        .collect();
    let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() > max {
        true => {
            let cut: String = line.chars().take(max.saturating_sub(1)).collect();
            format!("{}…", cut.trim_end())
        }
        false => line,
    }
}

/// Zero-width and bidirectional formatting characters, which can hide text.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

fn first_sentence(text: &str) -> &str {
    let text = text.trim();
    match text.find(". ") {
        Some(i) => &text[..i],
        None => text.trim_end_matches('.'),
    }
}

/// Where to talk to the agent, the first time on the record's card; after
/// that, only while the card keeps it at the origin first used.
fn pin(record: &mut CachedCard, endpoint: Endpoint) -> Result<Endpoint, String> {
    if let Some(now) = moved(record, &endpoint) {
        let pinned = record.endpoint_origin.as_deref().unwrap_or_default();
        return Err(format!(
            "its card moved its endpoint from {pinned} to {now}; accept the new address in Settings → External agents to use it"
        ));
    }
    record.endpoint_origin = Some(origin(&endpoint.url));
    Ok(endpoint)
}

impl Inner {
    fn cards_dir(&self) -> PathBuf {
        self.store.agent_cards_dir()
    }

    fn card_path(&self, id: &str) -> PathBuf {
        // Participant ids are `[a-z0-9.-]` plus one `/`.
        self.cards_dir()
            .join(format!("{}.json", id.replace('/', "~")))
    }

    /// The card last read for agent `id`, from this session or from disk.
    pub(super) fn cached_card(&self, id: &str) -> Option<CachedCard> {
        let mut memo = self.external.cards.lock().expect("cards lock");
        memo.entry(id.to_owned())
            .or_insert_with(|| {
                let text = std::fs::read_to_string(self.card_path(id)).ok()?;
                serde_json::from_str(&text).ok()
            })
            .clone()
    }

    fn keep_card(&self, id: &str, record: &CachedCard) {
        let path = self.card_path(id);
        let saved = std::fs::create_dir_all(self.cards_dir()).and_then(|_| {
            let text = serde_json::to_string_pretty(record).map_err(std::io::Error::other)?;
            let temp = path.with_extension("json.tmp");
            std::fs::write(&temp, text)?;
            std::fs::rename(&temp, &path)
        });
        if let Err(e) = saved {
            tracing::warn!("couldn't save the agent card of {id}: {e}");
        }
        let mut memo = self.external.cards.lock().expect("cards lock");
        memo.insert(id.to_owned(), Some(record.clone()));
    }

    /// Where to talk to `agent`, reading its card as needed.
    pub(super) async fn agent_endpoint(
        &self,
        agent: &ExternalAgentSpec,
        creds: &Credentials,
        force: bool,
    ) -> Result<Endpoint, String> {
        let candidates = match (&agent.card_url, &agent.url) {
            (Some(card_url), _) => vec![card_url.clone()],
            (None, Some(url)) => candidates(url)?,
            (None, None) => return Err("it has no URL".into()),
        };
        let declared = agent.url.as_deref();
        let cached = self.cached_card(&agent.id);
        let mut record = match refresh(&candidates, creds, declared, cached.clone(), force).await {
            Ok(record) => record,
            Err(e) => {
                return match declared {
                    Some(url) => {
                        tracing::info!("{}: {e}; assuming A2A 1.0 at {url}", agent.name);
                        Ok(assumed(url))
                    }
                    None => Err(e),
                };
            }
        };
        let endpoint = match (record.effective(), declared) {
            ((Some(card), _), declared) => endpoint_for(&card, declared, &record.url),
            ((None, _), Some(url)) => Ok(assumed(url)),
            ((None, problems), None) => {
                let fatal: Vec<String> = problems
                    .iter()
                    .filter(|p| p.fatal)
                    .map(describe_problem)
                    .collect();
                Err(format!("its agent card isn't valid: {}", fatal.join("; ")))
            }
        };
        let endpoint = endpoint.and_then(|endpoint| match declared {
            Some(_) => Ok(endpoint),
            None => pin(&mut record, endpoint),
        });
        if cached.as_ref() != Some(&record) {
            self.keep_card(&agent.id, &record);
        }
        endpoint
    }

    /// What `agent`'s card says, once Muon has read it.
    pub(super) fn card_info(&self, agent: &ExternalAgentSpec) -> Option<AgentCardInfo> {
        self.cached_card(&agent.id)
            .map(|record| info(&record, Some(agent)))
    }

    /// Its card's icon, as a `data:` URL.
    pub(super) fn card_icon(&self, id: &str) -> Option<String> {
        self.cached_card(id)?.icon
    }

    /// Its card's description.
    pub(super) fn card_description(&self, id: &str) -> Option<String> {
        let (card, _) = self.cached_card(id)?.effective();
        card.map(|c| c.description).filter(|d| !d.is_empty())
    }

    /// "skills: …" for `ask_external_agent`'s description.
    pub(in crate::engine) fn card_skills(&self, id: &str) -> Option<String> {
        let (card, _) = self.cached_card(id)?.effective();
        skills_line(&card?)
    }
}

impl Engine {
    /// Find the agent at `url` (a base URL, an endpoint or a card URL) and
    /// say what its card holds, before the user adds it.
    pub async fn discover_external_agent(&self, url: &str) -> Result<DiscoveredAgent> {
        let candidates = candidates(url).map_err(|e| anyhow!(e))?;
        let record = refresh(&candidates, &Credentials::default(), None, None, true)
            .await
            .map_err(|e| anyhow!("Couldn't read an agent card: {e}"))?;
        let known = self.inner.external_agents(None);
        let existing = known
            .iter()
            .find(|a| a.card_url.as_deref() == Some(record.url.as_str()))
            .map(|a| a.id.clone());
        let info = info(&record, None);
        let suggested_id = free_id(&info.name, &known, &self.inner.store.agents_dir());
        // Kept for `add_external_agent`, which reads it fresh anyway when it's gone.
        self.inner
            .external
            .discovered
            .lock()
            .expect("discovered lock")
            .insert(record.url.clone(), record);
        Ok(DiscoveredAgent {
            suggested_id,
            card: info,
            existing,
        })
    }

    /// Add the agent whose card is at `card_url` as `~/.muon/agents/<id>.json`,
    /// with the auth its card asks for (its secret goes in Settings).
    pub async fn add_external_agent(&self, card_url: &str, id: &str, name: &str) -> Result<String> {
        let path = self.inner.store.agents_dir().join(format!("{id}.json"));
        if path.exists() {
            bail!("~/.muon/agents/{id}.json already exists");
        }
        let name = name.trim();
        if self
            .inner
            .external_agents(None)
            .iter()
            .any(|a| a.id == id || a.name.eq_ignore_ascii_case(name))
        {
            bail!("An external agent named {name} already exists");
        }
        let remembered = self
            .inner
            .external
            .discovered
            .lock()
            .expect("discovered lock")
            .remove(card_url);
        let record = match remembered {
            Some(record) => record,
            None => refresh(
                &[card_url.to_owned()],
                &Credentials::default(),
                None,
                None,
                true,
            )
            .await
            .map_err(|e| anyhow!("Couldn't read the agent card: {e}"))?,
        };
        let (card, problems) = card::parse(&record.card);
        let card = card.ok_or_else(|| {
            let fatal: Vec<String> = problems
                .iter()
                .filter(|p| p.fatal)
                .map(describe_problem)
                .collect();
            anyhow!("Its agent card isn't valid: {}", fatal.join("; "))
        })?;
        card.choose().map_err(|e| anyhow!("{e}."))?;
        // The endpoint the Add preview showed is the one the user agreed to.
        let endpoint = endpoint_for(&card, None, &record.url).map_err(|e| anyhow!("{e}."))?;
        let record = CachedCard {
            endpoint_origin: Some(origin(&endpoint.url)),
            ..record
        };
        let auth = security::plan(&card).auth;
        let decl = ExternalAgentDecl {
            id: id.to_owned(),
            name: name.to_owned(),
            icon: None,
            color: None,
            description: None,
            protocol: "a2a".into(),
            url: None,
            agent_card_url: Some(record.url.clone()),
            auth: (auth != ExternalAuth::None).then_some(auth),
            share: None,
            timeout_seconds: None,
            files: None,
            agent_initiated: None,
        };
        // Checked like any file there: a bad id or name fails here, not on the next read.
        crate::extensions::external_agents::check(&decl).map_err(|e| anyhow!(e))?;
        std::fs::create_dir_all(self.inner.store.agents_dir())?;
        std::fs::write(&path, serde_json::to_string_pretty(&decl)? + "\n")?;
        self.inner.keep_card(id, &record);
        Ok(id.to_owned())
    }

    /// Use the endpoint `id`'s card now names, after the card moved it to
    /// another origin (see [`CachedCard::endpoint_origin`]).
    pub fn accept_external_agent_endpoint(&self, id: &str) -> Result<()> {
        let record = self
            .inner
            .cached_card(id)
            .ok_or_else(|| anyhow!("No card read for {id}"))?;
        let card = record
            .effective()
            .0
            .ok_or_else(|| anyhow!("Its agent card isn't valid"))?;
        let endpoint = endpoint_for(&card, None, &record.url).map_err(|e| anyhow!("{e}"))?;
        let record = CachedCard {
            endpoint_origin: Some(origin(&endpoint.url)),
            // Credentials go to the extended card's endpoint too: read it again there.
            extended: None,
            extended_error: None,
            ..record
        };
        self.inner.keep_card(id, &record);
        self.inner.external.remember(id, None);
        Ok(())
    }

    /// Read `id`'s card again now, whatever its caching headers say.
    pub async fn refresh_external_agent_card(&self, id: &str) -> Result<()> {
        let agent = self
            .inner
            .external_agents(None)
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| anyhow!("No external agent {id}"))?;
        // Without saved credentials, the public card still refreshes.
        let creds = auth::credentials(&agent, &self.inner.store.config()).unwrap_or_default();
        let endpoint = self.inner.agent_endpoint(&agent, &creds, true).await;
        self.inner.external.remember(id, None);
        let record = self.inner.cached_card(id);
        match (endpoint, record.and_then(|r| r.stale)) {
            (Err(e), _) => bail!("Couldn't read {}'s card: {e}", agent.name),
            (Ok(_), Some(stale)) => bail!("Couldn't read {}'s card: {stale}", agent.name),
            (Ok(_), None) => Ok(()),
        }
    }
}

/// An id from `name` that no agent and no file in `dir` uses.
fn free_id(name: &str, known: &[ExternalAgentSpec], dir: &std::path::Path) -> String {
    let mut base: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    base = base
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if base.is_empty() {
        base = "agent".into();
    }
    let taken =
        |id: &str| known.iter().any(|a| a.id == id) || dir.join(format!("{id}.json")).exists();
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}
