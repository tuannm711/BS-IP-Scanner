//! Measured time as strips, numbers and lines.

use super::incident::{Kind, Outage};

/// A piece of measured time of one target.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub time: i64,
    /// How much of it was measured, lost and slow. With gaps, `end` is later than `time + seconds`.
    pub end: i64,
    pub seconds: i64,
    pub lost: i64,
    pub ms_sum: i64,
    pub ms_count: i64,
    pub ms_max: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    #[default]
    NotMeasured,
    Present,
    Slow,
    Lost,
}

/// The time from `from` in `count` slots of `length` seconds.
pub fn strip(
    from: i64,
    length: i64,
    count: usize,
    spans: &[Span],
    outages: &[Outage],
) -> Vec<Slot> {
    let mut out = vec![Slot::NotMeasured; count];
    let slots = |start: i64, end: i64| {
        let first = (start - from).div_euclid(length).max(0);
        let last = (end - from + length - 1).div_euclid(length).min(count as i64);
        first as usize..last.max(first) as usize
    };
    for s in spans {
        out.get_mut(slots(s.time, s.end)).into_iter().flatten().for_each(|x| *x = Slot::Present);
    }
    for o in outages {
        let mark = if o.kind == Kind::Lost { Slot::Lost } else { Slot::Slow };
        // At least the slot in which it began.
        let range = slots(o.start, o.end.unwrap_or(i64::MAX / 2).max(o.start + 1));
        for slot in out.get_mut(range).into_iter().flatten() {
            // Nobody knows what happened while nothing was measured.
            if *slot != Slot::NotMeasured {
                *slot = mark.max(*slot);
            }
        }
    }
    out
}

/// The worst of several strips.
pub fn worst(strips: &[Vec<Slot>]) -> Vec<Slot> {
    let count = strips.iter().map(Vec::len).max().unwrap_or(0);
    (0..count)
        .map(|i| strips.iter().filter_map(|s| s.get(i)).max().copied().unwrap_or_default())
        .collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Numbers {
    /// From 0 to 1. None when nothing was measured.
    pub present: Option<f64>,
    pub average_ms: Option<f32>,
    pub max_ms: Option<u32>,
}

impl Numbers {
    pub fn of(spans: &[Span]) -> Self {
        let sum = |pick: fn(&Span) -> i64| spans.iter().map(pick).sum::<i64>();
        let (seconds, lost, count) = (sum(|s| s.seconds), sum(|s| s.lost), sum(|s| s.ms_count));
        Self {
            present: (seconds > 0).then(|| 1.0 - lost as f64 / seconds as f64),
            average_ms: (count > 0).then(|| sum(|s| s.ms_sum) as f32 / count as f32),
            max_ms: spans.iter().filter_map(|s| s.ms_max).max(),
        }
    }
}

/// The average time of the answers for every `length` seconds. None where there was no answer.
pub fn line(from: i64, length: i64, count: usize, spans: &[Span]) -> Vec<Option<f32>> {
    let mut sums = vec![(0i64, 0i64); count];
    for s in spans {
        let place = usize::try_from((s.time - from).div_euclid(length)).ok();
        if let Some(sum) = place.and_then(|i| sums.get_mut(i)) {
            *sum = (sum.0 + s.ms_sum, sum.1 + s.ms_count);
        }
    }
    sums.into_iter().map(|(sum, n)| (n > 0).then(|| sum as f32 / n as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Goal;

    fn span(time: i64, lost: i64, ms: i64) -> Span {
        let (ms_sum, ms_max) = (ms * 2, Some(ms as u32));
        Span { time, end: time + 60, seconds: 60, lost, ms_sum, ms_count: 2, ms_max }
    }

    fn outage(kind: Kind, start: i64, end: Option<i64>) -> Outage {
        let (goal, note) = (Goal::Gateway, String::new());
        Outage { id: 1, watch: 1, goal, kind, start, end, found: start, handled: None, note }
    }

    #[test]
    fn strips_show_only_what_was_measured() {
        let spans: Vec<Span> = (0..60).filter(|m| *m < 20 || *m >= 40).map(|m| span(m * 60, 0, 1))
            .collect();
        let outages = [outage(Kind::Slow, 0, Some(660)), outage(Kind::Lost, 900, Some(2_460))];
        use Slot::*;
        let all = strip(0, 600, 6, &spans, &outages);
        assert_eq!(all, [Slow, Lost, NotMeasured, NotMeasured, Lost, Present]);
        assert_eq!(strip(600, 600, 2, &spans, &[]), [Present, NotMeasured], "the edges are cut");
        assert_eq!(strip(0, 600, 1, &spans, &[outage(Kind::Lost, 0, None)]), [Lost]);
    }

    #[test]
    fn a_long_interval_fills_several_slots() {
        let hour = Span { time: 0, end: 3_600, seconds: 3_600, ..Span::default() };
        assert_eq!(strip(0, 1_800, 3, &[hour], &[])[..2], [Slot::Present; 2]);
    }

    #[test]
    fn numbers_and_lines() {
        let spans = [span(0, 0, 10), span(60, 60, 30), span(600, 0, 20)];
        let n = Numbers::of(&spans);
        assert_eq!(n.present, Some(1.0 - 1.0 / 3.0));
        assert_eq!((n.average_ms, n.max_ms), (Some(20.0), Some(30)));
        assert_eq!(Numbers::of(&[]), Numbers::default());
        assert_eq!(line(0, 120, 6, &spans), [Some(20.0), None, None, None, None, Some(20.0)]);
        let two = [vec![Slot::Present, Slot::Lost], vec![Slot::Slow, Slot::Present]];
        assert_eq!(worst(&two), [Slot::Slow, Slot::Lost]);
    }
}
