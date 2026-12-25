//! The way to an address, watched for a while: how every hop answers, and where trouble starts.

use crate::diag::{Stats, MAX_HOPS};
use crate::probe::{Echo, Prober};
use crate::scan::StopFlag;
use std::collections::{HashSet, VecDeque};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

/// Seconds that are kept.
pub const KEEP: u32 = 3_600;
/// The strip behind a hop: so many pieces of so many seconds.
pub const CELLS: usize = 45;
pub const CELL: u32 = 20;
/// Loss up to here is what every line has.
const NORMAL_LOSS: f32 = 0.01;
/// After fewer rounds nothing is said.
const ENOUGH: usize = 30;
/// Rounds after which all hops are looked for again, while the target is silent.
const AGAIN: u32 = 60;

/// What one hop did in one round.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub number: u8,
    pub ip: Option<Ipv4Addr>,
    pub ms: Option<f32>,
    /// Only when this address answers for the first time.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Point {
    pub number: u8,
    /// None while nobody has answered.
    pub ip: Option<Ipv4Addr>,
    pub name: Option<String>,
    /// The second, and how long the answer took.
    samples: VecDeque<(u32, Option<f32>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Empty,
    Good,
    /// Slow, or one answer missing.
    Weak,
    Bad,
}

impl Point {
    pub fn is_silent(&self) -> bool {
        self.ip.is_none()
    }

    pub fn count(&self) -> usize {
        self.samples.len()
    }

    pub fn stats(&self) -> Stats {
        Stats::of(self.samples.iter().map(|(_, ms)| *ms))
    }

    pub fn last(&self) -> Option<f32> {
        self.samples.back().and_then(|(_, ms)| *ms)
    }

    pub fn samples(&self) -> impl Iterator<Item = (u32, Option<f32>)> + '_ {
        self.samples.iter().copied()
    }

    /// The last quarter of an hour before `now`, the oldest piece first.
    pub fn cells(&self, now: u32) -> [Cell; CELLS] {
        let mut out = [Cell::Empty; CELLS];
        if self.is_silent() {
            return out;
        }
        let usual = self.stats().average.unwrap_or(0.0);
        let mut pieces: [Vec<Option<f32>>; CELLS] = std::array::from_fn(|_| vec![]);
        for (second, ms) in &self.samples {
            let age = (now.saturating_sub(*second) / CELL) as usize;
            if age < CELLS {
                pieces[CELLS - 1 - age].push(*ms);
            }
        }
        for (cell, piece) in out.iter_mut().zip(pieces).filter(|(_, p)| !p.is_empty()) {
            let lost = piece.iter().filter(|ms| ms.is_none()).count();
            let stats = Stats::of(piece.iter().copied());
            let slow = stats.average.is_some_and(|ms| ms > usual * 1.5 + 5.0);
            *cell = match lost {
                0 if !slow => Cell::Good,
                0 | 1 => Cell::Weak,
                _ => Cell::Bad,
            };
        }
        out
    }
}

/// On whose side a hop is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The first hop: the cable, the Wi-Fi or the gateway.
    First,
    /// Before the first public address.
    Inside,
    Outside,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    TooEarly,
    Good,
    /// Only this hop loses answers, which is usual for busy routers.
    Harmless { hop: u8 },
    /// Answers are lost from this hop to the target.
    Loss { hop: u8, side: Side },
    /// The target has never answered, but the hops before it do.
    SilentTarget,
    NoAnswer,
}

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub points: Vec<Point>,
    /// The second of the last round.
    pub now: u32,
    pub rounds: usize,
}

impl Route {
    /// Adds a round. The hops behind the last answer are gone.
    pub fn add(&mut self, second: u32, answers: &[Answer]) {
        self.points.truncate(answers.len());
        for (i, a) in answers.iter().enumerate() {
            if self.points.len() <= i {
                self.points.push(Point { number: a.number, ..Point::default() });
            }
            let point = &mut self.points[i];
            if a.ip.is_some() && a.ip != point.ip {
                (point.ip, point.name) = (a.ip, a.name.clone());
            }
            point.samples.push_back((second, a.ms));
            while point.samples.front().is_some_and(|(s, _)| second - s >= KEEP) {
                point.samples.pop_front();
            }
        }
        self.now = second;
        self.rounds += 1;
    }

