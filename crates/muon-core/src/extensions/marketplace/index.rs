//! The `index.json` a source serves (docs/marketplace-protocol.md, "The
//! index"), and the checks a client makes before trusting it. Unknown fields
//! are ignored, so later minor revisions of the protocol stay readable; an
//! entry or version that breaks a rule is dropped rather than failing the
//! whole index.

use std::collections::BTreeMap;

use anyhow::{Result, anyhow, bail};
use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::fetch::check_url;
pub use crate::protocol::MarketplaceRating as Rating;
use crate::protocol::SkillContribution;

/// The only `schemaVersion` this client reads.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub schema_version: u32,
    pub name: String,
    pub display_name: String,
    pub generated_at: String,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    pub featured: Vec<String>,
    /// The server API the source offers (1.1); `None` for static sources.
    #[serde(default)]
    pub capabilities: Option<Capabilities>,
    pub extensions: Vec<IndexEntry>,
}

/// Where a source's server API lives (docs/marketplace-protocol.md §6.1).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// The search endpoint, a resource.
    pub search: String,
    /// The extension document: a resource template with `{id}`.
    pub extension: String,
    #[serde(default)]
    pub categories: Option<String>,
    /// Star ratings: a resource template with `{id}` (1.1, §6.8).
    #[serde(default)]
    pub ratings: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub publisher: IndexPublisher,
    pub categories: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    /// `lucide:<name>`, or a resource.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub updated_at: String,
    /// The source's star rating; `None` when it has none or doesn't rate.
    #[serde(default)]
    pub rating: Option<Rating>,
    /// Newest first.
    pub versions: Vec<IndexVersion>,
}

/// The Bayesian prior of a source's star rating summary (§3.2): `PRIOR_WEIGHT`
/// ratings of `PRIOR_MEAN` stars (§6.2, `sort=rating`).
const PRIOR_MEAN: f64 = 3.5;
const PRIOR_WEIGHT: f64 = 5.0;

/// The score `sort=rating` ranks by, so one 5-star rating doesn't beat
/// many 4.6s. Muon has only the rounded average, so its score can
/// differ from a server's in the second decimal. A free function because
/// `Rating` is a wire type of muon-protocol.
pub fn rating_score(rating: &Rating) -> f64 {
    let count = f64::from(rating.count);
    (PRIOR_WEIGHT * PRIOR_MEAN + rating.average * count) / (PRIOR_WEIGHT + count)
}

