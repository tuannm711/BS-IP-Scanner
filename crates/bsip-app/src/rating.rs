//! Collects everything that is known about a site, lets it be judged, and keeps the score. For
//! the window as well as for the service, on the thread that owns the database.

use crate::book::Shared;
use crate::infra::Infra;
use crate::network::Network;
use crate::run::identities;
use crate::searching;
use crate::shield::Shield;
use bsip_core::assess::facts::{Facts, Line as Measure, Member, Papers, Presence, Room, Search,
    Watching};
use bsip_core::assess::wiring::wiring;
use bsip_core::assess::{judge, score, Mark, Outcome, Why, LASTS};
use bsip_core::device::{Device, State};
use bsip_core::dhcp::{self, Stand};
use bsip_core::findings::Kind as Found;
use bsip_core::identify::Kind;
use bsip_core::monitor::picture::Numbers;
use bsip_core::monitor::Goal;
use bsip_core::profile::{Customer, Profile};
use bsip_core::security::known::Known;
use bsip_core::site::Site;
use bsip_core::speed::{self, Speed};
use bsip_core::store::{Assessment, LeftOut, Line, Measured, Server, Store, StoreError};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Ipv4Addr;

const DAY: i64 = 86_400;
/// Connections are judged over this time, when at least so many days of it were watched.
const LATELY: i64 = 30 * DAY;
pub const ENOUGH_DAYS: usize = 7;
/// A search for servers counts for so long.
const SEARCHED: i64 = 30 * DAY;
/// So many assessments are shown.
const SHOWN: usize = 24;
/// Below this share of the plan the internet is slow.
const SLOW: f32 = 0.8;

/// Everything about the assessment and the measurements of a site that the screens show.
#[derive(Debug, Clone, Default)]
pub struct Rating {
    /// The newest first.
    pub assessments: Vec<Assessment>,
    pub left_out: Vec<LeftOut>,
    /// The newest first.
    pub speeds: Vec<Measured>,
    pub line: Line,
    pub servers: Vec<Server>,
    /// Addresses of the range that were used in the last week.
    pub used: Option<usize>,
    /// On so many of the last 30 days the site was watched.
    pub days: usize,
    /// The user has agreed to measure with the server on the internet.
    pub agreed: bool,
}

/// The setting that keeps this agreement.
pub const AGREED: &str = "speed_agreed";

impl Rating {
    pub fn load(store: &Store, site: i64, now: i64) -> Result<Self, StoreError> {
        let line = store.line(site)?;
        let left_out = store.left_out(site)?;
        let mut assessments = store.assessments(site, SHOWN)?;
        if let Some(last) = assessments.first_mut() {
            // What the user left out since counts at once.
            for o in &mut last.outcomes {
                match left_out.iter().any(|l| l.check == o.check) {
                    true => o.mark = Mark::LeftOut,
                    false if o.mark == Mark::LeftOut => o.mark = Mark::Unknown(Why::Again),
                    false => {}
                }
            }
            last.score = score(&last.outcomes);
        }
        Ok(Self {
            assessments,
            left_out,
            speeds: store.speeds(site)?,
            servers: store.servers(site)?,
            used: searching::used(store, site, &line, now)?,
            line,
            days: days(store, site, now)?,
            agreed: store.setting(AGREED)?.as_deref() == Some("1"),
        })
    }

    pub fn last(&self) -> Option<&Assessment> {
        self.assessments.first()
    }

    /// The last measurement of the internet, and the last one with another computer.
    pub fn internet(&self) -> Option<&Measured> {
        self.speeds.iter().find(|m| m.partner.is_none())
    }

    pub fn pair(&self) -> Option<&Measured> {
        self.speeds.iter().find(|m| m.partner.is_some())
    }

    pub fn answered(&self, site: &Site) -> Vec<(&Server, Stand)> {
        searching::last(&self.servers, &self.line, site)
    }
}

/// On how many of the last days the site was watched: the target with the most of them.
fn days(store: &Store, site: i64, now: i64) -> Result<usize, StoreError> {
    let watches = store.watches(site)?;
    let first = watches.iter().find(|w| w.goal == Goal::Gateway).or(watches.first());
    let Some(watch) = first else { return Ok(0) };
    let spans = store.spans(watch.id, now - LATELY, now, now)?;
    Ok(spans.iter().map(|s| s.time.div_euclid(DAY)).collect::<BTreeSet<_>>().len())
}

