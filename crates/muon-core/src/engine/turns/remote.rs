//! A turn this Muon runs for a shared project's host, on its person's own
//! account (protocol §9.3, §9.4): the [`TurnHost`] a client's loop uses.
//!
//! Everything that touches the project happens on the host. This side only
//! carries the loop's requests there over a [`TurnLink`]: the context to
//! call the model with, each tool call, each finished step and the live
//! deltas. It never runs anything locally, whatever a result says.
//!
//! The host is untrusted (§10.7): its context is checked for shape and
//! size before any model call, and provider state from other accounts'
//! steps is dropped from it (§9.10).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use serde_json::Value;
use tokio::time::Instant;

use super::lease::LEASE_GRACE;
use super::provider_state;
use super::{
    LeaseId, PauseReason, ReplyEnd, Step, StreamDelta, ToolCallRequest, ToolCallResult, TurnClaim,
    TurnCommand, TurnContext, TurnEnd, TurnHost, TurnLink,
};
use crate::chamber::{ChamberError, ErrorCode};
use crate::protocol::MemberId;

/// No model takes more than this many tokens. A context past it is refused
/// even for a model whose window isn't known: a host sending one is trying
/// to run up this person's bill or fill their memory.
const LARGEST_WINDOW: u64 = 2_000_000;

/// The loop stopped because the turn paused on this side (its person's
/// spending limit), not because anything failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("The turn paused: {0:?}")]
pub(crate) struct Paused(pub PauseReason);

/// What the client checks before each model call (protocol §9.11).
pub(crate) struct Checks {
    /// True once the loop owner's own spending limit is reached.
    pub budget_reached: Box<dyn Fn() -> bool + Send + Sync>,
    /// The context window of the model the turn runs on, in tokens; when
    /// it isn't known, the largest any model has.
    pub window: Option<u64>,
}

impl Checks {
    /// No limit and no known window.
    #[cfg(test)]
    pub fn none() -> Self {
        Self {
            budget_reached: Box::new(|| false),
            window: None,
        }
    }
}

/// How long and how often to retry a host that stopped answering. Every
/// turn command is safe to repeat (§9.4), so retrying can't run anything twice.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Retry {
    /// How long the lease is held for an unreachable host before giving up.
    pub hold: Duration,
    pub first: Duration,
    pub longest: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            hold: LEASE_GRACE,
            first: Duration::from_millis(500),
            longest: Duration::from_secs(30),
        }
    }
}

/// One claimed turn, run against its host.
pub(crate) struct RemoteTurnHost {
    link: Arc<dyn TurnLink>,
    lease: LeaseId,
    /// Who the host says this person is: their steps keep their provider state.
    you: MemberId,
    /// Steps recorded before this claim: the loop numbers its own from 0.
    first_step: u32,
    checks: Checks,
    retry: Retry,
    /// The whole context so far, as this account may send it.
    known: Mutex<TurnContext>,
}

impl RemoteTurnHost {
    /// Claim a turn with `claim` (`claimTurn`, `takeOverTurn` or a remote
    /// `resumeTurn`). A claim isn't retried: a second one would find the
    /// turn taken by the first.
    pub async fn claim(
        link: Arc<dyn TurnLink>,
        claim: TurnCommand,
        checks: Checks,
        retry: Retry,
    ) -> Result<Self> {
        let answer = link.call(claim).await?;
        let TurnClaim {
            lease,
            context,
            you,
            step,
        } = parse_claim(&*link, answer).await?;
        let host = Self {
            link,
            lease,
            you,
            first_step: step,
            checks,
            retry,
            known: Mutex::new(TurnContext {
                history: Vec::new(),
                at: 0,
                ..context.clone()
            }),
        };
        host.take_in(context)?;
        Ok(host)
    }

    /// Add what the host sent to what's known, checking it continues it.
    fn take_in(&self, new: TurnContext) -> Result<()> {
        let mut known = self.known.lock().expect("context lock");
        let expected = known.at + new.history.len() as u64;
        if new.at != expected {
            return Err(invalid("The host's context doesn't continue the history"));
        }
        if new.history.iter().any(|m| !is_message(m)) || new.tools.iter().any(|t| !is_tool(t)) {
            return Err(invalid("The host sent a malformed context"));
        }
        let history = provider_state::for_account(&new.history, Some(&self.you));
        known.history.extend(history);
        known.at = new.at;
        known.system = new.system;
        known.tools = new.tools;
        Ok(())
    }

