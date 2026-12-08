//! A model API that refuses a request, through the real Anthropic translator
//! and a local fake API: an image it rejects in the unanswered tool result
//! goes back to the agent as a note and the turn carries on (once per step),
//! other errors fail the turn and reach the agent with the next message, and
//! images over the pixel limit never reach the API.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::ImageFormat;
use serde_json::{Value, json};

use super::{Recorder, bundled_extensions, is_idle};
use crate::engine::{Engine, NewMessage, NewThread};
use crate::image_fit::testing::sample;
use crate::protocol::{
    AgentEvent, AgentOptions, AgentStatus, Effort, Envelope, MessageMode, PermissionMode,
};
use crate::provider::fake_api::{
    FakeApi, Reply, anthropic_definition, anthropic_error, anthropic_reply, anthropic_sse,
};

const TOO_LARGE: &str = "At least one of the image dimensions exceed max allowed size for many-image requests: 3000 pixels";

/// A test run: the engine, its thread, and every request body the thread sent.
pub(super) struct Run {
    pub(super) engine: Engine,
    pub(super) thread: String,
    pub(super) recorder: Arc<Recorder>,
    bodies: Arc<Mutex<Vec<Value>>>,
    _api: FakeApi,
    _dirs: [tempfile::TempDir; 2],
}

/// A thread asked `prompt` in a project holding `files`, against a fake API
/// that answers the thread's requests with `reply`, given how many came before.
pub(super) async fn run(
    prompt: &str,
    files: &[(&str, Vec<u8>)],
    reply: impl Fn(usize) -> Reply + Send + Sync + 'static,
) -> Run {
    let bodies: Arc<Mutex<Vec<Value>>> = Arc::default();
    let seen = bodies.clone();
    let api = FakeApi::start(move |body: &str| {
        // The thread's own requests offer tools; side calls (titles) get a short reply.
        if !body.contains("\"read_file\"") {
            return Reply::Stream(anthropic_reply("Title"));
        }
        let mut seen = seen.lock().unwrap();
        seen.push(serde_json::from_str(body).unwrap());
        reply(seen.len() - 1)
    })
    .await;
    let repo = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        std::fs::write(repo.path().join(name), bytes).unwrap();
    }
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "threads.useWorktrees": false, "context.projectContext": false }"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join("providers")).unwrap();
    std::fs::write(
        home.path().join("providers/anthropic.json"),
        anthropic_definition(&api.base_url()),
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: "test".into(),
        effort: Effort::Low,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, prompt, options))
        .await
        .unwrap();
    Run {
        engine,
        thread,
        recorder,
        bodies,
        _api: api,
        _dirs: [repo, home],
    }
}

impl Run {
    pub(super) async fn ended(&self, status: AgentStatus) -> Envelope {
        let thread = self.thread.clone();
        self.recorder
            .wait_for("the turn to end", move |e| {
                e.agent_id == thread
                    && matches!(&e.event, AgentEvent::Status { status: s, .. } if *s == status)
            })
            .await
    }

    /// Send `text` and wait for the thread's `turns`th turn to end.
    pub(super) async fn send(&self, text: &str, turns: usize) {
        self.engine
            .send_message(&self.thread, NewMessage::new(text, MessageMode::Queue))
            .unwrap();
        let idle = || {
            let events = self.recorder.events();
            events.iter().filter(|e| is_idle(e, &self.thread)).count()
        };
        self.recorder
            .wait_for("the turn to end", |_| idle() == turns)
            .await;
    }

    pub(super) async fn history(&self) -> Vec<Value> {
        let agent = self.engine.inner.agent(&self.thread).unwrap();
        agent.conversation.lock().await.messages.clone()
    }

    pub(super) fn bodies(&self) -> Vec<Value> {
        self.bodies.lock().unwrap().clone()
    }

    pub(super) fn notices(&self) -> Vec<String> {
        self.recorder
            .events()
            .into_iter()
            .filter(|e| e.agent_id == self.thread)
            .filter_map(|e| match e.event {
                AgentEvent::Notice { message } => Some(message),
                _ => None,
            })
            .collect()
    }
}

