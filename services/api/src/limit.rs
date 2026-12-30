use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// Counts events per address in fixed windows.
pub struct Limiter {
    max: u32,
    window: Duration,
    hits: HashMap<IpAddr, (Instant, u32)>,
}

impl Limiter {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            hits: HashMap::new(),
        }
    }

    pub fn is_blocked(&self, address: IpAddr, now: Instant) -> bool {
        self.hits
            .get(&network(address))
            .is_some_and(|(start, count)| now - *start < self.window && *count >= self.max)
    }

    pub fn hit(&mut self, address: IpAddr, now: Instant) {
        let (start, count) = self.hits.entry(network(address)).or_insert((now, 0));
        if now - *start >= self.window {
            (*start, *count) = (now, 0);
        }
        *count += 1;
    }

    pub fn sweep(&mut self, now: Instant) {
        self.hits.retain(|_, (start, _)| now - *start < self.window);
    }
}

/// One IPv6 customer owns at least a whole /64.
fn network(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((v6.to_bits() >> 64 << 64).into()),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(60);

    #[test]
    fn blocks_until_the_window_ends() {
        let mut limiter = Limiter::new(2, WINDOW);
        let (address, other) = ([1, 1, 1, 1].into(), [2, 2, 2, 2].into());
        let start = Instant::now();
        limiter.hit(address, start);
        assert!(!limiter.is_blocked(address, start));
        limiter.hit(address, start);
        assert!(limiter.is_blocked(address, start));
        assert!(!limiter.is_blocked(other, start));
        assert!(!limiter.is_blocked(address, start + WINDOW));
        limiter.hit(address, start + WINDOW);
        assert!(!limiter.is_blocked(address, start + WINDOW));
        limiter.sweep(start + WINDOW * 2);
        assert!(limiter.hits.is_empty());
    }

    #[test]
    fn changing_address_inside_the_same_network_does_not_help() {
        let mut limiter = Limiter::new(1, WINDOW);
        let now = Instant::now();
        limiter.hit("2001:db8::1".parse().unwrap(), now);
        assert!(limiter.is_blocked("2001:db8::2".parse().unwrap(), now));
        assert!(!limiter.is_blocked("2001:db8:0:1::1".parse().unwrap(), now));
        limiter.hit("::ffff:1.2.3.4".parse().unwrap(), now);
        assert!(limiter.is_blocked([1, 2, 3, 4].into(), now));
    }
}
