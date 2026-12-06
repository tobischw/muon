//! Rate limits (docs/multiplayer/protocol.md §10.5): token buckets, alone
//! or keyed by who is asking (an IP address, a session, a member).

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

use tokio::time::Instant;

/// `burst` at once, refilled at `burst` per `period`. "20 per minute" is
/// `Rate::new(20, minute)`; "50 a second, bursts of 200" is a bucket of
/// 200 refilled at 50 a second, `Rate::new(50, second).burst(200)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    burst: f64,
    per_second: f64,
}

impl Rate {
    pub fn new(count: u32, period: Duration) -> Self {
        Self {
            burst: f64::from(count),
            per_second: f64::from(count) / period.as_secs_f64(),
        }
    }

    pub fn burst(self, burst: u32) -> Self {
        Self {
            burst: f64::from(burst),
            ..self
        }
    }
}

const MINUTE: Duration = Duration::from_secs(60);

/// The defaults of §10.5 that the session layer and the host enforce.
pub mod defaults {
    use super::*;

    /// Handshakes per IP address, before authentication.
    pub fn handshakes() -> Rate {
        Rate::new(20, MINUTE)
    }

    /// `redeem` attempts per IP address: 5 a minute, and 30 a day.
    pub fn redeems() -> [Rate; 2] {
        [
            Rate::new(5, MINUTE),
            Rate::new(30, Duration::from_secs(24 * 3600)),
        ]
    }

    /// Commands per session: 50 a second, bursts of 200.
    pub fn commands() -> Rate {
        Rate::new(50, Duration::from_secs(1)).burst(200)
    }

    /// Messages to agents per member.
    pub fn messages() -> Rate {
        Rate::new(30, MINUTE)
    }

    /// New threads per member.
    pub fn threads() -> Rate {
        Rate::new(60, Duration::from_secs(3600))
    }

    /// Presence updates per device (extras are dropped, not refused).
    pub fn presence() -> Rate {
        Rate::new(10, Duration::from_secs(1))
    }

    /// Tool calls per turn in `members` mode.
    pub fn tool_calls() -> Rate {
        Rate::new(20, Duration::from_secs(1))
    }

    /// `stream` deltas forwarded per turn.
    pub fn stream_deltas() -> Rate {
        Rate::new(20, Duration::from_secs(1))
    }

    /// Picture changes per member (`setAvatar`).
    pub fn avatar_changes() -> Rate {
        Rate::new(10, Duration::from_secs(3600))
    }

    /// Pictures read per member (`readAvatar`); clients keep what they read.
    pub fn avatar_reads() -> Rate {
        Rate::new(120, MINUTE)
    }
}

/// One token bucket. Starts full.
#[derive(Debug, Clone)]
pub struct Bucket {
    rate: Rate,
    tokens: f64,
    at: Instant,
}

impl Bucket {
    pub fn new(rate: Rate) -> Self {
        Self {
            rate,
            tokens: rate.burst,
            at: Instant::now(),
        }
    }

    /// Take one token, or say how long until one is there.
    pub fn take(&mut self) -> Result<(), Duration> {
        self.refill();
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return Ok(());
        }
        let missing = 1.0 - self.tokens;
        Err(Duration::from_secs_f64(missing / self.rate.per_second))
    }

    /// Whether it's full again, so a keyed limiter can forget it.
    fn is_full(&mut self) -> bool {
        self.refill();
        self.tokens >= self.rate.burst
    }

    fn refill(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.rate.per_second).min(self.rate.burst);
        self.at = now;
    }
}

/// Several rates that all apply ("5 a minute and 30 a day"), one bucket
/// set per key. Full buckets are forgotten, so a flood of keys that each
/// ask once doesn't grow it for good.
#[derive(Debug)]
pub struct Limiter<K> {
    rates: Vec<Rate>,
    buckets: HashMap<K, Vec<Bucket>>,
}

impl<K: Eq + Hash + Clone> Limiter<K> {
    pub fn new(rates: impl IntoIterator<Item = Rate>) -> Self {
        Self {
            rates: rates.into_iter().collect(),
            buckets: HashMap::new(),
        }
    }

    /// Take one token for `key` from every rate, or none if any is empty:
    /// then the longest wait.
    pub fn take(&mut self, key: &K) -> Result<(), Duration> {
        if self.buckets.len() > 4096 {
            self.buckets
                .retain(|_, buckets| !buckets.iter_mut().all(Bucket::is_full));
        }
        let rates = &self.rates;
        let buckets = self
            .buckets
            .entry(key.clone())
            .or_insert_with(|| rates.iter().map(|rate| Bucket::new(*rate)).collect());
        let mut waits = Vec::new();
        for bucket in buckets.iter_mut() {
            let mut probe = bucket.clone();
            if let Err(wait) = probe.take() {
                waits.push(wait);
            }
        }
        if let Some(wait) = waits.into_iter().max() {
            return Err(wait);
        }
        for bucket in buckets.iter_mut() {
            bucket.take().expect("probed above");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_bucket_allows_its_burst_then_refills() {
        let mut bucket = Bucket::new(Rate::new(50, Duration::from_secs(1)).burst(200));
        for _ in 0..200 {
            bucket.take().unwrap();
        }
        let wait = bucket.take().unwrap_err();
        assert_eq!(wait, Duration::from_millis(20));
        tokio::time::advance(Duration::from_millis(100)).await;
        for _ in 0..5 {
            bucket.take().unwrap();
        }
        assert!(bucket.take().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn every_rate_applies_and_keys_are_separate() {
        let mut redeems = Limiter::new(defaults::redeems());
        let (a, b) = ("10.0.0.1", "10.0.0.2");
        for _ in 0..5 {
            redeems.take(&a).unwrap();
        }
        assert!(redeems.take(&a).is_err());
        redeems.take(&b).unwrap();

        // The minute refills; the day doesn't, after 30.
        for _ in 0..5 {
            tokio::time::advance(MINUTE).await;
            for _ in 0..5 {
                redeems.take(&a).unwrap();
            }
        }
        tokio::time::advance(MINUTE).await;
        let wait = redeems.take(&a).unwrap_err();
        assert!(wait > Duration::from_secs(60), "{wait:?}");
    }
}
