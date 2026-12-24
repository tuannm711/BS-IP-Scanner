//! Finds what is wrong with the VLANs and the ports of a site.

use super::map::{Gear, How, Known, Link, Map, Node};
use super::{Port, Reading};
use crate::device::State;
use crate::identify::Kind;
use crate::site::{Site, Vlan};
use crate::target::bounds;
use std::collections::{BTreeMap, BTreeSet};

/// So many damaged packets in 24 hours are worth a look.
pub const MANY_ERRORS: i64 = 1_000;

/// A port of a device that was read.
pub type At = (i64, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Issue {
    /// One end of a line has this VLAN and the other has not.
    Cut { vlan: u16, has: At, lacks: At },
    /// Packets without a number change their VLAN on this line.
    Native { a: (At, u16), b: (At, u16) },
    /// A device is in one VLAN and belongs to others.
    WrongVlan { device: i64, at: At, is: u16, should: Vec<u16> },
    /// Switches have a VLAN that the site does not declare, and so many devices are in it.
    Undeclared { vlan: u16, gears: Vec<i64>, ports: usize },
    /// Nearly all of its kind are in another VLAN.
    Kin { device: i64, kind: Kind, is: u16, others: u16 },
    /// Switches can be reached from the VLAN of the computers.
    Managed { gears: Vec<i64>, vlan: u16 },
    /// The site declares it, and no switch has it.
    Nowhere { vlan: u16 },
}

impl Issue {
    /// Only an idea, nothing that is wrong.
    pub fn is_hint(&self) -> bool {
        matches!(self, Issue::Kin { .. } | Issue::Managed { .. } | Issue::Nowhere { .. })
    }

    pub fn concerns(&self, number: u16) -> bool {
        match self {
            Issue::Cut { vlan, .. } | Issue::Undeclared { vlan, .. } => *vlan == number,
            Issue::Managed { vlan, .. } | Issue::Nowhere { vlan } => *vlan == number,
            Issue::Native { a, b } => a.1 == number || b.1 == number,
            Issue::WrongVlan { is, should, .. } => *is == number || should.contains(&number),
            Issue::Kin { is, others, .. } => *is == number || *others == number,
        }
    }
}

/// Everything the review looks at.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub site: &'a Site,
    pub known: &'a [Known],
    pub gears: &'a [Gear<'a>],
    pub map: &'a Map,
}