fn is_valid_rating(rating: &Rating) -> bool {
    rating.count > 0 && (1.0..=5.0).contains(&rating.average)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexPublisher {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexVersion {
    pub version: String,
    pub engines: Engines,
    pub published_at: String,
    pub size: u64,
    pub sha256: String,
    pub download: String,
    pub manifest: String,
    #[serde(default)]
    pub readme: Option<String>,
    #[serde(default)]
    pub changelog: Option<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub contributes: BTreeMap<String, u32>,
    /// Withdrawn by the publisher (§3.6): never chosen for an install.
    #[serde(default)]
    pub yanked: bool,
    /// The skills it adds, as their `SKILL.md`s name and describe them
    /// (1.2). Informational: a list that breaks the rules reads as none.
    #[serde(default, deserialize_with = "listed_skills")]
    pub skills: Vec<SkillContribution>,
}

/// Skills listed per version, at most.
const MAX_LISTED_SKILLS: usize = 100;
/// Characters of a listed skill's description kept.
const MAX_SKILL_DESCRIPTION: usize = 300;

fn listed_skills<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<SkillContribution>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let skills: Vec<SkillContribution> = serde_json::from_value(value).unwrap_or_default();
    Ok(skills
        .into_iter()
        .filter(|s| !s.name.is_empty() && s.name.chars().count() <= 64)
        .take(MAX_LISTED_SKILLS)
        .map(|s| SkillContribution {
            description: s.description.chars().take(MAX_SKILL_DESCRIPTION).collect(),
            name: s.name,
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Engines {
    pub muon: String,
}

impl Index {
    pub fn entry(&self, id: &str) -> Option<&IndexEntry> {
        self.extensions.iter().find(|e| e.id == id)
    }
}

impl IndexEntry {
    pub fn version(&self, version: &str) -> Option<&IndexVersion> {
        self.versions.iter().find(|v| v.version == version)
    }

    /// The newest version `app` can run that isn't yanked.
    pub fn newest_compatible(&self, app: &semver::Version) -> Option<&IndexVersion> {
        self.versions
            .iter()
            .find(|v| !v.yanked && v.is_compatible(app))
    }

    /// The newest version `app` can run, else the newest one not yanked,
    /// else the newest.
    pub fn latest(&self, app: &semver::Version) -> &IndexVersion {
        self.newest_compatible(app)
            .or_else(|| self.versions.iter().find(|v| !v.yanked))
            .unwrap_or(&self.versions[0])
    }

    /// Whether the version `app` would be offered contributes at least one
    /// of `kinds`, the manifest's `contributes` keys (§6.2 `contributes`).
    /// No kinds: every entry. A version without counts matches none.
    pub fn contributes_any(&self, app: &semver::Version, kinds: &[String]) -> bool {
        let offered = &self.latest(app).contributes;
        kinds.is_empty()
            || kinds
                .iter()
                .any(|kind| offered.get(kind).is_some_and(|&n| n > 0))
    }
}

impl IndexVersion {
    pub fn is_compatible(&self, app: &semver::Version) -> bool {
        engines_match(&self.engines.muon, app)
    }
}

/// Parse and check an index. Fails only when the whole document is
/// unusable; bad entries are dropped.
pub fn parse(bytes: &[u8]) -> Result<Index> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| anyhow!("index.json isn't valid JSON: {e}"))?;
    let version = value["schemaVersion"].as_u64().unwrap_or_default();
    if version != u64::from(SCHEMA_VERSION) {
        bail!(
            "index.json speaks muon-marketplace/{version}; this version of Muon reads muon-marketplace/{SCHEMA_VERSION}"
        );
    }
    let mut index: Index = serde_path_to_error::deserialize(value)
        .map_err(|e| anyhow!("index.json: {}: {}", e.path(), e.inner()))?;
    if !is_slug(&index.name) {
        bail!(
            "index.json: name \"{}\" must be lowercase letters, digits and -",
            index.name
        );
    }
    index
        .extensions
        .retain_mut(|entry| match check_entry(entry) {
            Ok(()) => true,
            Err(why) => {
                tracing::warn!("marketplace {}: skipping {}: {why}", index.name, entry.id);
                false
            }
        });
    let mut seen = std::collections::HashSet::new();
    index.extensions.retain(|e| seen.insert(e.id.clone()));
    Ok(index)
}

/// Parse one entry outside an index (a search item or an extension
/// document), with the same rules as the index's entries.
pub fn parse_entry(value: serde_json::Value) -> Result<IndexEntry> {
    let mut entry: IndexEntry = serde_path_to_error::deserialize(value)
        .map_err(|e| anyhow!("{}: {}", e.path(), e.inner()))?;
    check_entry(&mut entry).map_err(|why| anyhow!("{}: {why}", entry.id))?;
    Ok(entry)
}

fn check_entry(entry: &mut IndexEntry) -> Result<(), String> {
    if !is_extension_id(&entry.id) {
        return Err("not a valid extension id".into());
    }
    let publisher = entry.id.split('.').next().unwrap_or_default();
    if entry.publisher.id != publisher {
        return Err(format!("publisher.id must be \"{publisher}\""));
    }
    // A broken rating is only a missing one.
    entry.rating = entry.rating.filter(is_valid_rating);
    entry.versions.retain(|v| match check_version(v) {
        Ok(()) => true,
        Err(why) => {
            tracing::warn!("skipping {} {}: {why}", entry.id, v.version);
            false
        }
    });
    // Sources list newest first; don't rely on it.
    entry
        .versions
        .sort_by_key(|v| std::cmp::Reverse(parse_version(&v.version)));
    entry.versions.dedup_by(|a, b| a.version == b.version);
    if entry.versions.is_empty() {
        return Err("no usable versions".into());
    }
    Ok(())
}

fn check_version(v: &IndexVersion) -> Result<(), String> {
    if parse_version(&v.version).is_none() {
        return Err("not a semver version".into());
    }
    if v.sha256.len() != 64
        || !v
            .sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("sha256 must be 64 lowercase hex digits".into());
    }
    if v.size == 0 || v.size > super::MAX_ARCHIVE_BYTES {
        return Err(format!(
            "size must be 1 to {} bytes",
            super::MAX_ARCHIVE_BYTES
        ));
    }
    Ok(())
}

fn parse_version(text: &str) -> Option<semver::Version> {
    semver::Version::parse(text)
        .ok()
        .filter(|v| v.build.is_empty())
}

/// Whether `app` satisfies an `engines.muon` range. Ranges are npm-style:
/// comparators separated by spaces (or commas), `^`, `~`, `*`, `x`, and
/// alternatives joined by `||`. An unreadable range matches nothing.
pub fn engines_match(range: &str, app: &semver::Version) -> bool {
    crate::extensions::manifest::version_range(range)
        .is_ok_and(|sets| sets.iter().any(|req| req.matches(app)))
}

/// Resolve a resource from the index: a path relative to the source URL, or
/// an absolute URL. The result must pass the fetch rules.
pub fn resolve(base: &Url, resource: &str) -> Result<Url> {
    let mut dir = base.clone();
    if !dir.path().ends_with('/') {
        dir.set_path(&format!("{}/", dir.path()));
    }
    let url = dir
        .join(resource)
        .map_err(|e| anyhow!("\"{resource}\" isn't a valid resource: {e}"))?;
    let relative = !resource.contains("://");
    if relative && (url.origin() != dir.origin() || !url.path().starts_with(dir.path())) {
        bail!("\"{resource}\" leaves the source's folder");
    }
    check_url(&url)?;
    Ok(url)
}

pub fn is_extension_id(id: &str) -> bool {
    let Some((publisher, name)) = id.split_once('.') else {
        return false;
    };
    is_slug(publisher) && publisher.len() <= 39 && is_slug(name) && name.len() <= 64
}

pub fn is_slug(text: &str) -> bool {
    text.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && text.len() <= 64
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// One version of a fixture entry.
    pub fn version(version: &str, engines: &str, permissions: &[&str]) -> serde_json::Value {
        serde_json::json!({
            "version": version, "engines": { "muon": engines }, "publishedAt": "2026-12-01T12:00:00Z",
            "size": 3, "sha256": "a".repeat(64),
            "download": format!("x/{version}.tgz"), "manifest": format!("x/{version}.json"),
            "permissions": permissions, "contributes": { "themes": 1 }
        })
    }

    #[test]
    fn parses_and_drops_broken_entries() {
        let text = serde_json::json!({
            "schemaVersion": 1, "name": "test", "displayName": "Test", "generatedAt": "2026-12-05T00:00:00Z",
            "futureField": { "ignored": true },
            "extensions": [
                { "id": "acme.good", "displayName": "Good", "description": "", "publisher": { "id": "acme", "displayName": "Acme" },
                  "categories": [], "versions": [version("1.0.0", "*", &[]), version("1.2.0", "*", &[]), version("nope", "*", &[])] },
                { "id": "acme.liar", "displayName": "Liar", "description": "", "publisher": { "id": "other", "displayName": "Other" },
                  "categories": [], "versions": [version("1.0.0", "*", &[])] },
                { "id": "Bad Id", "displayName": "Bad", "description": "", "publisher": { "id": "x", "displayName": "X" },
                  "categories": [], "versions": [version("1.0.0", "*", &[])] }
            ]
        });
        let index = parse(text.to_string().as_bytes()).unwrap();
        assert_eq!(index.extensions.len(), 1);
        let versions: Vec<&str> = index.extensions[0]
            .versions
            .iter()
            .map(|v| v.version.as_str())
            .collect();
        assert_eq!(
            versions,
            ["1.2.0", "1.0.0"],
            "sorted newest first, invalid dropped"
        );
    }

    #[test]
    fn versions_list_their_skills_and_a_broken_list_reads_as_none() {
        let entry = |skills: serde_json::Value| {
            let mut v = version("1.0.0", "*", &["skills"]);
            v["skills"] = skills;
            parse_entry(serde_json::json!({
                "id": "acme.pack", "displayName": "Pack", "description": "", "categories": ["skills"],
                "publisher": { "id": "acme", "displayName": "Acme" }, "versions": [v]
            }))
            .unwrap()
        };
        let long = "x".repeat(400);
        let listed = entry(serde_json::json!([
            { "name": "release-notes", "description": "Draft release notes" },
            { "name": "", "description": "No name" },
            { "name": "long", "description": long }
        ]));
        let skills = &listed.versions[0].skills;
        assert_eq!(skills.len(), 2, "a skill without a name is dropped");
        assert_eq!(skills[0].name, "release-notes");
        assert_eq!(skills[0].description, "Draft release notes");
        assert_eq!(skills[1].description.chars().count(), 300);

        for broken in [
            serde_json::json!("release-notes"),
            serde_json::json!([{ "name": 3 }]),
            serde_json::json!({ "release-notes": "x" }),
        ] {
            let entry = entry(broken.clone());
            assert!(entry.versions[0].skills.is_empty(), "{broken}");
            assert_eq!(entry.versions.len(), 1, "the version stays: {broken}");
        }
        let without = parse_entry(serde_json::json!({
            "id": "acme.pack", "displayName": "Pack", "description": "", "categories": [],
            "publisher": { "id": "acme", "displayName": "Acme" }, "versions": [version("1.0.0", "*", &[])]
        }))
        .unwrap();
        assert!(
            without.versions[0].skills.is_empty(),
            "1.1 sources list none"
        );
    }

    #[test]
    fn refuses_other_schema_versions() {
        let error = parse(br#"{ "schemaVersion": 2 }"#).unwrap_err().to_string();
        assert!(error.contains("muon-marketplace/2"), "{error}");
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn engine_ranges_accept_npm_and_cargo_forms() {
        let app = semver::Version::new(0, 3, 1);
        assert!(engines_match(">=0.1.0", &app));
        assert!(engines_match(">=0.2.0 <0.4.0", &app));
        assert!(engines_match(">=0.2.0, <0.4.0", &app));
        assert!(!engines_match(">=0.4.0", &app));
        assert!(engines_match("<0.2.0 || ^0.3.0", &app));
        assert!(engines_match("*", &app));
        assert!(!engines_match("not a range", &app));
    }

    #[test]
    fn resources_resolve_against_the_source_url() {
        let base = Url::parse("http://127.0.0.1:7337/v1").unwrap();
        assert_eq!(
            resolve(&base, "extensions/a.b/1.0.0/a.tgz")
                .unwrap()
                .as_str(),
            "http://127.0.0.1:7337/v1/extensions/a.b/1.0.0/a.tgz"
        );
        assert_eq!(
            resolve(&base, "https://cdn.example.com/a.tgz")
                .unwrap()
                .host_str(),
            Some("cdn.example.com")
        );
        assert!(
            resolve(&base, "http://example.com/a.tgz").is_err(),
            "plain http off loopback"
        );
        assert!(
            resolve(&base, "https://user:pw@example.com/a.tgz").is_err(),
            "credentials"
        );
    }
}
