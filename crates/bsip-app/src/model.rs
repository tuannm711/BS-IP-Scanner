//! What the tables and the address map show, worked out from the saved data and a running scan.

use bsip_core::device::{Device, State};
use bsip_core::identify::{Identity, Kind};
use bsip_core::identity::{Index, Match};
use bsip_core::mac::Mac;
use bsip_core::oui;
use bsip_core::scan::Host;
use bsip_core::store::Sighting;
use crate::screens::about::found_text;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::Ipv4Addr;
use std::sync::Arc;

/// What devices and, while a scan runs, addresses are.
#[derive(Debug, Clone, Default)]
pub struct Identities {
    pub by_device: HashMap<i64, Arc<Identity>>,
    pub by_ip: BTreeMap<Ipv4Addr, Arc<Identity>>,
}

impl Identities {
    /// What was just found out comes first.
    fn of(&self, device: Option<i64>, ip: Option<Ipv4Addr>) -> Arc<Identity> {
        let now = ip.and_then(|ip| self.by_ip.get(&ip));
        now.or(device.and_then(|id| self.by_device.get(&id))).cloned().unwrap_or_default()
    }
}

/// One device or, while a scan runs, one host that is not a known device yet.
#[derive(Debug, Clone)]
pub struct Row {
    pub ip: Ipv4Addr,
    pub device: Option<i64>,
    pub name: Option<String>,
    pub mac: Option<Mac>,
    pub state: State,
    /// Answered in the picture that is shown.
    pub online: bool,
    pub first_seen: i64,
    pub last_seen: i64,
    pub host: Option<Host>,
    /// The type that the user chose.
    pub chosen: Option<Kind>,
    /// What the app found.
    pub identity: Arc<Identity>,
}

impl Row {
    pub fn ports(&self) -> &[u16] {
        self.host.as_ref().map_or(&[], |h| &h.open_ports)
    }

    pub fn matches(&self, search: &str) -> bool {
        let search = search.trim().to_lowercase();
        if search.is_empty() {
            return true;
        }
        let vendor = self.mac.and_then(oui::vendor).unwrap_or_default();
        let Identity { vendor: maker, model, system, .. } = &*self.identity;
        let said = [maker, model, system].into_iter().flatten();
        let has = |text: &str| text.to_lowercase().contains(&search);
        let kind = self.kind().map(|_| self.kind_text());
        if said.map(found_text).chain(kind).any(|t| has(&t)) {
            return true;
        }
        self.ip.to_string().contains(&search)
            || self.name.as_ref().is_some_and(|n| n.to_lowercase().contains(&search))
            || self.mac.is_some_and(|m| m.to_string().to_lowercase().contains(&search))
            || vendor.to_lowercase().contains(&search)
    }
}

/// Finds the known device of every host a running scan has found so far.
pub fn live_sightings(
    devices: &[Device],
    hosts: &BTreeMap<Ipv4Addr, Host>,
    now: i64,
) -> Vec<Sighting> {
    let mut index = Index::default();
    let mut oldest_first: Vec<_> = devices.iter().collect();
    oldest_first.sort_by_key(|d| (d.last_seen, d.id));
    for d in oldest_first {
        index.add(d.id, d.ip, d.mac);
    }
    let sighting = |host: &Host| {
        let device = match index.find(host.ip, host.mac.or(host.names.netbios_mac)) {
            Match::Known(id) | Match::Adopt(id) => Some(id),
            Match::New => None,
        };
        Sighting { host: host.clone(), device, time: now }
    };
    hosts.values().map(sighting).collect()
}