impl<'a> View<'a> {
    pub fn reading(&self, device: i64) -> Option<&'a Reading> {
        self.gears.iter().find(|g| g.device == device).map(|g| g.reading)
    }

    pub fn port(&self, (gear, port): At) -> Option<&'a Port> {
        self.reading(gear)?.port(port)
    }

    fn declared(&self, number: u16) -> Option<&'a Vlan> {
        self.site.vlans.iter().find(|v| v.number == number)
    }

    /// The VLAN a switch says, or else the one of the address. True when a switch said it.
    pub fn vlan_of(&self, k: &Known) -> Option<(u16, bool)> {
        let told = self.map.places.get(&k.id).and_then(|p| p.vlan).map(|v| (v, true));
        told.or_else(|| self.site.vlan_of(k.ip).map(|v| (v.number, false)))
    }

    /// Both ends of a line, when both were read and know their VLANs.
    fn both<'b>(&self, link: &'b Link) -> Option<[(At, &'a Port); 2]>
    where
        'a: 'b,
    {
        let end = |e: &super::map::End| {
            let Node::Device(gear) = e.node else { return None };
            let reading = self.reading(gear).filter(|r| r.knows_vlans())?;
            let port = reading.port(e.port?)?;
            Some(((gear, port.index), port))
        };
        Some([end(&link.upper)?, end(&link.lower)?])
    }

    /// The VLANs the device belongs to; empty when it may be in any.
    fn should_be(&self, k: &Known) -> Vec<u16> {
        if !k.allowed_vlans.is_empty() {
            return k.allowed_vlans.clone();
        }
        self.site.vlan_of(k.ip).map(|v| v.number).into_iter().collect()
    }
}

pub fn review(view: &View) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut natives = Vec::new();
    for link in &view.map.links {
        let Some([(a, one), (b, two)]) = view.both(link) else { continue };
        if let (Some(x), Some(y)) = (one.native, two.native) {
            if x != y {
                natives.push(Issue::Native { a: (a, x), b: (b, y) });
            }
        }
        let (has_a, has_b): (BTreeSet<u16>, BTreeSet<u16>) =
            (one.vlans().into_iter().collect(), two.vlans().into_iter().collect());
        for vlan in has_a.symmetric_difference(&has_b) {
            // That is the other issue.
            if natives.iter().any(|i| matches!(i, Issue::Native { a: x, .. } if x.0 == a))
                && [one.native, two.native].contains(&Some(*vlan))
            {
                continue;
            }
            let (has, lacks) = if has_a.contains(vlan) { (a, b) } else { (b, a) };
            let other = view.reading(lacks.0).is_some_and(|r| r.vlans.contains_key(vlan));
            if other || view.declared(*vlan).is_some() {
                out.push(Issue::Cut { vlan: *vlan, has, lacks });
            }
        }
    }
    out.extend(natives);
    out.extend(view.known.iter().filter_map(|k| misplaced(view, k)));
    undeclared(view, &mut out);
    kin(view, &mut out);
    managed(view, &mut out);
    if view.gears.iter().any(|g| g.reading.knows_vlans()) {
        let carried = |n| view.gears.iter().any(|g| g.reading.ports.iter().any(|p| p.carries(n)));
        let missing = view.site.vlans.iter().map(|v| v.number).filter(|n| !carried(*n));
        out.extend(missing.map(|vlan| Issue::Nowhere { vlan }));
    }
    out
}

fn misplaced(view: &View, k: &Known) -> Option<Issue> {
    let place = view.map.places.get(&k.id).filter(|p| p.how != How::Hand)?;
    let (at, is) = (place.seen?, place.vlan?);
    // The address of a switch says where it is managed, not what its cable carries.
    if view.reading(k.id).is_some() {
        return None;
    }
    let should = view.should_be(k);
    // A VLAN the site does not know is one issue, not one of every device in it.
    let is_known = !k.allowed_vlans.is_empty() || view.declared(is).is_some();
    let is_wrong = is_known && !should.is_empty() && !should.contains(&is);
    is_wrong.then_some(Issue::WrongVlan { device: k.id, at, is, should })
}

fn undeclared(view: &View, out: &mut Vec<Issue>) {
    if view.site.vlans.is_empty() {
        return;
    }
    let mut found: BTreeMap<u16, (Vec<i64>, usize)> = BTreeMap::new();
    for g in view.gears {
        for vlan in g.reading.vlans.keys().filter(|v| view.declared(**v).is_none()) {
            let ports = g.reading.ports.iter().filter(|p| p.carries(*vlan)).count();
            // Every switch has the first one, used or not.
            if ports == 0 && *vlan == 1 {
                continue;
            }
            let row = found.entry(*vlan).or_default();
            row.0.push(g.device);
            row.1 += ports;
        }
    }
    let issue = |(vlan, (gears, ports))| Issue::Undeclared { vlan, gears, ports };
    out.extend(found.into_iter().map(issue));
}

fn kin(view: &View, out: &mut Vec<Issue>) {
    for kind in [Kind::Camera, Kind::IpPhone, Kind::AccessPoint] {
        let all: Vec<(i64, u16)> = view
            .known
            .iter()
            .filter(|k| k.kind == Some(kind))
            .filter_map(|k| Some((k.id, view.vlan_of(k)?.0)))
            .collect();
        let mut count: BTreeMap<u16, usize> = BTreeMap::new();
        all.iter().for_each(|(_, v)| *count.entry(*v).or_default() += 1);
        let Some((most, n)) = count.into_iter().max_by_key(|(_, n)| *n) else { continue };
        if n < 3 || n * 4 < all.len() * 3 {
            continue;
        }
        for (device, is) in all.into_iter().filter(|(_, v)| *v != most) {
            // Said already, and in stronger words.
            let said = |i: &Issue| matches!(i, Issue::WrongVlan { device: d, .. } if *d == device);
            if !out.iter().any(said) {
                out.push(Issue::Kin { device, kind, is, others: most });
            }
        }
    }
}