/// A reply that reads `path`.
pub(super) fn reads(path: &str) -> Reply {
    let input = json!({ "path": path }).to_string();
    Reply::Stream(anthropic_sse(&[
        json!({"type": "message_start", "message": {"usage": {"input_tokens": 10}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {}}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": input}}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 5}}),
        json!({"type": "message_stop"}),
    ]))
}

/// A 400 whose message blames `path`, as Anthropic's API words it.
fn refused(path: &str) -> Reply {
    let message = format!("{path}: {TOO_LARGE}");
    let body = anthropic_error("invalid_request_error", &message).to_string();
    Reply::Status(400, body, vec![])
}

/// The size of the base64 image `block`.
fn size_of(block: &Value) -> (u32, u32) {
    let bytes = STANDARD
        .decode(block["source"]["data"].as_str().unwrap())
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap();
    (image.width(), image.height())
}

fn small_png() -> Vec<u8> {
    sample(40, 30, ImageFormat::Png)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_the_api_refuses_in_the_tool_result_goes_back_to_the_agent() {
    let run = run(
        "Look at the screenshot",
        &[("shot.png", small_png())],
        |n| match n {
            0 => reads("shot.png"),
            1 => refused("messages.2.content.0.image.source.base64.data"),
            _ => Reply::Stream(anthropic_reply("It couldn't be shown, so I moved on.")),
        },
    )
    .await;
    run.ended(AgentStatus::Idle).await;

    let note = format!("The image couldn't be sent: {TOO_LARGE}");
    let bodies = run.bodies();
    assert_eq!(bodies.len(), 3);
    let resent = &bodies[2]["messages"][2]["content"][0];
    assert_eq!(resent["type"], "tool_result");
    assert_eq!(resent["content"][1], json!({"type": "text", "text": note}));
    let history = run.history().await;
    assert_eq!(history[2]["content"][0]["content"][1]["text"], note);
    assert_eq!(history.len(), 4, "{history:#?}");
    assert!(
        run.notices()
            .contains(&"An image couldn't be sent; the agent was told why.".to_owned()),
        "{:?}",
        run.notices()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_block_is_fed_back_only_once_per_step() {
    let run = run(
        "Look at the screenshot",
        &[("shot.png", small_png())],
        |n| match n {
            0 => reads("shot.png"),
            _ => refused("messages.2.content.0.image.source.base64.data"),
        },
    )
    .await;
    run.ended(AgentStatus::Failed).await;
    assert_eq!(run.bodies().len(), 3, "the first request, then one retry");
    let notices = run.notices();
    assert!(notices.last().unwrap().contains(TOO_LARGE), "{notices:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn other_errors_fail_the_turn_and_the_next_message_carries_them() {
    let run = run(
        "Look at the screenshot",
        &[("shot.png", small_png())],
        |n| match n {
            0 => reads("shot.png"),
            // Blames the first message, which the API has accepted before.
            1 => refused("messages.0.content.0.text"),
            _ => Reply::Stream(anthropic_reply("Sorry about that.")),
        },
    )
    .await;
    let failed = run.ended(AgentStatus::Failed).await;
    let AgentEvent::Status { activity, .. } = failed.event else {
        unreachable!()
    };
    assert!(activity.unwrap().contains("API error 400"));
    let history = run.history().await;
    assert_eq!(
        history[2]["content"][0]["content"][1]["type"], "image",
        "nothing was changed"
    );
    // The turn is closed before the thread takes a new message.
    while run
        .engine
        .inner
        .agent(&run.thread)
        .unwrap()
        .conversation
        .lock()
        .await
        .turn_ends
        .is_empty()
    {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    run.send("try again", 1).await;
    let last = &run.bodies()[2]["messages"][2]["content"];
    let texts: Vec<&str> = last
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["text"].as_str())
        .collect();
    assert_eq!(texts[0], "try again");
    assert!(
        texts[1].starts_with("The previous request to the model failed")
            && texts[1].contains(TOO_LARGE),
        "{texts:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn images_over_the_pixel_limit_never_reach_the_api() {
    // A long, narrow full-page screenshot: one side over the limit, the other small.
    let run = run(
        "Look at the page",
        &[("page.png", sample(400, 3200, ImageFormat::Png))],
        |n| match n {
            0 => reads("page.png"),
            _ => Reply::Stream(anthropic_reply("Seen.")),
        },
    )
    .await;
    run.ended(AgentStatus::Idle).await;
    let sent = &run.bodies()[1]["messages"][2]["content"][0]["content"][1];
    assert_eq!(size_of(sent), (322, 2576));

    // A thread from before images were fitted on the way in: the stored
    // image stays as it is, and every request gets the same fitted copy.
    let oversized = STANDARD.encode(sample(300, 3500, ImageFormat::Png));
    let old_image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": oversized}});
    {
        let agent = run.engine.inner.agent(&run.thread).unwrap();
        let mut conversation = agent.conversation.lock().await;
        conversation.messages[0]["content"]
            .as_array_mut()
            .unwrap()
            .push(old_image.clone());
    }
    run.send("And now?", 2).await;
    run.send("Once more", 3).await;
    let bodies = run.bodies();
    let refitted = |body: &Value| {
        body["messages"][0]["content"]
            .as_array()
            .unwrap()
            .last()
            .cloned()
            .unwrap()
    };
    assert_eq!(size_of(&refitted(&bodies[2])), (221, 2576));
    assert_eq!(
        refitted(&bodies[2]),
        refitted(&bodies[3]),
        "the same bytes every time"
    );
    let history = run.history().await;
    assert_eq!(
        history[0]["content"].as_array().unwrap().last(),
        Some(&old_image)
    );
}
