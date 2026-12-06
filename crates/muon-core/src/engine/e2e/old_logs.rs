//! A thread log written before shared projects (docs/multiplayer/plan.md R0)
//! replays unchanged: every event reads back, and writes out again as it was.

use std::sync::Arc;

use serde_json::Value;

use super::{Recorder, bundled_extensions};
use crate::engine::Engine;
use crate::protocol::{AgentEvent, Envelope};

/// One line per event whose shape gained a field, as an older Muon wrote them.
const OLD_LOG: &str = r#"{"seq":1,"agentId":"t_old","at":1700000000000,"event":{"type":"spawned","agent":{"id":"t_old","parentId":null,"rootId":"t_old","projectId":"p_old","kind":"thread","title":"Old thread","color":2,"options":{"model":"test","effort":"low","mode":"autoEdit"},"cwd":"/tmp/old","branch":null,"forkedFrom":null,"createdAt":1700000000000}}}
{"seq":2,"agentId":"t_old","at":1700000000001,"event":{"type":"userMessage","turn":1,"text":"Fix the test"}}
{"seq":3,"agentId":"t_old","at":1700000000002,"by":"c_1","event":{"type":"messageQueued","messageId":"q_1","text":"Also the docs","mode":"queue"}}
{"seq":4,"agentId":"t_old","at":1700000000003,"event":{"type":"questionAsked","request":{"id":"q-1","questions":[{"question":"Which database?","header":null,"options":[{"label":"SQLite","description":null}],"multiSelect":false}]}}}
{"seq":5,"agentId":"t_old","at":1700000000004,"event":{"type":"scheduleChanged","schedule":{"prompt":"Update the docs","trigger":[{"type":"at","time":1700000000000}],"state":"fired","base":{"threadId":null,"branch":null}}}}
{"seq":6,"agentId":"t_old","at":1700000000005,"event":{"type":"status","status":"idle","activity":null}}
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_log_from_before_shared_projects_replays_unchanged() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(
        home.path().join("settings.json"),
        r#"{ "context.projectContext": false }"#,
    )
    .unwrap();
    let thread_dir = home.path().join("threads/t_old");
    std::fs::create_dir_all(&thread_dir).unwrap();
    std::fs::write(thread_dir.join("events.jsonl"), OLD_LOG).unwrap();

    let engine = Engine::open(
        home.path().to_path_buf(),
        bundled_extensions(),
        Arc::new(Recorder::default()),
    )
    .unwrap();
    let replayed: Vec<Envelope> = engine
        .snapshot()
        .into_iter()
        .filter(|e| e.agent_id == "t_old")
        .collect();

    let written: Vec<Value> = OLD_LOG
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(replayed.len() >= written.len(), "every old event replays");
    for (envelope, line) in replayed.iter().zip(&written) {
        assert_eq!(&serde_json::to_value(envelope).unwrap(), line);
        assert_eq!(envelope.loop_owner, None);
    }
    let AgentEvent::Spawned { agent } = &replayed[0].event else {
        panic!("the log starts with spawned");
    };
    assert_eq!(agent.started_by, None);
    assert!(
        matches!(&replayed[1].event, AgentEvent::UserMessage { mentions, .. } if mentions.is_empty())
    );
    assert!(
        matches!(&replayed[2].event, AgentEvent::MessageQueued { mentions, .. } if mentions.is_empty())
    );
    assert!(
        matches!(&replayed[3].event, AgentEvent::QuestionAsked { request } if request.to.is_empty())
    );
    assert!(
        matches!(&replayed[4].event, AgentEvent::ScheduleChanged { schedule } if schedule.payer.is_none())
    );
    engine.shutdown();
}
