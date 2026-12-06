//! What a host accepts for company sign-in (sso.md §4.1): the provider, who
//! may sign in, and the rules for what people may open. It's the
//! `multiplayer.sso` setting; the client secret, when there is one, is in
//! `config.json`, never here.

use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::secure_url;
use crate::preferences::{self, Additions, keys};
use crate::protocol::Role;

/// Google's issuer is shared by every Google account, so a host that trusts
/// it must say which domains are the company's.
pub const GOOGLE_ISSUER: &str = "https://accounts.google.com";

/// A project list that means every shared project.
pub const EVERY_PROJECT: &str = "*";

const DEFAULT_SESSION_HOURS: u32 = 168;
const DEFAULT_RECHECK_MINUTES: u32 = 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SsoConfig {
    /// The provider's issuer, exactly as its discovery document says it.
    pub issuer: String,
    /// The app registration's client id; ID tokens name it in `aud`.
    pub client_id: String,
    /// Email domains people must come from; empty for any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<String>,
    /// Groups people must be in, one at least; empty for any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// The ID token claim that lists groups.
    #[serde(default = "default_groups_claim")]
    pub groups_claim: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// How long a device's sign-in lasts before the browser again.
    #[serde(default = "default_session_hours")]
    pub session_hours: u32,
    /// How often the host asks the provider about each signed-in person.
    #[serde(default = "default_recheck_minutes")]
    pub recheck_minutes: u32,
    /// Take a person's picture from their account (the token's `picture`)
    /// when they haven't set one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pictures: bool,
}

/// Who a rule is for, what they may open, and as what.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Shared project ids, or `["*"]` for every one.
    pub projects: Vec<String>,
    pub role: Role,
}

impl Rule {
    /// Whether the rule names `project`.
    pub fn covers(&self, project: &str) -> bool {
        self.projects
            .iter()
            .any(|p| p == EVERY_PROJECT || p == project)
    }

    /// What the rule matches on, for `sso test` and the audit log.
    pub fn describe(&self) -> String {
        match (&self.group, &self.domain, &self.email) {
            (Some(group), _, _) => format!("group {group}"),
            (_, Some(domain), _) => format!("domain {domain}"),
            (_, _, Some(email)) => format!("email {email}"),
            _ => "nobody".into(),
        }
    }
}

fn default_groups_claim() -> String {
    "groups".into()
}

fn default_session_hours() -> u32 {
    DEFAULT_SESSION_HOURS
}

fn default_recheck_minutes() -> u32 {
    DEFAULT_RECHECK_MINUTES
}

impl SsoConfig {
    /// The setting's value as a config: `None` when it's empty (`{}` or
    /// `null`), an error saying what's wrong when it isn't a good one.
    pub fn from_setting(value: &Value) -> Result<Option<Self>> {
        match value {
            Value::Null => return Ok(None),
            Value::Object(map) if map.is_empty() => return Ok(None),
            _ => {}
        }
        let config: Self = serde_json::from_value(value.clone())
            .map_err(|e| anyhow::anyhow!("multiplayer.sso: {e}"))?;
        config.check()?;
        Ok(Some(config))
    }

    /// The setting in a runner's `<data>/settings.json`, for its command
    /// line (`muon-runner sso test`).
    pub fn configured(data: &Path) -> Result<Option<Self>> {
        let text = std::fs::read_to_string(data.join("settings.json")).unwrap_or_default();
        let loaded = preferences::load(&text, &Additions::default());
        let value = loaded.prefs.values().get(keys::MULTIPLAYER_SSO);
        Self::from_setting(value.unwrap_or(&Value::Null))
    }

    pub fn session(&self) -> Duration {
        Duration::from_secs(u64::from(self.session_hours) * 3600)
    }

    pub fn recheck(&self) -> Duration {
        Duration::from_secs(u64::from(self.recheck_minutes) * 60)
    }