fn managed(view: &View, out: &mut Vec<Issue>) {
    if view.site.vlans.len() < 2 {
        return;
    }
    let mut computers: BTreeMap<u16, usize> = BTreeMap::new();
    for k in view.known.iter().filter(|k| k.kind == Some(Kind::Computer)) {
        if let Some((vlan, _)) = view.vlan_of(k) {
            *computers.entry(vlan).or_default() += 1;
        }
    }
    let mut found: BTreeMap<u16, Vec<i64>> = BTreeMap::new();
    for k in view.known.iter().filter(|k| k.kind == Some(Kind::Switch)) {
        let vlan = view.site.vlan_of(k.ip).map(|v| v.number);
        if let Some(vlan) = vlan.filter(|v| computers.get(v).is_some_and(|n| *n >= 3)) {
            found.entry(vlan).or_default().push(k.id);
        }
    }
    out.extend(found.into_iter().map(|(vlan, gears)| Issue::Managed { gears, vlan }));
}

/// Why a port should be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Flaw {
    /// Slower than the port could do.
    Slow { fastest: u32 },
    Errors(i64),
    Vlan(Issue),
}

/// What a port of a device looks like, in this order of importance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Look {
    Off,
    Flawed,
    /// Another device of the network is there.
    Network,
    Used,
    Free,
}

pub fn flaws(view: &View, issues: &[Issue], at: At, errors: i64) -> Vec<Flaw> {
    let Some(port) = view.port(at) else { return vec![] };
    let mut out = Vec::new();
    // Many of these can do no more than 100 Mbps, and need no more.
    let plain = |k: &Known| {
        use Kind::{Camera, IpPhone, Printer, SmartHome, Tv};
        matches!(k.kind, Some(Camera | IpPhone | Printer | SmartHome | Tv))
            && view.map.places.get(&k.id).is_some_and(|p| p.seen == Some(at))
    };
    if port.is_slow() && !view.known.iter().any(plain) {
        out.push(Flaw::Slow { fastest: port.fastest.unwrap_or(0) });
    }
    if errors > MANY_ERRORS {
        out.push(Flaw::Errors(errors));
    }
    let here = |i: &&Issue| match i {
        Issue::Cut { has, lacks, .. } => *has == at || *lacks == at,
        Issue::Native { a, b } => a.0 == at || b.0 == at,
        Issue::WrongVlan { at: there, .. } => *there == at,
        _ => false,
    };
    out.extend(issues.iter().filter(here).cloned().map(Flaw::Vlan));
    out
}

pub fn look(view: &View, at: At, flaws: &[Flaw]) -> Look {
    let Some(port) = view.port(at) else { return Look::Free };
    let link = view.map.link_at(at.0, port.group.unwrap_or(at.1));
    match () {
        () if !port.enabled => Look::Off,
        () if !port.up => Look::Free,
        () if !flaws.is_empty() => Look::Flawed,
        () if link.is_some() => Look::Network,
        () => Look::Used,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Bad,
    /// Nobody told what is needed to know this.
    Unclear,
}

/// The questions about one VLAN, in the order of the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Declared,
    Joined,
    Addresses(Vec<i64>),
    Gateway,
    /// Devices that belong here and are elsewhere.
    Missing(Vec<i64>),
    /// Devices that are here and belong elsewhere.
    Guests(Vec<i64>),
    /// Devices that nobody approved.
    Strangers(Vec<i64>),
}