    /// Refuse a context the model can't take before calling it.
    fn check_size(&self, context: &TurnContext) -> Result<()> {
        let window = self.checks.window.unwrap_or(LARGEST_WINDOW);
        let start = crate::provider::visible_start(&context.history);
        let bytes = context.system.len()
            + serde_json::to_string(&context.tools).map_or(0, |t| t.len())
            + serde_json::to_string(&context.history[start..]).map_or(0, |h| h.len());
        let tokens = (bytes / 4) as u64;
        if tokens > window {
            return Err(anyhow!(
                "This thread's context (about {tokens} tokens) is larger than the model's \
                 window ({window} tokens). Pick a model with a larger window."
            ));
        }
        Ok(())
    }

    /// One turn command, retried while the host can't be reached, for as
    /// long as the lease is held for it.
    async fn call(&self, cmd: TurnCommand) -> Result<Value> {
        let started = Instant::now();
        let mut wait = self.retry.first;
        loop {
            match self.link.call(cmd.clone()).await {
                Ok(value) => return Ok(value),
                Err(e) if retryable(&e) && started.elapsed() + wait <= self.retry.hold => {
                    tracing::debug!("retrying a turn command: {e:#}");
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(self.retry.longest);
                }
                Err(e) => return Err(e),
            }
        }
    }
}

#[async_trait]
impl TurnHost for RemoteTurnHost {
    /// What's new on the host joins what's known. Called before each
    /// model call, so this is where the spending limit stops the turn.
    async fn context(&self, after: Option<u64>) -> Result<TurnContext> {
        if (self.checks.budget_reached)() {
            self.pause(PauseReason::Budget).await?;
            return Err(Paused(PauseReason::Budget).into());
        }
        let at = self.known.lock().expect("context lock").at;
        let answer = self
            .call(TurnCommand::TurnContext {
                lease: self.lease.clone(),
                after: at,
            })
            .await?;
        let new: TurnContext = serde_json::from_value(answer)
            .map_err(|e| invalid(&format!("The host sent a malformed context: {e}")))?;
        self.take_in(new)?;
        let whole = self.known.lock().expect("context lock").clone();
        self.check_size(&whole)?;
        Ok(match after {
            None => whole,
            Some(after) => {
                let from = usize::try_from(after)
                    .unwrap_or(usize::MAX)
                    .min(whole.history.len());
                TurnContext {
                    history: whole.history[from..].to_vec(),
                    ..whole
                }
            }
        })
    }

    async fn tool_call(&self, call: ToolCallRequest) -> Result<ToolCallResult> {
        let answer = self
            .call(TurnCommand::ToolCall {
                lease: self.lease.clone(),
                call,
            })
            .await?;
        serde_json::from_value(answer)
            .map_err(|e| invalid(&format!("The host sent a malformed tool result: {e}")))
    }

    async fn step(&self, mut step: Step) -> Result<()> {
        step.index += self.first_step;
        self.call(TurnCommand::Step {
            lease: self.lease.clone(),
            step,
        })
        .await
        .map(drop)
    }

    async fn refuse_call(&self, call_id: &str, error: &str) -> Result<()> {
        self.call(TurnCommand::RefuseCall {
            lease: self.lease.clone(),
            call_id: call_id.to_owned(),
            error: error.to_owned(),
        })
        .await
        .map(drop)
    }

    async fn goes_on(&self, reply: ReplyEnd) -> Result<bool> {
        let answer = self
            .call(TurnCommand::GoesOn {
                lease: self.lease.clone(),
                cut_off: reply == ReplyEnd::CutOff,
                empty: reply == ReplyEnd::Empty,
            })
            .await?;
        answer["goesOn"]
            .as_bool()
            .ok_or_else(|| invalid("The host's answer to goesOn isn't a yes or no"))
    }

