//! What a line can do: the sums of a measurement, and how the plan of a provider is written.

use crate::scan::StopFlag;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Megabits per second, and milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Speed {
    pub down: f32,
    pub up: f32,
    pub delay: Option<f32>,
    /// The delay while the line is full.
    pub busy: Option<f32>,
    /// Of the pings before the line was filled, from 0 to 1. None when nobody answers pings.
    pub loss: Option<f32>,
}

/// Another computer with this app.
#[derive(Debug, Clone, PartialEq)]
pub struct Partner {
    pub ip: std::net::Ipv4Addr,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Delay,
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub stage: Stage,
    pub mbps: f32,
    /// Of the whole measurement, from 0 to 1.
    pub done: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    NoAnswer,
    WrongCode,
    /// The server on the internet does not want to go on.
    Refused(u16),
    /// Another program uses the port.
    Busy,
    /// Nobody came in time.
    Late,
    Stopped,
}

#[derive(Debug, Clone, Copy)]
pub struct Times {
    /// A connection needs some time to become fast; this part does not count.
    pub warm: Duration,
    /// Of one direction, with the warm part.
    pub all: Duration,
}

impl Times {
    pub const REAL: Self =
        Self { warm: Duration::from_secs(2), all: Duration::from_secs(10) };
}

/// What the connections of one direction count together.
pub struct Meter<'a> {
    bytes: AtomicU64,
    over: AtomicBool,
    start: Instant,
    stop: &'a StopFlag,
    /// It ends when so much was moved, for very fast lines.
    most: u64,
}

impl Meter<'_> {
    /// Adds what was moved. False when it is time to end.
    pub fn add(&self, bytes: usize) -> bool {
        let have = self.bytes.fetch_add(bytes as u64, Ordering::Relaxed) + bytes as u64;
        if have >= self.most {
            self.over.store(true, Ordering::Relaxed);
        }
        !self.is_over()
    }

    /// Ends this direction for all connections, because the other side wants no more. What was
    /// moved until then counts. False when that is too little to tell the speed.
    pub fn end(&self, times: Times) -> bool {
        let is_new = !self.over.swap(true, Ordering::Relaxed);
        !is_new || self.start.elapsed() >= times.warm * 2
    }

    pub fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed) || self.stop.is_set()
    }
}

fn mbps(bytes: u64, time: Duration) -> f32 {
    let seconds = time.as_secs_f64().max(0.001);
    (bytes as f64 * 8.0 / 1_000_000.0 / seconds) as f32
}

/// Runs `lane` on so many threads until the time is up, and gives the speed of all together.
/// None when nothing was moved.
pub fn fill(
    lanes: usize,
    times: Times,
    most: u64,
    stop: &StopFlag,
    lane: &(dyn Fn(&Meter) + Sync),
    mut tell: impl FnMut(f32, f32),
) -> Option<f32> {
    let (bytes, over) = (AtomicU64::new(0), AtomicBool::new(false));
    let meter = Meter { bytes, over, start: Instant::now(), stop, most };
    let bytes = || meter.bytes.load(Ordering::Relaxed);
    std::thread::scope(|scope| {
        let all: Vec<_> = (0..lanes).map(|_| scope.spawn(|| lane(&meter))).collect();
        let start = Instant::now();
        let mut from = None;
        let (mut last, mut told) = ((Duration::ZERO, 0), Duration::ZERO);
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let (now, have) = (start.elapsed(), bytes());
            if from.is_none() && now >= times.warm {
                from = Some((now, have));
            }
            if now - told >= Duration::from_millis(250) {
                let share = now.as_secs_f32() / times.all.as_secs_f32();
                tell(mbps(have - last.1, now - last.0), share.min(1.0));
                (last, told) = ((now, have), now);
            }
            let is_done = now >= times.all || meter.is_over();
            if is_done || all.iter().all(|l| l.is_finished()) {
                meter.over.store(true, Ordering::Relaxed);
                // Very fast lines are done before they are warm.
                let (since, before) = from.filter(|f| now > f.0).unwrap_or_default();
                return (have > before).then(|| mbps(have - before, now - since));
            }
        }
    })
}

/// The value in the middle.
pub fn middle(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    values.get(values.len() / 2).copied()
}

