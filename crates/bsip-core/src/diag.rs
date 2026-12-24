//! Measures a connection: the numbers of a series of pings, and the way to an address.

use crate::probe::{Echo, Prober};
use crate::scan::StopFlag;
use std::net::Ipv4Addr;
use std::time::Duration;

/// Numbers in milliseconds. None when nothing was answered.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub min: Option<f32>,
    pub average: Option<f32>,
    pub max: Option<f32>,
    /// The average difference between an answer and the next one.
    pub jitter: Option<f32>,
    /// From 0 to 1.
    pub loss: f32,
}

impl Stats {
    /// `None` is a question without an answer.
    pub fn of(samples: impl IntoIterator<Item = Option<f32>>) -> Self {
        let samples: Vec<Option<f32>> = samples.into_iter().collect();
        let times: Vec<f32> = samples.iter().flatten().copied().collect();
        let average = |values: &[f32]| {
            (!values.is_empty()).then(|| values.iter().sum::<f32>() / values.len() as f32)
        };
        let steps: Vec<f32> = times.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
        let lost = samples.len() - times.len();
        Self {
            min: times.iter().copied().reduce(f32::min),
            average: average(&times),
            max: times.iter().copied().reduce(f32::max),
            jitter: average(&steps),
            loss: if lost == 0 { 0.0 } else { lost as f32 / samples.len() as f32 },
        }
    }
}

pub const MAX_HOPS: u8 = 30;
const TRIES: usize = 3;
/// So many hops are asked at the same time.
const TOGETHER: u8 = 4;
const TIMEOUT: Duration = Duration::from_secs(1);

/// One router on the way, or the target.
#[derive(Debug, Clone, PartialEq)]
pub struct Hop {
    pub number: u8,
    /// None when nobody answered.
    pub ip: Option<Ipv4Addr>,
    pub name: Option<String>,
    pub times: [Option<f32>; TRIES],
}

/// How a trace ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reached {
    Target,
    /// A router says that there is no way.
    Refused,
    /// The last hop was asked.
    No,
    Stopped,
}

fn hop(ip: Ipv4Addr, number: u8, prober: &dyn Prober, stop: &StopFlag) -> (Hop, Reached) {
    let mut out = Hop { number, ip: None, name: None, times: [None; TRIES] };
    let mut reached = Reached::No;
    for time in &mut out.times {
        if stop.is_set() {
            return (out, Reached::Stopped);
        }
        let Some((from, ms, echo)) = prober.echo(ip, number, TIMEOUT) else { continue };
        *time = Some(ms);
        out.ip = out.ip.or(Some(from));
        match echo {
            Echo::Target => (reached, out.ip) = (Reached::Target, Some(from)),
            Echo::Refused if reached == Reached::No => reached = Reached::Refused,
            _ => {}
        }
    }
    out.name = out.ip.and_then(|ip| prober.dns_name(ip, TIMEOUT));
    (out, reached)
}

/// Finds the way to `ip` and gives every hop to `show` in the right order.
pub fn trace(
    ip: Ipv4Addr,
    prober: &dyn Prober,
    stop: &StopFlag,
    mut show: impl FnMut(Hop),
) -> Reached {
    let mut first = 1;
    while first <= MAX_HOPS {
        let last = (first + TOGETHER - 1).min(MAX_HOPS);
        let hops: Vec<(Hop, Reached)> = std::thread::scope(|scope| {
            let all: Vec<_> =
                (first..=last).map(|n| scope.spawn(move || hop(ip, n, prober, stop))).collect();
            all.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (hop, reached) in hops {
            if reached != Reached::Stopped {
                show(hop);
            }
            if reached != Reached::No {
                return reached;
            }
        }
        first = last + 1;
    }
    Reached::No
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac::Mac;
    use crate::probe::{Names, PingReply};

    #[test]
    fn numbers_of_a_series() {
        let stats = Stats::of([Some(1.0), None, Some(3.0), Some(2.0)]);
        assert_eq!((stats.min, stats.average, stats.max), (Some(1.0), Some(2.0), Some(3.0)));
        assert_eq!((stats.jitter, stats.loss), (Some(1.5), 0.25));
        assert_eq!(Stats::of([]), Stats::default());
        assert_eq!(Stats::of([None, None]), Stats { loss: 1.0, ..Stats::default() });
        assert_eq!(Stats::of([Some(5.0)]).jitter, None);
    }

    /// A way with six hops; the fourth is silent.
    struct Way {
        end: Option<Echo>,
        stop: Option<StopFlag>,
    }

    impl Prober for Way {
        fn is_on_link(&self, _: Ipv4Addr) -> bool {
            false
        }
        fn arp(&self, _: Ipv4Addr) -> Option<Mac> {
            None
        }
        fn ping(&self, _: Ipv4Addr, _: Duration) -> Option<PingReply> {
            None
        }
        fn connects(&self, _: Ipv4Addr, _: u16, _: Duration) -> bool {
            false
        }
        fn names(&self, _: Ipv4Addr, _: Duration) -> Names {
            panic!("hops are asked for nothing but their DNS name")
        }
        fn dns_name(&self, ip: Ipv4Addr, _: Duration) -> Option<String> {
            (ip.octets()[0] == 8).then(|| "dns.example".into())
        }
        fn echo(&self, ip: Ipv4Addr, ttl: u8, _: Duration) -> Option<(Ipv4Addr, f32, Echo)> {
            if let Some(stop) = &self.stop {
                stop.stop();
            }
            match ttl {
                4 => None,
                6.. => self.end.map(|end| (ip, 20.0, end)),
                n => Some(([10, 0, 0, n].into(), f32::from(n), Echo::Passed)),
            }
        }
    }

    fn way(end: Option<Echo>, stop: &StopFlag) -> (Vec<Hop>, Reached) {
        let mut hops = vec![];
        let way = Way { end, stop: stop.is_set().then(|| stop.clone()) };
        let reached = trace([8, 8, 8, 8].into(), &way, stop, |hop| hops.push(hop));
        (hops, reached)
    }

    #[test]
    fn the_way_ends_at_the_target() {
        let (hops, reached) = way(Some(Echo::Target), &StopFlag::default());
        assert_eq!(reached, Reached::Target);
        assert_eq!(hops.iter().map(|h| h.number).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6]);
        assert_eq!((hops[3].ip, hops[3].times), (None, [None; 3]));
        assert_eq!(hops[4].times, [Some(5.0); 3]);
        assert_eq!(hops[5].name.as_deref(), Some("dns.example"));
    }

    #[test]
    fn a_target_that_is_silent_or_refused() {
        let (hops, reached) = way(None, &StopFlag::default());
        assert_eq!((hops.len(), reached), (30, Reached::No));
        let (hops, reached) = way(Some(Echo::Refused), &StopFlag::default());
        assert_eq!((hops.len(), reached), (6, Reached::Refused));
    }

    #[test]
    fn a_stop_ends_the_way() {
        let stop = StopFlag::default();
        stop.stop();
        assert_eq!(way(Some(Echo::Target), &stop), (vec![], Reached::Stopped));
    }
}