/// The last measurement that is not too old. One over a cable says more about the line.
fn newest(all: &[Measured], is_pair: bool, now: i64) -> Option<&Measured> {
    let fresh = || {
        let good = move |m: &&Measured| m.partner.is_some() == is_pair && now - m.time < LASTS;
        all.iter().filter(good)
    };
    fresh().find(|m| !m.wireless).or_else(|| if is_pair { None } else { fresh().next() })
}

fn watching(
    store: &Store,
    site: i64,
    kinds: &HashMap<i64, Option<Kind>>,
    now: i64,
) -> Result<Option<Watching>, StoreError> {
    if days(store, site, now)? < ENOUGH_DAYS {
        return Ok(None);
    }
    let outages = store.outage_counts(site, now - LATELY)?;
    let mut out = Watching::default();
    for w in store.watches(site)? {
        let numbers = Numbers::of(&store.spans(w.id, now - LATELY, now, now)?);
        let Some(share) = numbers.present else { continue };
        let device = if let Goal::Device(id) = w.goal { Some(id) } else { None };
        let presence = Presence {
            device,
            kind: device.and_then(|id| kinds.get(&id).copied().flatten()),
            share,
            average_ms: numbers.average_ms,
            outages: outages.get(&w.id).copied().unwrap_or(0),
        };
        match w.goal {
            Goal::Gateway => out.gateway = Some(presence),
            Goal::Internet => out.internet = Some(presence),
            Goal::Device(_) => out.devices.push(presence),
        }
    }
    Ok(Some(out))
}

/// The devices of the last scan, each with the network it is in.
fn members(infra: &Infra, devices: &[Device]) -> Vec<Member> {
    let prefix = |ip: Ipv4Addr| u32::from(ip) >> 8;
    let told: Vec<(u32, Option<u16>)> = infra.view(|view| {
        let vlan = |k| view.vlan_of(k).map(|(vlan, _)| vlan);
        infra.known.iter().map(|k| (prefix(k.ip), vlan(k))).collect()
    });
    // A device that no switch tells about is where most of its neighbours are.
    let mut most: BTreeMap<u32, BTreeMap<u16, usize>> = BTreeMap::new();
    for (net, vlan) in &told {
        if let Some(vlan) = vlan {
            *most.entry(*net).or_default().entry(*vlan).or_default() += 1;
        }
    }
    let usual = |net: u32| most.get(&net)?.iter().max_by_key(|(_, n)| **n).map(|(v, _)| *v);
    let one = |(k, (net, vlan)): (&bsip_core::infra::map::Known, &(u32, Option<u16>))| {
        let device = devices.iter().find(|d| d.id == k.id)?;
        Some(Member {
            id: k.id,
            ip: k.ip,
            kind: k.kind,
            has_name: !k.name.is_empty(),
            is_unknown: k.state == State::Unknown,
            is_banned: k.state == State::NotAllowed,
            fixed_ip: device.details.fixed_ip,
            net: vlan.or_else(|| usual(*net)).map_or(*net, u32::from),
        })
    };
    let online = infra.known.iter().zip(&told).filter(|(k, _)| k.online);
    online.filter_map(one).collect()
}

/// The VLANs of the switches, and how many of them the site describes.
fn vlans(infra: &Infra) -> Option<(usize, usize)> {
    let readings = infra.saved.iter().map(|s| &s.reading).filter(|r| r.knows_vlans());
    let all: BTreeSet<u16> = readings.flat_map(|r| r.vlans.keys().copied()).collect();
    let is_noted = |n: &&u16| {
        let noted = infra.site.vlans.iter().find(|v| v.number == **n);
        noted.is_some_and(|v| !v.name.trim().is_empty() && !v.subnet.trim().is_empty())
    };
    (!all.is_empty()).then(|| (all.len(), all.iter().filter(is_noted).count()))
}

/// The profile of a site and its customer.
fn of_site(customers: &[Customer], key: i64) -> Option<(&Customer, &Profile)> {
    let mut all = customers.iter().flat_map(|c| c.profiles.iter().map(move |p| (c, p)));
    all.find(|(_, p)| key != 0 && p.site == key)
}