/// Every known device once per address it was seen at, and every new host, by IP.
pub fn rows(devices: &[Device], picture: &[Sighting], identities: &Identities) -> Vec<Row> {
    let by_id: HashMap<i64, &Device> = devices.iter().map(|d| (d.id, d)).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(devices.len());
    for s in picture {
        let device = s.device.and_then(|id| by_id.get(&id));
        let host_name = s.host.names.best().map(str::to_string);
        seen.extend(s.device);
        out.push(Row {
            ip: s.host.ip,
            device: s.device,
            name: device.and_then(|d| d.name().map(str::to_string)).or(host_name),
            mac: s.host.mac.or(s.host.names.netbios_mac).or(device.and_then(|d| d.mac)),
            state: device.map(|d| d.state).unwrap_or_default(),
            online: true,
            first_seen: device.map_or(s.time, |d| d.first_seen),
            last_seen: s.time,
            host: Some(s.host.clone()),
            chosen: device.and_then(|d| d.details.kind),
            identity: identities.of(s.device, Some(s.host.ip)),
        });
    }
    for d in devices.iter().filter(|d| !seen.contains(&d.id)) {
        out.push(Row {
            ip: d.ip,
            device: Some(d.id),
            name: d.name().map(str::to_string),
            mac: d.mac,
            state: d.state,
            online: false,
            first_seen: d.first_seen,
            last_seen: d.last_seen,
            host: None,
            chosen: d.details.kind,
            identity: identities.of(Some(d.id), None),
        });
    }
    out.sort_by_key(|r| (r.ip, !r.online));
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    /// Not part of the scan.
    Outside,
    Free,
    Offline,
    Online(State),
}

/// The 256 addresses around `ip`, each with the row that uses it.
pub fn block(ip: Ipv4Addr, targets: &[Ipv4Addr], rows: &[Row]) -> Vec<(Cell, Option<usize>)> {
    let base = u32::from(ip) & 0xFFFF_FF00;
    let mut out: Vec<_> = (0..256)
        .map(|n| match targets.binary_search(&Ipv4Addr::from(base + n)) {
            Ok(_) => (Cell::Free, None),
            Err(_) => (Cell::Outside, None),
        })
        .collect();
    let first = rows.partition_point(|r| u32::from(r.ip) < base);
    for (i, row) in rows.iter().enumerate().skip(first) {
        let offset = u32::from(row.ip) - base;
        if offset > 255 {
            break;
        }
        // A device that is online wins over an old one that had the address before.
        if row.online || out[offset as usize].1.is_none() {
            let cell = if row.online { Cell::Online(row.state) } else { Cell::Offline };
            let place = &mut out[offset as usize];
            if !matches!(place.0, Cell::Online(_)) {
                *place = (cell, Some(i));
            }
        }
    }
    out
}

/// Addresses to scan that no known device uses. Both lists are sorted by address.
pub fn free_addresses(targets: &[Ipv4Addr], rows: &[Row]) -> usize {
    let mut used: Vec<_> = rows.iter().map(|r| r.ip).collect();
    used.dedup();
    targets.len() - used.iter().filter(|ip| targets.binary_search(ip).is_ok()).count()
}

/// The first address of the block of 256 that the map shows for `ip`.
pub fn base(ip: Ipv4Addr) -> Ipv4Addr {
    Ipv4Addr::from(u32::from(ip) & 0xFFFF_FF00)
}

