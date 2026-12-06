//! What a relay allows (docs/multiplayer/protocol.md §3.7): connections
//! per host id, bytes per minute, idle timeouts and pending connections per
//! client IP address. Counting and the byte budget are here; the relay
//! applies them.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use tokio::time::Instant;

/// The limits one relay enforces. The defaults suit a small VPS shared by
/// a few hosts.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Client connections to one host id at once, waiting or joined.
    pub connections_per_host: usize,
    /// Bytes all of one host id's connections may pass per minute, both
    /// directions together. Over it, traffic is slowed, not dropped.
    pub bytes_per_minute: u64,
    /// A joined connection or a registration with no traffic for this long
    /// is closed. Chamber pings after 20 s of silence, so a live session is
    /// never this quiet.
    pub idle: Duration,
    /// Client connections from one IP address waiting for their host.
    pub pending_per_ip: usize,
    /// How long a host has to accept a connection, and to answer a
    /// challenge (§12.9).
    pub answer_within: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connections_per_host: 32,
            bytes_per_minute: 256 * 1024 * 1024,
            idle: Duration::from_secs(90),
            pending_per_ip: 8,
            answer_within: Duration::from_secs(10),
        }
    }
}

/// How many of something each key holds, up to a cap. A [`Slot`] is one
/// of them, given back when it's dropped.
pub struct Counter<K: Eq + Hash + Clone> {
    cap: usize,
    counts: Arc<Mutex<HashMap<K, usize>>>,
}

impl<K: Eq + Hash + Clone> Counter<K> {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            counts: Arc::default(),
        }
    }

    /// One more for `key`, or `None` at the cap.
    pub fn take(&self, key: &K) -> Option<Slot<K>> {
        let mut counts = self.counts.lock().expect("counter lock");
        let count = counts.entry(key.clone()).or_default();
        if *count >= self.cap {
            return None;
        }
        *count += 1;
        Some(Slot {
            key: key.clone(),
            counts: self.counts.clone(),
        })
    }

    #[cfg(test)]
    fn count(&self, key: &K) -> usize {
        let counts = self.counts.lock().expect("counter lock");
        counts.get(key).copied().unwrap_or_default()
    }
}

/// One counted thing; dropping it gives it back.
pub struct Slot<K: Eq + Hash + Clone> {
    key: K,
    counts: Arc<Mutex<HashMap<K, usize>>>,
}

impl<K: Eq + Hash + Clone> Drop for Slot<K> {
    fn drop(&mut self) {
        let mut counts = self.counts.lock().expect("counter lock");
        if let Some(count) = counts.get_mut(&self.key) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.key);
            }
        }
    }
}

/// Bytes one host id's connections may pass: a minute's worth at once,
/// refilled continuously. Spending more than there is goes into debt,
/// which the caller waits off before sending.
#[derive(Debug)]
pub struct ByteBudget {
    per_minute: f64,
    available: f64,
    at: Instant,
}

impl ByteBudget {
    pub fn new(per_minute: u64) -> Self {
        Self {
            per_minute: per_minute as f64,
            available: per_minute as f64,
            at: Instant::now(),
        }
    }

    /// Spend `bytes`; answers how long to wait before passing them on.
    pub fn spend(&mut self, bytes: usize) -> Duration {
        let now = Instant::now();
        let refilled = now.duration_since(self.at).as_secs_f64() * self.per_minute / 60.0;
        self.available = (self.available + refilled).min(self.per_minute);
        self.at = now;
        self.available -= bytes as f64;
        if self.available >= 0.0 {
            return Duration::ZERO;
        }
        Duration::from_secs_f64(-self.available * 60.0 / self.per_minute)
    }
}

/// Each host id's byte budget, shared by its connections and forgotten
/// once none of them is open.
pub struct Budgets {
    per_minute: u64,
    live: Mutex<HashMap<String, Weak<Mutex<ByteBudget>>>>,
}

impl Budgets {
    pub fn new(per_minute: u64) -> Self {
        Self {
            per_minute,
            live: Mutex::default(),
        }
    }

    pub fn of(&self, host: &str) -> Arc<Mutex<ByteBudget>> {
        let mut live = self.live.lock().expect("budgets lock");
        if let Some(budget) = live.get(host).and_then(Weak::upgrade) {
            return budget;
        }
        live.retain(|_, budget| budget.strong_count() > 0);
        let budget = Arc::new(Mutex::new(ByteBudget::new(self.per_minute)));
        live.insert(host.to_owned(), Arc::downgrade(&budget));
        budget
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_counter_stops_at_its_cap_and_slots_give_back() {
        let counter = Counter::new(2);
        let a = counter.take(&"h_a").unwrap();
        let _b = counter.take(&"h_a").unwrap();
        assert!(counter.take(&"h_a").is_none(), "at the cap");
        let _other = counter.take(&"h_b").expect("keys are separate");
        drop(a);
        assert_eq!(counter.count(&"h_a"), 1);
        assert!(counter.take(&"h_a").is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_budget_passes_a_minutes_worth_then_slows_traffic_down() {
        let mut budget = ByteBudget::new(6_000);
        assert_eq!(budget.spend(6_000), Duration::ZERO);
        // 100 bytes a second from here on.
        assert_eq!(budget.spend(500), Duration::from_secs(5));
        tokio::time::advance(Duration::from_secs(5)).await;
        assert_eq!(budget.spend(100), Duration::from_secs(1));
        tokio::time::advance(Duration::from_secs(61)).await;
        assert_eq!(
            budget.spend(6_000),
            Duration::ZERO,
            "refilled, to a minute's worth"
        );
        assert!(budget.spend(1) > Duration::ZERO, "but no more");
    }

    #[test]
    fn a_host_ids_connections_share_one_budget_until_they_close() {
        let budgets = Budgets::new(1_000);
        let first = budgets.of("h_a");
        let second = budgets.of("h_a");
        assert!(Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &budgets.of("h_b")));
        first.lock().unwrap().spend(1_000);
        drop((first, second));
        let fresh = budgets.of("h_a");
        assert_eq!(fresh.lock().unwrap().spend(1_000), Duration::ZERO);
    }
}