    fn check(&self) -> Result<()> {
        secure_url(&self.issuer)?;
        if self.client_id.trim().is_empty() {
            bail!("multiplayer.sso: clientId is empty");
        }
        if self.groups_claim.trim().is_empty() {
            bail!("multiplayer.sso: groupsClaim is empty");
        }
        if !(1..=2160).contains(&self.session_hours) {
            bail!("multiplayer.sso: sessionHours is from 1 to 2160");
        }
        if !(5..=1440).contains(&self.recheck_minutes) {
            bail!("multiplayer.sso: recheckMinutes is from 5 to 1440");
        }
        if self.issuer.trim_end_matches('/') == GOOGLE_ISSUER && self.domains.is_empty() {
            bail!("multiplayer.sso: Google's issuer is every Google account's; list your domains");
        }
        for domain in &self.domains {
            if domain.is_empty() || domain.contains('@') || domain.contains('/') {
                bail!("multiplayer.sso: {domain:?} isn't a domain");
            }
        }
        for (i, rule) in self.rules.iter().enumerate() {
            let matchers = [&rule.group, &rule.domain, &rule.email]
                .iter()
                .filter(|m| m.as_ref().is_some_and(|m| !m.trim().is_empty()))
                .count();
            if matchers != 1 {
                bail!("multiplayer.sso: rules[{i}] needs one of group, domain or email");
            }
            if rule.projects.is_empty() {
                bail!("multiplayer.sso: rules[{i}] names no projects");
            }
            if rule.role == Role::Owner {
                bail!("multiplayer.sso: rules[{i}] can't make anyone the owner");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn okta() -> Value {
        json!({
            "issuer": "https://acme.okta.com",
            "clientId": "0oa8f2kq1xYbZ9w3h5d7",
            "groups": ["eng", "eng-leads"],
            "rules": [
                { "group": "eng", "projects": ["p_shop", "p_docs"], "role": "collaborator" },
                { "group": "eng-leads", "projects": ["*"], "role": "approver" }
            ]
        })
    }

    #[test]
    fn a_config_reads_with_its_defaults() {
        let config = SsoConfig::from_setting(&okta()).unwrap().unwrap();
        assert_eq!(config.groups_claim, "groups");
        assert_eq!(config.session(), Duration::from_secs(168 * 3600));
        assert_eq!(config.recheck(), Duration::from_secs(3600));
        assert!(config.rules[0].covers("p_shop") && !config.rules[0].covers("p_blog"));
        assert!(config.rules[1].covers("p_blog"));
        assert_eq!(config.rules[1].describe(), "group eng-leads");
        assert_eq!(SsoConfig::from_setting(&json!({})).unwrap(), None);
        assert_eq!(SsoConfig::from_setting(&Value::Null).unwrap(), None);
    }

    #[test]
    fn a_bad_config_says_what_is_wrong() {
        let wrong = |change: fn(&mut Value), says: &str| {
            let mut value = okta();
            change(&mut value);
            let error = SsoConfig::from_setting(&value).unwrap_err().to_string();
            assert!(error.contains(says), "{error} doesn't say {says}");
        };
        wrong(|v| v["issuer"] = json!("http://acme.okta.com"), "https://");
        wrong(|v| v["clientId"] = json!(" "), "clientId");
        wrong(|v| v["sessionHours"] = json!(0), "sessionHours");
        wrong(|v| v["recheckMinutes"] = json!(1), "recheckMinutes");
        wrong(|v| v["rules"][0]["role"] = json!("owner"), "owner");
        wrong(|v| v["rules"][0]["projects"] = json!([]), "no projects");
        wrong(|v| v["rules"][0]["domain"] = json!("acme.com"), "one of");
        wrong(
            |v| v["rules"][0] = json!({ "projects": ["*"], "role": "viewer" }),
            "one of",
        );
        wrong(|v| v["secret"] = json!("shh"), "unknown field");
        wrong(
            |v| v["issuer"] = json!("https://accounts.google.com"),
            "list your domains",
        );
        wrong(|v| v["domains"] = json!(["ana@acme.com"]), "isn't a domain");
    }
}