/// Every block of 256 that has addresses to scan.
pub fn blocks(targets: &[Ipv4Addr]) -> Vec<Ipv4Addr> {
    let mut out = vec![];
    let mut rest = targets;
    while let Some(first) = rest.first().map(|ip| base(*ip)) {
        out.push(first);
        rest = &rest[rest.partition_point(|ip| base(*ip) <= first)..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::device::Details;
    use bsip_core::identify::{conclude, Clue, Field};
    use bsip_core::probe::Names;
    use bsip_core::target::parse_targets;

    fn ip(n: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 168, 1, n)
    }
    fn mac(n: u8) -> Mac {
        Mac([0, 0x1D, 0xAA, 0, 0, n])
    }
    fn device(id: i64, n: u8, state: State) -> Device {
        Device {
            id,
            mac: Some(mac(n)),
            ip: ip(n),
            network_name: Some(format!("PC-{n}")),
            state,
            details: Details::default(),
            first_seen: 1,
            last_seen: 2,
            identified: None,
        }
    }
    fn host(n: u8, m: Option<u8>) -> Host {
        let names = Names { dns: Some(format!("dns-{n}")), ..Names::default() };
        let mac = m.map(mac);
        Host { ip: ip(n), mac, arp: true, ping: None, tcp: None, open_ports: vec![80], names }
    }

    #[test]
    fn a_running_scan_recognises_known_devices() {
        let devices = [device(1, 1, State::Approved), device(2, 2, State::NotAllowed)];
        // Device 2 answers at .9 now, and .5 is new.
        let hosts = [host(5, Some(5)), host(9, Some(2))].map(|h| (h.ip, h));
        let rows = rows(
            &devices,
            &live_sightings(&devices, &BTreeMap::from(hosts), 50),
            &Identities::default(),
        );
        let short: Vec<_> =
            rows.iter().map(|r| (r.ip, r.device, r.online, r.state, r.last_seen)).collect();
        assert_eq!(
            short,
            [
                (ip(1), Some(1), false, State::Approved, 2),
                (ip(5), None, true, State::Unknown, 50),
                (ip(9), Some(2), true, State::NotAllowed, 50),
            ]
        );
        assert_eq!(rows[1].name.as_deref(), Some("dns-5"));
        assert_eq!(rows[2].name.as_deref(), Some("PC-2"));
        assert_eq!(rows[2].ports(), [80]);
    }

    #[test]
    fn search_finds_parts_of_everything() {
        let clues = [("TL-WA1201", Field::WebTitle), ("SSH-2.0-dropbear", Field::Ssh)];
        let clues = clues.map(|(text, field)| Clue::new(field, text).unwrap());
        let mut identities = Identities::default();
        identities.by_device.insert(1, Arc::new(conclude(&clues)));
        let row = &rows(&[device(1, 34, State::Unknown)], &[], &identities)[0];
        for text in ["", " .34 ", "pc-3", "1d:aa", "draytek", "wa1201", "linux", "tp-link"] {
            assert!(row.matches(text), "{text}");
        }
        // What the running scan says about an address is newer.
        identities.by_ip.insert(ip(34), Arc::default());
        let seen = live_sightings(&[], &BTreeMap::from([(ip(34), host(34, None))]), 9);
        assert!(!rows(&[], &seen, &identities)[0].matches("linux"));
        assert!(!row.matches("camera"));
    }

    #[test]
    fn the_map_shows_one_block() {
        let targets = parse_targets("192.168.1.0/24", "192.168.1.200-210").unwrap();
        let devices = [
            device(1, 1, State::Approved),
            device(2, 7, State::Unknown),
            Device { ip: ip(1), ..device(3, 3, State::Unknown) },
        ];
        let picture = live_sightings(&devices, &BTreeMap::from([(ip(1), host(1, Some(1)))]), 9);
        let rows = rows(&devices, &picture, &Identities::default());
        let map = block(ip(77), &targets, &rows);
        assert_eq!(map.len(), 256);
        assert_eq!(map[0].0, Cell::Outside);
        assert_eq!(map[1].0, Cell::Online(State::Approved));
        assert_eq!(rows[map[1].1.unwrap()].device, Some(1), "online wins over an old address");
        assert_eq!(map[2], (Cell::Free, None));
        assert_eq!(map[7].0, Cell::Offline);
        assert_eq!(map[205].0, Cell::Outside);
        assert_eq!(free_addresses(&targets, &rows), 254 - 11 - 2);
        let many = parse_targets("10.0.0.0/23, 192.168.1.5", "").unwrap();
        let expected = [[10, 0, 0, 0], [10, 0, 1, 0], [192, 168, 1, 0]];
        assert_eq!(blocks(&many), expected.map(Ipv4Addr::from));
        assert!(blocks(&[]).is_empty());
        let other = block(Ipv4Addr::new(10, 0, 0, 1), &targets, &rows);
        assert!(other.iter().all(|c| *c == (Cell::Outside, None)));
    }
}
