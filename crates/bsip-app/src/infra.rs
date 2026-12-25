//! Everything the screens and the service know about the switches of a site, put together from the
//! database on the thread that owns it.

use crate::i18n::tr;
use crate::run::identities;
use crate::trf;
use bsip_core::device::Device;
use bsip_core::findings::{Finding, Kind as Found};
use bsip_core::identify::{Identity, Kind};
use bsip_core::infra::change::Change;
use bsip_core::infra::map::{build, Gear, Known, Map, Node, Record, Seat};
use bsip_core::infra::review::{flaws, look, review, At, Flaw, Issue, Look, View};
use bsip_core::infra::{Port, Reading};
use bsip_core::site::Site;
use bsip_core::store::{self, Access, Saved, Sighting, Store, StoreError, Use};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct Infra {
    /// As it is saved; the review depends on its VLANs.
    pub site: Site,
    pub accesses: Vec<Access>,
    pub uses: Vec<Use>,
    pub saved: Vec<Saved>,
    pub seats: Vec<Seat>,
    pub records: Vec<Record>,
    pub boxes: Vec<store::Box>,
    /// Damaged packets in the last 24 hours.
    pub errors: BTreeMap<At, i64>,
    pub known: Vec<Known>,
    pub map: Map,
    pub issues: Vec<Issue>,
    /// Every port of the devices that were read: how it looks, and why it should be looked at.
    pub looks: BTreeMap<At, (Look, Vec<Flaw>)>,
}

/// What is at a port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occupant {
    pub name: String,
    /// Its address, or what else is to say.
    pub below: String,
    pub kind: Option<Kind>,
    /// The device, when it is only one.
    pub device: Option<i64>,
}

fn gears(saved: &[Saved]) -> Vec<Gear<'_>> {
    saved.iter().map(|s| Gear { device: s.device, reading: &s.reading }).collect()
}

/// The devices of a site as the map wants them.
fn known(
    devices: &[Device],
    picture: &[Sighting],
    identities: &HashMap<i64, Arc<Identity>>,
) -> Vec<Known> {
    let one = |d: &Device| {
        let found = identities.get(&d.id).and_then(|i| i.kind.as_ref()).map(|k| k.value);
        Known {
            id: d.id,
            ip: d.ip,
            mac: d.mac,
            name: d.name().unwrap_or_default().into(),
            kind: d.details.kind.or(found),
            state: d.state,
            allowed_vlans: d.details.allowed_vlans.clone(),
            online: picture.iter().any(|s| s.device == Some(d.id)),
        }
    };
    devices.iter().map(one).collect()
}

impl Infra {
    /// Reads all of it.
    pub fn load(store: &Store, site: i64, now: i64) -> Result<Self, StoreError> {
        let (devices, picture) = (store.devices(site)?, store.picture(site)?);
        let found = identities(store, site, &devices, &picture)?;
        Self::with(store, site, (&devices, &picture, &found), now)
    }

    /// The same when the devices were read already.
    pub fn with(
        store: &Store,
        site: i64,
        (devices, picture, found): (&[Device], &[Sighting], &HashMap<i64, Arc<Identity>>),
        now: i64,
    ) -> Result<Self, StoreError> {
        let Some(the_site) = store.sites()?.into_iter().find(|s| s.id == site) else {
            return Ok(Self::default());
        };
        let mut all = Self {
            site: the_site,
            accesses: store.accesses(site)?,
            uses: store.uses(site)?,
            saved: store.gears(site)?,
            seats: store.seats(site)?,
            records: store.records(site)?,
            boxes: store.boxes(site)?,
            errors: store.port_errors(site, now)?,
            known: known(devices, picture, found),
            map: Map::default(),
            issues: vec![],
            looks: BTreeMap::new(),
        };
        all.draw();
        Ok(all)
    }

    /// Works out the map and the review.
    fn draw(&mut self) {
        let gateway = self.site.gateway_ip;
        let gateway = self.known.iter().find(|k| Some(k.ip) == gateway).map(|k| k.id);
        let gears = gears(&self.saved);
        self.map = build(&self.known, &gears, &self.seats, &self.records, gateway);
        let (site, known, map) = (&self.site, &self.known[..], &self.map);
        let view = View { site, known, gears: &gears, map };
        self.issues = review(&view);
        let ports = self.saved.iter().flat_map(|s| {
            s.reading.ports.iter().map(|p| (s.device, p.index))
        });
        let one = |at: At| {
            let errors = self.errors.get(&at).copied().unwrap_or(0);
            let flaws = flaws(&view, &self.issues, at, errors);
            (at, (look(&view, at, &flaws), flaws))
        };
        self.looks = ports.map(one).collect();
    }