/// What the profile of the site says. None while it is locked. Nothing secret leaves it.
fn papers(book: &Shared, infra: &Infra) -> Option<Papers> {
    let book = book.lock();
    let open = book.open.as_ref()?;
    let needs = |k: &&bsip_core::infra::map::Known| {
        matches!(k.kind, Some(Kind::Switch | Kind::Router | Kind::Firewall))
            || Some(k.ip) == infra.site.gateway_ip
    };
    let gear: Vec<_> = infra.known.iter().filter(|k| k.online).filter(needs).collect();
    let mut out = Papers { gear: gear.len(), ..Papers::default() };
    let found = of_site(&open.customers, infra.site.key);
    for k in gear {
        let mut items = found.iter().flat_map(|(_, p)| &p.items).filter(|item| {
            item.linked
                && match item.mac.parse().ok() {
                    Some(mac) => k.mac == Some(mac),
                    None => item.address.trim() == k.ip.to_string(),
                }
        });
        let item = items.next();
        let has_file = |id: u64| found.is_some_and(|(_, p)| p.files.iter().any(|f| f.item == id));
        if !item.is_some_and(|i| has_file(i.id)) {
            out.without_config.push(k.id);
        }
        let has_login = |i: &bsip_core::profile::Item| {
            i.accounts.iter().any(|a| !a.user.trim().is_empty() || !a.password.is_empty())
        };
        if !item.is_some_and(has_login) {
            out.without_login.push(k.id);
        }
    }
    if let Some((customer, profile)) = found {
        out.has_provider = profile
            .lines
            .iter()
            .any(|l| !l.provider.trim().is_empty() && !l.support.trim().is_empty());
        let reachable = |c: &&bsip_core::profile::Contact| {
            !c.phone.trim().is_empty() || !c.email.trim().is_empty()
        };
        out.contacts = customer.contacts.iter().filter(reachable).count();
    }
    Some(out)
}

/// Takes the plan of the line, and the range when the user typed none, out of the open profile.
/// They are kept, because they are needed while it is locked.
pub fn take_plan(store: &Store, site: &Site, book: &Shared) -> Result<(), StoreError> {
    let (plan, range) = {
        let book = book.lock();
        let Some(open) = &book.open else { return Ok(()) };
        let Some((_, profile)) = of_site(&open.customers, site.key) else { return Ok(()) };
        let plan = profile.lines.iter().find_map(|l| speed::plan(&l.plan));
        let ranges: Vec<_> =
            profile.network.dhcp.iter().filter_map(|d| dhcp::range(&d.range)).collect();
        // The one that this network gets its addresses from.
        let own = site.gateway_ip.map(|g| u32::from(g) >> 8);
        let fits = |r: &&(Ipv4Addr, Ipv4Addr)| Some(u32::from(r.0) >> 8) == own;
        (plan, ranges.iter().find(fits).or(ranges.first()).copied())
    };
    let line = store.line(site.id)?;
    if let Some((down, up)) = plan {
        if (Some(down), up) != (line.plan_down, line.plan_up) {
            store.save_plan(site.id, Some(down), up)?;
        }
    }
    if range.is_some() && line.range.is_none() {
        store.save_range(site.id, range)?;
    }
    Ok(())
}

