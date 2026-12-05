//! Efficient reads, end to end with scripted models: a scout on the fast
//! tier finds ranges that its parent then reads; re-reads come back as
//! "unchanged" until a compaction; and the tokens a find-and-fix flow on a
//! 3,000-line file sends, with the setting off and on.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use regex::Regex;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, is_idle, reply, tool_use, use_model};
use crate::engine::Engine;
use crate::engine::NewThread;
use crate::protocol::{AgentEvent, AgentKind, AgentOptions, Effort, PermissionMode};
use crate::provider::{
    ListedModel, ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};

/// What one request carried.
#[derive(Clone)]
struct Sent {
    scout: bool,
    model: String,
    tools: Vec<String>,
    /// The messages, and the tool definitions, as JSON: to estimate tokens.
    message_chars: usize,
    tool_chars: usize,
    /// The tool results in its last message.
    results: Vec<String>,
}

type Script = dyn Fn(&Sent, usize) -> ModelResponse + Send + Sync;

/// Answers with `script`, given the request and how many replies its agent made so far.
struct Scripted {
    script: Box<Script>,
    sent: Mutex<Vec<Sent>>,
}

impl Scripted {
    fn new(script: impl Fn(&Sent, usize) -> ModelResponse + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            script: Box::new(script),
            sent: Mutex::default(),
        })
    }

    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }
}