    pub fn side(&self, hop: u8) -> Side {
        let public = |p: &&Point| p.ip.is_some_and(|ip| !ip.is_private() && !ip.is_link_local());
        let border = self.points.iter().find(public).map_or(u8::MAX, |p| p.number);
        match hop {
            hop if hop >= border => Side::Outside,
            0 | 1 => Side::First,
            _ => Side::Inside,
        }
    }

    pub fn verdict(&self) -> Verdict {
        let Some(target) = self.points.last() else { return Verdict::TooEarly };
        if self.points.iter().all(Point::is_silent) {
            return if self.rounds < 5 { Verdict::TooEarly } else { Verdict::NoAnswer };
        }
        if target.is_silent() {
            return if self.rounds < 5 { Verdict::TooEarly } else { Verdict::SilentTarget };
        }
        if target.count() < ENOUGH {
            return Verdict::TooEarly;
        }
        let end = target.stats().loss;
        let hops = || self.points.iter().filter(|p| !p.is_silent());
        if end <= NORMAL_LOSS {
            let mut lossy = hops().filter(|p| p.stats().loss > 0.03);
            return lossy.next().map_or(Verdict::Good, |p| Verdict::Harmless { hop: p.number });
        }
        // Walks back from the target as long as the hops lose about as much.
        let lossy = hops().rev().take_while(|p| p.stats().loss >= end / 2.0);
        let hop = lossy.last().map_or(target.number, |p| p.number);
        Verdict::Loss { hop, side: self.side(hop) }
    }
}

/// How many hops belong to the way after this round, when there were `known` before.
fn length(answers: &[Answer], echoes: &[Option<Echo>], known: Option<usize>) -> usize {
    let end = echoes.iter().position(|e| matches!(e, Some(Echo::Target | Echo::Refused)));
    let last = answers.iter().rposition(|a| a.ip.is_some());
    let seen = last.map_or(1, |at| (at + 2).min(usize::from(MAX_HOPS)));
    match (end, known) {
        (Some(end), _) => end + 1,
        // When the line is down the way is still as long as it was.
        (None, Some(known)) => known.max(seen),
        (None, None) => seen,
    }
}

