//! Compares two scans of one site. Only what both of them looked at counts.

use crate::scan::Host;
use crate::store::{Hosts, Scan, Status};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    New,
    Missing,
    Ip { before: Vec<Ipv4Addr>, after: Vec<Ipv4Addr> },
    Name { before: String, after: String },
    Opened(u16),
    Closed(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub what: What,
    pub device: Option<i64>,
    /// The latest address.
    pub ip: Ipv4Addr,
    /// The name it had when it was seen last.
    pub name: Option<String>,
}

/// A scan and what it found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Side {
    pub scan: Scan,
    pub hosts: Hosts,
}

/// A device, or an address whose device was deleted.
#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Key {
    Device(i64),
    Ip(Ipv4Addr),
}

fn by_device(side: &Side) -> BTreeMap<Key, Vec<&Host>> {
    let mut out: BTreeMap<Key, Vec<&Host>> = BTreeMap::new();
    for (host, device) in &side.hosts {
        out.entry(device.map_or(Key::Ip(host.ip), Key::Device)).or_default().push(host);
    }
    for hosts in out.values_mut() {
        hosts.sort_by_key(|h| h.ip);
    }
    out
}

/// The first source that gave a name in both scans, but not the same one.
fn new_name(before: &[&Host], after: &[&Host]) -> Option<What> {
    let sources: [fn(&Host) -> Option<&String>; 3] =
        [|h| h.names.dns.as_ref(), |h| h.names.netbios.as_ref(), |h| h.names.mdns.as_ref()];
    sources.into_iter().find_map(|source| {
        let names = |hosts: &[&Host]| -> Vec<String> {
            hosts.iter().filter_map(|h| source(h)).cloned().collect()
        };
        let (old, new) = (names(before), names(after));
        let same = |a: &String| old.iter().any(|b| a.to_lowercase() == b.to_lowercase());
        let after = new.iter().find(|name| !same(name))?.clone();
        (!new.iter().any(same)).then_some(What::Name { before: old.first()?.clone(), after })
    })
}

