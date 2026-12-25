//! What the screens about monitoring show, read from the database in one go on its own thread.

use crate::i18n::local_seconds;
use crate::run::identities;
use crate::service::control::Status;
use crate::service::watch;
use bsip_core::device::State;
use bsip_core::identify::Kind;
use bsip_core::monitor::incident::{self, incidents, others, Incident, Others, Outage};
use bsip_core::monitor::picture::{strip, Numbers, Slot, Span};
use bsip_core::monitor::schedule::{How, Repeat, Schedule};
use bsip_core::monitor::{Goal, Hours, Monitor, Watch, MAX_WATCHED};
use bsip_core::store::{Latest, Service, Store, StoreError};
use std::collections::HashMap;

pub const DAY: i64 = 86_400;
/// A strip shows a day in half hours.
pub const SLOT: i64 = 1_800;
pub const SLOTS: usize = 48;
/// Incidents stay in the lists for so long.
const LATELY: i64 = 7 * DAY;
/// For so many slow answers the usual time is looked up.
const MANY_SLOW: usize = 50;

/// The service, and which sites it is to watch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceNow {
    pub service: Service,
    pub status: Status,
    pub on: Vec<i64>,
}

/// Monitoring of one site.
#[derive(Debug, Clone, Default)]
pub struct Watching {
    pub site: i64,
    pub monitor: Monitor,
    pub schedules: Vec<Schedule>,
    pub watches: Vec<Watch>,
    pub latest: HashMap<i64, Latest>,
    /// When the strips begin.
    pub from: i64,
    /// The last 24 hours of every target, and what they come to.
    pub strips: HashMap<i64, Vec<Slot>>,
    pub numbers: HashMap<i64, Numbers>,
    pub outages: Vec<Outage>,
    pub incidents: Vec<Incident>,
    /// For outages with slow answers: the average then, and on other days.
    pub slow: HashMap<i64, (u32, Option<u32>)>,
}

fn average(spans: &[Span]) -> Option<u32> {
    Numbers::of(spans).average_ms.map(|ms| ms.round().max(1.0) as u32)
}

impl Watching {
    pub fn read(store: &Store, site: i64, now: i64) -> Result<Self, StoreError> {
        let from = now - now.rem_euclid(SLOT) + SLOT - DAY;
        let outages = store.outages(site, now - LATELY)?;
        let mut slow = HashMap::new();
        let is_slow = |o: &&Outage| o.kind == incident::Kind::Slow;
        for o in outages.iter().filter(is_slow).take(MANY_SLOW) {
            let then = store.spans(o.watch, o.start, o.end.unwrap_or(now), now)?;
            let before = store.spans(o.watch, o.start - LATELY, o.start, now)?;
            slow.extend(average(&then).map(|ms| (o.id, (ms, average(&before)))));
        }
        let spans = store.recent(site, from, SLOT)?;
        let watches = store.watches(site)?;
        let mut of_watch: HashMap<i64, Vec<Outage>> = HashMap::new();
        for o in &outages {
            of_watch.entry(o.watch).or_default().push(o.clone());
        }
        let picture = |w: &Watch| {
            let spans = spans.get(&w.id).map_or(&[][..], |s| s);
            let outages = of_watch.get(&w.id).map_or(&[][..], |o| o);
            (w.id, strip(from, SLOT, SLOTS, spans, outages))
        };
        Ok(Self {
            site,
            monitor: store.monitor(site)?,
            schedules: store.schedules(site)?.into_iter().map(|(s, _)| s).collect(),
            latest: store.latest(site)?,
            from,
            strips: watches.iter().map(picture).collect(),
            numbers: spans.iter().map(|(id, s)| (*id, Numbers::of(s))).collect(),
            watches,
            incidents: incidents(&outages),
            outages,
            slow,
        })
    }

    pub fn watch(&self, goal: Goal) -> Option<&Watch> {
        self.watches.iter().find(|w| w.goal == goal)
    }

    /// The outage of a target that lasts now.
    pub fn lasting(&self, watch: i64, kind: incident::Kind) -> Option<&Outage> {
        self.outages.iter().find(|o| o.watch == watch && o.kind == kind && o.end.is_none())
    }

    pub fn devices(&self) -> Vec<(i64, Hours)> {
        let device = |w: &Watch| match w.goal {
            Goal::Device(id) => Some((id, w.hours)),
            _ => None,
        };
        self.watches.iter().filter_map(device).collect()
    }
}

