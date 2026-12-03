use std::time::{SystemTime, UNIX_EPOCH};

/// Retry policy with exponential backoff + jitter.
#[derive(Debug, Clone)]
pub struct RetryPolicy {
    /// Maximum number of attempts per chunk (1 = no retry). `0` means retry forever.
    pub max_attempts: u32,
    /// Base backoff in milliseconds.
    pub base_ms: u64,
    /// Maximum backoff in milliseconds.
    pub max_ms: u64,
    /// Add random jitter in `[0, backoff/2]`.
    pub jitter: bool,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy { max_attempts: 5, base_ms: 500, max_ms: 30_000, jitter: true }
    }
}

impl RetryPolicy {
    /// Compute backoff delay before retry `attempt` (1-based: first retry after attempt 1).
    /// `server_hint_ms` (e.g. `Retry-After`) wins if it is larger.
    pub fn backoff_ms(&self, attempt: u32, server_hint_ms: Option<u64>) -> u64 {
        let exp = self.base_ms.saturating_mul(1u64 << attempt.saturating_sub(1).min(20));
        let mut d = exp.min(self.max_ms);
        if self.jitter {
            d = d.saturating_add(pseudo_random(d / 2 + 1));
        }
        if let Some(hint) = server_hint_ms {
            d = d.max(hint);
        }
        d
    }

    /// Whether another attempt is allowed given `attempts_so_far` (1-based count of attempts already made).
    pub fn should_retry(&self, attempts_so_far: u32) -> bool {
        self.max_attempts == 0 || attempts_so_far < self.max_attempts
    }
}

/// Cheap non-crypto randomness in `[0, n)` derived from the wall clock.
fn pseudo_random(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
        .unwrap_or(0x9E3779B97F4A7C15);
    // SplitMix64
    let mut z = nanos.wrapping_add(0x9E3779B97F4A7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^= z >> 31;
    z % n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        let p = RetryPolicy { max_attempts: 10, base_ms: 100, max_ms: 1000, jitter: false };
        assert_eq!(p.backoff_ms(1, None), 100);
        assert_eq!(p.backoff_ms(2, None), 200);
        assert_eq!(p.backoff_ms(3, None), 400);
        assert_eq!(p.backoff_ms(4, None), 800);
        assert_eq!(p.backoff_ms(5, None), 1000); // capped
        assert_eq!(p.backoff_ms(10, None), 1000);
    }

    #[test]
    fn server_hint_wins() {
        let p = RetryPolicy { max_attempts: 5, base_ms: 100, max_ms: 1000, jitter: false };
        assert_eq!(p.backoff_ms(1, Some(5000)), 5000);
    }

    #[test]
    fn should_retry_respects_max() {
        let p = RetryPolicy { max_attempts: 3, base_ms: 1, max_ms: 1, jitter: false };
        assert!(p.should_retry(1));
        assert!(p.should_retry(2));
        assert!(!p.should_retry(3));
        let inf = RetryPolicy { max_attempts: 0, base_ms: 1, max_ms: 1, jitter: false };
        assert!(inf.should_retry(1000));
    }
}