/// Changes, in the order of [`What`] and then by address.
pub fn compare(before: &Side, after: &Side) -> Vec<Change> {
    let targets = |side: &Side| side.scan.targets.iter().copied().collect::<HashSet<_>>();
    let (old_targets, new_targets) = (targets(before), targets(after));
    // A scan that did not end says nothing about what it did not find.
    let is_whole = |side: &Side| side.scan.status == Status::Complete;
    let (old_whole, new_whole) = (is_whole(before), is_whole(after));
    let both: Vec<u16> =
        before.scan.ports.iter().filter(|p| after.scan.ports.contains(p)).copied().collect();
    let (old, new) = (by_device(before), by_device(after));

    let mut out = vec![];
    for key in old.keys().chain(new.keys()).copied().collect::<BTreeSet<_>>() {
        let none = vec![];
        let (a, b) = (old.get(&key).unwrap_or(&none), new.get(&key).unwrap_or(&none));
        let Some(last) = b.first().or(a.first()) else { continue };
        let device = match key {
            Key::Device(id) => Some(id),
            Key::Ip(_) => None,
        };
        let name = last.names.best().map(str::to_string);
        let mut add = |what| out.push(Change { what, device, ip: last.ip, name: name.clone() });
        if a.is_empty() || b.is_empty() {
            if a.is_empty() && old_whole && b.iter().any(|h| old_targets.contains(&h.ip)) {
                add(What::New);
            }
            if b.is_empty() && new_whole && a.iter().any(|h| new_targets.contains(&h.ip)) {
                add(What::Missing);
            }
            continue;
        }
        let covered = |hosts: &[&Host]| -> Vec<Ipv4Addr> {
            let ips = hosts.iter().map(|h| h.ip);
            ips.filter(|ip| old_targets.contains(ip) && new_targets.contains(ip)).collect()
        };
        let (from, to) = (covered(a), covered(b));
        let gained = old_whole && to.iter().any(|ip| !from.contains(ip));
        let lost = new_whole && from.iter().any(|ip| !to.contains(ip));
        if !from.is_empty() && !to.is_empty() && (gained || lost) {
            add(What::Ip { before: from, after: to });
        }
        if let Some(what) = new_name(a, b) {
            add(what);
        }
        for port in &both {
            let is_open = |hosts: &[&Host]| hosts.iter().any(|h| h.open_ports.contains(port));
            match (is_open(a), is_open(b)) {
                (false, true) if old_whole => add(What::Opened(*port)),
                (true, false) if new_whole => add(What::Closed(*port)),
                _ => {}
            }
        }
    }
    let order = |what: &What| match what {
        What::New => 0,
        What::Missing => 1,
        What::Ip { .. } => 2,
        What::Name { .. } => 3,
        What::Opened(port) => 4 + u32::from(*port),
        What::Closed(port) => 70_000 + u32::from(*port),
    };
    out.sort_by_key(|c| {
        let kind = order(&c.what);
        (kind.min(4) + u32::from(kind >= 70_000), c.ip, kind)
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Names;

    fn ip(n: u8) -> Ipv4Addr {
        [10, 0, 0, n].into()
    }

    fn host(n: u8, name: &str, ports: &[u16]) -> Host {
        Host {
            ip: ip(n),
            mac: None,
            arp: true,
            ping: None,
            tcp: None,
            open_ports: ports.to_vec(),
            names: Names { dns: Some(name.into()), ..Names::default() },
        }
    }

    fn side(status: Status, targets: std::ops::Range<u8>, hosts: Vec<(Host, i64)>) -> Side {
        let targets = targets.map(ip).collect();
        let ports = vec![22, 80, 443];
        let scan = Scan { id: 1, started: 1, ended: Some(2), status, targets, ports };
        Side { scan, hosts: hosts.into_iter().map(|(h, d)| (h, Some(d))).collect() }
    }

    fn whats(before: &Side, after: &Side) -> Vec<(u8, What)> {
        compare(before, after).into_iter().map(|c| (c.ip.octets()[3], c.what)).collect()
    }

    #[test]
    fn everything_that_changed_is_listed() {
        let before = side(
            Status::Complete,
            1..100,
            vec![
                (host(1, "gw", &[80]), 1),
                (host(2, "laptop", &[]), 2),
                (host(3, "pc", &[80]), 3),
                (host(4, "nas", &[22, 80]), 4),
                (host(5, "old", &[]), 5),
            ],
        );
        let after = side(
            Status::Complete,
            1..100,
            vec![
                (host(1, "GW", &[80]), 1),
                (host(4, "nas", &[80, 443]), 4),
                (host(5, "new", &[]), 5),
                (host(9, "pc", &[80]), 3),
                (host(7, "ap", &[80]), 7),
            ],
        );
        assert_eq!(
            whats(&before, &after),
            [
                (7, What::New),
                (2, What::Missing),
                (9, What::Ip { before: vec![ip(3)], after: vec![ip(9)] }),
                (5, What::Name { before: "old".into(), after: "new".into() }),
                (4, What::Opened(443)),
                (4, What::Closed(22)),
            ]
        );
        assert!(compare(&before, &before).is_empty());
    }

    #[test]
    fn only_what_both_scans_covered_counts() {
        let hosts = |n: u8| vec![(host(n, "a", &[80]), i64::from(n)), (host(1, "gw", &[22]), 1)];
        // Address 50 was in only one of the ranges.
        let narrow = side(Status::Complete, 1..10, vec![(host(1, "gw", &[22]), 1)]);
        let wide = side(Status::Complete, 1..100, hosts(50));
        assert!(compare(&narrow, &wide).is_empty() && compare(&wide, &narrow).is_empty());

        let mut other = wide.clone();
        other.scan.ports = vec![80];
        other.hosts[1].0.open_ports.clear();
        assert!(compare(&wide, &other).is_empty(), "port 22 was not tried again");
    }

    #[test]
    fn a_stopped_scan_reports_nothing_missing() {
        let whole = side(Status::Complete, 1..100, vec![(host(2, "a", &[80]), 2)]);
        let stopped = side(Status::Stopped, 1..100, vec![(host(3, "b", &[22]), 3)]);
        assert_eq!(whats(&whole, &stopped), [(3, What::New)]);
        assert_eq!(whats(&stopped, &whole), [(3, What::Missing)]);
        let closed = side(Status::Stopped, 1..100, vec![(host(2, "a", &[]), 2)]);
        assert!(compare(&whole, &closed).is_empty());
    }

    #[test]
    fn a_silent_name_service_is_no_new_name() {
        let whole = |h: Host| side(Status::Complete, 1..100, vec![(h, 2)]);
        let mut other = host(2, "PC-2", &[]);
        other.names = Names { netbios: Some("PC2".into()), ..Names::default() };
        assert!(compare(&whole(host(2, "pc-2.lan", &[])), &whole(other)).is_empty());
    }
}
