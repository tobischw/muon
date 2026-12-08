//! What a model call does when the network or the server fails, against a
//! local fake API. Retry waits are milliseconds under test (`RetryPolicy`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::fake_api::{
    FakeApi, Reply, anthropic_error, anthropic_provider, anthropic_reply, anthropic_sse,
    anthropic_start,
};
use super::{ModelRequest, ModelResponse, ProviderError, StreamEvent};

async fn call(
    base_url: &str,
    cancel: &CancellationToken,
) -> (Result<ModelResponse, ProviderError>, Vec<StreamEvent>) {
    let provider = anthropic_provider(base_url);
    let request = ModelRequest {
        model: "claude-test".into(),
        system: String::new(),
        messages: vec![serde_json::json!({"role": "user", "content": "Hi"})],
        tools: Vec::new(),
        effort: crate::protocol::Effort::Low,
        compact_at_tokens: None,
        clear_tool_outputs: None,
        long_cache: false,
        cache_key: None,
        max_tokens: None,
        server_tools: Vec::new(),
        show_reasoning: false,
    };
    let mut events = Vec::new();
    let result = provider
        .stream(&request, &mut |e| events.push(e), cancel)
        .await;
    (result, events)
}

/// Answers the first `n` requests with `first`, then with a whole reply of `text`.
fn after(
    n: usize,
    first: impl Fn() -> Reply + Send + Sync + 'static,
    text: &'static str,
) -> impl Fn(&str) -> Reply + Send + Sync + 'static {
    let seen = Arc::new(AtomicUsize::new(0));
    move |_body: &str| {
        if seen.fetch_add(1, Ordering::SeqCst) < n {
            first()
        } else {
            Reply::Stream(anthropic_reply(text))
        }
    }
}

fn text_of(response: &ModelResponse) -> &str {
    response.content[0]["text"].as_str().unwrap()
}

fn retries(events: &[StreamEvent]) -> Vec<bool> {
    events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::Retrying { offline, .. } => Some(*offline),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_stream_that_breaks_after_output_is_restarted() {
    let broken = || Reply::BreakAfter(anthropic_sse(&anthropic_start(&["Hel", "lo wor"])));
    let api = FakeApi::start(after(1, broken, "Hello world")).await;
    let (result, events) = call(&api.base_url(), &CancellationToken::new()).await;

    assert_eq!(text_of(&result.unwrap()), "Hello world");
    assert_eq!(api.requests(), 2);
    let restarted = events
        .iter()
        .position(|e| matches!(e, StreamEvent::Restarted { .. }))
        .expect("a restart marker");
    assert_eq!(
        events[..restarted],
        [
            StreamEvent::TextDelta("Hel".into()),
            StreamEvent::TextDelta("lo wor".into())
        ],
        "the restart takes back exactly what streamed before it"
    );
    assert!(matches!(
        events[restarted + 1],
        StreamEvent::Retrying { offline: false, .. }
    ));
    assert_eq!(
        events.last(),
        Some(&StreamEvent::TextDelta("Hello world".into()))
    );
}

#[tokio::test]
async fn a_stream_that_ends_early_without_output_is_retried_quietly() {
    let cut = || Reply::Stream(anthropic_sse(&anthropic_start(&[])));
    let api = FakeApi::start(after(2, cut, "Done")).await;
    let (result, events) = call(&api.base_url(), &CancellationToken::new()).await;

    assert_eq!(text_of(&result.unwrap()), "Done");
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, StreamEvent::Restarted { .. }))
    );
    assert_eq!(retries(&events), [false, false]);
}

#[tokio::test]
async fn an_unreachable_server_is_waited_for() {
    let api = FakeApi::start_after(
        Duration::from_millis(60),
        after(0, || unreachable!(), "Back"),
    )
    .await;
    let (result, events) = call(&api.base_url(), &CancellationToken::new()).await;

    assert_eq!(text_of(&result.unwrap()), "Back");
    let waits = retries(&events);
    assert!(waits.len() >= 2, "it kept trying: {events:?}");
    assert!(
        waits.iter().all(|offline| *offline),
        "each wait was for the network"
    );
    let StreamEvent::Retrying {
        message, retry_at, ..
    } = &events[0]
    else {
        panic!("{events:?}");
    };
    assert!(message.starts_with("Waiting for the network"), "{message}");
    assert!(*retry_at > 0);
}

