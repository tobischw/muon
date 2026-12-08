//! Requests whose key a command prints, against a local fake API: the key
//! goes in the provider's own header, and a refused key is renewed once.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::fake_api::{FakeApi, Head, Reply, anthropic_error, anthropic_reply};
use super::http::Credential;
use super::key_command::KeyCommand;
use super::{ModelRequest, Provider, ProviderError, connect, definition};
use crate::protocol::{Effort, KeyCommandInfo};

/// A provider at `api` that sends its key as `header`, from `command`.
fn provider(api: &FakeApi, kind: &str, header: &str, command: &str) -> Arc<dyn Provider> {
    let def = definition::parse(
        &json!({
            "id": "acme",
            "name": "Acme",
            "api": kind,
            "baseUrl": api.base_url(),
            "auth": { "header": header, "prefix": "Bearer " },
            "modelList": "openai",
        })
        .to_string(),
    )
    .unwrap();
    let info = KeyCommandInfo {
        command: command.into(),
        setting: "auth.commands".into(),
        by_organization: false,
        locked: false,
    };
    let command = KeyCommand::new(info, Duration::from_secs(300));
    connect(
        Arc::new(def),
        Credential::Command(Arc::new(command)),
        None,
        Arc::default(),
    )
}

/// Counts its runs in `dir`'s `runs` file and prints `<$MUON_PROVIDER>-key-<run>`.
fn counting(dir: &Path) -> String {
    let runs = dir.join("runs");
    format!(
        "echo run >> '{0}'; printf '%s-key-%s' \"$MUON_PROVIDER\" \"$(wc -l < '{0}' | tr -d ' ')\"",
        runs.display()
    )
}

fn runs(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("runs"))
        .map(|text| text.lines().count())
        .unwrap_or(0)
}

async fn ask(provider: &dyn Provider) -> Result<String, ProviderError> {
    let request = ModelRequest {
        model: "m".into(),
        system: String::new(),
        messages: vec![json!({"role": "user", "content": "Hi"})],
        tools: Vec::new(),
        effort: Effort::Low,
        compact_at_tokens: None,
        clear_tool_outputs: None,
        long_cache: false,
        cache_key: None,
        max_tokens: None,
        server_tools: Vec::new(),
        show_reasoning: false,
    };
    let cancel = CancellationToken::new();
    let response = provider.stream(&request, &mut |_| {}, &cancel).await?;
    Ok(response.content[0]["text"].as_str().unwrap().to_owned())
}

/// Answers `ok` to requests that send the key `good`, and refuses the rest with `status`.
fn accepting(
    good: &'static str,
    status: u16,
    ok: impl Fn() -> Reply + Send + Sync + 'static,
) -> impl Fn(&Head, &str) -> Reply + Send + Sync + 'static {
    move |head, _| {
        let sent = head.iter().find(|(name, _)| name == "authorization");
        if sent.is_some_and(|(_, value)| *value == format!("Bearer {good}")) {
            return ok();
        }
        let refusal = anthropic_error("authentication_error", "bad key").to_string();
        Reply::Status(status, refusal, Vec::new())
    }
}

fn hello() -> Reply {
    Reply::Stream(anthropic_reply("Hello"))
}

#[tokio::test]
async fn the_key_a_command_prints_goes_in_the_providers_header() {
    let dir = tempfile::tempdir().unwrap();
    let api = FakeApi::start(|_| hello()).await;
    let acme = provider(
        &api,
        "anthropic-messages",
        "authorization",
        &counting(dir.path()),
    );
    assert_eq!(ask(&*acme).await.unwrap(), "Hello");
    assert_eq!(ask(&*acme).await.unwrap(), "Hello");
    let sent = api.header("authorization");
    assert_eq!(
        sent,
        [
            Some("Bearer acme-key-1".into()),
            Some("Bearer acme-key-1".into())
        ]
    );
    assert_eq!(runs(dir.path()), 1, "kept for the TTL");
}

#[tokio::test]
async fn a_refused_key_is_renewed_and_the_request_sent_again() {
    for status in [401, 403] {
        let dir = tempfile::tempdir().unwrap();
        let api = FakeApi::start_with_headers(accepting("acme-key-2", status, hello)).await;
        let acme = provider(
            &api,
            "anthropic-messages",
            "authorization",
            &counting(dir.path()),
        );
        assert_eq!(ask(&*acme).await.unwrap(), "Hello", "{status}");
        let sent = api.header("authorization");
        assert_eq!(
            sent,
            [
                Some("Bearer acme-key-1".into()),
                Some("Bearer acme-key-2".into())
            ]
        );
        assert_eq!(runs(dir.path()), 2);
    }
}

#[tokio::test]
async fn a_key_refused_twice_fails_after_one_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let api = FakeApi::start_with_headers(accepting("never", 401, hello)).await;
    let acme = provider(
        &api,
        "anthropic-messages",
        "authorization",
        &counting(dir.path()),
    );
    let error = ask(&*acme).await.unwrap_err().to_string();
    assert!(error.contains("401"), "{error}");
    assert_eq!((api.requests(), runs(dir.path())), (2, 2));
}

#[tokio::test]
async fn model_lists_renew_a_refused_key_too() {
    let dir = tempfile::tempdir().unwrap();
    let list = || {
        Reply::Status(
            200,
            json!({"data": [{"id": "gpt-6-test"}]}).to_string(),
            Vec::new(),
        )
    };
    let api = FakeApi::start_with_headers(accepting("acme-key-2", 401, list)).await;
    let acme = provider(&api, "openai-chat", "authorization", &counting(dir.path()));
    let listed = acme.list_models().await.unwrap();
    assert_eq!(listed[0].id, "gpt-6-test");
    assert_eq!(runs(dir.path()), 2);
}

#[tokio::test]
async fn a_failing_command_fails_the_request_without_sending_it() {
    let api = FakeApi::start(|_| hello()).await;
    let acme = provider(
        &api,
        "anthropic-messages",
        "x-api-key",
        "printf 'SECRET%s' OUT; exit 2",
    );
    let error = ask(&*acme).await.unwrap_err().to_string();
    assert!(
        error.contains("Acme: couldn't get a key from its command"),
        "{error}"
    );
    assert!(
        error.contains("exit code 2") && !error.contains("SECRETOUT"),
        "{error}"
    );
    assert_eq!(api.requests(), 0);
}
