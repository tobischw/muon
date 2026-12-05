//! What providers say about the room that is left: rate limits from the
//! headers of replies, and credit from balance endpoints. Kept in memory for
//! Settings and sent as `ProviderLimitsChanged`; never persisted, because
//! the values are stale minutes later.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::{Engine, Inner};
use crate::protocol::{EngineEvent, Millis, ProviderLimits, RateLimit, now_ms};

/// Ask a provider for its credit at most this often.
const BALANCE_INTERVAL: Millis = 30_000;

#[derive(Default)]
pub(super) struct LimitsStore(Mutex<State>);

#[derive(Default)]
struct State {
    by_provider: HashMap<String, ProviderLimits>,
    /// When each provider's credit was last asked for.
    balance_asked: HashMap<String, Millis>,
}

impl LimitsStore {
    /// Change one provider's entry and return a copy of it.
    fn update(
        &self,
        provider_id: &str,
        change: impl FnOnce(&mut ProviderLimits),
    ) -> ProviderLimits {
        let mut state = self.0.lock().expect("limits lock");
        let entry = state
            .by_provider
            .entry(provider_id.to_owned())
            .or_insert_with(|| ProviderLimits {
                provider_id: provider_id.to_owned(),
                ..ProviderLimits::default()
            });
        change(entry);
        entry.clone()
    }

    /// Whether to ask `provider_id` for its credit now. Marks it asked.
    fn should_ask_balance(&self, provider_id: &str, now: Millis) -> bool {
        let mut state = self.0.lock().expect("limits lock");
        let last = state.balance_asked.get(provider_id).copied();
        if last.is_some_and(|last| now.saturating_sub(last) < BALANCE_INTERVAL) {
            return false;
        }
        state.balance_asked.insert(provider_id.to_owned(), now);
        true
    }

    pub(super) fn all(&self) -> Vec<ProviderLimits> {
        let state = self.0.lock().expect("limits lock");
        let mut all: Vec<_> = state.by_provider.values().cloned().collect();
        all.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
        all
    }
}

impl Inner {
    /// Keep the rate limits that a reply from `provider_id` reported.
    pub(super) fn record_rate_limits(&self, provider_id: &str, rate_limits: &[RateLimit]) {
        if rate_limits.is_empty() {
            return;
        }
        let limits = self.provider_limits.update(provider_id, |entry| {
            entry.rate_limits = rate_limits.to_vec();
            entry.rate_limits_at = Some(now_ms());
        });
        self.emitter
            .engine_event(EngineEvent::ProviderLimitsChanged { limits });
    }

    /// Ask for the credit of every provider with a balance endpoint, or
    /// just `only`, in the background. Providers asked in the last 30
    /// seconds are skipped.
    pub(super) fn refresh_balances(self: &Arc<Self>, only: Option<&str>) {
        for (id, provider) in self.providers().with_balance(only) {
            if !self.provider_limits.should_ask_balance(&id, now_ms()) {
                continue;
            }
            let inner = Arc::downgrade(self);
            self.runtime.spawn(async move {
                let result = provider.balance().await;
                let Some(inner) = inner.upgrade() else { return };
                let limits = inner.provider_limits.update(&id, |entry| match result {
                    Ok(balance) => {
                        entry.balance = balance;
                        entry.balance_at = Some(now_ms());
                        entry.balance_error = None;
                    }
                    Err(e) => entry.balance_error = Some(e.to_string()),
                });
                inner
                    .emitter
                    .engine_event(EngineEvent::ProviderLimitsChanged { limits });
            });
        }
    }
}

impl Engine {
    /// What every provider has said so far. Also asks for fresh credit;
    /// it arrives as `ProviderLimitsChanged`.
    pub fn provider_limits(&self) -> Vec<ProviderLimits> {
        self.inner.refresh_balances(None);
        self.inner.provider_limits.all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_credit_at_most_every_interval() {
        let store = LimitsStore::default();
        assert!(store.should_ask_balance("openrouter", 1_000));
        assert!(!store.should_ask_balance("openrouter", 1_000 + BALANCE_INTERVAL - 1));
        assert!(store.should_ask_balance("other", 1_001));
        assert!(store.should_ask_balance("openrouter", 1_000 + BALANCE_INTERVAL));
    }
}
