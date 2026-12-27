use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 令牌桶限速器。用户令牌官方上限约 3 请求/秒，这里默认 2.5/秒留余量。
pub struct RateLimiter {
    inner: Mutex<Bucket>,
    rate_per_sec: f64,
    capacity: f64,
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(rate_per_sec: f64) -> Self {
        let rate = rate_per_sec.clamp(0.1, 3.0);
        Self {
            inner: Mutex::new(Bucket { tokens: rate, last: Instant::now() }),
            rate_per_sec: rate,
            capacity: rate,
        }
    }

    pub fn default_user_token() -> Self {
        Self::new(2.5)
    }

    /// 纯函数：给定当前令牌数与流逝秒数，算补充后的令牌数（便于单测）。
    pub fn refill(tokens: f64, elapsed_secs: f64, rate: f64, capacity: f64) -> f64 {
        (tokens + elapsed_secs.max(0.0) * rate).min(capacity)
    }

    /// 纯函数：还差多少秒才能拿到 1 个令牌。
    pub fn wait_secs(tokens: f64, rate: f64) -> f64 {
        if tokens >= 1.0 {
            0.0
        } else {
            (1.0 - tokens) / rate
        }
    }

    /// 阻塞等待直到拿到 1 个令牌。
    pub fn acquire(&self) {
        loop {
            let wait = {
                let mut b = self.inner.lock().unwrap();
                let now = Instant::now();
                let elapsed = now.duration_since(b.last).as_secs_f64();
                b.tokens = Self::refill(b.tokens, elapsed, self.rate_per_sec, self.capacity);
                b.last = now;
                if b.tokens >= 1.0 {
                    b.tokens -= 1.0;
                    return;
                }
                Self::wait_secs(b.tokens, self.rate_per_sec)
            };
            std::thread::sleep(Duration::from_secs_f64(wait.max(0.01)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refill_caps_at_capacity() {
        assert_eq!(RateLimiter::refill(0.0, 10.0, 2.5, 2.5), 2.5);
        assert!((RateLimiter::refill(1.0, 0.4, 2.5, 2.5) - 2.0).abs() < 1e-9);
        assert_eq!(RateLimiter::refill(2.0, -5.0, 2.5, 2.5), 2.0);
    }

    #[test]
    fn wait_calculation() {
        assert_eq!(RateLimiter::wait_secs(1.5, 2.5), 0.0);
        assert!((RateLimiter::wait_secs(0.0, 2.5) - 0.4).abs() < 1e-9);
        assert!((RateLimiter::wait_secs(0.5, 2.5) - 0.2).abs() < 1e-9);
    }

    #[test]
    fn acquire_eventually_returns() {
        let rl = RateLimiter::new(50.0_f64.min(3.0)); // clamped to 3/s, capacity 3
        let t = Instant::now();
        for _ in 0..4 {
            rl.acquire();
        }
        // 前 3 个立即，第 4 个约等 1/3 秒
        assert!(t.elapsed() >= Duration::from_millis(200));
        assert!(t.elapsed() < Duration::from_secs(3));
    }
}
