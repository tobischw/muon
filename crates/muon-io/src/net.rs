//! Retrying network requests: telling a network that can't be reached from a
//! server that failed, and how long to back off before trying again.

use std::error::Error as _;
use std::io::ErrorKind;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

/// The longest `Retry-After` honored. A server asking for more gets tried
/// again after this; one that's still not ready ends the run soon enough.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);

/// How failures are retried. There are two budgets: a server error or a
/// broken stream gets `max_retries` more tries; a network that can't be
/// reached is waited out for up to `outage_limit`, since it usually comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    pub max_retries: u32,
    /// The first wait; it doubles with every try, up to `max_delay`.
    pub base_delay: Duration,
    pub max_delay: Duration,
    pub outage_limit: Duration,
}

impl RetryPolicy {
    /// For model calls and other work someone is waiting on.
    #[cfg(not(any(test, feature = "testing")))]
    pub const STANDARD: Self = Self {
        max_retries: 4,
        base_delay: Duration::from_secs(1),
        max_delay: Duration::from_secs(30),
        outage_limit: Duration::from_secs(300),
    };
    /// Tests wait milliseconds, not minutes: this crate's own, and those of the crates that
    /// enable its `testing` feature (`cfg(test)` holds only in this crate's).
    #[cfg(any(test, feature = "testing"))]
    pub const STANDARD: Self = Self {
        max_retries: 4,
        base_delay: Duration::from_millis(2),
        max_delay: Duration::from_millis(30),
        outage_limit: Duration::from_millis(400),
    };

    /// For background fetches whose cached result stays in use meanwhile:
    /// a couple of quick tries, no waiting out an outage.
    pub const fn quick(self) -> Self {
        Self {
            max_retries: 2,
            outage_limit: Duration::ZERO,
            ..self
        }
    }

    fn backoff(&self, tries: u32) -> Duration {
        let factor = 1u32.checked_shl(tries.min(16)).unwrap_or(u32::MAX);
        self.base_delay.saturating_mul(factor).min(self.max_delay)
    }
}

/// What kind of failure a try ended with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The request never reached the server: DNS, refused, reset, no route,
    /// a TLS handshake that timed out.
    Offline,
    /// The server answered with a retryable error (408, 409, 429, 5xx), or
    /// the response broke off.
    Transient,
}

/// The next wait in a run of retries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    pub delay: Duration,
    /// Retrying because the network is down, not because the server failed.
    pub offline: bool,
}

/// One run of retries against `policy`.
pub struct Retries {
    policy: RetryPolicy,
    transient: u32,
    offline: u32,
    /// When the current run of `Offline` failures began.
    outage_since: Option<Instant>,
}

impl Retries {
    pub fn new(policy: RetryPolicy) -> Self {
        Self {
            policy,
            transient: 0,
            offline: 0,
            outage_since: None,
        }
    }

    /// Server errors and broken streams retried so far.
    pub fn transient(&self) -> u32 {
        self.transient
    }

    pub fn policy(&self) -> RetryPolicy {
        self.policy
    }

    /// The wait before trying again after `failure`, or `None` once its budget
    /// is spent. `retry_after` is the server's `Retry-After`, if it sent one.
    pub fn next(&mut self, failure: Failure, retry_after: Option<Duration>) -> Option<Wait> {
        match failure {
            Failure::Offline => {
                let since = *self.outage_since.get_or_insert_with(Instant::now);
                let remaining = self.policy.outage_limit.checked_sub(since.elapsed())?;
                if remaining.is_zero() {
                    return None;
                }
                self.offline += 1;
                Some(Wait {
                    delay: self.policy.backoff(self.offline).min(remaining),
                    offline: true,
                })
            }
            Failure::Transient => {
                // The server answered, so the network is back.
                self.outage_since = None;
                self.offline = 0;
                if self.transient == self.policy.max_retries {
                    return None;
                }
                self.transient += 1;
                Some(Wait {
                    delay: retry_after
                        .map(|wait| wait.min(MAX_RETRY_AFTER))
                        .unwrap_or_else(|| self.policy.backoff(self.transient)),
                    offline: false,
                })
            }
        }
    }
}

/// Whether an HTTP status is worth retrying: a timeout, a conflict, rate
/// limiting or a server error.
pub fn is_retryable_status(status: u16) -> bool {
    matches!(status, 408 | 409 | 429 | 500..=599)
}

