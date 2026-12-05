//! The thread's agent asks an external agent itself with `ask_external_agent`
//! (docs/external-agents.md §9): the card and its answers, `allow` and
//! `never`, the per-turn cap, Stop, files, and agents that are turned off.

use super::*;
use crate::engine::e2e::tool_use;
use crate::protocol::{AgentContact, Initiator, PermissionDecision};

const TOOL: &str = "ask_external_agent";

/// A thread agent that asks when told to: a message `call: [inputs]` makes it
/// call the tool once per input, in one step; a step after tool results
/// says "Done.". Records the tools offered and the tool results it got.
#[derive(Default)]
struct Asker {
    offered: Mutex<Vec<Vec<String>>>,
    results: Mutex<Vec<(String, bool)>>,
}

impl Asker {
    fn offered_last(&self) -> Vec<String> {
        self.offered
            .lock()
            .unwrap()
            .last()
            .cloned()
            .unwrap_or_default()
    }

    fn results(&self) -> Vec<(String, bool)> {
        self.results.lock().unwrap().clone()
    }

    async fn wait_for_results(&self, n: usize) -> Vec<(String, bool)> {
        for _ in 0..1000 {
            if self.results().len() >= n {
                return self.results();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!(
            "timed out waiting for {n} tool results: {:?}",
            self.results()
        );
    }
}

#[async_trait]
impl Provider for Asker {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let names = request
            .tools
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect();
        self.offered.lock().unwrap().push(names);
        let last = request.messages.last().cloned().unwrap_or_default();
        let blocks = last["content"].as_array().cloned().unwrap_or_default();
        let results: Vec<(String, bool)> = blocks
            .iter()
            .filter(|b| b["type"] == "tool_result")
            .map(|b| {
                (
                    b["content"].as_str().unwrap_or_default().to_owned(),
                    b["is_error"].as_bool().unwrap_or(false),
                )
            })
            .collect();
        if !results.is_empty() {
            self.results.lock().unwrap().extend(results);
            return Ok(reply(
                vec![json!({ "type": "text", "text": "Done." })],
                StopReason::EndTurn,
            ));
        }
        let text = match last["content"].as_str() {
            Some(text) => text.to_owned(),
            None => blocks
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        };
        let Some(calls) = text.strip_prefix("call: ") else {
            return Ok(reply(
                vec![json!({ "type": "text", "text": "Main reply" })],
                StopReason::EndTurn,
            ));
        };
        let inputs: Vec<Value> = serde_json::from_str(calls).unwrap();
        let content = inputs
            .into_iter()
            .enumerate()
            .map(|(i, input)| tool_use(&format!("ask{i}"), TOOL, input))
            .collect();
        Ok(reply(content, StopReason::ToolUse))
    }
}

struct Setup {
    engine: Engine,
    sink: Arc<Sink>,
    model: Arc<Asker>,
    received: Received,
    thread: String,
    project: String,
    dirs: Vec<tempfile::TempDir>,
}

async fn asking_setup(hang: bool) -> Setup {
    let (engine, sink, _main, received, thread, dirs) = setup(hang).await;
    let model = Arc::new(Asker::default());
    use_model(&engine, model.clone());
    let project = engine.projects()[0].id.clone();
    Setup {
        engine,
        sink,
        model,
        received,
        thread,
        project,
        dirs,
    }
}

impl Setup {
    fn ask(&self, inputs: Value) {
        let text = format!("call: {inputs}");
        self.engine
            .send_message(&self.thread, NewMessage::new(&text, MessageMode::Steer))
            .unwrap();
    }

    fn set_contact(&self, contact: AgentContact) {
        self.engine
            .set_external_agent_contact(&self.project, RIVER, Some(contact))
            .unwrap();
    }

    fn cards(&self) -> Vec<crate::protocol::PermissionRequest> {
        self.sink
            .events()
            .into_iter()
            .filter_map(|e| match e.event {
                AgentEvent::PermissionRequested { request } if request.external_ask.is_some() => {
                    Some(request)
                }
                _ => None,
            })
            .collect()
    }

    async fn card(&self, n: usize) -> crate::protocol::PermissionRequest {
        self.sink
            .wait_for("an ask card", n + 1, |e| {
                matches!(e, AgentEvent::PermissionRequested { request } if request.external_ask.is_some())
            })
            .await;
        self.cards().remove(n)
    }

