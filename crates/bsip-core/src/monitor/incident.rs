//! Puts outages that belong together into one line for the user.

use super::Goal;

/// Outages that start within this time have the same reason, most likely.
const TOGETHER: i64 = 120;
/// So many devices make a common reason likely.
const MANY: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lost,
    Slow,
}

impl Kind {
    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            Kind::Lost => "lost",
            Kind::Slow => "slow",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outage {
    pub id: i64,
    pub watch: i64,
    pub goal: Goal,
    pub kind: Kind,
    pub start: i64,
    /// None while it lasts.
    pub end: Option<i64>,
    /// When the service was sure.
    pub found: i64,
    pub handled: Option<i64>,
    pub note: String,
}

impl Outage {
    fn overlaps(&self, other: &Outage) -> bool {
        let before = |a: &Outage, b: &Outage| a.end.is_some_and(|end| end <= b.start);
        !before(self, other) && !before(other, self)
    }

    fn starts_with(&self, other: &Outage) -> bool {
        self.start.abs_diff(other.start) <= TOGETHER as u64 && self.overlaps(other)
    }
}

/// What else was gone during an outage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Others {
    /// Everything else answered.
    None,
    /// These were lost at the same moment.
    Together(Vec<Goal>),
    /// These were gone already, or went later.
    Meanwhile(Vec<Goal>),
}