    fn stream(&self, delta: StreamDelta) {
        self.link.stream(&self.lease, delta);
    }

    async fn pause(&self, reason: PauseReason) -> Result<()> {
        self.call(TurnCommand::PauseTurn {
            lease: self.lease.clone(),
            reason,
        })
        .await
        .map(drop)
    }

    async fn end(&self, end: TurnEnd) -> Result<()> {
        self.call(TurnCommand::EndTurn {
            lease: self.lease.clone(),
            stop: end,
        })
        .await
        .map(drop)
    }
}

/// A claim's answer. On the wire its context comes as a blob, which the
/// answer names as `{ "blob": n }`; an inline context is taken as it is.
async fn parse_claim(link: &dyn TurnLink, mut answer: Value) -> Result<TurnClaim> {
    if let Some(blob) = answer["context"]["blob"].as_u64() {
        let id =
            u32::try_from(blob).map_err(|_| invalid("The host named a blob that can't exist"))?;
        let bytes = link.blob(id).await?;
        answer["context"] = serde_json::from_slice(&bytes)
            .map_err(|e| invalid(&format!("The host's context isn't JSON: {e}")))?;
    }
    serde_json::from_value(answer)
        .map_err(|e| invalid(&format!("The host's claim is malformed: {e}")))
}

/// Lost connections and a host that's busy for a moment; never an answer
/// that the turn can't go on (`no_lease`, `conflict`, `forbidden`, …).
fn retryable(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<ChamberError>() {
        Some(e) => matches!(e.code, ErrorCode::Unreachable | ErrorCode::RateLimited),
        None => true,
    }
}

fn is_message(message: &Value) -> bool {
    matches!(message["role"].as_str(), Some("user" | "assistant"))
        && (message["content"].is_array() || message["content"].is_string())
}

fn is_tool(tool: &Value) -> bool {
    tool["name"].is_string()
}

