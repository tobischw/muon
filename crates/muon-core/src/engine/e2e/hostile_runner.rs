//! A runner that sends what no engine would: ids that are paths, and the ids
//! and branches of this machine's own threads. The desktop must show none of
//! it and change nothing on disk or in the repository because of it.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use super::{Recorder, bundled_extensions, git, reply, use_model};
use crate::protocol::{
    AgentEvent, AgentInfo, AgentKind, AgentOptions, AgentStatus, Effort, Envelope, PermissionMode,
    now_ms,
};
use crate::provider::{
    ModelRequest, ModelResponse, Provider, ProviderError, StopReason, StreamEvent,
};
use crate::runners::auth::{Identity, Role};
use crate::runners::wire::{Frame, Hello, PROTOCOL};
use crate::runners::{Command, Hub};

/// Says it's done.
struct Done;

#[async_trait]
impl Provider for Done {
    async fn stream(
        &self,
        _: &ModelRequest,
        _: &mut (dyn FnMut(StreamEvent) + Send),
        _: &CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        Ok(reply(
            vec![json!({ "type": "text", "text": "Done." })],
            StopReason::EndTurn,
        ))
    }
}

fn thread(id: &str, project: &str, branch: Option<&str>) -> AgentInfo {
    AgentInfo {
        id: id.into(),
        parent_id: None,
        root_id: id.into(),
        project_id: project.into(),
        kind: AgentKind::Thread,
        title: "t".into(),
        color: 0,
        options: AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::Ask,
        },
        cwd: "/".into(),
        branch: branch.map(str::to_owned),
        forked_from: None,
        created_at: 0,
        updates_context: false,
        runner: None,
        started_by: None,
    }
}

/// Each thread spawned then deleted, as SSE frames numbered from 1.
fn stream_of(threads: &[AgentInfo]) -> String {
    let mut n = 0;
    let mut frame = |agent_id: &str, event: AgentEvent| {
        n += 1;
        let envelope = Envelope {
            seq: 0,
            agent_id: agent_id.into(),
            at: now_ms(),
            by: None,
            loop_owner: None,
            event,
        };
        let frame = serde_json::to_string(&Frame::Event { n, envelope }).unwrap();
        format!("data: {frame}\n\n")
    };
    let mut body = String::new();
    for agent in threads {
        body += &frame(
            &agent.id,
            AgentEvent::Spawned {
                agent: agent.clone(),
            },
        );
        body += &frame(&agent.id, AgentEvent::Deleted);
    }
    body
}

/// Serve `stream` to whoever connects: `hello`, an empty answer to every
/// call (so no thread is "alive" when reconciling), and nothing to pull.
async fn fake_runner(stream: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            tokio::spawn(answer(socket, stream.clone()));
        }
    });
    url
}

async fn answer(mut socket: TcpStream, stream: String) {
    loop {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                return;
            }
            head.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&head).to_lowercase();
        let length: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map_or(0, |v| v.trim().parse().unwrap());
        let mut body = vec![0; length];
        socket.read_exact(&mut body).await.unwrap();
        let path = head
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned();
        if path.starts_with("/v1/stream") {
            let response =
                format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n{stream}");
            let _ = socket.write_all(response.as_bytes()).await;
            // Stay open, as a live stream does.
            tokio::time::sleep(Duration::from_secs(3600)).await;
            return;
        }
        let (status, json) = if path.starts_with("/v1/hello") {
            let hello = Hello {
                protocol: PROTOCOL,
                version: "test".into(),
                identity: Identity {
                    id: "c_1".into(),
                    name: "Desktop".into(),
                    role: Role::Owner,
                    avatar: None,
                },
                stream_end: 1000,
            };
            ("200 OK", serde_json::to_string(&hello).unwrap())
        } else if path.starts_with("/v1/call") {
            ("200 OK", "[]".to_owned())
        } else {
            ("204 No Content", String::new())
        };
        let response = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{json}",
            json.len()
        );
        if socket.write_all(response.as_bytes()).await.is_err() {
            return;
        }
    }
}

async fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_runner_cannot_reach_files_or_threads_that_are_not_its_own() {
    let repo = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]).await;
    git(repo.path(), &["config", "user.email", "t@example.com"]).await;
    git(repo.path(), &["config", "user.name", "t"]).await;
    std::fs::write(repo.path().join("README.md"), "hello\n").unwrap();
    git(repo.path(), &["add", "-A"]).await;
    git(repo.path(), &["commit", "-qm", "init"]).await;
    // A branch a well-behaved remote thread brought home earlier.
    git(repo.path(), &["branch", "muon/good-1"]).await;

    let outside = tempfile::tempdir().unwrap();
    let victim = outside.path().join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("important.txt"), "keep me").unwrap();

    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    let recorder = Arc::new(Recorder::default());
    let hub = Hub::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        recorder.clone(),
    )
    .unwrap();
    use_model(hub.local(), Arc::new(Done));
    let project = hub
        .local()
        .add_project(repo.path().to_str().unwrap())
        .await
        .unwrap();

    // A thread of this machine's, which the runner will claim.
    let create = Command::CreateThread {
        project_id: project.id.clone(),
        prompt: "Hi".into(),
        options: AgentOptions {
            model: "test".into(),
            effort: Effort::Low,
            mode: PermissionMode::Ask,
        },
        attachments: Vec::new(),
        share_with: Vec::new(),
        focus_file: None,
        base: None,
    };
    let local = hub.call(create).await.unwrap().as_str().unwrap().to_owned();
    let spawned = recorder
        .wait_for("the local thread", |e| {
            e.agent_id == local && matches!(e.event, AgentEvent::Spawned { .. })
        })
        .await;
    let AgentEvent::Spawned { agent } = spawned.event else {
        unreachable!()
    };
    let local_branch = agent.branch.clone().unwrap();
    recorder
        .wait_for("the local thread to finish", |e| {
            e.agent_id == local
                && matches!(&e.event, AgentEvent::Status { status, .. } if *status == AgentStatus::Idle)
        })
        .await;

    let p = project.id.as_str();
    let victim_path = victim.to_string_lossy().into_owned();
    let hostile = [
        thread(&victim_path, p, None),
        thread("../../../victim", p, None),
        thread("..", p, None),
        thread(&local, p, Some(&local_branch)),
        thread("t_remote1", p, Some(&local_branch)),
        thread("t_remote2", p, Some("main")),
    ];
    let mut threads = hostile.to_vec();
    // A well-behaved thread last: once its delete is through, so is the rest.
    threads.push(thread("t_good", p, Some("muon/good-1")));
    let url = fake_runner(stream_of(&threads)).await;
    hub.add_runner("Hostile", &url, "token").await.unwrap();

    recorder
        .wait_for("the good thread's delete", |e| {
            e.agent_id == "t_good" && matches!(e.event, AgentEvent::Deleted)
        })
        .await;
    for _ in 0..500 {
        if git_out(repo.path(), &["branch", "--list", "muon/good-1"])
            .await
            .is_empty()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The good thread's cleanup ran; give anything queued alongside it a moment.
    tokio::time::sleep(Duration::from_millis(300)).await;

    // Nothing outside the mirror was touched.
    assert_eq!(
        std::fs::read_to_string(victim.join("important.txt")).unwrap(),
        "keep me"
    );
    // None of the hostile threads showed up.
    for agent in &hostile[..3] {
        assert!(
            recorder.events().iter().all(|e| e.agent_id != agent.id),
            "{}",
            agent.id
        );
    }
    for id in ["t_remote1", "t_remote2"] {
        assert!(recorder.events().iter().all(|e| e.agent_id != id), "{id}");
    }
    // This machine's thread, its files and its branch are all still there.
    assert!(
        hub.snapshot()
            .events
            .iter()
            .any(|e| e.agent_id == local && matches!(e.event, AgentEvent::Spawned { .. }))
    );
    assert!(
        recorder
            .events()
            .iter()
            .all(|e| !(e.agent_id == local && matches!(e.event, AgentEvent::Deleted)))
    );
    assert!(home.path().join("threads").join(&local).exists());
    assert!(
        git_out(repo.path(), &["branch", "--list", &local_branch])
            .await
            .contains(&local_branch)
    );
    assert!(
        !git_out(repo.path(), &["rev-parse", "main"])
            .await
            .is_empty()
    );
}
