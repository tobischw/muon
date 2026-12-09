//! This engine's agents as the agent loop sees them.

use std::sync::{Arc, Mutex};

use super::Inner;
use super::agent::Agent;
use super::compaction::ContextState;
use crate::preferences::keys;
use crate::protocol::{AgentEvent, AgentOptions, AgentStatus, RateLimit, Task, Usage};
use crate::provider::{Registry, ServerToolEvent, ServerToolRequest};
use muon_harness::{LoopAgent, LoopSettings};

/// One of this engine's agents, for one run of the loop.
pub(super) struct EngineLoopAgent<'a> {
    inner: &'a Arc<Inner>,
    agent: &'a Arc<Agent>,
}

impl<'a> EngineLoopAgent<'a> {
    pub(super) fn new(inner: &'a Arc<Inner>, agent: &'a Arc<Agent>) -> Self {
        Self { inner, agent }
    }
}

impl LoopAgent for EngineLoopAgent<'_> {
    fn id(&self) -> &str {
        &self.agent.info.id
    }

    fn options(&self) -> AgentOptions {
        self.agent.options()
    }

    fn providers(&self) -> Arc<Registry> {
        self.inner.providers()
    }

    /// Read from settings.json on every call, so edits apply at the next step.
    fn settings(&self) -> LoopSettings {
        let prefs = self.inner.prefs();
        LoopSettings {
            cache_duration: prefs.str(keys::CACHE_DURATION).to_owned(),
            compact_at_tokens: prefs.u64(keys::COMPACT_AT_TOKENS),
            smart_compaction: prefs.bool(keys::SMART_COMPACTION),
            smart_models: prefs.bool(keys::SMART_MODELS),
            show_reasoning: prefs.bool(keys::SHOW_REASONING),
        }
    }

    fn server_tools(&self) -> Vec<ServerToolRequest> {
        self.inner.provider_tool_requests(self.agent)
    }

    fn context(&self) -> &Mutex<ContextState> {
        &self.agent.context
    }

    fn tasks(&self) -> Vec<Task> {
        self.inner
            .tasks
            .get(&self.inner.emitter, &self.agent.info.id)
    }

    fn forget_reads(&self) {
        self.agent.reads.reset();
    }

    fn set_status(&self, status: AgentStatus, activity: Option<String>) {
        self.agent.set_status(&self.inner.emitter, status, activity);
    }

    fn emit(&self, event: AgentEvent) {
        self.agent.emit(&self.inner.emitter, event);
    }

    fn server_tool(&self, event: ServerToolEvent) {
        self.inner.show_server_tool(self.agent, event);
    }

    fn provider_replied(&self, provider: &str, rate_limits: &[RateLimit]) {
        self.inner.record_rate_limits(provider, rate_limits);
        self.inner.refresh_balances(Some(provider));
    }

    fn model_call(&self, model: &str, duration_ms: u64, usage: &Usage, error: Option<&str>) {
        self.agent.emit(
            &self.inner.emitter,
            AgentEvent::ModelCall {
                model: model.to_owned(),
                duration_ms,
                usage: *usage,
                error: error.map(str::to_owned),
            },
        );
    }
}
