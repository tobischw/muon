//! Replies that stop short, through the real Anthropic translator and a
//! local fake API: one that fills the model's context window runs none of
//! its calls and ends with a notice, and an empty reply right after tool
//! results is nudged once.

use serde_json::{Value, json};

use super::api_errors::{reads, run};
use crate::protocol::AgentStatus;
use crate::provider::fake_api::{Reply, anthropic_reply, anthropic_sse};

/// A reply of `blocks` (content block starts, without deltas) that stopped for `stop`.
fn stopped(blocks: &[Value], stop: &str) -> Reply {
    let mut events =
        vec![json!({"type": "message_start", "message": {"usage": {"input_tokens": 10}}})];
    for (index, block) in blocks.iter().enumerate() {
        events.push(json!({"type": "content_block_start", "index": index, "content_block": block}));
        events.push(json!({"type": "content_block_stop", "index": index}));
    }
    events.extend([
        json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 3}}),
        json!({"type": "message_stop"}),
    ]);
    Reply::Stream(anthropic_sse(&events))
}

fn texts(message: &Value) -> Vec<String> {
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["text"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_fills_the_context_window_runs_no_calls() {
    let call = json!({"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "a.txt"}});
    let run = run(
        "Read it",
        &[("a.txt", b"secret".to_vec())],
        move |n| match n {
            0 => stopped(std::slice::from_ref(&call), "model_context_window_exceeded"),
            _ => Reply::Stream(anthropic_reply("Done.")),
        },
    )
    .await;
    run.ended(AgentStatus::Idle).await;
    let bodies = run.bodies();
    assert_eq!(bodies.len(), 2);
    let result = &bodies[1]["messages"].as_array().unwrap().last().unwrap()["content"][0];
    assert_eq!(result["type"], "tool_result");
    assert_eq!(result["is_error"], true);
    let output = result["content"].to_string();
    assert!(output.contains("cut off"), "{output}");
    assert!(!output.contains("secret"), "the call never ran: {output}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_fills_the_context_window_ends_with_a_notice() {
    let text = json!({"type": "text", "text": "Half an ans"});
    let run = run("Explain", &[], move |_| {
        stopped(std::slice::from_ref(&text), "model_context_window_exceeded")
    })
    .await;
    run.ended(AgentStatus::Idle).await;
    assert_eq!(run.bodies().len(), 1);
    let notices = run.notices();
    assert!(
        notices
            .iter()
            .any(|n| n.contains("filled the model's context window")),
        "{notices:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_reply_after_tool_results_is_nudged_once() {
    let run = run("Read it", &[("a.txt", b"hello".to_vec())], |n| match n {
        0 => reads("a.txt"),
        1 => stopped(&[], "end_turn"),
        _ => Reply::Stream(anthropic_reply("It says hello.")),
    })
    .await;
    run.ended(AgentStatus::Idle).await;
    let bodies = run.bodies();
    assert_eq!(bodies.len(), 3, "one more request after the empty reply");
    let messages = bodies[2]["messages"].as_array().unwrap();
    let last = messages.last().unwrap();
    assert_eq!(last["content"][0]["type"], "tool_result");
    let notes = texts(last);
    assert!(
        notes
            .iter()
            .any(|t| t.contains("Your last reply was empty")),
        "{notes:?}"
    );
    // The empty reply never joined the history.
    let history = run.history().await;
    assert!(
        history
            .iter()
            .all(|m| m["content"].as_array().is_none_or(|c| !c.is_empty())),
        "{history:#?}"
    );
    assert_eq!(texts(history.last().unwrap()), ["It says hello."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_empty_reply_ends_the_turn() {
    let run = run("Read it", &[("a.txt", b"hello".to_vec())], |n| match n {
        0 => reads("a.txt"),
        _ => stopped(&[], "end_turn"),
    })
    .await;
    run.ended(AgentStatus::Idle).await;
    assert_eq!(run.bodies().len(), 3);
}