    fn streamed(&self) -> Vec<Value> {
        self.received
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r["method"] == "SendStreamingMessage")
            .cloned()
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ask_shows_a_card_and_allow_sends_continuing_the_conversation() {
    let s = asking_setup(false).await;
    // The thread is on Auto-allow (setup): that doesn't approve this.
    s.ask(json!([{ "agent": "River", "message": "Is the cart retry idempotent?" }]));
    let card = s.card(0).await;
    assert!(s.model.offered_last().contains(&TOOL.to_owned()));
    let ask = card.external_ask.clone().unwrap();
    assert_eq!(card.tool, TOOL);
    assert_eq!(card.title, "The agent wants to ask River");
    assert_eq!(
        (ask.participant_id.as_str(), ask.message.as_str()),
        (RIVER, "Is the cart retry idempotent?")
    );
    assert!(ask.shares_thread && ask.joins);
    assert!(
        s.received.lock().unwrap().is_empty(),
        "nothing sent before Allow"
    );

    s.engine
        .resolve_permission(&card.id, PermissionDecision::AllowOnce)
        .unwrap();
    let results = s.model.wait_for_results(1).await;
    let (result, error) = &results[0];
    assert!(!error);
    assert!(result.starts_with("River replied:\n\n[Muon] "), "{result}");
    assert_eq!(super::fenced_reply(result), "Use a fake clock (1).");
    let events = s.sink.events();
    assert!(events.iter().any(|e| matches!(&e.event,
        AgentEvent::ParticipantJoined { participant } if participant.id == RIVER)));
    let started = events
        .iter()
        .find_map(|e| match &e.event {
            AgentEvent::ExternalReplyStarted {
                initiated_by,
                question,
                ..
            } => Some((*initiated_by, question.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(started.0, Some(Initiator::Agent));
    let question = started.1.unwrap();
    assert_eq!(question.text, "Is the cart retry idempotent?");
    assert_eq!(question.agent_id, s.thread);
    assert!(events.iter().any(|e| matches!(
        &e.event,
        AgentEvent::ExternalMessage {
            initiated_by: Some(Initiator::Agent),
            status: ExternalReplyStatus::Done,
            ..
        }
    )));
    let first = &s.streamed()[0]["params"]["message"];
    assert_eq!(first["parts"][0]["metadata"]["muon"]["part"], "context");
    assert_eq!(first["parts"][1]["text"], "Is the cart retry idempotent?");

    // Only this message, and "Always allow": the same conversation continues.
    s.ask(json!([{ "agent": "acme.river/river", "message": "And the checkout?", "share": "messageOnly" }]));
    let card = s.card(1).await;
    let ask = card.external_ask.clone().unwrap();
    assert!(!ask.shares_thread && !ask.joins);
    s.engine
        .resolve_permission(&card.id, PermissionDecision::AllowAlways)
        .unwrap();
    s.model.wait_for_results(2).await;
    let second = &s.streamed()[1]["params"]["message"];
    assert_eq!(second["contextId"], "ctx-1", "one conversation per thread");
    let parts = second["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 1, "no conversation: {parts:?}");
    assert_eq!(parts[0]["text"], "And the checkout?");
    let policy = s.engine.external_agents(Some(&s.project))[0].agent_initiated;
    assert_eq!(policy.user, Some(AgentContact::Allow));

    // From now on, no card.
    s.ask(json!([{ "agent": "river", "message": "Thanks, one more?" }]));
    s.model.wait_for_results(3).await;
    assert_eq!(s.cards().len(), 2);
    assert_eq!(s.streamed().len(), 3);
    // A later user mention shares the agent's exchange as part of the conversation.
    let third = &s.streamed()[2]["params"]["message"];
    let context = third["parts"][0]["text"].as_str().unwrap();
    assert!(
        context.contains("[Agent, to River] And the checkout?\n\n[River] Use a fake clock (2)."),
        "{context}"
    );
    assert!(!context.contains("Ask River"), "no tool line: {context}");
    drop(s.dirs);
}

#[tokio::test(flavor = "multi_thread")]
async fn denying_the_card_tells_the_agent() {
    let s = asking_setup(false).await;
    s.ask(json!([{ "agent": "River", "message": "Hi" }]));
    let card = s.card(0).await;
    s.engine
        .resolve_permission(&card.id, PermissionDecision::Deny)
        .unwrap();
    let results = s.model.wait_for_results(1).await;
    assert!(results[0].1);
    assert!(
        results[0]
            .0
            .contains("The user declined sending this to River")
    );
    assert!(s.streamed().is_empty());
    assert!(
        !s.sink
            .events()
            .iter()
            .any(|e| matches!(e.event, AgentEvent::ParticipantJoined { .. }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn never_is_refused_and_not_offered() {
    let s = asking_setup(false).await;
    s.set_contact(AgentContact::Never);
    s.ask(json!([{ "agent": "River", "message": "Hi" }]));
    let results = s.model.wait_for_results(1).await;
    assert!(!s.model.offered_last().contains(&TOOL.to_owned()));
    assert!(results[0].1, "an error");
    assert!(
        results[0]
            .0
            .contains("doesn't let agents ask River on their own"),
        "{}",
        results[0].0
    );
    assert!(s.cards().is_empty() && s.streamed().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turned_off_agent_isnt_offered() {
    let s = asking_setup(false).await;
    s.engine
        .set_preference("externalAgents.disabled", Some(json!([RIVER])))
        .unwrap();
    s.ask(json!([{ "agent": "River", "message": "Hi" }]));
    let results = s.model.wait_for_results(1).await;
    assert!(!s.model.offered_last().contains(&TOOL.to_owned()));
    assert!(
        results[0].0.contains("River is turned off"),
        "{}",
        results[0].0
    );
    assert!(s.streamed().is_empty());

    s.engine
        .set_preference("externalAgents.disabled", None)
        .unwrap();
    s.engine
        .send_message(&s.thread, NewMessage::new("hello", MessageMode::Steer))
        .unwrap();
    for _ in 0..200 {
        if s.model.offered_last().contains(&TOOL.to_owned()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("offered again once turned back on");
}

#[tokio::test(flavor = "multi_thread")]
async fn allow_chosen_by_the_user_asks_without_a_card() {
    let s = asking_setup(false).await;
    s.set_contact(AgentContact::Allow);
    s.ask(json!([{ "agent": "River", "message": "Quick one" }]));
    let results = s.model.wait_for_results(1).await;
    assert!(!results[0].1, "{}", results[0].0);
    assert!(s.cards().is_empty());
    assert!(s.sink.events().iter().any(|e| matches!(&e.event,
        AgentEvent::ParticipantJoined { participant } if participant.id == RIVER)));
    assert_eq!(s.streamed().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_user_stops_sharing_only_they_can_share_again() {
    let s = asking_setup(false).await;
    s.set_contact(AgentContact::Allow);
    s.ask(json!([{ "agent": "River", "message": "Quick one" }]));
    s.model.wait_for_results(1).await;
    assert!(s.cards().is_empty());

    s.engine.remove_participant(&s.thread, RIVER).unwrap();
    s.ask(json!([{ "agent": "River", "message": "One more" }]));
    let card = s.card(0).await;
    assert!(card.external_ask.as_ref().unwrap().joins);
    assert_eq!(s.streamed().len(), 1, "nothing sent before the user agrees");
    s.engine
        .resolve_permission(&card.id, PermissionDecision::Deny)
        .unwrap();
    let results = s.model.wait_for_results(2).await;
    assert!(results[1].1, "declined: {}", results[1].0);
    assert_eq!(s.streamed().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_per_turn_are_capped() {
    let s = asking_setup(false).await;
    s.set_contact(AgentContact::Allow);
    let inputs: Vec<Value> = (0..6)
        .map(|i| json!({ "agent": "River", "message": format!("question {i}") }))
        .collect();
    s.ask(json!(inputs));
    let results = s.model.wait_for_results(6).await;
    let paused: Vec<&(String, bool)> = results.iter().filter(|(_, error)| *error).collect();
    assert_eq!(paused.len(), 1, "{results:?}");
    assert!(
        paused[0]
            .0
            .starts_with("Paused: external agents were asked 5 times this turn")
    );
    assert_eq!(s.streamed().len(), 5);

    // A new turn starts counting again.
    s.ask(json!([{ "agent": "River", "message": "next turn" }]));
    let results = s.model.wait_for_results(7).await;
    assert!(!results[6].1, "{}", results[6].0);
}

#[tokio::test(flavor = "multi_thread")]
async fn stop_cancels_a_call() {
    let s = asking_setup(true).await;
    s.set_contact(AgentContact::Allow);
    s.ask(json!([{ "agent": "River", "message": "Think hard" }]));
    s.sink
        .wait_for("the reply to start", 1, |e| {
            matches!(e, AgentEvent::ExternalReplyStarted { .. })
        })
        .await;
    for _ in 0..200 {
        if !s.received.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.engine.cancel(&s.thread).unwrap();
    s.sink
        .wait_for("the reply to stop", 1, |e| {
            matches!(
                e,
                AgentEvent::ExternalMessage {
                    status: ExternalReplyStatus::Cancelled,
                    ..
                }
            )
        })
        .await;
    s.sink
        .wait_for("the turn to stop", 1, |e| {
            matches!(
                e,
                AgentEvent::Status {
                    status: AgentStatus::Cancelled,
                    ..
                }
            )
        })
        .await;
    for _ in 0..200 {
        if s.received
            .lock()
            .unwrap()
            .iter()
            .any(|r| r["method"] == "CancelTask")
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("CancelTask wasn't sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_the_agent_names_follow_the_file_rules() {
    let s = asking_setup(false).await;
    s.set_contact(AgentContact::Allow);
    let repo = s.dirs[0].path();
    write(repo, "src/app.ts", "export const app = 1;");
    write(repo, ".env", "TOKEN=abc");
    s.ask(
        json!([{ "agent": "River", "message": "Review these", "files": ["src/app.ts", ".env"] }]),
    );
    let request = file_request(&s.sink, 0).await;
    assert_eq!(request.by, FileRequester::ThreadAgent);
    let listed: Vec<(&str, bool)> = request
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.secret))
        .collect();
    assert_eq!(listed, [("src/app.ts", false), (".env", true)]);
    s.engine
        .resolve_external_files(&request.id, FileShareDecision::AllowOnce, None)
        .unwrap();
    let results = s.model.wait_for_results(1).await;
    assert!(
        results[0].0.contains("(Sent to River: src/app.ts)"),
        "{}",
        results[0].0
    );
    assert_eq!(files_in(&s.received, 0), ["src/app.ts"]);
    let (sent, skipped) = last_sent(&s.sink);
    assert_eq!(sent, ["src/app.ts"]);
    assert_eq!(
        skipped,
        [(".env".to_owned(), "looks like a secret".to_owned())]
    );
}
