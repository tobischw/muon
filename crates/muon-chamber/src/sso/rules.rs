//! Who may sign in, what they may open without asking, and what changes
//! when the host checks them again (sso.md §5). Pure: the host's book and
//! the provider are elsewhere.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::config::SsoConfig;
use super::verify::Identity;
use crate::protocol::{ProjectId, Role};

/// What the rules read about a person, as the provider last said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    /// The company domain, lower case: `hd`, or a verified email's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// A verified email, lower case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

impl From<&Identity> for Person {
    fn from(identity: &Identity) -> Self {
        Self {
            domain: identity.domain(),
            email: identity.verified_email(),
            groups: identity.groups.clone(),
        }
    }
}

/// Why someone may not sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("their domain isn't one of the host's")]
    Domain,
    #[error("they're in none of the host's groups")]
    Group,
}

/// Whether `person` may sign in at all: from one of the host's domains, and
/// in one of its groups, when it lists any.
pub fn admits(config: &SsoConfig, person: &Person) -> Result<(), Refusal> {
    if !config.domains.is_empty() {
        let theirs = person.domain.as_deref().unwrap_or_default();
        if !config
            .domains
            .iter()
            .any(|d| d.eq_ignore_ascii_case(theirs))
        {
            return Err(Refusal::Domain);
        }
    }
    if !config.groups.is_empty() && !config.groups.iter().any(|g| person.groups.contains(g)) {
        return Err(Refusal::Group);
    }
    Ok(())
}

/// What a rule gives in one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entitlement {
    pub role: Role,
    /// The rule that gives it, by its place in `rules`.
    pub rule: usize,
}

/// The projects among `shared` that `person` may open without asking, each
/// with the highest role any of their rules gives there.
pub fn entitlements(
    config: &SsoConfig,
    person: &Person,
    shared: &[ProjectId],
) -> BTreeMap<ProjectId, Entitlement> {
    let mut out: BTreeMap<ProjectId, Entitlement> = BTreeMap::new();
    for (rule_at, rule) in config.rules.iter().enumerate() {
        if !matches(rule, person) {
            continue;
        }
        for project in shared.iter().filter(|p| rule.covers(p)) {
            let better = out.get(project).is_none_or(|e| rule.role > e.role);
            if better {
                out.insert(
                    project.clone(),
                    Entitlement {
                        role: rule.role,
                        rule: rule_at,
                    },
                );
            }
        }
    }
    out
}

fn matches(rule: &super::config::Rule, person: &Person) -> bool {
    let same =
        |a: &str, b: &Option<String>| b.as_deref().is_some_and(|b| a.eq_ignore_ascii_case(b));
    match (&rule.group, &rule.domain, &rule.email) {
        (Some(group), _, _) => person.groups.contains(group),
        (_, Some(domain), _) => same(domain, &person.domain),
        (_, _, Some(email)) => same(email, &person.email),
        _ => false,
    }
}

/// One change a check makes to someone's projects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A rule let them in and no longer covers the project.
    Leave(ProjectId),
    /// A rule let them in and now gives another role.
    SetRole(ProjectId, Role),
}