pub fn others(outage: &Outage, all: &[Outage]) -> Others {
    let rest = all.iter().filter(|o| o.kind == Kind::Lost && o.id != outage.id);
    let rest: Vec<&Outage> = rest.filter(|o| o.overlaps(outage)).collect();
    let mut together: Vec<Goal> =
        rest.iter().filter(|o| o.starts_with(outage)).map(|o| o.goal).collect();
    if !together.is_empty() {
        together.dedup();
        return Others::Together(together);
    }
    let mut meanwhile: Vec<Goal> = rest.iter().map(|o| o.goal).collect();
    meanwhile.dedup();
    if meanwhile.is_empty() { Others::None } else { Others::Meanwhile(meanwhile) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// One device is gone.
    Device,
    /// Three or more devices went at the same moment.
    Many,
    /// The gateway is gone; what went with it is in the list as well.
    Gateway,
    /// Only the internet is gone.
    Internet,
    Slow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incident {
    pub what: What,
    /// Never empty. The one that gives the incident its name is the first.
    pub outages: Vec<Outage>,
    pub start: i64,
    /// None while a part of it lasts.
    pub end: Option<i64>,
    pub found: i64,
    /// What went at the same time or was gone, but is not part of this.
    pub others: Others,
}

impl Incident {
    fn new(what: What, outages: Vec<Outage>, all: &[Outage]) -> Self {
        let start = outages.iter().map(|o| o.start).min().unwrap_or_default();
        let ends: Option<Vec<i64>> = outages.iter().map(|o| o.end).collect();
        let found = outages.iter().map(|o| o.found).min().unwrap_or_default();
        let others = match outages.as_slice() {
            [one] => others(one, all),
            _ => Others::None,
        };
        Self { what, start, end: ends.and_then(|e| e.into_iter().max()), found, others, outages }
    }

    /// When the user handled all of it.
    pub fn handled(&self) -> Option<i64> {
        let all: Option<Vec<i64>> = self.outages.iter().map(|o| o.handled).collect();
        all.and_then(|all| all.into_iter().max())
    }

    pub fn ids(&self) -> Vec<i64> {
        self.outages.iter().map(|o| o.id).collect()
    }
}

/// The newest first.
pub fn incidents(all: &[Outage]) -> Vec<Incident> {
    let mut rest: Vec<&Outage> = all.iter().filter(|o| o.kind == Kind::Lost).collect();
    rest.sort_by_key(|o| (o.start, o.id));
    let mut out = Vec::new();
    // Takes everything out of `rest` that went together with the first one.
    let take = |rest: &mut Vec<&Outage>, first: &Outage, devices: bool| -> Vec<Outage> {
        let fits = |o: &&Outage| {
            o.id != first.id
                && o.starts_with(first)
                && (!devices || matches!(o.goal, Goal::Device(_)))
        };
        let group: Vec<Outage> = rest.iter().copied().filter(fits).cloned().collect();
        rest.retain(|o| o.id != first.id && !fits(o));
        std::iter::once(first.clone()).chain(group).collect()
    };
    let gateways: Vec<&Outage> =
        rest.iter().copied().filter(|o| o.goal == Goal::Gateway).collect();
    for gateway in gateways {
        let group = take(&mut rest, gateway, false);
        out.push(Incident::new(What::Gateway, group, all));
    }
    while let Some(first) = rest.first().copied() {
        if first.goal == Goal::Internet {
            rest.remove(0);
            out.push(Incident::new(What::Internet, vec![first.clone()], all));
            continue;
        }
        let group = take(&mut rest, first, true);
        if group.len() >= MANY {
            out.push(Incident::new(What::Many, group, all));
        } else {
            out.extend(group.into_iter().map(|o| Incident::new(What::Device, vec![o], all)));
        }
    }
    let slow = all.iter().filter(|o| o.kind == Kind::Slow);
    out.extend(slow.map(|o| Incident::new(What::Slow, vec![o.clone()], all)));
    out.sort_by_key(|i| std::cmp::Reverse((i.start, i.outages[0].id)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lost(id: i64, goal: Goal, start: i64, end: Option<i64>) -> Outage {
        let kind = Kind::Lost;
        let note = String::new();
        Outage { id, watch: id, goal, kind, start, end, found: start + 120, handled: None, note }
    }

    #[test]
    fn three_devices_at_once_are_one_incident() {
        let all = [
            lost(1, Goal::Device(1), 1_000, Some(1_240)),
            lost(2, Goal::Device(2), 1_010, Some(1_240)),
            lost(3, Goal::Device(3), 1_060, Some(1_300)),
            lost(4, Goal::Device(4), 5_000, None),
        ];
        let found = incidents(&all);
        assert_eq!(found.iter().map(|i| i.what).collect::<Vec<_>>(), [What::Device, What::Many]);
        assert_eq!((found[1].start, found[1].end), (1_000, Some(1_300)));
        assert_eq!((found[0].end, &found[0].others), (None, &Others::None));
        assert_eq!(incidents(&all[..2]).len(), 2, "two may be a coincidence");
    }

    #[test]
    fn what_goes_with_the_gateway_belongs_to_it() {
        let all = [
            lost(1, Goal::Internet, 1_000, Some(2_000)),
            lost(2, Goal::Gateway, 1_020, Some(1_900)),
            lost(3, Goal::Device(3), 1_050, Some(1_900)),
            lost(4, Goal::Internet, 9_000, None),
        ];
        let found = incidents(&all);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].what, &found[0].others), (What::Internet, &Others::None));
        assert_eq!((found[1].what, found[1].ids()), (What::Gateway, vec![2, 1, 3]));
    }

    #[test]
    fn what_else_was_gone() {
        let all = [
            lost(1, Goal::Device(1), 0, Some(90_000)),
            lost(2, Goal::Device(2), 5_000, Some(5_600)),
            lost(3, Goal::Device(3), 5_060, Some(5_600)),
            lost(4, Goal::Device(4), 90_000, None),
        ];
        assert_eq!(others(&all[1], &all), Others::Together(vec![Goal::Device(3)]));
        let meanwhile = vec![Goal::Device(2), Goal::Device(3)];
        assert_eq!(others(&all[0], &all), Others::Meanwhile(meanwhile));
        assert_eq!(others(&all[3], &all), Others::None, "one ended when the other began");
    }

    #[test]
    fn an_incident_is_handled_when_all_of_it_is() {
        let mut all = vec![lost(1, Goal::Gateway, 0, None), lost(2, Goal::Internet, 0, None)];
        all[0].handled = Some(7);
        assert_eq!(incidents(&all)[0].handled(), None);
        all[1].handled = Some(9);
        assert_eq!(incidents(&all)[0].handled(), Some(9));
    }
}