/// What the checks look at.
fn facts(
    store: &Store,
    (devices, infra, shield): (&[Device], &Infra, &Shield),
    book: Option<&Shared>,
    now: i64,
) -> Result<Facts, StoreError> {
    let site = &infra.site;
    let (line, speeds) = (store.line(site.id)?, store.speeds(site.id)?);
    let kinds = infra.known.iter().map(|k| (k.id, k.kind)).collect();
    let flaws = infra.looks.iter().map(|(at, (_, flaws))| (*at, flaws.clone())).collect();
    let servers = store.servers(site.id)?;
    let searched = line.searched.is_some_and(|time| now - time < SEARCHED);
    let search = searched.then(|| {
        let here = searching::last(&servers, &line, site);
        let device = |s: &Server| infra.known.iter().find(|k| k.ip == s.offer.server);
        let strange = here.iter().filter(|(_, stand)| *stand == Stand::Stranger);
        Search {
            strangers: strange.map(|(s, _)| device(s).map(|k| k.id)).collect(),
            servers: here.len(),
        }
    });
    let used = searching::used(store, site.id, &line, now)?;
    let backup = store.setting("profile_backup_time")?.and_then(|t| t.parse::<i64>().ok());
    Ok(Facts {
        dangers: shield
            .is_checked()
            .then(|| shield.judged.dangers.iter().map(|d| (d.issue, d.device)).collect()),
        members: members(infra, devices),
        wiring: infra.view(|view| wiring(view, &infra.issues, &flaws)),
        watching: watching(store, site.id, &kinds, now)?,
        search,
        room: line.range.zip(used).map(|((first, last), used)| Room { first, last, used }),
        conflicts: store.conflicts(site.id, now - LATELY)?,
        line: newest(&speeds, false, now).map(|m| Measure {
            down: m.speed.down,
            delay: m.speed.delay,
            busy: m.speed.busy,
            loss: m.speed.loss,
            plan: line.plan_down,
            time: m.time,
        }),
        floors: newest(&speeds, true, now).map(|m| (m.speed.down.min(m.speed.up), m.time)),
        papers: book.and_then(|b| papers(b, infra)),
        vlans: vlans(infra),
        backup: backup.filter(|t| *t > 0).map(|t| (now - t).max(0) / DAY),
        has_profiles: store.vault_header()?.is_some(),
    })
}

/// Puts in what an assessment before has seen, where it still counts, and what the user left out.
fn complete(outcomes: &mut [Outcome], before: &[Assessment], left_out: &[LeftOut], now: i64) {
    for o in outcomes {
        if left_out.iter().any(|l| l.check == o.check) {
            o.mark = Mark::LeftOut;
            continue;
        }
        if !o.check.needs_profile() || o.mark != Mark::Unknown(Why::Locked) {
            continue;
        }
        let old = before.iter().find_map(|a| {
            let old = a.outcome(o.check).filter(|o| o.points().is_some())?;
            Some((old, old.kept.unwrap_or(a.time)))
        });
        if let Some((old, time)) = old.filter(|(_, time)| now - time < LASTS) {
            *o = Outcome { kept: Some(time), ..old.clone() };
        }
    }
}

/// Judges a site with what is known now, and saves it. Returns the score before and now.
pub fn assess(
    store: &mut Store,
    site: i64,
    book: Option<&Shared>,
    known: Option<&Known>,
    now: i64,
) -> Result<(Option<u32>, Option<u32>), StoreError> {
    let (devices, picture) = (store.devices(site)?, store.picture(site)?);
    let found = identities(store, site, &devices, &picture)?;
    let seen = (&devices[..], &picture[..], &found);
    let shield = Shield::load(store, site, seen, known, now)?;
    let infra = Infra::with(store, site, seen, now)?;
    if let Some(book) = book {
        take_plan(store, &infra.site, book)?;
    }
    let mut outcomes = judge(&facts(store, (&devices, &infra, &shield), book, now)?);
    let before = store.assessments(site, SHOWN)?;
    complete(&mut outcomes, &before, &store.left_out(site)?, now);
    let score = score(&outcomes);
    store.save_assessment(site, score, &outcomes, now)?;
    Ok((before.first().and_then(|a| a.score), score))
}

/// Is the way out of this computer over Wi-Fi?
pub fn is_wireless(network: &dyn Network) -> bool {
    let all = network.adapters().unwrap_or_default();
    all.iter().find(|a| a.gateway.is_some()).is_some_and(|a| a.wireless)
}

/// Saves a measurement of the internet. Returns what is to be told when it is slow and that is
/// new.
pub fn keep_internet(
    store: &mut Store,
    site: i64,
    speed: &Speed,
    wireless: bool,
    now: i64,
) -> Result<Option<String>, StoreError> {
    store.save_speed(site, None, speed, wireless, now)?;
    let Some(plan) = store.line(site)?.plan_down else { return Ok(None) };
    if speed.down >= plan * SLOW {
        store.end_news(site, Found::SlowInternet, "", now)?;
        return Ok(None);
    }
    // Slow over Wi-Fi says nothing about the line.
    if wireless {
        return Ok(None);
    }
    let detail = format!("{:.0}/{plan:.0}", speed.down);
    let is_new = store.add_news(site, Found::SlowInternet, None, "", &detail, now)?;
    Ok(is_new.then_some(detail))
}
