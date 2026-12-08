//! Commands an agent describes in its own words: `bash` takes an optional
//! `description`, which the transcript and the activity line show in place
//! of the command. Display only: the model's history keeps its call as sent.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{ScriptedRun, calling, run_thread, say};
use crate::protocol::{AgentEvent, ToolCall};

/// What the thread's requests carried besides messages: its system prompt
/// and `bash`'s input schema, one entry per request.
type Seen = Arc<Mutex<Vec<(String, Value)>>>;

#[tokio::test(flavor = "multi_thread")]
async fn described_commands_show_their_description_and_plain_ones_still_run() {
    let seen: Seen = Arc::default();
    let record = seen.clone();
    let model = Arc::new(ScriptedRun::new(move |request, steps| {
        let bash = request.tools.iter().find(|t| t["name"] == "bash").unwrap();
        let schema = bash["input_schema"].clone();
        record
            .lock()
            .unwrap()
            .push((request.system.clone(), schema));
        match steps {
            0 => calling(
                "b1",
                "bash",
                json!({"command": "echo described", "description": "Say  something\n"}),
            ),
            // A model that skips it, or a call from before it existed.
            1 => calling("b2", "bash", json!({"command": "echo plain"})),
            _ => say("Done."),
        }
    }));
    let (events, _thread) = run_thread(model.clone()).await;

    let started: Vec<ToolCall> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::ToolStarted { call } => Some(call.clone()),
            _ => None,
        })
        .collect();
    let [described, plain] = &started[..] else {
        panic!("{started:#?}")
    };
    assert_eq!(described.description.as_deref(), Some("Say something"));
    assert_eq!(described.title, "Run echo described");
    assert_eq!(described.detail.as_deref(), Some("echo described"));
    assert_eq!(plain.description, None);
    assert_eq!(plain.title, "Run echo plain");
    let finished_ok = events
        .iter()
        .filter(|e| matches!(&e.event, AgentEvent::ToolFinished { result } if result.ok))
        .count();
    assert_eq!(finished_ok, 2);

    // What the agent is doing now reads as its own words.
    let activities: Vec<String> = events
        .iter()
        .filter_map(|e| match &e.event {
            AgentEvent::Status { activity, .. } => activity.clone(),
            _ => None,
        })
        .collect();
    assert!(
        activities.iter().any(|a| a == "Say something"),
        "{activities:?}"
    );
    assert!(
        activities.iter().any(|a| a == "Run echo plain"),
        "{activities:?}"
    );

    // History keeps the call exactly as the model sent it.
    let last = model.requests().pop().unwrap();
    assert!(
        last.contains(r#""description":"Say  something\n""#),
        "{last}"
    );

    // Asked for in the prompt and the schema, and the same on every request
    // of the thread, so its prompt cache holds.
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    let (system, schema) = &seen[0];
    assert!(system.contains("Give every `bash` call a `description`"));
    assert_eq!(schema["properties"]["description"]["type"], "string");
    assert_eq!(schema["required"], json!(["command"]));
    assert!(seen.iter().all(|s| s == &seen[0]));
}

#[test]
fn calls_recorded_before_descriptions_still_load() {
    let old = json!({
        "type": "toolStarted",
        "call": { "id": "c1", "name": "bash", "title": "Run ls", "detail": "ls", "childAgentId": null }
    });
    let event: AgentEvent = serde_json::from_value(old).unwrap();
    let AgentEvent::ToolStarted { call } = event else {
        panic!()
    };
    assert_eq!(call.description, None);
    // And a call without one is written without the field.
    let written = serde_json::to_value(&call).unwrap();
    assert!(written.get("description").is_none());
}
