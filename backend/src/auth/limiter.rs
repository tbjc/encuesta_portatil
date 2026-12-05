use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_FAILURES: u32 = 5;
const WINDOW: Duration = Duration::from_secs(15 * 60);
const BLOCK: Duration = Duration::from_secs(15 * 60);
const MAX_ENTRIES: usize = 10_000;

#[derive(Default)]
struct Entry {
    failures: u32,
    window_start: Option<Instant>,
    blocked_until: Option<Instant>,
}

#[derive(Default)]
pub struct LoginLimiter {
    entries: Mutex<HashMap<String, Entry>>,
}

impl LoginLimiter {
    pub fn allow(&self, keys: &[String]) -> bool {
        self.allow_at(keys, Instant::now())
    }

    pub fn record_failure(&self, keys: &[String]) {
        self.record_failure_at(keys, Instant::now());
    }

    pub fn clear(&self, keys: &[String]) {
        let mut entries = self.entries.lock().expect("limiter envenenado");
        for key in keys {
            entries.remove(key);
        }
    }

    fn allow_at(&self, keys: &[String], now: Instant) -> bool {
        let entries = self.entries.lock().expect("limiter envenenado");
        keys.iter().all(|key| {
            entries
                .get(key)
                .and_then(|entry| entry.blocked_until)
                .is_none_or(|blocked_until| blocked_until <= now)
        })
    }

    fn record_failure_at(&self, keys: &[String], now: Instant) {
        let mut entries = self.entries.lock().expect("limiter envenenado");
        if entries.len() > MAX_ENTRIES {
            entries.retain(|_, entry| {
                entry
                    .blocked_until
                    .is_some_and(|blocked_until| blocked_until > now)
                    || entry
                        .window_start
                        .is_some_and(|start| now.duration_since(start) < WINDOW)
            });
        }

        for key in keys {
            let entry = entries.entry(key.clone()).or_default();
            let window_start = entry.window_start.get_or_insert(now);
            if now.duration_since(*window_start) >= WINDOW {
                *window_start = now;
                entry.failures = 0;
            }
            entry.failures += 1;
            if entry.failures >= MAX_FAILURES {
                entry.blocked_until = Some(now + BLOCK);
                entry.failures = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<String> {
        vec!["ip:127.0.0.1".to_string(), "user:admin".to_string()]
    }

    #[test]
    fn blocks_after_five_failures_and_expires() {
        let limiter = LoginLimiter::default();
        let keys = keys();
        let now = Instant::now();

        for _ in 0..MAX_FAILURES - 1 {
            limiter.record_failure_at(&keys, now);
        }
        assert!(limiter.allow_at(&keys, now));

        limiter.record_failure_at(&keys, now);
        assert!(!limiter.allow_at(&keys, now));
        assert!(!limiter.allow_at(&keys, now + BLOCK - Duration::from_secs(1)));
        assert!(limiter.allow_at(&keys, now + BLOCK + Duration::from_secs(1)));
    }

    #[test]
    fn success_clears_failures() {
        let limiter = LoginLimiter::default();
        let keys = keys();
        let now = Instant::now();

        for _ in 0..MAX_FAILURES - 1 {
            limiter.record_failure_at(&keys, now);
        }
        limiter.clear(&keys);
        limiter.record_failure_at(&keys, now);
        assert!(limiter.allow_at(&keys, now));
    }

    #[test]
    fn window_resets_old_failures() {
        let limiter = LoginLimiter::default();
        let keys = keys();
        let now = Instant::now();

        for _ in 0..MAX_FAILURES - 1 {
            limiter.record_failure_at(&keys, now);
        }
        limiter.record_failure_at(&keys, now + WINDOW + Duration::from_secs(1));
        assert!(limiter.allow_at(&keys, now + WINDOW + Duration::from_secs(1)));
    }
}