fn invalid(message: &str) -> anyhow::Error {
    ChamberError::new(ErrorCode::Invalid, message).into()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;

    use bytes::Bytes;
    use serde_json::json;

    use super::*;
    use crate::protocol::{StreamedKind, Usage};

    /// A link that answers from a script and remembers what it was sent.
    #[derive(Default)]
    pub(crate) struct ScriptedLink {
        pub sent: Mutex<Vec<TurnCommand>>,
        pub answers: Mutex<VecDeque<Result<Value>>>,
        pub streamed: Mutex<Vec<(String, StreamDelta)>>,
        pub blobs: Mutex<Vec<Bytes>>,
    }

    impl ScriptedLink {
        pub fn answer(&self, answer: Result<Value>) {
            self.answers.lock().unwrap().push_back(answer);
        }

        pub fn sent(&self) -> Vec<TurnCommand> {
            self.sent.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl TurnLink for ScriptedLink {
        async fn call(&self, cmd: TurnCommand) -> Result<Value> {
            self.sent.lock().unwrap().push(cmd);
            self.answers
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(json!({})))
        }

        async fn blob(&self, id: u32) -> Result<Bytes> {
            self.blobs
                .lock()
                .unwrap()
                .get(id as usize)
                .cloned()
                .ok_or_else(|| anyhow!("no blob {id}"))
        }

        fn stream(&self, lease: &str, delta: StreamDelta) {
            self.streamed
                .lock()
                .unwrap()
                .push((lease.to_owned(), delta));
        }
    }

    fn user(text: &str) -> Value {
        json!({ "role": "user", "content": [{ "type": "text", "text": text }] })
    }

    fn context(history: Vec<Value>, at: u64) -> TurnContext {
        TurnContext {
            system: "You are Muon".into(),
            tools: vec![json!({ "name": "read_file", "input_schema": { "type": "object" } })],
            history,
            at,
        }
    }

    fn claim_answer(history: Vec<Value>) -> Value {
        let at = history.len() as u64;
        json!({ "lease": "l_1", "you": "m_sam", "context": context(history, at) })
    }

    fn quick() -> Retry {
        Retry {
            hold: Duration::from_secs(120),
            first: Duration::from_millis(500),
            longest: Duration::from_secs(30),
        }
    }

    async fn claimed(link: &Arc<ScriptedLink>, history: Vec<Value>) -> RemoteTurnHost {
        link.answer(Ok(claim_answer(history)));
        let claim = TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 2,
        };
        RemoteTurnHost::claim(link.clone(), claim, Checks::none(), quick())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn the_context_grows_with_what_the_host_appends() {
        let link = Arc::new(ScriptedLink::default());
        let host = claimed(&link, vec![user("hi")]).await;
        assert_eq!(host.lease, "l_1");

        let result = json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "c1", "content": "ok" }] });
        link.answer(Ok(
            serde_json::to_value(context(vec![result.clone()], 2)).unwrap()
        ));
        let whole = host.context(None).await.unwrap();
        assert_eq!(whole.history, vec![user("hi"), result.clone()]);
        assert_eq!(whole.at, 2);
        assert_eq!(
            link.sent()[1],
            TurnCommand::TurnContext {
                lease: "l_1".into(),
                after: 1
            }
        );

        link.answer(Ok(serde_json::to_value(context(Vec::new(), 2)).unwrap()));
        let since = host.context(Some(1)).await.unwrap();
        assert_eq!(since.history, vec![result]);

        // A host whose answer doesn't continue the history is refused.
        link.answer(Ok(
            serde_json::to_value(context(vec![user("x")], 7)).unwrap()
        ));
        let error = host.context(None).await.unwrap_err();
        let code = error.downcast_ref::<ChamberError>().unwrap().code;
        assert_eq!(code, ErrorCode::Invalid);
    }

    #[tokio::test]
    async fn a_context_given_as_a_blob_is_read_from_it() {
        let link = Arc::new(ScriptedLink::default());
        let whole = context(vec![user("hi")], 1);
        link.blobs
            .lock()
            .unwrap()
            .push(Bytes::from(serde_json::to_vec(&whole).unwrap()));
        link.answer(Ok(
            json!({ "lease": "l_1", "you": "m_sam", "context": { "blob": 0 } }),
        ));
        let claim = TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 1,
        };
        let host = RemoteTurnHost::claim(link.clone(), claim, Checks::none(), quick())
            .await
            .unwrap();
        assert_eq!(host.known.lock().unwrap().history, whole.history);
    }

    #[tokio::test]
    async fn other_accounts_provider_state_never_reaches_the_model() {
        let link = Arc::new(ScriptedLink::default());
        let mut ana = json!({ "role": "assistant", "content": [
            { "type": "thinking", "thinking": "hm", "signature": "ana-sig" },
            { "type": "text", "text": "Done" },
        ]});
        ana["content"]
            .as_array_mut()
            .unwrap()
            .push(provider_state::loop_marker(&"m_ana".into()));
        let host = claimed(&link, vec![user("hi"), ana]).await;
        link.answer(Ok(serde_json::to_value(context(Vec::new(), 2)).unwrap()));
        let whole = host.context(None).await.unwrap();
        let sent = serde_json::to_string(&whole.history).unwrap();
        assert!(!sent.contains("ana-sig"));
        assert!(sent.contains("Done"));
    }

    #[tokio::test]
    async fn an_unreachable_host_is_retried_for_as_long_as_the_lease_lasts() {
        let link = Arc::new(ScriptedLink::default());
        link.answer(Ok(claim_answer(vec![user("hi")])));
        let retry = Retry {
            hold: Duration::from_millis(300),
            first: Duration::from_millis(10),
            longest: Duration::from_millis(40),
        };
        let claim = TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 2,
        };
        let host = RemoteTurnHost::claim(link.clone(), claim, Checks::none(), retry)
            .await
            .unwrap();
        let ok = json!({ "ok": true, "content": "fine", "summary": "1 line" });
        link.answer(Err(anyhow!("connection reset")));
        link.answer(Err(
            ChamberError::new(ErrorCode::Unreachable, "resuming").into()
        ));
        link.answer(Ok(ok));
        let call = ToolCallRequest {
            call_id: "c1".into(),
            name: "read_file".into(),
            input: json!({}),
        };
        let started = Instant::now();
        let result = host.tool_call(call.clone()).await.unwrap();
        assert!(result.ok);
        assert!(started.elapsed() >= Duration::from_millis(30));
        // The same call each time, so the host runs it once.
        let calls: Vec<_> = link.sent()[1..].to_vec();
        assert_eq!(calls.len(), 3);
        assert!(
            calls
                .iter()
                .all(|c| matches!(c, TurnCommand::ToolCall { call: sent, .. } if sent == &call))
        );

        // Past the lease's grace it stops.
        for _ in 0..100 {
            link.answer(Err(anyhow!("connection refused")));
        }
        let started = Instant::now();
        assert!(host.step(step()).await.is_err());
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(200) && waited <= Duration::from_millis(350));

        // An answer that the turn can't go on isn't retried.
        link.answers.lock().unwrap().clear();
        link.answer(Err(super::super::lease::no_lease().into()));
        let before = link.sent().len();
        assert!(host.step(step()).await.is_err());
        assert_eq!(link.sent().len(), before + 1);
    }

    #[tokio::test]
    async fn steps_continue_the_numbering_of_an_earlier_claim() {
        let link = Arc::new(ScriptedLink::default());
        let mut answer = claim_answer(vec![user("hi")]);
        answer["step"] = json!(3);
        link.answer(Ok(answer));
        let claim = TurnCommand::ResumeTurn {
            agent_id: "t_1".into(),
        };
        let host = RemoteTurnHost::claim(link.clone(), claim, Checks::none(), quick())
            .await
            .unwrap();
        host.step(step()).await.unwrap();
        let TurnCommand::Step { step: sent, .. } = link.sent().last().unwrap().clone() else {
            panic!("not a step");
        };
        assert_eq!(sent.index, 3);
    }

    fn step() -> Step {
        Step {
            index: 0,
            content: vec![json!({ "type": "text", "text": "Done" })],
            model: "anthropic:claude".into(),
            usage: Usage::default(),
        }
    }

    #[tokio::test]
    async fn a_reached_spending_limit_pauses_the_turn_before_the_model_call() {
        let link = Arc::new(ScriptedLink::default());
        link.answer(Ok(claim_answer(vec![user("hi")])));
        let checks = Checks {
            budget_reached: Box::new(|| true),
            window: None,
        };
        let claim = TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 1,
        };
        let host = RemoteTurnHost::claim(link.clone(), claim, checks, quick())
            .await
            .unwrap();
        let error = host.context(None).await.unwrap_err();
        assert_eq!(
            error.downcast_ref::<Paused>(),
            Some(&Paused(PauseReason::Budget))
        );
        assert_eq!(
            link.sent().last().unwrap(),
            &TurnCommand::PauseTurn {
                lease: "l_1".into(),
                reason: PauseReason::Budget
            }
        );
    }

    #[tokio::test]
    async fn a_context_larger_than_the_window_is_refused_before_any_model_call() {
        let link = Arc::new(ScriptedLink::default());
        link.answer(Ok(claim_answer(vec![user(&"word ".repeat(10_000))])));
        let checks = Checks {
            budget_reached: Box::new(|| false),
            window: Some(1_000),
        };
        let claim = TurnCommand::ClaimTurn {
            agent_id: "t_1".into(),
            turn: 1,
        };
        let host = RemoteTurnHost::claim(link.clone(), claim, checks, quick())
            .await
            .unwrap();
        link.answer(Ok(serde_json::to_value(context(Vec::new(), 1)).unwrap()));
        let error = host.context(None).await.unwrap_err();
        assert!(error.to_string().contains("larger than the model's window"));
    }

    #[tokio::test]
    async fn deltas_go_one_way_with_the_lease() {
        let link = Arc::new(ScriptedLink::default());
        let host = claimed(&link, vec![user("hi")]).await;
        let delta = StreamDelta {
            kind: StreamedKind::Text,
            text: "Hel".into(),
        };
        host.stream(delta.clone());
        assert_eq!(
            link.streamed.lock().unwrap().clone(),
            vec![("l_1".to_owned(), delta)]
        );
    }
}