/// Asks all hops to `ip` again and again until it is stopped.
pub fn watch(
    ip: Ipv4Addr,
    prober: &dyn Prober,
    stop: &StopFlag,
    every: Duration,
    mut show: impl FnMut(Vec<Answer>),
) {
    let mut names: HashSet<Ipv4Addr> = HashSet::new();
    let (mut known, mut reached, mut round) = (None, false, 0);
    while !stop.is_set() {
        let start = Instant::now();
        let all = known.is_none() || (!reached && round % AGAIN == 0);
        let count = if all { MAX_HOPS } else { known.unwrap_or(1) as u8 };
        let told = &names;
        let one = |number: u8| {
            let Some((from, ms, echo)) = prober.echo(ip, number, Duration::from_secs(1)) else {
                return (Answer { number, ip: None, ms: None, name: None }, None);
            };
            let name = (!told.contains(&from))
                .then(|| prober.dns_name(from, Duration::from_secs(1)))
                .flatten();
            // "Cannot be reached" is no answer of the target.
            let ms = (echo != Echo::Refused).then_some(ms);
            (Answer { number, ip: Some(from), ms, name }, Some(echo))
        };
        let (mut answers, echoes): (Vec<_>, Vec<_>) = std::thread::scope(|scope| {
            let all: Vec<_> = (1..=count).map(|n| scope.spawn(move || one(n))).collect();
            all.into_iter().filter_map(|h| h.join().ok()).unzip()
        });
        if stop.is_set() {
            return;
        }
        names.extend(answers.iter().filter_map(|a| a.ip));
        let long = length(&answers, &echoes, known);
        reached |= echoes.contains(&Some(Echo::Target));
        known = Some(long);
        answers.truncate(long);
        show(answers);
        round += 1;
        // In small steps, so that a stop is heard.
        while start.elapsed() < every && !stop.is_set() {
            let rest = every.saturating_sub(start.elapsed());
            std::thread::sleep(rest.min(Duration::from_millis(50)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mac::Mac;
    use crate::probe::{Names, PingReply};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn ip(number: u8) -> Ipv4Addr {
        match number {
            1 => [192, 168, 1, 1].into(),
            n => [203, 0, 113, n].into(),
        }
    }

    /// `loss` says for every hop how many of 100 answers are missing; None is a silent hop.
    fn route(loss: &[Option<usize>]) -> Route {
        let mut route = Route::default();
        for second in 0..200u32 {
            let answers: Vec<Answer> = (1..).zip(loss).map(|(number, loss)| {
                let there = loss.is_some_and(|l| second as usize % 100 >= l);
                let ip = loss.map(|_| ip(number));
                Answer { number, ip, ms: there.then_some(10.0), name: None }
            }).collect();
            route.add(second, &answers);
        }
        route
    }

    #[test]
    fn loss_starts_where_all_later_hops_lose_as_well() {
        let zero = Some(0);
        let verdict = |loss: &[Option<usize>]| route(loss).verdict();
        assert_eq!(verdict(&[zero, zero, zero]), Verdict::Good);
        let loss = |hop, side| Verdict::Loss { hop, side };
        let outside = loss(3, Side::Outside);
        assert_eq!(verdict(&[zero, zero, Some(7), None, Some(7), Some(6)]), outside);
        assert_eq!(verdict(&[zero, Some(40), zero, zero]), Verdict::Harmless { hop: 2 });
        assert_eq!(verdict(&[Some(9), Some(8), Some(9)]), loss(1, Side::First));
        // Only the target loses, and a hop in the middle that is not on the way to blame.
        assert_eq!(verdict(&[zero, Some(30), zero, Some(5)]), loss(4, Side::Outside));
        assert_eq!(verdict(&[zero, zero, None]), Verdict::SilentTarget);
        assert_eq!(verdict(&[None, None]), Verdict::NoAnswer);
        assert_eq!(Route::default().verdict(), Verdict::TooEarly);
    }

    #[test]
    fn the_strip_shows_the_last_quarter_of_an_hour() {
        let mut route = Route::default();
        for second in 0..100 {
            let ms = match second {
                25 => None,
                45 | 46 => None,
                60..80 => Some(90.0),
                _ => Some(10.0),
            };
            route.add(second, &[Answer { number: 1, ip: Some(ip(1)), ms, name: None }]);
        }
        let cells = route.points[0].cells(99);
        assert!(cells[..40].iter().all(|c| *c == Cell::Empty));
        use Cell::{Bad, Good, Weak};
        assert_eq!(cells[40..], [Good, Weak, Bad, Weak, Good]);
    }

    #[test]
    fn old_answers_are_forgotten() {
        let mut route = Route::default();
        for second in 0..KEEP + 50 {
            route.add(second, &[Answer { number: 1, ip: Some(ip(1)), ms: Some(1.0), name: None }]);
        }
        assert_eq!(route.points[0].count(), KEEP as usize);
    }

    /// Five hops; the line behind the second is cut after some rounds.
    struct Line {
        asked: AtomicU32,
        cut_after: u32,
    }

    impl Prober for Line {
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
            Names::default()
        }
        fn dns_name(&self, ip: Ipv4Addr, _: Duration) -> Option<String> {
            Some(format!("name of {ip}"))
        }
        fn echo(&self, to: Ipv4Addr, ttl: u8, _: Duration) -> Option<(Ipv4Addr, f32, Echo)> {
            if ttl == 1 {
                self.asked.fetch_add(1, Ordering::SeqCst);
            }
            let is_cut = self.asked.load(Ordering::SeqCst) > self.cut_after;
            match ttl {
                1 | 2 => Some((ip(ttl), 1.0, Echo::Passed)),
                _ if is_cut => None,
                3 | 4 => Some((ip(ttl), 5.0, Echo::Passed)),
                _ => Some((to, 9.0, Echo::Target)),
            }
        }
    }

    #[test]
    fn a_line_that_is_cut_keeps_its_hops() {
        let line = Line { asked: AtomicU32::new(0), cut_after: 3 };
        let (stop, mut rounds) = (StopFlag::default(), vec![]);
        watch(ip(9), &line, &stop, Duration::ZERO, |answers| {
            rounds.push(answers);
            if rounds.len() == 6 {
                stop.stop();
            }
        });
        assert_eq!(rounds.len(), 6);
        assert!(rounds.iter().all(|r| r.len() == 5), "{rounds:?}");
        assert_eq!(rounds[0][4].name.as_deref(), Some("name of 203.0.113.9"));
        assert_eq!(rounds[1][4].name, None);
        assert_eq!(rounds[5][2].ms, None);
    }
}