    pub fn view<R>(&self, f: impl FnOnce(&View) -> R) -> R {
        let gears = gears(&self.saved);
        f(&View { site: &self.site, known: &self.known, gears: &gears, map: &self.map })
    }

    pub fn known(&self, device: i64) -> Option<&Known> {
        self.known.iter().find(|k| k.id == device)
    }

    pub fn saved(&self, device: i64) -> Option<&Saved> {
        self.saved.iter().find(|s| s.device == device)
    }

    pub fn reading(&self, device: i64) -> Option<&Reading> {
        self.saved(device).map(|s| &s.reading)
    }

    pub fn port(&self, (gear, port): At) -> Option<&Port> {
        self.reading(gear)?.port(port)
    }

    /// The name of a port, or its number when it has none.
    pub fn port_name(&self, at: At) -> String {
        let name = self.port(at).map(|p| p.name.clone()).filter(|n| !n.is_empty());
        name.unwrap_or_else(|| at.1.to_string())
    }

    /// The short name of a port: the last number when no other port has the same.
    pub fn port_short(&self, at: At) -> String {
        let full = self.port_name(at);
        let short = short_port(&full);
        let last = |name: &str| name.rsplit('/').next().unwrap_or_default().to_string();
        let own = last(short);
        let same = |p: &&Port| last(short_port(&p.name)) == own;
        let alone = |r: &Reading| r.ports.iter().filter(same).count() < 2;
        match self.reading(at.0).is_some_and(alone) {
            true => own,
            false => short.to_string(),
        }
    }

    pub fn flaws(&self, at: At) -> &[Flaw] {
        self.looks.get(&at).map_or(&[], |(_, flaws)| flaws)
    }

    pub fn look(&self, at: At) -> Look {
        self.looks.get(&at).map_or(Look::Free, |(look, _)| *look)
    }

    /// The devices that a switch sees at a port, without the network device that is there itself.
    pub fn at_port(&self, at: At) -> Vec<&Known> {
        let is_here = |k: &&Known| {
            let place = self.map.places.get(&k.id);
            place.is_some_and(|p| p.seen == Some(at) && p.live)
        };
        self.known.iter().filter(is_here).collect()
    }

    /// Who is at a port.
    pub fn occupant(&self, at: At) -> Option<Occupant> {
        let link = self.map.link_at(at.0, at.1);
        let far = link.map(|l| match l.upper.node == Node::Device(at.0) {
            true => l.lower.node,
            false => l.upper.node,
        });
        let mut here = self.at_port(at);
        here.retain(|k| far != Some(Node::Device(k.id)));
        if let Some(far) = far {
            let device = if let Node::Device(id) = far { Some(id) } else { None };
            let known = device.and_then(|id| self.known(id));
            let name = self.name(far);
            let is_down = link.is_some_and(|l| l.lower.node == far);
            let name = match (here.len(), known.and_then(|k| k.kind)) {
                (0, _) => name,
                _ if !is_down => name,
                (n, Some(Kind::AccessPoint)) => {
                    trf!("{} và {} máy Wi-Fi", "{} and {} on Wi-Fi", name, n)
                }
                (n, _) => trf!("{}, {} thiết bị", "{}, {} devices", name, n),
            };
            let below = known.map(|k| k.ip.to_string()).unwrap_or_default();
            let kind = known.map_or(Some(Kind::Switch), |k| k.kind);
            return Some(Occupant { name, below, kind, device });
        }
        let first = here.first()?;
        let name = self.device_name(first.id);
        let (below, device) = match here.len() {
            1 => (first.ip.to_string(), Some(first.id)),
            n => (trf!("và {} thiết bị nữa", "and {} more", n - 1), None),
        };
        Some(Occupant { name, below, kind: first.kind, device })
    }

    /// The ports in use, and all of them.
    pub fn port_count(&self, device: i64) -> Option<(usize, usize)> {
        let ports = &self.reading(device)?.ports;
        Some((ports.iter().filter(|p| p.up).count(), ports.len()))
    }

    /// `20, Kho`
    pub fn vlan_text(&self, number: u16) -> String {
        match self.vlan_name(number) {
            name if name.is_empty() => number.to_string(),
            name => format!("{number}, {name}"),
        }
    }

