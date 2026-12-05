//! The Agent Card (A2A 1.0 §4.4, and the 0.3 shape), read into one model
//! and checked against the spec. Every problem names its field
//! (`skills[2].tags`). Problems Muon can't work around are fatal; spec
//! violations it can live with are kept as warnings, so a slightly sloppy
//! agent still works and the user sees what's off.

use serde_json::{Map, Value};

use crate::engine::external::a2a::Dialect;
use crate::protocol::CardProblem;

/// Which version's shape the card has: 1.0 lists `supportedInterfaces`, 0.3
/// has a top-level `url` with `preferredTransport` and `additionalInterfaces`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    V1,
    V03,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub shape: Shape,
    pub name: String,
    pub description: String,
    pub version: String,
    pub provider: Option<Provider>,
    pub icon_url: Option<String>,
    pub documentation_url: Option<String>,
    /// In the card's order of preference: the first is preferred.
    pub interfaces: Vec<Interface>,
    pub capabilities: Capabilities,
    pub schemes: Vec<(String, Scheme)>,
    /// Any one entry is enough; an entry needs all of its schemes (name,
    /// scopes). Empty: the card states no requirement.
    pub requirements: Vec<Vec<(String, Vec<String>)>>,
    pub input_modes: Vec<String>,
    pub output_modes: Vec<String>,
    pub skills: Vec<Skill>,
    pub signatures: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub organization: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    pub url: String,
    /// `JSONRPC`, `GRPC`, `HTTP+JSON`, or another binding.
    pub binding: String,
    /// `Major.Minor`, e.g. "1.0" or "0.3".
    pub version: String,
    pub tenant: Option<String>,
}

impl Interface {
    pub fn is_json_rpc(&self) -> bool {
        let binding = self.binding.to_ascii_uppercase().replace(['-', '_'], "");
        binding == "JSONRPC"
    }

    /// The dialect Muon speaks it in, if it speaks its version.
    pub fn dialect(&self) -> Option<Dialect> {
        match self.version.split('.').next()? {
            "1" => Some(Dialect::V1),
            // 0.2 already used 0.3's method names.
            "0" if matches!(minor(&self.version), Some(2 | 3)) => Some(Dialect::V03),
            _ => None,
        }
    }
}