/// What a check does to the projects someone joined by a rule.
///
/// `joined` holds those projects with the role the rule gave; `current`
/// their roles now; `entitled` what the rules give them now. A project
/// whose role an admin changed since is the admin's from then on: it's left
/// alone and dropped from `joined`. Answers the changes and the new
/// `joined`.
pub fn reconcile(
    joined: &BTreeMap<ProjectId, Role>,
    current: &BTreeMap<ProjectId, Role>,
    entitled: &BTreeMap<ProjectId, Role>,
) -> (Vec<Change>, BTreeMap<ProjectId, Role>) {
    let mut changes = Vec::new();
    let mut still = BTreeMap::new();
    for (project, given) in joined {
        match (current.get(project), entitled.get(project)) {
            // They left, or were removed: nothing to do.
            (None, _) => {}
            // An admin changed it by hand.
            (Some(now), _) if now != given => {}
            (Some(_), None) => changes.push(Change::Leave(project.clone())),
            (Some(now), Some(role)) if role != now => {
                changes.push(Change::SetRole(project.clone(), *role));
                still.insert(project.clone(), *role);
            }
            (Some(now), Some(_)) => {
                still.insert(project.clone(), *now);
            }
        }
    }
    (changes, still)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config() -> SsoConfig {
        SsoConfig::from_setting(&json!({
            "issuer": "https://acme.okta.com",
            "clientId": "muon",
            "domains": ["acme.com"],
            "groups": ["eng", "eng-leads", "design"],
            "rules": [
                { "group": "eng", "projects": ["p_shop", "p_docs"], "role": "collaborator" },
                { "group": "eng-leads", "projects": ["*"], "role": "approver" },
                { "group": "design", "projects": ["p_shop"], "role": "commenter" },
                { "email": "Cy@acme.com", "projects": ["p_infra"], "role": "viewer" }
            ]
        }))
        .unwrap()
        .unwrap()
    }

    fn person(domain: &str, groups: &[&str]) -> Person {
        Person {
            domain: Some(domain.into()),
            email: None,
            groups: groups.iter().map(|g| (*g).to_owned()).collect(),
        }
    }

    fn shared() -> Vec<ProjectId> {
        ["p_shop", "p_docs", "p_infra"].map(String::from).to_vec()
    }

    #[test]
    fn only_the_hosts_domains_and_groups_sign_in() {
        let config = config();
        assert_eq!(admits(&config, &person("acme.com", &["eng"])), Ok(()));
        assert_eq!(admits(&config, &person("ACME.com", &["design"])), Ok(()));
        assert_eq!(
            admits(&config, &person("evil.com", &["eng"])),
            Err(Refusal::Domain)
        );
        assert_eq!(
            admits(&config, &person("acme.com", &["sales"])),
            Err(Refusal::Group)
        );
        let nobody = Person::default();
        assert_eq!(admits(&config, &nobody), Err(Refusal::Domain));
    }

    #[test]
    fn groups_map_to_the_highest_role_each_rule_gives() {
        let config = config();
        let ana = entitlements(&config, &person("acme.com", &["eng", "design"]), &shared());
        let roles: Vec<(&str, Role)> = ana.iter().map(|(p, e)| (p.as_str(), e.role)).collect();
        assert_eq!(
            roles,
            [
                ("p_docs", Role::Collaborator),
                ("p_shop", Role::Collaborator)
            ]
        );
        let lead = entitlements(
            &config,
            &person("acme.com", &["eng", "eng-leads"]),
            &shared(),
        );
        assert!(
            lead.values()
                .all(|e| e.role == Role::Approver && e.rule == 1)
        );
        assert_eq!(lead.len(), 3);
        // A rule only reaches projects that are shared.
        let only_shop = entitlements(&config, &person("acme.com", &["eng"]), &["p_shop".into()]);
        assert_eq!(only_shop.keys().collect::<Vec<_>>(), ["p_shop"]);
        // Emails match without case, and only verified ones are ever here.
        let cy = Person {
            email: Some("cy@acme.com".into()),
            ..person("acme.com", &[])
        };
        let cy = entitlements(&config, &cy, &shared());
        assert_eq!(cy["p_infra"].role, Role::Viewer);
        assert!(entitlements(&config, &person("acme.com", &["sales"]), &shared()).is_empty());
    }

    #[test]
    fn a_check_takes_back_what_rules_gave_and_leaves_what_admins_did() {
        let map = |pairs: &[(&str, Role)]| -> BTreeMap<ProjectId, Role> {
            pairs.iter().map(|(p, r)| ((*p).to_owned(), *r)).collect()
        };
        use Role::*;
        let joined = map(&[
            ("p_shop", Collaborator),
            ("p_docs", Collaborator),
            ("p_infra", Viewer),
            ("p_gone", Viewer),
        ]);
        let current = map(&[
            ("p_shop", Collaborator),
            ("p_docs", Collaborator),
            ("p_infra", Approver),
        ]);
        let entitled = map(&[("p_shop", Approver)]);
        let (changes, still) = reconcile(&joined, &current, &entitled);
        assert_eq!(
            changes,
            [
                Change::Leave("p_docs".into()),
                Change::SetRole("p_shop".into(), Approver)
            ]
        );
        // p_infra's role was raised by an admin; p_gone they left.
        assert_eq!(still, map(&[("p_shop", Approver)]));
        // Nothing changed: nothing to do.
        let (changes, still) = reconcile(&still, &map(&[("p_shop", Approver)]), &entitled);
        assert!(changes.is_empty());
        assert_eq!(still, map(&[("p_shop", Approver)]));
    }
}