/// Down and up of a plan, such as "300 Mbps", "1 Gbps" or "FTTH 300/150 Mbps".
pub fn plan(text: &str) -> Option<(f32, Option<f32>)> {
    let text = text.to_lowercase().replace(',', ".");
    let mut numbers: Vec<(f32, Option<f32>)> = vec![];
    let mut rest = text.as_str();
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        rest = &rest[at..];
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let number = rest[..end].trim_end_matches('.').parse().ok();
        rest = rest[end..].trim_start();
        let factor = match rest {
            r if r.starts_with("gb") || r.starts_with("gig") => Some(1000.0),
            r if r.starts_with("mb") || r.starts_with("meg") => Some(1.0),
            r if r.starts_with('m') && !r[1..].starts_with(char::is_alphabetic) => Some(1.0),
            r if r.starts_with('g') && !r[1..].starts_with(char::is_alphabetic) => Some(1000.0),
            _ => None,
        };
        numbers.extend(number.map(|n| (n, factor)));
        // "300/150 Mbps": the unit belongs to both.
        if factor.is_none() && !rest.starts_with('/') {
            numbers.pop();
        }
    }
    let unit = numbers.iter().find_map(|n| n.1)?;
    let value = |(n, factor): &(f32, Option<f32>)| n * factor.unwrap_or(unit);
    let down = numbers.first().map(value).filter(|n| *n > 0.0)?;
    Some((down, numbers.get(1).map(value).filter(|n| *n > 0.0)))
}

/// Usual speeds of cables and ports in Mbps.
const STEPS: [f32; 5] = [10.0, 100.0, 1_000.0, 2_500.0, 10_000.0];

/// The speed of a port that a measurement between two computers comes close to.
pub fn step(mbps: f32) -> Option<f32> {
    STEPS.into_iter().find(|step| (step * 0.8..=step * 1.0).contains(&mbps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_as_people_write_them() {
        let all = [
            ("300 Mbps", Some((300.0, None))),
            ("1 Gbps", Some((1000.0, None))),
            ("FTTH 300/150 Mbps", Some((300.0, Some(150.0)))),
            ("Gói 2 năm, 150Mbps", Some((150.0, None))),
            ("1Gbps / 500 Mbps", Some((1000.0, Some(500.0)))),
            ("Super250 250M", Some((250.0, None))),
            ("1,5 Gb/s", Some((1500.0, None))),
            ("Doanh nghiệp", None),
            ("", None),
            ("0 Mbps", None),
            ("Fiber 80", None),
        ];
        for (text, expected) in all {
            assert_eq!(plan(text), expected, "{text}");
        }
    }

    #[test]
    fn the_warm_part_does_not_count() {
        let times =
            Times { warm: Duration::from_millis(200), all: Duration::from_millis(600) };
        let start = Instant::now();
        // Nothing at first, then steadily 100 000 bytes every 10 ms on each of two lanes.
        let lane = |meter: &Meter| loop {
            std::thread::sleep(Duration::from_millis(10));
            let bytes = if start.elapsed() < Duration::from_millis(150) { 0 } else { 100_000 };
            if !meter.add(bytes) {
                return;
            }
        };
        let stop = StopFlag::default();
        let mut told = 0;
        let got = fill(2, times, u64::MAX, &stop, &lane, |_, _| told += 1).unwrap();
        // At most 160 Mbps; a slow computer makes it less.
        assert!((20.0..=175.0).contains(&got), "{got}");
        assert!(told > 0);
        let nothing = |_: &Meter| {};
        assert_eq!(fill(2, times, u64::MAX, &stop, &nothing, |_, _| {}), None);
        let much = |meter: &Meter| while meter.add(1_000) {};
        assert!(fill(2, Times::REAL, 1_000_000, &stop, &much, |_, _| {}).is_some());
    }

    #[test]
    fn a_refusal_ends_all_connections_and_tells_whether_it_was_enough() {
        let times = Times { warm: Duration::from_millis(100), all: Duration::from_secs(20) };
        for (after, enough) in [(20, false), (400, true)] {
            let told = std::sync::Mutex::new(vec![]);
            let first = AtomicBool::new(true);
            let lane = |meter: &Meter| {
                let is_first = first.swap(false, Ordering::Relaxed);
                let start = Instant::now();
                while meter.add(1_000) {
                    std::thread::sleep(Duration::from_millis(5));
                    if is_first && start.elapsed() >= Duration::from_millis(after) {
                        told.lock().unwrap().push(meter.end(times));
                    }
                }
            };
            let start = Instant::now();
            assert!(fill(3, times, u64::MAX, &StopFlag::default(), &lane, |_, _| {}).is_some());
            assert!(start.elapsed() < Duration::from_secs(10));
            assert_eq!(*told.lock().unwrap(), [enough]);
        }
    }

    #[test]
    fn steps_of_cables() {
        assert_eq!(step(94.0), Some(100.0));
        assert_eq!(step(941.0), Some(1000.0));
        assert_eq!(step(480.0), None);
        assert_eq!(middle(vec![3.0, 1.0, 9.0]), Some(3.0));
        assert_eq!(middle(vec![]), None);
    }
}
