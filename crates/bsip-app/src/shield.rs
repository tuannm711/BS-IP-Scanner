//! Everything the screens and the service know about the security of a site, put together from
//! the database on the thread that owns it.

use crate::checking::{self, Known as Seen, Order};
use crate::run::identities;
use bsip_core::device::Device;
use bsip_core::findings::Finding;
use bsip_core::identify::Identity;
use bsip_core::security::judge::{judge, Danger, Issue, Judged, Level, Subject, Weakness};
use bsip_core::security::known::Known;
use bsip_core::store::{Accepted, Checked, Safety, Span, Status, Store, StoreError, Told};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// Days after which the user should check again.
pub const OLD: i64 = 30;

#[derive(Debug, Clone, Default)]
pub struct Shield {
    /// The last checks that ended, the newest first.
    pub checks: Vec<Safety>,
    pub checked: HashMap<i64, Checked>,
    pub told: Vec<Told>,
    pub judged: Judged,
    pub spans: BTreeMap<Danger, Span>,
    pub accepted: Vec<Accepted>,
    pub notes: HashMap<Issue, String>,
    /// The day of the file of weaknesses, such as `2026-12-20`.
    pub data: Option<String>,
    /// Seconds that a check of all devices takes.
    pub seconds: u64,
}

/// The devices as they are judged.
fn subjects<'a>(
    devices: &'a [Device],
    identities: &'a HashMap<i64, Arc<Identity>>,
    told: &'a [Told],
) -> Vec<Subject<'a>> {
    let subject = |d: &'a Device| {
        let identity = identities.get(&d.id);
        let text = |found: Option<&'a bsip_core::identify::Found<String>>| {
            found.map_or("", |f| f.value.as_str())
        };
        let found = identity.and_then(|i| i.kind.as_ref()).map(|k| k.value);
        Subject {
            device: d.id,
            kind: d.details.kind.or(found),
            vendor: text(identity.and_then(|i| i.vendor.as_ref())),
            model: text(identity.and_then(|i| i.model.as_ref())),
            firmware: text(identity.and_then(|i| i.firmware.as_ref())),
            services: told.iter().filter(|t| t.device == d.id).map(|t| &t.service).collect(),
        }
    };
    devices.iter().map(subject).collect()
}

impl Shield {
    pub fn load(
        store: &Store,
        site: i64,
        seen: Seen,
        known: Option<&Known>,
        now: i64,
    ) -> Result<Self, StoreError> {
        let (devices, _, identities) = seen;
        let (told, checked) = (store.services(site)?, store.checked(site)?);
        // A site that nobody has checked has no dangers, only devices with a known firmware.
        let judged = match checked.is_empty() {
            true => Judged::default(),
            false => {
                let own: Vec<_> =
                    devices.iter().filter(|d| checked.contains_key(&d.id)).cloned().collect();
                judge(&subjects(&own, identities, &told), known, now)
            }
        };
        let jobs = checking::jobs_of(seen, &told, None, Order::default());
        let checks = store.safeties(site, 10)?;
        Ok(Self {
            checks: checks.into_iter().filter(|c| c.status != Status::Running).collect(),
            checked,
            judged,
            spans: store.dangers(site)?,
            accepted: store.accepted(site)?,
            notes: store.danger_notes(site)?,
            data: known.map(|k| k.date.clone()),
            seconds: checking::seconds(&jobs),
            told,
        })
    }

    /// Was this site ever checked?
    pub fn is_checked(&self) -> bool {
        !self.checks.is_empty() || !self.checked.is_empty()
    }

    /// When the last check began.
    pub fn time(&self) -> Option<i64> {
        self.checks.first().map(|c| c.started)
    }

    pub fn acceptance(&self, danger: &Danger, now: i64) -> Option<&Accepted> {
        self.accepted.iter().find(|a| a.covers(danger, now))
    }

    /// The dangers that nobody has accepted, the worst issue first.
    pub fn open(&self, now: i64) -> BTreeMap<Issue, Vec<&Danger>> {
        let mut out: BTreeMap<Issue, Vec<&Danger>> = BTreeMap::new();
        for d in self.judged.dangers.iter().filter(|d| self.acceptance(d, now).is_none()) {
            out.entry(d.issue).or_default().push(d);
        }
        out
    }

    /// Acceptances that still hide something.
    pub fn in_force(&self, now: i64) -> Vec<&Accepted> {
        let hides = |a: &&Accepted| self.judged.dangers.iter().any(|d| a.covers(d, now));
        self.accepted.iter().filter(hides).collect()
    }

    /// Was it found by the last check, and not by one before?
    pub fn is_new(&self, danger: &Danger) -> bool {
        let [last, _, ..] = self.checks.as_slice() else { return false };
        self.spans.get(danger).is_some_and(|s| s.first >= last.started)
    }

    /// Dangers that the last check did not find any more, by issue and device.
    pub fn gone(&self) -> usize {
        let [last, _, ..] = self.checks.as_slice() else { return 0 };
        let still = |d: &Danger| {
            self.judged.dangers.iter().any(|o| (o.issue, o.device) == (d.issue, d.device))
        };
        let gone = self.spans.iter().filter(|(d, s)| {
            s.gone.is_some_and(|time| time >= last.started) && !still(d)
        });
        gone.map(|(d, _)| (d.issue, d.device)).collect::<BTreeSet<_>>().len()
    }

    /// What is dangerous at one port, the worst first.
    pub fn at(&self, device: i64, port: u16) -> impl Iterator<Item = &Danger> {
        self.judged.dangers.iter().filter(move |d| d.device == device && d.port == port)
    }

    pub fn weaknesses_at(&self, device: i64, port: u16) -> impl Iterator<Item = &Weakness> {
        self.judged.weaknesses.iter().filter(move |w| w.device == device && w.port == port)
    }
}

/// Devices of dangers, each once, in the order of the list.
pub fn devices(dangers: &[&Danger]) -> Vec<i64> {
    let mut out: Vec<i64> = vec![];
    for d in dangers {
        if !out.contains(&d.device) {
            out.push(d.device);
        }
    }
    out
}

/// How many issues there are of a level.
pub fn count(open: &BTreeMap<Issue, Vec<&Danger>>, level: Level) -> usize {
    open.keys().filter(|i| i.level() == level).count()
}

/// Dangers of one answer alone, to count them while the others are still asked.
pub fn count_of(answer: &checking::Answer, now: i64) -> usize {
    let services = answer.services.iter().collect();
    let device = answer.device;
    let subject = Subject { device, kind: None, vendor: "", model: "", firmware: "", services };
    judge(&[subject], None, now).dangers.len()
}

/// Judges a site with what is known now, and remembers what is new. Returns the new findings.
pub fn settle(
    store: &mut Store,
    site: i64,
    known: Option<&Known>,
    now: i64,
) -> Result<Vec<Finding>, StoreError> {
    let (devices, picture) = (store.devices(site)?, store.picture(site)?);
    let identities = identities(store, site, &devices, &picture)?;
    let shield = Shield::load(store, site, (&devices, &picture, &identities), known, now)?;
    if !shield.is_checked() {
        return Ok(vec![]);
    }
    store.settle(site, &shield.judged.dangers, now)
}