    /// What a device is called: by the user, by the network, by itself, or by its address.
    pub fn device_name(&self, device: i64) -> String {
        let known = self.known(device);
        let own = || self.reading(device).map(|r| r.about.name.clone());
        let name = known.map(|k| k.name.clone()).filter(|n| !n.is_empty()).or_else(own);
        let ip = || known.map(|k| k.ip.to_string()).unwrap_or_default();
        name.filter(|n| !n.is_empty()).unwrap_or_else(ip)
    }

    pub fn name(&self, node: Node) -> String {
        match node {
            Node::Device(id) => self.device_name(id),
            Node::Hidden { .. } => tr("Switch chưa rõ", "Unknown switch").into(),
            Node::Box(id) => {
                let found = self.boxes.iter().find(|b| b.id == id);
                found.map(|b| b.name.clone()).unwrap_or_default()
            }
        }
    }

    pub fn ip(&self, device: i64) -> Option<Ipv4Addr> {
        self.known(device).map(|k| k.ip)
    }

    /// The name of a VLAN: that of the site, or else the one a switch gives it.
    pub fn vlan_name(&self, number: u16) -> String {
        let own = self.site.vlans.iter().find(|v| v.number == number).map(|v| v.name.clone());
        let told = || {
            let mut names = self.saved.iter().filter_map(|s| s.reading.vlans.get(&number));
            names.find(|n| !n.is_empty()).cloned()
        };
        own.filter(|n| !n.is_empty()).or_else(told).unwrap_or_default()
    }

    /// Something was read, or the user wrote something down.
    pub fn is_empty(&self) -> bool {
        self.saved.is_empty() && self.records.is_empty()
    }

    /// When the oldest and the newest of the readings were made.
    pub fn times(&self) -> Option<(i64, i64)> {
        let times = || self.saved.iter().map(|s| s.time);
        Some((times().min()?, times().max()?))
    }

    /// What a change becomes in the list of findings.
    pub fn finding(&self, change: &Change) -> Option<Finding> {
        let list = |all: &[u16]| all.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        let at_port = |kind, at: At, detail: String| (kind, at.0, detail, self.port_name(at));
        let (kind, device, detail, place) = match change {
            Change::Moved { device, from, to } => {
                let (old, new) = (self.device_name(from.0), self.device_name(to.0));
                let detail = format!("{old}\t{}\t{new}", self.port_name(*from));
                (Found::Moved, *device, detail, self.port_name(*to))
            }
            Change::Errors { at, count } => at_port(Found::PortErrors, *at, count.to_string()),
            Change::Crowd { at, devices } => {
                at_port(Found::HiddenSwitch, *at, devices.to_string())
            }
            Change::Down { at, far } => at_port(Found::LineDown, *at, self.name(*far)),
            Change::Vlans { at, removed, added } => {
                let detail = format!("{}\t{}", list(removed), list(added));
                at_port(Found::PortVlans, *at, detail)
            }
            Change::Firmware { gear, old } => {
                let new = self.reading(*gear).map(|r| r.about.firmware.clone());
                let detail = format!("{old}\t{}", new.unwrap_or_default());
                (Found::Firmware, *gear, detail, String::new())
            }
        };
        Some(Finding { kind, device, ip: self.ip(device)?, detail, place })
    }
}

/// The short name of a port for a small place: `gi23` is `23`, `GigabitEthernet1/0/5` is `1/0/5`,
/// and names such as `LAN1` stay.
pub fn short_port(name: &str) -> &str {
    const USUAL: [&str; 14] = [
        "gi", "gigabitethernet", "te", "tengigabitethernet", "fa", "fastethernet", "eth",
        "ethernet", "port", "xg", "ge", "xe", "g", "tengig",
    ];
    let at = name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len());
    let start = name[..at].trim().to_lowercase();
    match USUAL.contains(&start.as_str()) && at < name.len() {
        true => &name[at..],
        false => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_have_short_names() {
        let all = [
            ("gi23", "23"),
            ("GigabitEthernet1/0/5", "1/0/5"),
            ("gigabitEthernet 1/0/24", "1/0/24"),
            ("Port 5", "5"),
            ("LAN1", "LAN1"),
            ("wan", "wan"),
            ("Ethernet", "Ethernet"),
            ("", ""),
            ("cổng 3", "cổng 3"),
        ];
        for (name, short) in all {
            assert_eq!(short_port(name), short);
        }
    }
}