/// One VLAN from every side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneVlan {
    pub number: u16,
    /// The switches that have it, with the ports that carry it.
    pub gears: Vec<(i64, Vec<u32>)>,
    pub devices: Vec<i64>,
    pub checks: Vec<(Check, Verdict)>,
}

/// Every VLAN that the site declares or a switch has.
pub fn numbers(view: &View) -> Vec<u16> {
    let mut all: BTreeSet<u16> = view.site.vlans.iter().map(|v| v.number).collect();
    for g in view.gears {
        let used = |v: &&u16| **v != 1 || g.reading.ports.iter().any(|p| p.carries(1));
        all.extend(g.reading.vlans.keys().filter(used));
    }
    all.into_iter().collect()
}

pub fn one(view: &View, issues: &[Issue], number: u16) -> OneVlan {
    let carries = |g: &Gear| {
        let ports = g.reading.ports.iter().filter(|p| p.carries(number));
        let ports: Vec<u32> = ports.map(|p| p.index).collect();
        (!ports.is_empty()).then_some((g.device, ports))
    };
    let gears: Vec<(i64, Vec<u32>)> = view.gears.iter().filter_map(carries).collect();
    let is_here = |k: &&Known| view.vlan_of(k).is_some_and(|(v, _)| v == number);
    let here: Vec<&Known> = view.known.iter().filter(is_here).collect();
    let ids = |pick: &dyn Fn(&Known) -> bool| -> Vec<i64> {
        here.iter().filter(|k| pick(k)).map(|k| k.id).collect()
    };
    let known = view.gears.iter().any(|g| g.reading.knows_vlans());
    let good = |is_good| if is_good { Verdict::Good } else { Verdict::Bad };
    let when = |known, is_good| if known { good(is_good) } else { Verdict::Unclear };

    let declared = view.declared(number);
    let subnet = declared.and_then(|v| bounds(v.subnet.trim()).ok());
    let is_in = |ip: std::net::Ipv4Addr| {
        subnet.is_some_and(|(first, last)| (first..=last).contains(&u32::from(ip)))
    };
    let outside = ids(&|k| !is_in(k.ip));
    let is_cut = issues.iter().any(|i| matches!(i, Issue::Cut { vlan, .. } if *vlan == number));
    let is_lined = view.map.links.iter().any(|l| view.both(l).is_some());
    // The router has an address in the subnet, or the gateway of the site is in it.
    let routed = view.gears.iter().flat_map(|g| {
        g.reading.addresses.iter().map(|(ip, _)| (*ip, g.device))
    });
    let is_gateway = |ip| view.site.gateway_ip == Some(ip);
    let is_router = |id: i64| {
        let k = view.known.iter().find(|k| k.id == id);
        k.is_some_and(|k| is_gateway(k.ip) || k.kind == Some(Kind::Router))
    };
    let answers = routed.into_iter().any(|(ip, g)| is_in(ip) && is_router(g))
        || view.known.iter().any(|k| is_gateway(k.ip) && is_in(k.ip) && k.online);
    let silent = view.known.iter().any(|k| is_gateway(k.ip) && is_in(k.ip) && !k.online);

    let misplaced = |pick: &dyn Fn(u16, &[u16]) -> bool| -> Vec<i64> {
        let of = |i: &Issue| match i {
            Issue::WrongVlan { device, is, should, .. } if pick(*is, should) => Some(*device),
            _ => None,
        };
        issues.iter().filter_map(of).collect()
    };
    let missing = misplaced(&|_, should| should.contains(&number));
    let guests = misplaced(&|is, _| is == number);
    let strangers = ids(&|k| k.state != State::Approved);
    let is_on_switch = known && gears.iter().any(|(_, ports)| !ports.is_empty());
    let checks = vec![
        (Check::Declared, when(known || declared.is_none(), declared.is_some() && is_on_switch)),
        (Check::Joined, when(is_lined, !is_cut)),
        (Check::Addresses(outside.clone()), when(subnet.is_some(), outside.is_empty())),
        (Check::Gateway, match (answers, silent) {
            (true, _) => Verdict::Good,
            (false, true) => Verdict::Bad,
            (false, false) => Verdict::Unclear,
        }),
        (Check::Missing(missing.clone()), when(known, missing.is_empty())),
        (Check::Guests(guests.clone()), when(known, guests.is_empty())),
        (Check::Strangers(strangers.clone()), good(strangers.is_empty())),
    ];
    let devices = here.iter().map(|k| k.id).collect();
    OneVlan { number, gears, devices, checks }
}