#[async_trait]
impl Provider for Scripted {
    async fn stream(
        &self,
        request: &ModelRequest,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        _cancel: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        let results = request
            .messages
            .last()
            .and_then(|m| m["content"].as_array())
            .map(|blocks| {
                blocks
                    .iter()
                    .filter(|b| b["type"] == "tool_result")
                    .map(|b| b["content"].as_str().unwrap_or_default().to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let sent = Sent {
            scout: request.system.starts_with("You are a Muon scout"),
            model: request.model.clone(),
            tools: request
                .tools
                .iter()
                .filter_map(|t| t["name"].as_str().map(str::to_owned))
                .collect(),
            message_chars: json!(request.messages).to_string().len(),
            tool_chars: json!(request.tools).to_string().len(),
            results,
        };
        let replies = request
            .messages
            .iter()
            .filter(|m| m["role"] == "assistant")
            .count();
        self.sent.lock().unwrap().push(sent.clone());
        Ok((self.script)(&sent, replies))
    }
}

fn calls(id: &str, name: &str, input: Value) -> ModelResponse {
    reply(vec![tool_use(id, name, input)], StopReason::ToolUse)
}

fn text(text: &str) -> ModelResponse {
    reply(
        vec![json!({"type": "text", "text": text})],
        StopReason::EndTurn,
    )
}

/// A project with `files`, `settings`, and the Anthropic models of every
/// tier listed; a thread on `model` runs `script` to the end.
async fn run_thread(
    settings: Value,
    files: &[(&str, &str)],
    model: &str,
    script: Arc<Scripted>,
) -> (tempfile::TempDir, Arc<Recorder>, String) {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    for (path, content) in files {
        let path = repo.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    let mut all = json!({"context.projectContext": false, "threads.useWorktrees": false});
    for (key, value) in settings.as_object().unwrap() {
        all[key] = value.clone();
    }
    std::fs::write(home.path().join("settings.json"), all.to_string()).unwrap();
    let recorder = Arc::new(Recorder::default());
    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    {
        let mut providers = engine.inner.providers.write().unwrap();
        let listed = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
            .map(|id| ListedModel {
                id: id.into(),
                ..ListedModel::default()
            })
            .to_vec();
        *providers = Arc::new(providers.with_models("anthropic", listed));
    }
    use_model(&engine, script);
    let project = engine
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();
    let options = AgentOptions {
        model: model.into(),
        effort: Effort::High,
        mode: PermissionMode::FullAuto,
    };
    let thread = engine
        .create_thread(NewThread::new(&project.id, "Go", options))
        .await
        .unwrap();
    recorder
        .wait_for("thread idle", |e| is_idle(e, &thread))
        .await;
    drop(home);
    (repo, recorder, thread)
}

/// A Rust file of `functions` 30-line functions, `compute_0` and up.
fn long_rust_file(functions: usize) -> String {
    (0..functions)
        .map(|i| {
            let body: String = (0..27)
                .map(|j| format!("    let v{j} = x.wrapping_mul({j}) + {i}; // step {j}\n"))
                .collect();
            format!("/// Computes step {i}.\npub fn compute_{i}(x: u64) -> u64 {{\n{body}}}\n")
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scout_maps_the_code_and_its_parent_reads_one_range() {
    let file = long_rust_file(20);
    let file = file.replace("pub fn compute_12(", "pub fn save_pins(");
    let script = Scripted::new(|sent, replies| {
        if sent.scout {
            return match replies {
                0 => calls("s1", "grep", json!({"pattern": "fn save_pins"})),
                1 => calls(
                    "s2",
                    "read_file",
                    json!({"path": "src/tabs.rs", "mode": "outline"}),
                ),
                _ => {
                    // Point at the range the outline gave.
                    let outline = sent.results.join("\n");
                    let range = Regex::new(r"fn save_pins  (\d+-\d+)").unwrap();
                    let range = &range.captures(&outline).expect("save_pins in the outline")[1];
                    text(&format!(
                        "Answer: Pinned tabs are saved by save_pins.\nRanges:\n- src/tabs.rs:{range} — writes the pins"
                    ))
                }
            };
        }
        match replies {
            0 => calls(
                "t1",
                "scout",
                json!({"question": "Where are pinned tabs saved?", "topic": "tab pinning"}),
            ),
            1 => {
                let report = sent.results.join("\n");
                let range = Regex::new(r"src/tabs\.rs:(\d+)-(\d+)").unwrap();
                let c = range.captures(&report).expect("a range in the report");
                let (start, end): (usize, usize) = (c[1].parse().unwrap(), c[2].parse().unwrap());
                calls(
                    "t2",
                    "read_file",
                    json!({"path": "src/tabs.rs", "offset": start, "limit": end + 1 - start}),
                )
            }
            _ => text("Done."),
        }
    });
    let settings = json!({"agent.smartModels": true, "agent.efficientReads": true});
    let (_repo, recorder, _thread) = run_thread(
        settings,
        &[("src/tabs.rs", &file)],
        "anthropic:claude-opus-5-5",
        script.clone(),
    )
    .await;

    let spawned = recorder
        .events()
        .into_iter()
        .find_map(|e| match e.event {
            AgentEvent::Spawned { agent } if agent.kind == AgentKind::Subagent => Some(agent),
            _ => None,
        })
        .expect("a scout was spawned");
    assert_eq!(spawned.title, "Scout: tab pinning");
    assert_eq!(spawned.options.model, "anthropic:claude-haiku-5-5");

    let sent = script.sent();
    let (scout, parent): (Vec<&Sent>, Vec<&Sent>) = sent.iter().partition(|s| s.scout);
    assert!(parent[0].tools.contains(&"scout".to_owned()));
    for request in &scout {
        assert_eq!(request.model, "claude-haiku-5-5");
        assert_eq!(
            request.tools,
            ["read_file", "glob", "grep"],
            "read-only, nothing else"
        );
    }
    let report = &parent[1].results[0];
    assert!(
        report.starts_with("Scout: tab pinning reported:"),
        "{report}"
    );
    assert!(
        report.contains("- src/tabs.rs:362-390 — writes the pins"),
        "{report}"
    );
    let read = &parent[2].results[0];
    assert!(
        read.contains("   362\tpub fn save_pins(x: u64) -> u64 {"),
        "{read}"
    );
    assert!(
        !read.contains("   361\t") && !read.contains("   391\t"),
        "just the range"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn re_reads_are_skipped_until_a_compaction() {
    let script = Scripted::new(|_, replies| {
        let read = |id: &str| tool_use(id, "read_file", json!({"path": "notes.txt"}));
        match replies {
            0 => reply(vec![read("r1")], StopReason::ToolUse),
            1 => reply(vec![read("r2")], StopReason::ToolUse),
            2 => reply(
                vec![
                    json!({"type": "compaction", "content": "Read notes.txt."}),
                    read("r3"),
                ],
                StopReason::ToolUse,
            ),
            _ => text("Done."),
        }
    });
    let settings = json!({"agent.efficientReads": true});
    let (_repo, _recorder, _thread) = run_thread(
        settings,
        &[("notes.txt", "one\ntwo\n")],
        "test",
        script.clone(),
    )
    .await;
    let results: Vec<String> = script
        .sent()
        .iter()
        .skip(1)
        .map(|s| s.results[0].clone())
        .collect();
    assert!(results[0].contains("     2\ttwo"));
    assert_eq!(
        results[1],
        "Unchanged since you read lines 1-2 of notes.txt at step 1 (1 step ago); it's still in \
         your context. Pass `force: true` to get it again."
    );
    assert!(
        results[2].contains("     2\ttwo"),
        "sent again after compaction: {}",
        results[2]
    );
}

/// Estimated tokens a run sent, over all its requests.
struct Cost {
    /// Conversation history, resent with every request.
    messages: usize,
    /// Tool definitions, also in every request.
    tools: usize,
    /// The largest tool result.
    largest: usize,
}

/// One scripted find-and-fix run on a 3,000-line file, and what it sent.
async fn find_and_fix(efficient: bool, steps: fn(usize) -> Option<(&'static str, Value)>) -> Cost {
    let file = long_rust_file(100);
    assert_eq!(file.lines().count(), 3000);
    let script = Scripted::new(move |_, replies| match steps(replies) {
        Some((name, input)) => calls(&format!("c{replies}"), name, input),
        None => text("Fixed."),
    });
    let settings = json!({"agent.efficientReads": efficient, "agent.smartModels": false});
    let (repo, _recorder, _thread) = run_thread(
        settings,
        &[("src/compute.rs", &file)],
        "test",
        script.clone(),
    )
    .await;
    let fixed = std::fs::read_to_string(repo.path().join("src/compute.rs")).unwrap();
    assert!(
        fixed.contains("let v3 = x.wrapping_mul(3) + 84; // step 3"),
        "the fix landed"
    );
    let sent = script.sent();
    // About four characters per token.
    Cost {
        messages: sent.iter().map(|s| s.message_chars).sum::<usize>() / 4,
        tools: sent.iter().map(|s| s.tool_chars).sum::<usize>() / 4,
        largest: sent
            .iter()
            .flat_map(|s| s.results.iter().map(String::len))
            .max()
            .unwrap_or(0)
            / 4,
    }
}

/// The fix: one line inside `compute_83`.
fn fix() -> Value {
    json!({
        "path": "src/compute.rs",
        "old_string": "    let v3 = x.wrapping_mul(3) + 83; // step 3",
        "new_string": "    let v3 = x.wrapping_mul(3) + 84; // step 3"
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn efficient_reads_send_far_fewer_tokens_to_find_and_fix_a_function() {
    // Before: read the file (2,000 lines), read the rest, edit.
    let whole = |step| match step {
        0 => Some(("read_file", json!({"path": "src/compute.rs"}))),
        1 => Some((
            "read_file",
            json!({"path": "src/compute.rs", "offset": 2001}),
        )),
        2 => Some(("edit_file", fix())),
        _ => None,
    };
    // Before, done carefully: grep for it, read around the match, edit.
    let grep_first = |step| match step {
        0 => Some(("grep", json!({"pattern": "fn compute_83\\("}))),
        1 => Some((
            "read_file",
            json!({"path": "src/compute.rs", "offset": 2490, "limit": 35}),
        )),
        2 => Some(("edit_file", fix())),
        _ => None,
    };
    // After: the read opens as outline and head, then one symbol, then the edit.
    let outline_first = |step| match step {
        0 => Some(("read_file", json!({"path": "src/compute.rs"}))),
        1 => Some((
            "read_file",
            json!({"path": "src/compute.rs", "symbol": "compute_83"}),
        )),
        2 => Some(("edit_file", fix())),
        _ => None,
    };
    let runs = [
        ("off, whole-file reads", find_and_fix(false, whole).await),
        (
            "off, grep then range",
            find_and_fix(false, grep_first).await,
        ),
        (
            "on, outline then symbol",
            find_and_fix(true, outline_first).await,
        ),
        (
            "on, the same calls as the first",
            find_and_fix(true, whole).await,
        ),
    ];
    println!("Find and fix one function in a 3,000-line file; estimated tokens over 4 requests:");
    for (name, cost) in &runs {
        println!(
            "  {name:<32} history {:>7}  tool definitions {:>6}  largest result {:>6}",
            cost.messages, cost.tools, cost.largest
        );
    }
    let (before, after) = (&runs[0].1, &runs[2].1);
    assert!(
        after.messages * 10 < before.messages,
        "{} vs {}",
        after.messages,
        before.messages
    );
    assert!(after.largest * 10 < before.largest);
    assert!(
        runs[3].1.messages * 2 < before.messages,
        "bounded even with the old calls"
    );
}