/// Everything the user sets for one site. It is saved together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setup {
    pub monitor: Monitor,
    pub schedules: Vec<Schedule>,
    pub watched: Vec<(i64, Hours)>,
}

impl Setup {
    pub fn of(w: &Watching) -> Self {
        let (monitor, schedules) = (w.monitor.clone(), w.schedules.clone());
        Self { monitor, schedules, watched: w.devices() }
    }

    /// What a site starts with: two scans, and the devices that everybody needs.
    pub fn first(store: &Store, site: i64) -> Result<Self, StoreError> {
        let (devices, picture) = (store.devices(site)?, store.picture(site)?);
        let found = identities(store, site, &devices, &picture)?;
        let needed = devices.iter().filter(|d| d.state != State::NotAllowed).filter(|d| {
            let said = found.get(&d.id).and_then(|i| i.kind.as_ref()).map(|k| k.value);
            matches!(
                d.details.kind.or(said),
                Some(
                    Kind::Router
                        | Kind::Switch
                        | Kind::AccessPoint
                        | Kind::Firewall
                        | Kind::Server
                        | Kind::Nas
                )
            )
        });
        let mut needed: Vec<_> = needed.collect();
        needed.sort_by_key(|d| d.ip);
        let plan = |how, repeat| Schedule { id: 0, on: true, how, range: String::new(), repeat };
        let often = Repeat::Often { every: 30, from: 7 * 60, to: 19 * 60, days: 0b011_1111 };
        Ok(Self {
            monitor: Monitor::default(),
            schedules: vec![plan(How::Find, often), plan(How::Full, Repeat::Daily { at: 18 * 60 })],
            watched: needed.iter().take(MAX_WATCHED).map(|d| (d.id, Hours::Always)).collect(),
        })
    }

    /// Whether the site is watched at all is not part of this.
    pub fn save(&self, store: &mut Store, site: i64, now: i64) -> Result<(), StoreError> {
        let before = store.monitor(site)?;
        let on = before.on;
        let when = |m: &Monitor| (m.safety, m.safety_day, m.safety_at);
        if when(&before) != when(&self.monitor) {
            store.set_setting(&watch::since(site), &now.to_string())?;
        }
        let new = &self.monitor;
        if (before.assess, before.assess_day) != (new.assess, new.assess_day) {
            store.set_setting(&watch::assess_since(site), &now.to_string())?;
        }
        let when = |m: &Monitor| (m.speed, m.speed_day, m.speed_at);
        if when(&before) != when(new) {
            store.set_setting(&watch::speed_since(site), &now.to_string())?;
        }
        store.save_monitor(site, &Monitor { on, ..self.monitor.clone() })?;
        let old = store.schedules(site)?;
        for (s, _) in old.iter().filter(|(s, _)| !self.schedules.iter().any(|n| n.id == s.id)) {
            store.delete_schedule(s.id)?;
        }
        // One that is saved again starts to count anew, so only what changed is saved.
        for s in self.schedules.iter().filter(|s| !old.iter().any(|(o, _)| o == *s)) {
            store.save_schedule(site, s, now)?;
        }
        store.set_watched(site, &self.watched)
    }
}

/// One target over some days.
#[derive(Debug, Clone)]
pub struct History {
    pub site: i64,
    pub goal: Goal,
    pub days: u32,
    pub from: i64,
    pub to: i64,
    pub spans: Vec<Span>,
    /// Only lost connections, the newest first.
    pub outages: Vec<(Outage, Others)>,
}

impl History {
    pub fn read(
        store: &Store,
        (site, goal, days): (i64, Goal, u32),
        now: i64,
    ) -> Result<Self, StoreError> {
        let from = match days {
            1 => now - now.rem_euclid(SLOT) + SLOT - DAY,
            _ => now - local_seconds(now).rem_euclid(DAY) - (i64::from(days) - 1) * DAY,
        };
        let to = from + i64::from(days) * DAY;
        let mut history = Self { site, goal, days, from, to, spans: vec![], outages: vec![] };
        if let Some(watch) = store.watch_of(site, goal)? {
            history.spans = store.spans(watch, from, to, now)?;
            let all = store.outages(site, from)?;
            let own = all.iter().filter(|o| {
                let is_lost = o.kind == incident::Kind::Lost;
                is_lost && o.watch == watch && o.end.is_none_or(|end| end >= from)
            });
            history.outages = own.map(|o| (o.clone(), others(o, &all))).collect();
        }
        Ok(history)
    }
}