#[cfg(test)]
mod tests {
    use super::super::map::build;
    use super::super::map::tests::{gears, known, switch};
    use super::*;

    fn site() -> Site {
        let vlan = |number, subnet: &str| Vlan {
            number,
            name: format!("V{number}"),
            subnet: subnet.into(),
            purpose: String::new(),
        };
        Site {
            gateway_ip: Some([192, 168, 1, 1].into()),
            vlans: vec![
                vlan(1, "192.168.1.0/24"),
                vlan(20, "192.168.20.0/24"),
                vlan(30, "192.168.30.0/24"),
            ],
            ..Site::default()
        }
    }

    /// Two switches joined at their eighth ports, with computers from 10 on.
    fn office() -> (Vec<Known>, Vec<(i64, Reading)>) {
        let mut all = vec![known(1, Some(Kind::Router))];
        all.extend([2, 3].map(|n| known(n, Some(Kind::Switch))));
        all.extend((10..14).map(|n| known(n, Some(Kind::Computer))));
        let mut two = switch(2, 8, &[(1, 1), (8, 3), (2, 10), (3, 11)]);
        let mut three = switch(3, 8, &[(8, 2), (1, 12), (2, 13)]);
        for r in [&mut two, &mut three] {
            r.vlans = [(1, "default".to_string()), (20, "Kho".into())].into();
            r.ports[7].tagged = vec![20];
        }
        (all, vec![(2, two), (3, three)])
    }

    fn check(all: &[Known], read: &[(i64, Reading)], then: impl FnOnce(&View, Vec<Issue>)) {
        let (site, gears) = (site(), gears(read));
        let map = build(all, &gears, &[], &[], Some(1));
        let view = View { site: &site, known: all, gears: &gears, map: &map };
        then(&view, review(&view).into_iter().filter(|i| !i.is_hint()).collect());
    }

    #[test]
    fn a_vlan_that_ends_in_the_middle() {
        let (all, mut read) = office();
        check(&all, &read, |_, issues| assert_eq!(issues, []));
        read[1].1.ports[7].tagged.clear();
        check(&all, &read, |view, issues| {
            assert_eq!(issues, [Issue::Cut { vlan: 20, has: (2, 8), lacks: (3, 8) }]);
            assert!(issues[0].concerns(20) && !issues[0].concerns(1));
            let found = flaws(view, &issues, (3, 8), 0);
            assert_eq!(found.len(), 1);
            assert_eq!(look(view, (3, 8), &found), Look::Flawed);
            assert_eq!(look(view, (2, 1), &[]), Look::Network);
            assert_eq!(look(view, (2, 2), &[]), Look::Used);
            let one = one(view, &issues, 20);
            assert_eq!(one.gears, [(2, vec![8])]);
            assert_eq!(one.checks[1], (Check::Joined, Verdict::Bad));
        });
        // A VLAN that only one end knows is its own affair.
        read[1].1.vlans.remove(&20);
        read[0].1.ports[7].tagged = vec![77];
        check(&all, &read, |_, issues| assert_eq!(issues, []));
    }

    #[test]
    fn two_ends_with_different_native_vlans() {
        let (all, mut read) = office();
        read[1].1.ports[7].native = Some(20);
        read[1].1.ports[7].tagged.clear();
        check(&all, &read, |_, issues| {
            assert_eq!(issues, [Issue::Native { a: ((2, 8), 1), b: ((3, 8), 20) }]);
        });
    }