/// Whether a request failed before reaching the server.
pub fn is_offline(error: &reqwest::Error) -> bool {
    if error.is_connect() {
        return true;
    }
    let mut source = error.source();
    while let Some(cause) = source {
        if let Some(io) = cause.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                ErrorKind::ConnectionRefused
                    | ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::NotConnected
                    | ErrorKind::NetworkUnreachable
                    | ErrorKind::HostUnreachable
                    | ErrorKind::NetworkDown
                    | ErrorKind::BrokenPipe
            )
        {
            return true;
        }
        source = cause.source();
    }
    false
}

/// What went wrong, in the words of the innermost cause: reqwest's own
/// message ("error sending request") hides "Connection refused".
pub fn describe(error: &reqwest::Error) -> String {
    let mut deepest = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        deepest = cause.to_string();
        source = cause.source();
    }
    deepest
}

/// Sleep `delay` unless `cancel` fires first; false when it did.
pub async fn wait(delay: Duration, cancel: &CancellationToken) -> bool {
    tokio::select! {
        _ = cancel.cancelled() => false,
        _ = tokio::time::sleep(delay) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: RetryPolicy = RetryPolicy {
        max_retries: 2,
        base_delay: Duration::from_secs(1),
        max_delay: Duration::from_secs(30),
        outage_limit: Duration::from_secs(300),
    };

    #[test]
    fn server_errors_get_a_fixed_number_of_doubling_tries() {
        let mut retries = Retries::new(POLICY);
        let delays: Vec<_> = (0..3)
            .map(|_| retries.next(Failure::Transient, None).map(|w| w.delay))
            .collect();
        assert_eq!(
            delays,
            [
                Some(Duration::from_secs(2)),
                Some(Duration::from_secs(4)),
                None
            ]
        );
    }

    #[test]
    fn retry_after_wins_over_the_backoff() {
        let mut retries = Retries::new(POLICY);
        let wait = retries.next(Failure::Transient, Some(Duration::from_secs(7)));
        assert_eq!(wait.unwrap().delay, Duration::from_secs(7));
    }

    #[test]
    fn retry_after_is_capped() {
        let mut retries = Retries::new(POLICY);
        let wait = retries.next(Failure::Transient, Some(Duration::from_secs(3600)));
        assert_eq!(wait.unwrap().delay, MAX_RETRY_AFTER);
    }

    #[test]
    fn an_outage_is_waited_out_with_capped_backoff_and_no_try_limit() {
        let mut retries = Retries::new(POLICY);
        let delays: Vec<_> = (0..8)
            .map(|_| retries.next(Failure::Offline, None).unwrap())
            .collect();
        assert!(delays.iter().all(|w| w.offline));
        assert_eq!(delays[0].delay, Duration::from_secs(2));
        assert_eq!(delays[7].delay, Duration::from_secs(30));
        assert_eq!(retries.transient(), 0, "outages don't spend the try budget");
    }

    #[test]
    fn an_outage_ends_at_its_time_limit() {
        let short = RetryPolicy {
            outage_limit: Duration::from_millis(20),
            ..POLICY
        };
        let mut retries = Retries::new(short);
        let first = retries.next(Failure::Offline, None).unwrap();
        assert!(first.delay <= Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(25));
        assert_eq!(retries.next(Failure::Offline, None), None);
    }

    #[test]
    fn quick_retries_never_wait_out_an_outage() {
        let mut retries = Retries::new(POLICY.quick());
        assert_eq!(retries.next(Failure::Offline, None), None);
        assert!(retries.next(Failure::Transient, None).is_some());
    }

    #[test]
    fn classifies_only_the_statuses_worth_retrying() {
        for status in [408, 409, 429, 500, 502, 503, 529] {
            assert!(is_retryable_status(status), "{status}");
        }
        for status in [400, 401, 403, 404, 422] {
            assert!(!is_retryable_status(status), "{status}");
        }
    }

    #[tokio::test]
    async fn a_refused_connection_is_offline() {
        // Bind then drop, so nothing listens on the port.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let error = reqwest::get(format!("http://127.0.0.1:{port}/"))
            .await
            .unwrap_err();
        assert!(is_offline(&error));
        assert!(describe(&error).to_lowercase().contains("refused"));
    }

    #[tokio::test]
    async fn wait_ends_early_when_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let started = Instant::now();
        assert!(!wait(Duration::from_secs(60), &cancel).await);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