fn minor(version: &str) -> Option<u32> {
    version.split('.').nth(1)?.parse().ok()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub streaming: bool,
    pub push_notifications: bool,
    pub extended_card: bool,
    pub extensions: Vec<Extension>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    pub uri: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scheme {
    ApiKey {
        location: KeyIn,
        name: String,
    },
    /// An RFC 7235 scheme: `Bearer`, `Basic`, …
    Http {
        scheme: String,
        bearer_format: Option<String>,
    },
    OAuth2 {
        /// `authorizationCode`, `clientCredentials`, `deviceCode`, …
        flows: Vec<String>,
    },
    OpenIdConnect,
    MutualTls,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyIn {
    Header,
    Query,
    Cookie,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub examples: Vec<String>,
    pub input_modes: Vec<String>,
    pub output_modes: Vec<String>,
}

impl Card {
    /// The interface Muon talks to: the first JSON-RPC one in a version it
    /// speaks (the spec says to prefer earlier entries). Otherwise why not.
    pub fn choose(&self) -> Result<&Interface, String> {
        if let Some(interface) = self
            .interfaces
            .iter()
            .find(|i| i.is_json_rpc() && i.dialect().is_some())
        {
            return Ok(interface);
        }
        let json_rpc: Vec<&str> = self
            .interfaces
            .iter()
            .filter(|i| i.is_json_rpc())
            .map(|i| i.version.as_str())
            .collect();
        if !json_rpc.is_empty() {
            return Err(format!(
                "{} speaks A2A {} only; Muon speaks 1.0 and 0.3",
                self.name,
                json_rpc.join(", ")
            ));
        }
        let mut bindings: Vec<&str> = self.interfaces.iter().map(|i| i.binding.as_str()).collect();
        bindings.dedup();
        Err(format!(
            "{} offers only {}; Muon speaks A2A over JSON-RPC",
            self.name,
            bindings.join(" and ")
        ))
    }

    /// Every media type it takes: its defaults and its skills' own.
    pub fn accepted_inputs(&self) -> Vec<String> {
        let mut modes = self.input_modes.clone();
        for mode in self.skills.iter().flat_map(|s| &s.input_modes) {
            if !modes.contains(mode) {
                modes.push(mode.clone());
            }
        }
        modes
    }
}

/// Whether `media_type` is among `modes`. No modes means the card didn't
/// say, so anything goes. Bare `text`, `image`, `file` and `data` (seen on
/// older cards) count as their families.
pub fn accepts(modes: &[String], media_type: &str) -> bool {
    if modes.is_empty() {
        return true;
    }
    let media_type = essence(media_type);
    let family = media_type.split('/').next().unwrap_or_default();
    modes.iter().any(|mode| {
        let mode = essence(mode);
        match mode.as_str() {
            "*/*" | "*" | "file" => true,
            "text" | "image" | "audio" | "video" => family == mode,
            "data" => media_type == "application/json",
            _ => match mode.strip_suffix("/*") {
                Some(prefix) => family == prefix,
                None => mode == media_type,
            },
        }
    })
}

/// Media types Muon can show in a reply.
pub fn can_show(mode: &str) -> bool {
    let mode = essence(mode);
    mode == "*/*"
        || mode == "*"
        || ["text", "data", "image", "file"].contains(&mode.as_str())
        || mode.starts_with("text/")
        || mode.starts_with("image/")
        || mode == "application/json"
        || mode == "application/pdf"
}

fn essence(media_type: &str) -> String {
    media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// Read a card. `Err` when Muon can't use it; either way, the problems
/// found, fatal ones first.
pub fn parse(value: &Value) -> (Option<Card>, Vec<CardProblem>) {
    let mut r = Reader::default();
    let card = value.as_object().and_then(|card| r.card(card));
    if !value.is_object() {
        r.fatal("", "isn't a JSON object");
    }
    r.problems.sort_by_key(|p| !p.fatal);
    let fatal = r.problems.iter().any(|p| p.fatal);
    (card.filter(|_| !fatal), r.problems)
}

/// How much a field matters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    /// Muon can't work without it.
    Muon,
    /// The spec requires it; Muon copes without.
    Spec,
    Optional,
}

#[derive(Default)]
struct Reader {
    problems: Vec<CardProblem>,
}

type Obj = Map<String, Value>;

impl Reader {
    fn fatal(&mut self, path: &str, message: &str) {
        self.problem(path, message, true);
    }

    fn warn(&mut self, path: &str, message: &str) {
        self.problem(path, message, false);
    }

    fn problem(&mut self, path: &str, message: &str, fatal: bool) {
        self.problems.push(CardProblem {
            path: path.to_owned(),
            message: message.to_owned(),
            fatal,
        });
    }

    fn missing(&mut self, path: &str, need: Need) {
        match need {
            Need::Muon => self.fatal(path, "is required"),
            Need::Spec => self.warn(path, "is required by A2A"),
            Need::Optional => {}
        }
    }

    fn wrong_type(&mut self, path: &str, need: Need, expected: &str) {
        let message = format!("should be {expected}");
        match need {
            Need::Muon => self.fatal(path, &message),
            _ => self.warn(path, &message),
        }
    }

    fn string(&mut self, obj: &Obj, key: &str, path: &str, need: Need) -> Option<String> {
        let path = join(path, key);
        match obj.get(key) {
            None | Some(Value::Null) => {
                self.missing(&path, need);
                None
            }
            Some(Value::String(s)) if s.trim().is_empty() => {
                self.missing(&path, need);
                None
            }
            Some(Value::String(s)) => Some(s.trim().to_owned()),
            Some(_) => {
                self.wrong_type(&path, need, "a string");
                None
            }
        }
    }

    fn url(&mut self, obj: &Obj, key: &str, path: &str, need: Need) -> Option<String> {
        let url = self.string(obj, key, path, need)?;
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(url);
        }
        self.wrong_type(&join(path, key), need, "an http(s) URL");
        None
    }

    fn bool(&mut self, obj: &Obj, key: &str, path: &str) -> bool {
        match obj.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                self.warn(&join(path, key), "should be true or false");
                false
            }
        }
    }

    fn strings(&mut self, obj: &Obj, key: &str, path: &str, need: Need) -> Vec<String> {
        let path = join(path, key);
        match obj.get(key) {
            None | Some(Value::Null) => {
                self.missing(&path, need);
                Vec::new()
            }
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| match item.as_str() {
                    Some(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                    _ => {
                        self.warn(&format!("{path}[{i}]"), "should be a string");
                        None
                    }
                })
                .collect(),
            Some(_) => {
                self.wrong_type(&path, need, "a list of strings");
                Vec::new()
            }
        }
    }

    fn object<'a>(&mut self, obj: &'a Obj, key: &str, path: &str, need: Need) -> Option<&'a Obj> {
        let path = join(path, key);
        match obj.get(key) {
            None | Some(Value::Null) => {
                self.missing(&path, need);
                None
            }
            Some(Value::Object(o)) => Some(o),
            Some(_) => {
                self.wrong_type(&path, need, "an object");
                None
            }
        }
    }

    fn array<'a>(&mut self, obj: &'a Obj, key: &str, path: &str, need: Need) -> &'a [Value] {
        let path = join(path, key);
        match obj.get(key) {
            None | Some(Value::Null) => {
                self.missing(&path, need);
                &[]
            }
            Some(Value::Array(items)) => items,
            Some(_) => {
                self.wrong_type(&path, need, "a list");
                &[]
            }
        }
    }

    fn card(&mut self, card: &Obj) -> Option<Card> {
        let shape = if card.contains_key("supportedInterfaces") || !card.contains_key("url") {
            Shape::V1
        } else {
            Shape::V03
        };
        let name = self.string(card, "name", "", Need::Muon);
        let description = self.string(card, "description", "", Need::Spec);
        let version = self.string(card, "version", "", Need::Spec);
        let provider = self
            .object(card, "provider", "", Need::Optional)
            .and_then(|p| {
                let organization = self.string(p, "organization", "provider", Need::Spec)?;
                let url = self.url(p, "url", "provider", Need::Spec);
                Some(Provider { organization, url })
            });
        let icon_url = self.url(card, "iconUrl", "", Need::Optional);
        let documentation_url = self.url(card, "documentationUrl", "", Need::Optional);
        let interfaces = match shape {
            Shape::V1 => self.interfaces(card),
            Shape::V03 => self.legacy_interfaces(card),
        };
        let path = match shape {
            Shape::V1 => "supportedInterfaces",
            Shape::V03 => "url",
        };
        if interfaces.is_empty() && !self.problems.iter().any(|p| p.fatal && p.path == path) {
            self.fatal(path, "names no endpoint Muon can use");
        }
        let capabilities = self.capabilities(card, shape);
        let schemes = self.schemes(card);
        let requirements = self.requirements(card, &schemes);
        let input_modes = self.strings(card, "defaultInputModes", "", Need::Spec);
        let output_modes = self.strings(card, "defaultOutputModes", "", Need::Spec);
        let skills = self.skills(card);
        let signatures = self.signatures(card);
        Some(Card {
            shape,
            name: name?,
            description: description.unwrap_or_default(),
            version: version.unwrap_or_default(),
            provider,
            icon_url,
            documentation_url,
            interfaces,
            capabilities,
            schemes,
            requirements,
            input_modes,
            output_modes,
            skills,
            signatures,
        })
    }

    fn interfaces(&mut self, card: &Obj) -> Vec<Interface> {
        let list = self.array(card, "supportedInterfaces", "", Need::Muon);
        if list.is_empty() && card.get("supportedInterfaces").is_some_and(Value::is_array) {
            self.fatal("supportedInterfaces", "is empty");
        }
        list.iter()
            .enumerate()
            .filter_map(|(i, entry)| {
                let path = format!("supportedInterfaces[{i}]");
                let Some(entry) = entry.as_object() else {
                    self.warn(&path, "should be an object");
                    return None;
                };
                let url = self.url(entry, "url", &path, Need::Spec)?;
                let binding = self.string(entry, "protocolBinding", &path, Need::Spec)?;
                let version = self
                    .string(entry, "protocolVersion", &path, Need::Spec)
                    .map_or_else(|| "1.0".to_owned(), |v| major_minor(&v));
                let tenant = self.string(entry, "tenant", &path, Need::Optional);
                Some(Interface {
                    url,
                    binding,
                    version,
                    tenant,
                })
            })
            .collect()
    }

    /// 0.3: `url` in `preferredTransport` (JSON-RPC by default), then
    /// `additionalInterfaces`, all in the card's `protocolVersion`.
    fn legacy_interfaces(&mut self, card: &Obj) -> Vec<Interface> {
        let version = self
            .string(card, "protocolVersion", "", Need::Spec)
            .map_or_else(|| "0.3".to_owned(), |v| major_minor(&v));
        let mut interfaces = Vec::new();
        if let Some(url) = self.url(card, "url", "", Need::Muon) {
            let binding = self
                .string(card, "preferredTransport", "", Need::Optional)
                .unwrap_or_else(|| "JSONRPC".to_owned());
            interfaces.push(Interface {
                url,
                binding,
                version: version.clone(),
                tenant: None,
            });
        }
        let extra = self.array(card, "additionalInterfaces", "", Need::Optional);
        for (i, entry) in extra.iter().enumerate() {
            let path = format!("additionalInterfaces[{i}]");
            let Some(entry) = entry.as_object() else {
                self.warn(&path, "should be an object");
                continue;
            };
            let (Some(url), Some(binding)) = (
                self.url(entry, "url", &path, Need::Spec),
                self.string(entry, "transport", &path, Need::Spec),
            ) else {
                continue;
            };
            let duplicate = interfaces
                .iter()
                .any(|i| i.url == url && i.binding.eq_ignore_ascii_case(&binding));
            if !duplicate {
                interfaces.push(Interface {
                    url,
                    binding,
                    version: version.clone(),
                    tenant: None,
                });
            }
        }
        interfaces
    }

    fn capabilities(&mut self, card: &Obj, shape: Shape) -> Capabilities {
        let Some(caps) = self.object(card, "capabilities", "", Need::Spec) else {
            return Capabilities::default();
        };
        let extensions = self
            .array(caps, "extensions", "capabilities", Need::Optional)
            .iter()
            .enumerate()
            .filter_map(|(i, ext)| {
                let path = format!("capabilities.extensions[{i}]");
                let ext = ext.as_object()?;
                Some(Extension {
                    uri: self.string(ext, "uri", &path, Need::Spec)?,
                    required: self.bool(ext, "required", &path),
                })
            })
            .collect();
        // 0.3 put the extended card's flag at the top level, under one of two names.
        let extended_card = match shape {
            Shape::V1 => self.bool(caps, "extendedAgentCard", "capabilities"),
            Shape::V03 => false,
        } || self.bool(card, "supportsAuthenticatedExtendedCard", "")
            || self.bool(card, "supportsExtendedAgentCard", "");
        Capabilities {
            streaming: self.bool(caps, "streaming", "capabilities"),
            push_notifications: self.bool(caps, "pushNotifications", "capabilities"),
            extended_card,
            extensions,
        }
    }

    fn schemes(&mut self, card: &Obj) -> Vec<(String, Scheme)> {
        let Some(schemes) = self.object(card, "securitySchemes", "", Need::Optional) else {
            return Vec::new();
        };
        schemes
            .iter()
            .filter_map(|(name, scheme)| {
                let path = format!("securitySchemes.{name}");
                let Some(scheme) = scheme.as_object() else {
                    self.warn(&path, "should be an object");
                    return None;
                };
                let parsed = self.scheme(scheme, &path);
                parsed.map(|s| (name.clone(), s))
            })
            .collect()
    }

    /// 1.0 wraps a scheme in a member named for its kind; 0.3 follows
    /// OpenAPI, with `type`.
    fn scheme(&mut self, scheme: &Obj, path: &str) -> Option<Scheme> {
        let member = |key: &str| scheme.get(key).and_then(Value::as_object);
        let (kind, body, path) = if let Some(kind) = scheme.get("type").and_then(Value::as_str) {
            (kind.to_owned(), scheme, path.to_owned())
        } else if let Some((key, body)) = [
            "apiKeySecurityScheme",
            "httpAuthSecurityScheme",
            "oauth2SecurityScheme",
            "openIdConnectSecurityScheme",
            "mtlsSecurityScheme",
        ]
        .iter()
        .find_map(|key| member(key).map(|body| (*key, body)))
        {
            let kind = key
                .trim_end_matches("SecurityScheme")
                .replace("httpAuth", "http");
            (kind, body, join(path, key))
        } else {
            self.warn(path, "isn't a security scheme Muon knows");
            return None;
        };
        match kind.as_str() {
            "apiKey" => {
                // 1.0 says `location`; 0.3 (OpenAPI) says `in`.
                let location = body
                    .get("location")
                    .or_else(|| body.get("in"))
                    .and_then(Value::as_str);
                let location = match location.map(str::to_ascii_lowercase).as_deref() {
                    Some("header") => KeyIn::Header,
                    Some("query") => KeyIn::Query,
                    Some("cookie") => KeyIn::Cookie,
                    _ => {
                        self.warn(
                            &join(&path, "location"),
                            "should be header, query or cookie",
                        );
                        return None;
                    }
                };
                let name = self.string(body, "name", &path, Need::Spec)?;
                Some(Scheme::ApiKey { location, name })
            }
            "http" => Some(Scheme::Http {
                scheme: self.string(body, "scheme", &path, Need::Spec)?,
                bearer_format: self.string(body, "bearerFormat", &path, Need::Optional),
            }),
            "oauth2" => {
                let flows = self
                    .object(body, "flows", &path, Need::Spec)
                    .map(|flows| flows.keys().cloned().collect())
                    .unwrap_or_default();
                Some(Scheme::OAuth2 { flows })
            }
            "openIdConnect" => Some(Scheme::OpenIdConnect),
            "mtls" | "mutualTLS" => Some(Scheme::MutualTls),
            other => {
                self.warn(
                    &join(&path, "type"),
                    &format!("\"{other}\" isn't a known scheme"),
                );
                None
            }
        }
    }

    /// 1.0: `securityRequirements: [{ "schemes": { name: { "list": [scopes] } } }]`;
    /// 0.3: `security: [{ name: [scopes] }]`.
    fn requirements(
        &mut self,
        card: &Obj,
        schemes: &[(String, Scheme)],
    ) -> Vec<Vec<(String, Vec<String>)>> {
        let key = if card.contains_key("securityRequirements") {
            "securityRequirements"
        } else {
            "security"
        };
        let list = self.array(card, key, "", Need::Optional);
        let mut requirements = Vec::new();
        for (i, entry) in list.iter().enumerate() {
            let entry_path = format!("{key}[{i}]");
            let names = match entry.get("schemes").and_then(Value::as_object) {
                Some(names) => names,
                None => match entry.as_object() {
                    Some(names) => names,
                    None => {
                        self.warn(&entry_path, "should be an object");
                        continue;
                    }
                },
            };
            let mut all = Vec::new();
            for (name, scopes) in names {
                if schemes.iter().any(|(n, _)| n == name) {
                    let scopes = scopes.get("list").unwrap_or(scopes);
                    let scopes = scopes
                        .as_array()
                        .map(|s| {
                            s.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    all.push((name.clone(), scopes));
                } else {
                    let message = "names a scheme securitySchemes doesn't declare";
                    self.warn(&join(&entry_path, name), message);
                }
            }
            requirements.push(all);
        }
        requirements
    }

    fn skills(&mut self, card: &Obj) -> Vec<Skill> {
        let list = self.array(card, "skills", "", Need::Spec);
        list.iter()
            .enumerate()
            .filter_map(|(i, skill)| {
                let path = format!("skills[{i}]");
                let Some(skill) = skill.as_object() else {
                    self.warn(&path, "should be an object");
                    return None;
                };
                let id = self.string(skill, "id", &path, Need::Spec);
                let name = self.string(skill, "name", &path, Need::Spec);
                let description = self.string(skill, "description", &path, Need::Spec);
                let tags = self.strings(skill, "tags", &path, Need::Spec);
                let examples = self.strings(skill, "examples", &path, Need::Optional);
                let input_modes = self.strings(skill, "inputModes", &path, Need::Optional);
                let output_modes = self.strings(skill, "outputModes", &path, Need::Optional);
                let name = name.or_else(|| id.clone())?;
                Some(Skill {
                    id: id.unwrap_or_else(|| name.clone()),
                    name,
                    description: description.unwrap_or_default(),
                    tags,
                    examples,
                    input_modes,
                    output_modes,
                })
            })
            .collect()
    }

    fn signatures(&mut self, card: &Obj) -> Vec<Value> {
        let list = self.array(card, "signatures", "", Need::Optional);
        list.iter()
            .enumerate()
            .filter(|(i, signature)| {
                let path = format!("signatures[{i}]");
                let complete = signature.as_object().is_some_and(|s| {
                    s.get("protected").is_some_and(Value::is_string)
                        && s.get("signature").is_some_and(Value::is_string)
                });
                if !complete {
                    self.warn(&path, "needs protected and signature strings");
                }
                complete
            })
            .map(|(_, signature)| signature.clone())
            .collect()
    }
}

fn join(path: &str, key: &str) -> String {
    match path.is_empty() {
        true => key.to_owned(),
        false => format!("{path}.{key}"),
    }
}

/// "0.3.0" → "0.3": versions are negotiated as `Major.Minor`.
fn major_minor(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::json;

    pub fn v1_card() -> Value {
        json!({
            "name": "River", "description": "Shopify's internal agent.", "version": "2.1.0",
            "provider": { "organization": "Shopify", "url": "https://shopify.com" },
            "supportedInterfaces": [
                { "url": "https://river.example.com/grpc", "protocolBinding": "GRPC", "protocolVersion": "1.0" },
                { "url": "https://river.example.com/a2a", "protocolBinding": "JSONRPC", "protocolVersion": "1.0", "tenant": "acme" }
            ],
            "capabilities": { "streaming": true, "extendedAgentCard": true,
                "extensions": [{ "uri": "https://ext.example/x", "required": true }] },
            "securitySchemes": { "key": { "apiKeySecurityScheme": { "location": "header", "name": "X-Api-Key" } } },
            "securityRequirements": [{ "schemes": { "key": { "list": [] } } }],
            "defaultInputModes": ["text/plain"], "defaultOutputModes": ["text/markdown"],
            "skills": [{ "id": "review", "name": "Review", "description": "Reviews code.", "tags": ["code"],
                "examples": ["Review this"], "inputModes": ["image/png"] }]
        })
    }

    #[test]
    fn reads_a_1_0_card_and_picks_the_first_json_rpc_interface() {
        let (card, problems) = parse(&v1_card());
        assert!(problems.is_empty(), "{problems:?}");
        let card = card.unwrap();
        assert_eq!(card.shape, Shape::V1);
        assert_eq!(card.provider.as_ref().unwrap().organization, "Shopify");
        let chosen = card.choose().unwrap();
        assert_eq!(chosen.url, "https://river.example.com/a2a");
        assert_eq!(chosen.tenant.as_deref(), Some("acme"));
        assert_eq!(chosen.dialect(), Some(Dialect::V1));
        assert!(card.capabilities.extended_card);
        assert!(card.capabilities.extensions[0].required);
        assert_eq!(
            card.schemes,
            vec![(
                "key".into(),
                Scheme::ApiKey {
                    location: KeyIn::Header,
                    name: "X-Api-Key".into()
                }
            )]
        );
        assert_eq!(card.requirements, vec![vec![("key".into(), vec![])]]);
        assert_eq!(card.accepted_inputs(), vec!["text/plain", "image/png"]);
    }

    #[test]
    fn reads_a_0_3_card() {
        let card = json!({
            "protocolVersion": "0.3.0", "name": "Old", "description": "d", "version": "1",
            "url": "https://old.example.com/rpc", "preferredTransport": "JSONRPC",
            "additionalInterfaces": [{ "url": "https://old.example.com/rest", "transport": "HTTP+JSON" }],
            "capabilities": { "streaming": false }, "supportsAuthenticatedExtendedCard": true,
            "securitySchemes": { "bearer": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT" } },
            "security": [{ "bearer": [] }],
            "defaultInputModes": ["text"], "defaultOutputModes": ["text"], "skills": []
        });
        let (card, problems) = parse(&card);
        assert!(problems.is_empty(), "{problems:?}");
        let card = card.unwrap();
        assert_eq!(card.shape, Shape::V03);
        assert_eq!(card.interfaces.len(), 2);
        let chosen = card.choose().unwrap();
        assert_eq!(chosen.dialect(), Some(Dialect::V03));
        assert_eq!(chosen.url, "https://old.example.com/rpc");
        assert!(card.capabilities.extended_card);
        assert!(!card.capabilities.streaming);
        assert!(matches!(&card.schemes[0].1, Scheme::Http { scheme, .. } if scheme == "bearer"));
    }

    #[test]
    fn names_the_field_of_each_problem() {
        let card = json!({
            "description": 5, "supportedInterfaces": [{ "url": "ftp://x", "protocolBinding": "JSONRPC" }],
            "capabilities": {}, "defaultInputModes": "text", "skills": [{ "id": "a" }]
        });
        let (card, problems) = parse(&card);
        assert!(card.is_none());
        let paths: Vec<(&str, bool)> = problems
            .iter()
            .map(|p| (p.path.as_str(), p.fatal))
            .collect();
        assert_eq!(paths[0], ("name", true));
        assert!(paths.contains(&("supportedInterfaces", true)));
        assert!(paths.contains(&("description", false)));
        assert!(paths.contains(&("supportedInterfaces[0].url", false)));
        assert!(paths.contains(&("defaultInputModes", false)));
        assert!(paths.contains(&("skills[0].tags", false)));
        assert!(paths.contains(&("skills[0].name", false)));
        assert_eq!(parse(&json!([1])).1[0].message, "isn't a JSON object");
    }

    #[test]
    fn explains_transports_and_versions_muon_doesnt_speak() {
        let mut card = v1_card();
        card["supportedInterfaces"] = json!([
            { "url": "https://r/grpc", "protocolBinding": "GRPC", "protocolVersion": "1.0" },
            { "url": "https://r/rest", "protocolBinding": "HTTP+JSON", "protocolVersion": "1.0" }
        ]);
        let card_only_grpc = parse(&card).0.unwrap();
        assert_eq!(
            card_only_grpc.choose().unwrap_err(),
            "River offers only GRPC and HTTP+JSON; Muon speaks A2A over JSON-RPC"
        );
        card["supportedInterfaces"] = json!([{ "url": "https://r/a2a", "protocolBinding": "JSONRPC", "protocolVersion": "2.0" }]);
        let future = parse(&card).0.unwrap();
        assert_eq!(
            future.choose().unwrap_err(),
            "River speaks A2A 2.0 only; Muon speaks 1.0 and 0.3"
        );
    }

    #[test]
    fn matches_media_types_with_wildcards_and_families() {
        let modes = |m: &[&str]| m.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(accepts(&[], "image/png"));
        assert!(accepts(&modes(&["image/*"]), "image/png"));
        assert!(accepts(&modes(&["text"]), "text/markdown; charset=utf-8"));
        assert!(!accepts(&modes(&["text/plain"]), "image/png"));
        assert!(accepts(&modes(&["application/PDF"]), "application/pdf"));
        assert!(can_show("text/markdown") && can_show("image/webp") && !can_show("audio/mpeg"));
    }
}