#[tokio::test]
async fn an_outage_that_lasts_ends_with_a_clear_error() {
    let started = Instant::now();
    let (result, events) = call(&FakeApi::unreachable_url(), &CancellationToken::new()).await;

    let Err(ProviderError::Network(message)) = result else {
        panic!("{result:?}");
    };
    assert!(message.contains("couldn't reach Anthropic"), "{message}");
    assert!(
        message.contains("Check your connection, then retry"),
        "{message}"
    );
    assert!(
        retries(&events).len() > 4,
        "outages aren't capped by the try count"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn a_bad_request_is_not_retried() {
    let body = anthropic_error("invalid_request_error", "messages: field required").to_string();
    let api = FakeApi::start(move |_: &str| Reply::Status(400, body.clone(), vec![])).await;
    let (result, events) = call(&api.base_url(), &CancellationToken::new()).await;

    let Err(ProviderError::Api(message)) = result else {
        panic!("{result:?}");
    };
    assert!(message.contains("400"), "{message}");
    assert_eq!(api.requests(), 1);
    assert!(events.is_empty());
}

#[tokio::test]
async fn an_error_the_stream_reports_is_retried_only_when_it_can_pass() {
    let invalid = anthropic_sse(&[anthropic_error("invalid_request_error", "bad")]);
    let api = FakeApi::start(move |_: &str| Reply::Stream(invalid.clone())).await;
    let (result, _) = call(&api.base_url(), &CancellationToken::new()).await;
    assert!(matches!(result, Err(ProviderError::Api(_))));
    assert_eq!(
        api.requests(),
        1,
        "an invalid request fails the same every time"
    );

    let overloaded = || {
        Reply::Stream(anthropic_sse(&[anthropic_error(
            "overloaded_error",
            "Overloaded",
        )]))
    };
    let api = FakeApi::start(after(1, overloaded, "Fine")).await;
    let (result, _) = call(&api.base_url(), &CancellationToken::new()).await;
    assert_eq!(text_of(&result.unwrap()), "Fine");
}

#[tokio::test]
async fn server_errors_get_a_few_tries_then_say_so() {
    let body = anthropic_error("overloaded_error", "Overloaded").to_string();
    let api = FakeApi::start(move |_: &str| Reply::Status(529, body.clone(), vec![])).await;
    let (result, events) = call(&api.base_url(), &CancellationToken::new()).await;

    let Err(ProviderError::Api(message)) = result else {
        panic!("{result:?}");
    };
    assert!(message.contains("gave up after 4 retries"), "{message}");
    assert_eq!(api.requests(), 5);
    assert_eq!(retries(&events), [false; 4]);
}

#[tokio::test]
async fn stop_ends_a_wait_at_once() {
    let api = FakeApi::start(|_: &str| {
        Reply::Status(429, "{}".into(), vec![("retry-after", "30".into())])
    })
    .await;
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        stopper.cancel();
    });
    let started = Instant::now();
    let (result, events) = call(&api.base_url(), &cancel).await;

    assert!(
        matches!(result, Err(ProviderError::Cancelled)),
        "{result:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    let StreamEvent::Retrying { retry_at, .. } = &events[0] else {
        panic!("{events:?}");
    };
    let promised = retry_at.saturating_sub(crate::protocol::now_ms());
    assert!(promised > 20_000, "the notice says when: in about 30 s");
}

#[tokio::test]
async fn the_last_event_counts_without_a_closing_blank_line() {
    // The reply ends with the event that says how it stopped, and no blank line after it.
    let mut events = anthropic_start(&["Whole"]);
    events.push(serde_json::json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}}));
    let unterminated = anthropic_sse(&events).trim_end().to_owned();
    let api = FakeApi::start(move |_: &str| Reply::Stream(unterminated.clone())).await;
    let (result, _) = call(&api.base_url(), &CancellationToken::new()).await;
    assert_eq!(text_of(&result.unwrap()), "Whole");
    assert_eq!(api.requests(), 1);
}

#[tokio::test]
async fn model_lists_get_a_quick_second_try() {
    let page = serde_json::json!({ "data": [{ "id": "claude-test" }], "has_more": false });
    let seen = Arc::new(AtomicUsize::new(0));
    let api = FakeApi::start(move |_: &str| {
        if seen.fetch_add(1, Ordering::SeqCst) == 0 {
            Reply::Status(503, "{}".into(), vec![])
        } else {
            Reply::Status(200, page.to_string(), vec![])
        }
    })
    .await;
    let models = anthropic_provider(&api.base_url())
        .list_models()
        .await
        .unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(api.requests(), 2);

    // An unreachable server isn't waited for: the cached list stays in use.
    let started = Instant::now();
    let unreachable = anthropic_provider(&FakeApi::unreachable_url());
    assert!(matches!(
        unreachable.list_models().await,
        Err(ProviderError::Network(_))
    ));
    assert!(started.elapsed() < Duration::from_secs(2));
}
