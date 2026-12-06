//! Who did what (protocol §8.1, §8.4): events a person caused carry their
//! member id in `Envelope.by`, even when an agent records them later, and
//! messages and questions name the people they mention or address.

use serde_json::{Value, json};

use crate::chamber::Roster;
use crate::engine::emitter::ACTOR;
use crate::protocol::MemberId;

/// Run `emit` with `by` as the actor, so the events it publishes carry it.
pub(crate) fn as_author<R>(by: Option<&MemberId>, emit: impl FnOnce() -> R) -> R {
    match by {
        Some(by) => ACTOR.sync_scope(by.clone(), emit),
        None => emit(),
    }
}

/// The members `text` mentions with `@label`, in roster order.
pub(crate) fn mentions(text: &str, roster: &Roster) -> Vec<MemberId> {
    let text = text.to_lowercase();
    roster
        .members
        .iter()
        .filter(|member| {
            let tag = format!("@{}", member.label.to_lowercase());
            text.match_indices(&tag).any(|(at, _)| {
                text[at + tag.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric())
            })
        })
        .map(|member| member.id.clone())
        .collect()
}

/// `ask_user`'s definition, with `to` for addressing people by member id.
/// Offered only when a project has more than one member, so prompts don't
/// change for people who never share. The ids aren't listed, so the tools
/// stay the same as people come and go; the roster notes name them.
pub(crate) fn with_addressees(mut definition: Value) -> Value {
    definition["input_schema"]["properties"]["to"] = json!({
        "type": "array",
        "items": { "type": "string" },
        "description": "Member ids of the people these questions are for, when they're for \
                        particular people (such as people whose instructions conflict). Leave \
                        it out to ask anyone who may answer."
    });
    definition
}

/// The member ids of `input`'s `to` that are in `roster`.
pub(crate) fn addressees(input: &Value, roster: &Roster) -> Vec<MemberId> {
    input["to"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|id| roster.members.iter().any(|m| m.id == *id))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{MemberInfo, Role};

    fn roster() -> Roster {
        let member = |id: &str, label: &str| MemberInfo {
            id: id.into(),
            label: label.into(),
            name: label.into(),
            color: 0,
            role: Role::Collaborator,
            avatar: None,
        };
        Roster {
            owner: "m_tobi".into(),
            members: vec![member("m_tobi", "Tobi"), member("m_ana", "Ana")],
        }
    }

    #[test]
    fn mentions_match_whole_labels_in_any_case() {
        let roster = roster();
        assert_eq!(mentions("@ana can you look?", &roster), ["m_ana"]);
        assert_eq!(
            mentions("ask @Tobi and @ANA.", &roster),
            ["m_tobi", "m_ana"]
        );
        assert!(mentions("@anabel and ana@example.com", &roster).is_empty());
    }

    #[test]
    fn questions_are_addressed_only_to_members() {
        let roster = roster();
        let input = json!({ "to": ["m_ana", "m_stranger"] });
        assert_eq!(addressees(&input, &roster), ["m_ana"]);
        let definition = with_addressees(json!({ "input_schema": { "properties": {} } }));
        assert_eq!(
            definition["input_schema"]["properties"]["to"]["type"],
            "array"
        );
    }
}
