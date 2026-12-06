//! `muon-runner sso test`: what a host's company sign-in will do, checked
//! against the provider before anyone signs in (sso.md §4.1). One line per
//! check, each marked fine, worth a look, or broken.

use super::config::{EVERY_PROJECT, GOOGLE_ISSUER, SsoConfig};
use super::provider::Provider;
use crate::protocol::ProjectId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Fine,
    Look,
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub mark: Mark,
    pub text: String,
}

fn line(mark: Mark, text: impl Into<String>) -> Line {
    Line {
        mark,
        text: text.into(),
    }
}

/// A shared project, as rules name it and people know it.
#[derive(Debug, Clone)]
pub struct Shared {
    pub id: ProjectId,
    pub name: String,
}

/// Check `config` with its provider: the discovery document, the flow, the
/// keys and refresh tokens, then who it lets in and what its rules open
/// among `shared`. `has_secret` says whether a client secret is set.
pub async fn check(config: &SsoConfig, shared: &[Shared], has_secret: bool) -> Vec<Line> {
    let mut out = Vec::new();
    let provider = Provider::new(&config.issuer);
    let discovery = match provider.discovery().await {
        Ok(discovery) => discovery,
        Err(e) => {
            out.push(line(
                Mark::Broken,
                format!("Couldn't use {}: {e:#}", config.issuer),
            ));
            return out;
        }
    };
    out.push(line(
        Mark::Fine,
        format!("{} answers as itself", config.issuer),
    ));
    out.push(match discovery.does_pkce() {
        true => line(
            Mark::Fine,
            "It does the authorization code flow with S256 PKCE",
        ),
        false => line(
            Mark::Broken,
            "It doesn't list the authorization code flow with S256 PKCE",
        ),
    });
    let algorithms = &discovery.id_token_signing_alg_values_supported;
    if !algorithms.is_empty() && !algorithms.iter().any(|a| a == "RS256" || a == "ES256") {
        out.push(line(
            Mark::Broken,
            format!(
                "It signs ID tokens with {}; Muon takes RS256 and ES256",
                algorithms.join(", ")
            ),
        ));
    }
    out.push(match provider.usable_keys().await {
        Ok(0) => line(Mark::Broken, "It publishes no RS256 or ES256 signing key"),
        Ok(n) => line(
            Mark::Fine,
            format!("It publishes {n} signing key{}", plural(n)),
        ),
        Err(e) => line(Mark::Broken, format!("Couldn't read its keys: {e:#}")),
    });
    out.push(match discovery.offers_refresh() {
        true => line(
            Mark::Fine,
            format!(
                "It offers refresh tokens: people are checked every {} minutes",
                config.recheck_minutes
            ),
        ),
        false => line(
            Mark::Look,
            format!(
                "It doesn't say it offers refresh tokens: people are checked only when they sign in, every {} hours; keep sessionHours short",
                config.session_hours
            ),
        ),
    });
    let google = config.issuer.trim_end_matches('/') == GOOGLE_ISSUER;
    out.push(match (has_secret, google) {
        (true, _) => line(Mark::Fine, "A client secret is set"),
        (false, true) => line(
            Mark::Look,
            "No client secret: Google's desktop clients need theirs (muon-runner sso set-secret)",
        ),
        (false, false) => line(Mark::Fine, "No client secret: a public client with PKCE"),
    });
    out.extend(who(config));
    out.extend(rules(config, shared));
    out.push(line(
        Mark::Fine,
        "Register http://127.0.0.1/callback (any port) as the redirect URI",
    ));
    out
}

/// Who may sign in.
fn who(config: &SsoConfig) -> Vec<Line> {
    let mut out = Vec::new();
    match (config.domains.is_empty(), config.groups.is_empty()) {
        (true, true) => out.push(line(
            Mark::Look,
            "Anyone the provider vouches for may sign in; set domains or groups to narrow it",
        )),
        _ => {
            if !config.domains.is_empty() {
                out.push(line(
                    Mark::Fine,
                    format!("People from {} may sign in", config.domains.join(", ")),
                ));
            }
            if !config.groups.is_empty() {
                out.push(line(
                    Mark::Fine,
                    format!(
                        "People in {} may sign in (claim {})",
                        config.groups.join(", "),
                        config.groups_claim
                    ),
                ));
            }
        }
    }
    out
}

/// What each rule opens, and the projects rules name that aren't shared.
fn rules(config: &SsoConfig, shared: &[Shared]) -> Vec<Line> {
    if config.rules.is_empty() {
        return vec![line(
            Mark::Fine,
            "No rules: people ask to join each project",
        )];
    }
    let name = |id: &str| shared.iter().find(|p| p.id == id).map(|p| p.name.clone());
    let mut out = Vec::new();
    for (i, rule) in config.rules.iter().enumerate() {
        let opens = match rule.projects.iter().any(|p| p == EVERY_PROJECT) {
            true => "every shared project".to_owned(),
            false => {
                let names: Vec<String> = rule.projects.iter().filter_map(|p| name(p)).collect();
                match names.is_empty() {
                    true => "nothing shared".to_owned(),
                    false => names.join(", "),
                }
            }
        };
        out.push(line(
            Mark::Fine,
            format!(
                "{} opens {opens} as {}",
                rule.describe(),
                serde_json::to_value(rule.role)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default()
            ),
        ));
        for project in &rule.projects {
            if project != EVERY_PROJECT && name(project).is_none() {
                out.push(line(
                    Mark::Look,
                    format!("rules[{i}] names {project}, which isn't shared"),
                ));
            }
        }
    }
    out
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::chamber::sso::fake_issuer::FakeIssuer;

    #[tokio::test]
    async fn a_good_config_checks_out_line_by_line() {
        let issuer = FakeIssuer::start("muon").await;
        let config = SsoConfig::from_setting(&json!({
            "issuer": issuer.issuer, "clientId": "muon", "domains": ["acme.com"],
            "rules": [
                { "group": "eng", "projects": ["p_shop", "p_gone"], "role": "collaborator" },
                { "group": "eng-leads", "projects": ["*"], "role": "approver" }
            ]
        }))
        .unwrap()
        .unwrap();
        let shared = [Shared {
            id: "p_shop".into(),
            name: "shop-app".into(),
        }];
        let lines = check(&config, &shared, false).await;
        let text: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert!(lines.iter().all(|l| l.mark != Mark::Broken), "{text:#?}");
        assert!(text.contains(&"It publishes 1 signing key"), "{text:#?}");
        assert!(text.contains(&"People from acme.com may sign in"));
        assert!(text.contains(&"group eng opens shop-app as collaborator"));
        assert!(text.contains(&"group eng-leads opens every shared project as approver"));
        let gone = lines.iter().find(|l| l.text.contains("p_gone")).unwrap();
        assert_eq!(gone.mark, Mark::Look);
    }

    #[tokio::test]
    async fn an_issuer_that_isnt_one_says_so_and_stops() {
        let issuer = FakeIssuer::start("muon").await;
        let config = SsoConfig::from_setting(&json!({
            "issuer": format!("{}/other", issuer.issuer), "clientId": "muon"
        }))
        .unwrap()
        .unwrap();
        let lines = check(&config, &[], false).await;
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].mark, Mark::Broken);
        // With nobody narrowed down, it says who'd get in.
        assert_eq!(who(&config)[0].mark, Mark::Look);
    }
}
