//! Whether the thread's agent may ask an external agent on its own
//! (docs/external-agents.md §9). Like files, this is a trust decision of its
//! own: the thread's permission mode never applies, only the agent's declared
//! default and the user's choice for the project, which wins.

use serde::{Deserialize, Serialize};

use super::ProjectRules;
use crate::protocol::{AgentContact, AgentContactPolicy};

/// The user's choice for one external agent in a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentContactRule {
    /// The participant id, e.g. `acme.river/river`.
    pub agent: String,
    pub contact: AgentContact,
}

/// `agent`'s `agentInitiated` setting in a project.
pub fn contact_policy(
    declared: AgentContact,
    rules: &ProjectRules,
    agent: &str,
) -> AgentContactPolicy {
    let user = rules
        .agent_initiated
        .iter()
        .find(|r| r.agent == agent)
        .map(|r| r.contact);
    AgentContactPolicy {
        contact: user.unwrap_or(declared),
        declared,
        user,
    }
}

/// Set (or with `None`, forget) the user's choice for `agent`. False when nothing changed.
pub fn set_contact_rule(
    rules: &mut ProjectRules,
    agent: &str,
    contact: Option<AgentContact>,
) -> bool {
    let before = rules.agent_initiated.clone();
    rules.agent_initiated.retain(|r| r.agent != agent);
    if let Some(contact) = contact {
        rules.agent_initiated.push(AgentContactRule {
            agent: agent.to_owned(),
            contact,
        });
    }
    rules.agent_initiated != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_choice_wins_and_can_be_forgotten() {
        let mut rules = ProjectRules::default();
        let policy = contact_policy(AgentContact::Allow, &rules, "river");
        assert_eq!(policy.contact, AgentContact::Allow);
        assert_eq!(policy.user, None);

        assert!(set_contact_rule(
            &mut rules,
            "river",
            Some(AgentContact::Never)
        ));
        assert!(!set_contact_rule(
            &mut rules,
            "river",
            Some(AgentContact::Never)
        ));
        let policy = contact_policy(AgentContact::Allow, &rules, "river");
        assert_eq!(policy.contact, AgentContact::Never);
        assert_eq!(policy.declared, AgentContact::Allow);
        // Other agents keep their own.
        assert_eq!(
            contact_policy(AgentContact::Ask, &rules, "mika").contact,
            AgentContact::Ask
        );

        assert!(set_contact_rule(&mut rules, "river", None));
        assert!(rules.agent_initiated.is_empty());
    }
}
