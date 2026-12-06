//! A person suggests a layout to everyone in a shared project
//! (docs/multiplayer/protocol.md §12.6, `shareLayout`). Like an agent's
//! `suggest_layout`, it only suggests: a `LayoutShared` event in the thread,
//! whose `by` says who, that each person's Muon offers them. Dock layouts
//! are per person (§5.1), so nobody's changes without their own click.

use anyhow::Result;

use super::Engine;
use super::emitter::ACTOR;
use super::suggest_layout::{MAX_TITLE_CHARS, tidy};
use crate::chamber::{ChamberError, ErrorCode};
use crate::layout;
use crate::protocol::{AgentEvent, LayoutSpec, LayoutSuggestion, Millis, now_ms};
use crate::runners::auth::not_found;

/// One person's suggestions in a project come at most this often: each one
/// stays on everyone's screen until they answer it.
const SHARE_GAP_MS: Millis = 10_000;

impl Engine {
    /// Records `spec`, named `title`, in `agent_id`'s thread as the caller's
    /// suggestion to everyone in its project.
    pub fn share_layout(&self, agent_id: &str, title: &str, spec: LayoutSpec) -> Result<()> {
        let inner = &self.inner;
        let info = inner.emitter.info_of(agent_id).ok_or_else(not_found)?;
        let problems = layout::problems(&spec);
        if !problems.is_empty() {
            let message = format!("Fix the layout: {}.", layout::describe_problems(&problems));
            return Err(ChamberError::new(ErrorCode::Invalid, message).into());
        }
        let title = tidy(title, MAX_TITLE_CHARS);
        if title.is_empty() {
            return Err(ChamberError::new(ErrorCode::Invalid, "Name the layout.").into());
        }
        let by = ACTOR.try_with(Clone::clone).ok();
        if shared_lately(self, &by, &info.project_id) {
            return Err(ChamberError::new(
                ErrorCode::RateLimited,
                "You just suggested a layout. Try again in a moment.",
            )
            .into());
        }
        let suggestion = LayoutSuggestion {
            id: format!("ls_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
            profile: None,
            spec: Some(spec),
            title,
            reason: String::new(),
        };
        let thread = info.root_id;
        inner
            .emitter
            .emit(&thread, &thread, AgentEvent::LayoutShared { suggestion });
        Ok(())
    }
}

/// Whether `by` suggested a layout in `project` less than [`SHARE_GAP_MS`] ago.
fn shared_lately(engine: &Engine, by: &Option<String>, project: &str) -> bool {
    let emitter = &engine.inner.emitter;
    let since = now_ms().saturating_sub(SHARE_GAP_MS);
    let recent: Vec<String> = emitter.read(|events| {
        events
            .iter()
            .rev()
            .take_while(|e| e.at >= since)
            .filter(|e| matches!(e.event, AgentEvent::LayoutShared { .. }) && &e.by == by)
            .map(|e| e.agent_id.clone())
            .collect()
    });
    recent.iter().any(|thread| {
        emitter
            .info_of(thread)
            .is_some_and(|info| info.project_id == project)
    })
}
