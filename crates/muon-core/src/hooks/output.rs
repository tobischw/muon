//! What a command hook printed, read as a [`HookOutput`]. Muon's flat shape
//! and Claude Code's are both accepted, so Claude Code hook scripts work
//! unchanged:
//!
//! - top level: `decision` (`approve`/`block`, or Muon's `allow`/`deny`/`ask`),
//!   `reason`, `continue: false` with `stopReason`;
//! - `hookSpecificOutput`: `permissionDecision` and `permissionDecisionReason`,
//!   `additionalContext`, `updatedInput`, and for `PermissionRequest`
//!   `decision: { behavior, message, updatedInput }`.

use serde_json::{Map, Value};

use crate::protocol::{HookDecision, HookEvent, HookOutput};

/// Read a hook's stdout. Empty means proceed. Plain text that isn't JSON is
/// context for the agent on `SessionStart` and `UserPromptSubmit` (as in
/// Claude Code) and ignored otherwise.
pub fn parse(event: HookEvent, stdout: &str) -> Result<HookOutput, String> {
    let text = stdout.trim();
    if text.is_empty() {
        return Ok(HookOutput::default());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(fields)) => Ok(from_fields(event, &fields)),
        Ok(_) | Err(_) if takes_plain_context(event) => Ok(HookOutput {
            additional_context: Some(text.to_owned()),
            ..HookOutput::default()
        }),
        Ok(_) => Err("printed JSON that isn't an object".into()),
        Err(_) => Ok(HookOutput::default()),
    }
}

fn takes_plain_context(event: HookEvent) -> bool {
    matches!(event, HookEvent::SessionStart | HookEvent::UserPromptSubmit)
}

fn from_fields(event: HookEvent, top: &Map<String, Value>) -> HookOutput {
    let specific = top.get("hookSpecificOutput").and_then(Value::as_object);
    let field = |name: &str| {
        specific
            .and_then(|s| s.get(name))
            .or_else(|| top.get(name))
            .filter(|v| !v.is_null())
    };
    let text = |name: &str| field(name).and_then(Value::as_str).map(str::to_owned);

    let mut output = HookOutput {
        decision: top
            .get("decision")
            .and_then(Value::as_str)
            .and_then(decision),
        reason: text("reason"),
        additional_context: text("additionalContext"),
        updated_input: field("updatedInput").cloned(),
        updated_prompt: text("updatedPrompt"),
    };
    if let Some(specific) = specific {
        if let Some(d) = specific
            .get("permissionDecision")
            .and_then(Value::as_str)
            .and_then(decision)
        {
            output.decision = Some(d);
            output.reason = text("permissionDecisionReason").or(output.reason);
        }
        // PermissionRequest answers with `decision: { behavior, message, updatedInput }`.
        if let Some(answer) = specific.get("decision").and_then(Value::as_object) {
            output.decision = answer
                .get("behavior")
                .and_then(Value::as_str)
                .and_then(decision);
            if let Some(message) = answer.get("message").and_then(Value::as_str) {
                output.reason = Some(message.to_owned());
            }
            if let Some(input) = answer.get("updatedInput").filter(|v| !v.is_null()) {
                output.updated_input = Some(input.clone());
            }
        }
    }
    // `continue: false` stops the agent: for a stop hook that means "let it
    // stop"; everywhere else it blocks.
    if top.get("continue") == Some(&Value::Bool(false)) {
        let why = text("stopReason");
        if matches!(event, HookEvent::Stop | HookEvent::SubagentStop) {
            output.decision = None;
        } else {
            output.decision = Some(HookDecision::Block);
            output.reason = why.or(output.reason);
        }
    }
    output
}

fn decision(word: &str) -> Option<HookDecision> {
    match word {
        "allow" | "approve" => Some(HookDecision::Allow),
        "deny" => Some(HookDecision::Deny),
        "ask" => Some(HookDecision::Ask),
        "block" => Some(HookDecision::Block),
        _ => None,
    }
}

/// The decision as it counts for `event`: `block` and `deny` mean the same
/// thing, spelled as the event spells it, and decisions an event can't
/// take are dropped.
pub fn for_event(event: HookEvent, decision: Option<HookDecision>) -> Option<HookDecision> {
    use HookDecision::{Allow, Block, Deny};
    match (event, decision?) {
        (HookEvent::PreToolUse, Block) => Some(Deny),
        (HookEvent::PreToolUse, d) => Some(d),
        (HookEvent::PermissionRequest, Block) => Some(Deny),
        (HookEvent::PermissionRequest, d @ (Allow | Deny)) => Some(d),
        (
            HookEvent::UserPromptSubmit
            | HookEvent::PostToolUse
            | HookEvent::Stop
            | HookEvent::SubagentStop,
            Block | Deny,
        ) => Some(Block),
        _ => None,
    }
}
