//! Turns the answers of one target into outages.

/// Answers must be slow for this time before that counts.
const SLOW_FOR: i64 = 300;
/// And fast again for this time until it is over.
const FAST_FOR: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    pub here: bool,
    /// Devices that do not answer pings have no time.
    pub ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Seconds between two rounds.
    pub every: i64,
    pub fails: u32,
    pub slow_ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Lost { since: i64 },
    Back { since: i64, until: i64 },
    Slow { since: i64 },
    Fast { since: i64, until: i64 },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Track {
    lost: Option<i64>,
    slow: Option<i64>,
    /// When it was asked last.
    last: Option<i64>,
    /// Rounds without an answer, and the first of them.
    misses: u32,
    first_miss: i64,
    slow_since: Option<i64>,
    fast_since: Option<i64>,
}

impl Track {
    /// Goes on where the last run of the service ended: the start of open outages, and when the
    /// target was asked last.
    pub fn resume(lost: Option<i64>, slow: Option<i64>, last: Option<i64>) -> Self {
        Self { lost, slow, last, ..Self::default() }
    }

    pub fn is_lost(&self) -> bool {
        self.lost.is_some()
    }

    pub fn is_slow(&self) -> bool {
        self.slow.is_some()
    }

    pub fn see(&mut self, now: i64, answer: Answer, limits: Limits) -> Vec<Event> {
        let mut out = Vec::new();
        let before = self.last.replace(now);
        // The computer slept, or measuring was paused: nobody knows what happened meanwhile.
        let gap = before.filter(|last| now - last > limits.every * 3);
        if gap.is_some() {
            (self.misses, self.slow_since, self.fast_since) = (0, None, None);
        }
        // What was open is known to have lasted until the last question before the gap.
        let end = gap.unwrap_or(now);
        if !answer.here {
            if self.lost.is_some() {
                return out;
            }
            if self.misses == 0 {
                self.first_miss = now;
            }
            self.misses += 1;
            if self.misses >= limits.fails {
                let since = self.first_miss;
                self.lost = Some(since);
                self.slow_since = None;
                if let Some(slow) = self.slow.take() {
                    out.push(Event::Fast { since: slow, until: since });
                }
                out.push(Event::Lost { since });
            }
            return out;
        }
        self.misses = 0;
        if let Some(since) = self.lost.take() {
            out.push(Event::Back { since, until: end.max(since) });
        }
        let Some(ms) = answer.ms else { return out };
        if ms > limits.slow_ms {
            self.fast_since = None;
            let since = *self.slow_since.get_or_insert(now);
            if self.slow.is_none() && now - since >= SLOW_FOR {
                self.slow = Some(since);
                out.push(Event::Slow { since });
            }
        } else {
            self.slow_since = None;
            if let Some(slow) = self.slow {
                let since = *self.fast_since.get_or_insert(end);
                if now - since >= FAST_FOR {
                    self.slow = None;
                    self.fast_since = None;
                    out.push(Event::Fast { since: slow, until: since.max(slow) });
                }
            }
        }
        out
    }

    /// Ends what is open without an answer, because the target is not asked any more.
    pub fn close(&mut self) -> Vec<Event> {
        let until = self.last.unwrap_or_default();
        let lost = self.lost.map(|since| Event::Back { since, until: until.max(since) });
        let slow = self.slow.map(|since| Event::Fast { since, until: until.max(since) });
        *self = Self::default();
        lost.into_iter().chain(slow).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits { every: 60, fails: 3, slow_ms: 200 };
    const GONE: Answer = Answer { here: false, ms: None };
    const HERE: Answer = Answer { here: true, ms: Some(5) };
    const SLOW: Answer = Answer { here: true, ms: Some(300) };

    /// Asks once a minute and collects what happened, with the minute.
    fn run(track: &mut Track, first: i64, answers: &[Answer]) -> Vec<(i64, Event)> {
        let mut out = Vec::new();
        for (minute, answer) in (first..).zip(answers) {
            out.extend(track.see(minute * 60, *answer, LIMITS).into_iter().map(|e| (minute, e)));
        }
        out
    }

    #[test]
    fn an_outage_starts_with_the_first_silence() {
        let mut t = Track::default();
        let events = run(&mut t, 1, &[HERE, GONE, GONE, HERE, GONE, GONE, GONE, GONE, HERE]);
        let (since, until) = (5 * 60, 9 * 60);
        assert_eq!(events, [(7, Event::Lost { since }), (9, Event::Back { since, until })]);
        assert!(!t.is_lost());
    }

    #[test]
    fn time_without_measuring_is_no_outage() {
        let mut t = Track::default();
        run(&mut t, 1, &[HERE, GONE, GONE]);
        assert_eq!(run(&mut t, 500, &[GONE, GONE]), [], "counting starts again");
        assert_eq!(run(&mut t, 502, &[GONE]), [(502, Event::Lost { since: 500 * 60 })]);
        // It came back while the computer slept, so only the measured part counts.
        let back = Event::Back { since: 500 * 60, until: 502 * 60 };
        assert_eq!(run(&mut t, 900, &[HERE]), [(900, back)]);
    }

    #[test]
    fn an_open_outage_goes_on_after_a_restart() {
        let mut t = Track::resume(Some(100), None, Some(600));
        assert_eq!(t.see(660, GONE, LIMITS), []);
        assert_eq!(t.see(720, HERE, LIMITS), [Event::Back { since: 100, until: 720 }]);
    }

    #[test]
    fn slow_needs_five_minutes_and_ends_after_one() {
        let mut t = Track::default();
        assert_eq!(run(&mut t, 1, &[SLOW, SLOW, SLOW, HERE, SLOW, SLOW]), []);
        let events = run(&mut t, 7, &[SLOW, SLOW, SLOW, SLOW, HERE, SLOW, HERE, HERE]);
        let since = 5 * 60;
        let expected =
            [(10, Event::Slow { since }), (14, Event::Fast { since, until: 13 * 60 })];
        assert_eq!(events, expected);
    }

    #[test]
    fn a_lost_target_is_not_slow_any_more() {
        let mut t = Track::default();
        run(&mut t, 1, &[SLOW; 7]);
        assert!(t.is_slow());
        let events = run(&mut t, 8, &[GONE, GONE, GONE]);
        let fast = Event::Fast { since: 60, until: 480 };
        assert_eq!(events, [(10, fast), (10, Event::Lost { since: 480 })]);
        assert_eq!(t.close(), [Event::Back { since: 480, until: 600 }]);
        assert_eq!(t, Track::default());
    }

    #[test]
    fn devices_without_ping_are_neither_slow_nor_lost() {
        let mut t = Track::default();
        assert_eq!(run(&mut t, 1, &[Answer { here: true, ms: None }; 20]), []);
    }
}