    #[test]
    fn a_device_at_the_wrong_port() {
        let (mut all, mut read) = office();
        all[3].allowed_vlans = vec![20];
        all[4].ip = [192, 168, 20, 11].into();
        // The site knows nothing of this one, so nobody can say where the device belongs.
        read[1].1.learned.iter_mut().for_each(|l| l.vlan = Some(77));
        check(&all, &read, |view, issues| {
            let wrong = |device, port| {
                Issue::WrongVlan { device, at: (2, port), is: 1, should: vec![20] }
            };
            assert_eq!(issues, [wrong(10, 2), wrong(11, 3)]);
            let one_vlan = |n| one(view, &issues, n).checks;
            assert_eq!(one_vlan(20)[4], (Check::Missing(vec![10, 11]), Verdict::Bad));
            assert_eq!(one_vlan(1)[5], (Check::Guests(vec![10, 11]), Verdict::Bad));
            assert_eq!(one_vlan(1)[2], (Check::Addresses(vec![11]), Verdict::Bad));
            assert_eq!(one_vlan(1)[3], (Check::Gateway, Verdict::Good));
            assert_eq!(one_vlan(20)[3], (Check::Gateway, Verdict::Unclear));
        });
    }

    #[test]
    fn vlans_nobody_declared_and_hints() {
        let (mut all, mut read) = office();
        read[1].1.vlans.insert(99, String::new());
        read[1].1.ports[6].native = Some(99);
        all.extend((40..44).map(|n| known(n, Some(Kind::Camera))));
        for k in all.iter_mut().filter(|k| k.id > 40) {
            k.ip = [192, 168, 30, k.id as u8].into();
        }
        let (site, gears) = (site(), gears(&read));
        let map = build(&all, &gears, &[], &[], Some(1));
        let view = View { site: &site, known: &all, gears: &gears, map: &map };
        assert_eq!(review(&view), [
            Issue::Undeclared { vlan: 99, gears: vec![3], ports: 1 },
            Issue::Kin { device: 40, kind: Kind::Camera, is: 1, others: 30 },
            Issue::Managed { gears: vec![2, 3], vlan: 1 },
            Issue::Nowhere { vlan: 30 },
        ]);
        assert_eq!(numbers(&view), [1, 20, 30, 99]);
        let one = one(&view, &[], 30);
        assert_eq!((one.devices.len(), one.checks[0].1), (3, Verdict::Bad));
    }

    #[test]
    fn slow_ports_and_damaged_packets() {
        let (all, mut read) = office();
        let port = &mut read[0].1.ports[1];
        (port.speed, port.fastest) = (100, Some(1_000));
        read[0].1.ports[4].up = false;
        read[0].1.ports[5].enabled = false;
        check(&all, &read, |view, _| {
            assert_eq!(flaws(view, &[], (2, 2), 1_000), [Flaw::Slow { fastest: 1_000 }]);
            assert_eq!(flaws(view, &[], (2, 3), 1_284), [Flaw::Errors(1_284)]);
            let looks = [5, 6].map(|p| look(view, (2, p), &[]));
            assert_eq!(looks, [Look::Free, Look::Off]);
        });
    }

    #[test]
    fn without_switches_only_what_the_addresses_say() {
        let (all, _) = office();
        let site = site();
        let map = Map::default();
        let view = View { site: &site, known: &all, gears: &[], map: &map };
        assert_eq!(review(&view), [Issue::Managed { gears: vec![2, 3], vlan: 1 }]);
        let verdicts: Vec<Verdict> = one(&view, &[], 1).checks.iter().map(|c| c.1).collect();
        use Verdict::{Good, Unclear};
        assert_eq!(verdicts, [Unclear, Unclear, Good, Good, Unclear, Unclear, Good]);
    }
}
