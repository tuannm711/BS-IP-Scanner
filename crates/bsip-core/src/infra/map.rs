//! Puts together what the switches of a site told: which device is at which port, and which cable
//! goes where.

use super::{Neighbour, Port, Reading};
use crate::device::State;
use crate::identify::Kind;
use crate::mac::Mac;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::net::Ipv4Addr;

/// So many devices behind one port need a switch that nobody told about.
pub const CROWD: usize = 3;

/// A device of the site.
#[derive(Debug, Clone)]
pub struct Known {
    pub id: i64,
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    pub name: String,
    pub kind: Option<Kind>,
    pub state: State,
    /// Empty means any.
    pub allowed_vlans: Vec<u16>,
    pub online: bool,
}

/// A device that was read.
#[derive(Debug, Clone, Copy)]
pub struct Gear<'a> {
    pub device: i64,
    pub reading: &'a Reading,
}

/// Where a device was seen last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    pub device: i64,
    pub gear: i64,
    pub port: u32,
    pub vlan: Option<u16>,
    /// Behind an access point, where devices move all the time.
    pub wireless: bool,
    pub since: i64,
    pub last: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Device(i64),
    /// A switch that nobody told about, behind a port of a device.
    Hidden { gear: i64, port: u32 },
    /// A switch without an address that the user wrote down.
    Box(i64),
}

/// A connection the user wrote down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub id: i64,
    pub child: Node,
    pub parent: Node,
    pub port: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// A switch said it.
    Told,
    Inferred,
    /// The user wrote it down.
    Hand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub node: Node,
    pub port: Option<u32>,
    /// The name of the port; empty when nobody knows it.
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The end that is nearer to the gateway.
    pub upper: End,
    pub lower: End,
    pub how: How,
    /// One of them introduced itself to the other.
    pub introduced: bool,
    /// The address tables of the switches say it as well.
    pub in_tables: bool,
}

/// Where a device is connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// What it hangs on, such as an access point.
    pub at: Node,
    /// The port of the switch that sees it.
    pub seen: Option<(i64, u32)>,
    pub label: String,
    pub vlan: Option<u16>,
    /// False for a device that is not in the table now.
    pub live: bool,
    pub how: How,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hidden {
    pub gear: i64,
    pub port: u32,
    pub devices: Vec<i64>,
    /// Addresses in the table that belong to no device of the site.
    pub strangers: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Map {
    /// Starting points: the gateway first, then one of every part that is not joined to it.
    pub roots: Vec<Node>,
    pub links: Vec<Link>,
    pub places: HashMap<i64, Place>,
    pub hidden: Vec<Hidden>,
    /// Records that a switch contradicts: the record, and where the switch sees the device.
    pub contradicted: Vec<(i64, (i64, u32))>,
}

/// Addresses that hypervisors give to their machines.
fn is_virtual(mac: Mac) -> bool {
    matches!(
        mac.0,
        [0x00, 0x50, 0x56, ..]
            | [0x00, 0x0C, 0x29, ..]
            | [0x00, 0x05, 0x69, ..]
            | [0x00, 0x15, 0x5D, ..]
            | [0x08, 0x00, 0x27, ..]
            | [0x52, 0x54, 0x00, ..]
            | [0x02, 0x42, ..]
    )
}

/// Does a device of this kind have others behind it?
pub fn passes(kind: Option<Kind>) -> bool {
    use Kind::{AccessPoint, Firewall, Router, Switch};
    matches!(kind, Some(Router | Switch | AccessPoint | Firewall))
}

/// The letters at the start and the numbers behind them: "GigabitEthernet1/0/1" is "gi", "1/0/1".
fn parts(name: &str) -> (String, &str) {
    let at = name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len());
    let start = name[..at].chars().filter(|c| c.is_alphabetic()).take(2);
    (start.flat_map(char::to_lowercase).collect(), &name[at..])
}

/// The port of this name, also when the other side shortens it.
pub fn port_named<'a>(reading: &'a Reading, name: &str) -> Option<&'a Port> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let only = |same: &dyn Fn(&Port) -> bool| {
        let mut found = reading.ports.iter().filter(|p| same(p));
        found.next().filter(|_| found.next().is_none())
    };
    let (start, numbers) = parts(name);
    only(&|p| p.name.eq_ignore_ascii_case(name))
        .or_else(|| only(&|p| !numbers.is_empty() && parts(&p.name) == (start.clone(), numbers)))
        .or_else(|| only(&|p| start.is_empty() && parts(&p.name).1 == numbers))
}

fn same_name(a: &str, b: &str) -> bool {
    let short = |n: &str| n.split('.').next().unwrap_or_default().trim().to_lowercase();
    !short(a).is_empty() && short(a) == short(b)
}

struct Builder<'a> {
    gears: BTreeMap<i64, &'a Reading>,
    known: BTreeMap<i64, &'a Known>,
    /// Whose address this is.
    owners: HashMap<Mac, i64>,
    /// The port at which a switch sees another device that was read.
    sees: HashMap<(i64, i64), u32>,
}

/// A cable between two devices that were read.
struct Cable {
    a: (i64, Option<u32>, String),
    b: (i64, Option<u32>, String),
    introduced: bool,
    in_tables: bool,
}

impl<'a> Builder<'a> {
    fn new(known: &'a [Known], gears: &[Gear<'a>]) -> Self {
        let gears: BTreeMap<i64, &Reading> = gears.iter().map(|g| (g.device, g.reading)).collect();
        let known: BTreeMap<i64, &Known> = known.iter().map(|k| (k.id, k)).collect();
        // A device in another subnet has no address in our scans, but routers know it.
        let arp: HashMap<Ipv4Addr, Mac> =
            gears.values().flat_map(|r| r.arp.iter().copied()).collect();
        let mut owners = HashMap::new();
        for k in known.values() {
            if let Some(mac) = k.mac.or_else(|| arp.get(&k.ip).copied()) {
                owners.entry(mac).or_insert(k.id);
            }
        }
        for (id, reading) in &gears {
            let own = reading.own.iter().filter(|m| !m.is_virtual_router());
            owners.extend(own.map(|m| (*m, *id)));
        }
        let mut b = Self { gears, known, owners, sees: HashMap::new() };
        for (id, reading) in &b.gears {
            for l in &reading.learned {
                let other = b.owners.get(&l.mac).filter(|o| *o != id && b.gears.contains_key(o));
                if let Some(other) = other {
                    b.sees.entry((*id, *other)).or_insert(l.port);
                }
            }
        }
        b
    }

    fn is_switch(&self, id: i64) -> bool {
        self.gears.get(&id).is_some_and(|r| r.is_switch())
    }

    fn passes(&self, id: i64) -> bool {
        self.gears.contains_key(&id) || passes(self.known.get(&id).and_then(|k| k.kind))
    }

    /// The port that stands for the group of this one.
    fn port(&self, gear: i64, port: u32) -> u32 {
        let found = self.gears.get(&gear).and_then(|r| r.port(port));
        found.and_then(|p| p.group).unwrap_or(port)
    }

    fn label(&self, gear: i64, port: Option<u32>) -> String {
        let port = port.and_then(|p| self.gears.get(&gear)?.port(p));
        port.map(|p| p.name.clone()).unwrap_or_default()
    }

    /// Which device introduced itself.
    fn who(&self, n: &Neighbour) -> Option<i64> {
        let by_mac = n.mac.and_then(|m| self.owners.get(&m).copied());
        let by_ip = || {
            let ip = n.ip?;
            let own = |r: &&Reading| r.addresses.iter().any(|(a, _)| *a == ip);
            let gear = self.gears.iter().find(|(_, r)| own(r)).map(|(id, _)| *id);
            gear.or_else(|| self.known.values().find(|k| k.ip == ip).map(|k| k.id))
        };
        let by_name = || {
            let gears = self.gears.iter().map(|(id, r)| (*id, r.about.name.as_str()));
            let known = self.known.values().map(|k| (k.id, k.name.as_str()));
            let named = gears.chain(known).filter(|(_, name)| same_name(name, &n.name));
            let ids: BTreeSet<i64> = named.map(|(id, _)| id).collect();
            ids.first().copied().filter(|_| ids.len() == 1)
        };
        by_mac.or_else(by_ip).or_else(by_name)
    }

    /// The cables between devices that were read.
    fn cables(&self) -> Vec<Cable> {
        let mut all: Vec<Cable> = Vec::new();
        for (id, reading) in &self.gears {
            for n in &reading.near {
                let far = self.who(n).filter(|f| f != id && self.gears.contains_key(f));
                let Some(far) = far else { continue };
                let port = self.port(*id, n.port);
                let far_port = port_named(self.gears[&far], &n.far_port);
                let far_port = far_port.map(|p| self.port(far, p.index));
                // The other end said the same.
                let same = all.iter_mut().find(|c| {
                    let fits =
                        |a: Option<u32>, b: Option<u32>| a.is_none() || b.is_none() || a == b;
                    (c.a.0, c.b.0) == (far, *id)
                        && fits(c.b.1, Some(port))
                        && fits(c.a.1, far_port)
                        || (c.a.0, c.b.0) == (*id, far) && c.a.1 == Some(port)
                });
                match same {
                    Some(c) if c.a.0 == far => {
                        c.a.1 = c.a.1.or(far_port);
                        c.b.1 = Some(port);
                    }
                    Some(_) => {}
                    None => all.push(Cable {
                        a: (*id, Some(port), String::new()),
                        b: (far, far_port, n.far_port.clone()),
                        introduced: true,
                        in_tables: false,
                    }),
                }
            }
        }
        let all_gears = self.gears.keys().copied();
        let switches: Vec<i64> = all_gears.filter(|g| self.is_switch(*g)).collect();
        let sees = |a: i64, b: i64| self.sees.get(&(a, b)).copied();
        for (i, a) in switches.iter().enumerate() {
            for b in &switches[i + 1..] {
                let (Some(pa), Some(pb)) = (sees(*a, *b), sees(*b, *a)) else { continue };
                let same = |c: &&mut Cable| {
                    (c.a.0, c.b.0) == (*a, *b) || (c.a.0, c.b.0) == (*b, *a)
                };
                if let Some(c) = all.iter_mut().find(same) {
                    c.in_tables = true;
                    let (pa, pb) = if c.a.0 == *a { (pa, pb) } else { (pb, pa) };
                    (c.a.1, c.b.1) = (c.a.1.or(Some(pa)), c.b.1.or(Some(pb)));
                    continue;
                }
                let is_between = |c: &i64| {
                    c != a && c != b && sees(*a, *c) == Some(pa) && sees(*b, *c) == Some(pb)
                };
                if !switches.iter().any(is_between) {
                    all.push(Cable {
                        a: (*a, Some(pa), String::new()),
                        b: (*b, Some(pb), String::new()),
                        introduced: false,
                        in_tables: true,
                    });
                }
            }
        }
        all
    }
}

/// A line without a direction yet.
struct Line {
    ends: [End; 2],
    how: How,
    introduced: bool,
    in_tables: bool,
}

/// What is at one port: devices with their VLAN and whether they are there now, and addresses
/// that belong to nobody.
#[derive(Default)]
struct Behind {
    devices: BTreeMap<i64, (Option<u16>, bool)>,
    strangers: BTreeSet<Mac>,
}

pub fn build(
    known: &[Known],
    gears: &[Gear],
    seats: &[Seat],
    records: &[Record],
    gateway: Option<i64>,
) -> Map {
    let b = Builder::new(known, gears);
    let mut map = Map::default();
    let mut lines: Vec<Line> = Vec::new();
    // Ports that lead to another switch: who is seen there is somewhere else.
    let mut onward: BTreeSet<(i64, u32)> = BTreeSet::new();
    for ((gear, other), port) in &b.sees {
        if b.is_switch(*other) {
            onward.insert((*gear, *port));
        }
    }
    for c in b.cables() {
        // One without a table is looked up like every other device.
        if b.is_switch(c.a.0) != b.is_switch(c.b.0) {
            continue;
        }
        onward.extend(c.a.1.map(|p| (c.a.0, p)));
        onward.extend(c.b.1.map(|p| (c.b.0, p)));
        let end = |(gear, port, label): (i64, Option<u32>, String)| End {
            node: Node::Device(gear),
            port,
            label: Some(b.label(gear, port)).filter(|l| !l.is_empty()).unwrap_or(label),
        };
        let (introduced, in_tables) = (c.introduced, c.in_tables);
        lines.push(Line { ends: [end(c.a), end(c.b)], how: How::Told, introduced, in_tables });
    }

    let mut behind: BTreeMap<(i64, u32), Behind> = BTreeMap::new();
    let mut live: BTreeSet<i64> = BTreeSet::new();
    // Every address goes to the port where it is with the fewest others.
    let mut crowd: HashMap<(i64, u32), usize> = HashMap::new();
    let mut spots: BTreeMap<Mac, Vec<(i64, u32, Option<u16>)>> = BTreeMap::new();
    for (gear, reading) in &b.gears {
        for l in &reading.learned {
            let is_own = l.mac.is_virtual_router() || b.owners.get(&l.mac) == Some(gear);
            if !is_own && !onward.contains(&(*gear, l.port)) {
                *crowd.entry((*gear, l.port)).or_default() += 1;
                spots.entry(l.mac).or_default().push((*gear, l.port, l.vlan));
            }
        }
    }
    for (mac, spots) in &spots {
        let best = spots.iter().min_by_key(|(g, p, _)| (crowd[&(*g, *p)], *g, *p));
        let Some((gear, port, vlan)) = best else { continue };
        let at = behind.entry((*gear, *port)).or_default();
        match b.owners.get(mac) {
            Some(device) if live.insert(*device) => {
                at.devices.insert(*device, (*vlan, true));
            }
            Some(_) => {}
            None => {
                at.strangers.insert(*mac);
            }
        }
    }
    // Access points say who they are also when nobody is in the table.
    let mut introduced: HashMap<i64, (i64, u32, String)> = HashMap::new();
    for (gear, reading) in &b.gears {
        for n in &reading.near {
            let port = b.port(*gear, n.port);
            let Some(far) = b.who(n).filter(|f| f != gear && !b.is_switch(*f)) else { continue };
            if onward.contains(&(*gear, port)) || !b.is_switch(*gear) {
                continue;
            }
            introduced.insert(far, (*gear, port, n.far_port.clone()));
            if live.insert(far) {
                behind.entry((*gear, port)).or_default().devices.insert(far, (None, true));
            }
        }
    }
    for s in seats {
        let is_there = b.gears.get(&s.gear).is_some_and(|r| r.port(s.port).is_some());
        if is_there && b.known.contains_key(&s.device) && !onward.contains(&(s.gear, s.port)) {
            let at = (s.gear, s.port);
            if !live.contains(&s.device) && !b.is_switch(s.device) {
                behind.entry(at).or_default().devices.insert(s.device, (s.vlan, false));
            }
        }
    }

    for ((gear, port), at) in behind {
        let label = b.label(gear, Some(port));
        let here = |node| End { node, port: Some(port), label: label.clone() };
        let there = |device: i64| {
            let label = introduced.get(&device).map(|(_, _, l)| l.clone()).unwrap_or_default();
            End { node: Node::Device(device), port: None, label }
        };
        let passing: Vec<i64> = at.devices.keys().copied().filter(|d| b.passes(*d)).collect();
        let physical = at.devices.keys().filter(|d| {
            let k = b.known.get(d);
            let is_machine = k.is_some_and(|k| k.kind == Some(Kind::VirtualMachine));
            !is_machine && !k.and_then(|k| k.mac).is_some_and(is_virtual)
        });
        let physical = physical.count() + at.strangers.iter().filter(|m| !is_virtual(**m)).count();
        let parent = match passing.as_slice() {
            [one] => {
                let introduced = introduced.contains_key(one);
                lines.push(Line {
                    ends: [here(Node::Device(gear)), there(*one)],
                    how: How::Told,
                    introduced,
                    in_tables: true,
                });
                Node::Device(*one)
            }
            [] if physical < CROWD => Node::Device(gear),
            several => {
                let hidden = Node::Hidden { gear, port };
                let devices = at.devices.keys().copied().collect();
                let strangers = at.strangers.len();
                map.hidden.push(Hidden { gear, port, devices, strangers });
                let blank = End { node: hidden, port: None, label: String::new() };
                let inferred = |ends| Line {
                    ends,
                    how: How::Inferred,
                    introduced: false,
                    in_tables: true,
                };
                lines.push(inferred([here(Node::Device(gear)), blank.clone()]));
                lines.extend(several.iter().map(|d| inferred([blank.clone(), there(*d)])));
                hidden
            }
        };
        for (device, (vlan, live)) in &at.devices {
            let is_it = parent == Node::Device(*device);
            let place = Place {
                at: if is_it { Node::Device(gear) } else { parent },
                seen: Some((gear, port)),
                label: label.clone(),
                vlan: *vlan,
                live: *live,
                how: if matches!(parent, Node::Hidden { .. }) { How::Inferred } else { How::Told },
            };
            map.places.insert(*device, place);
        }
    }

    by_hand(&b, records, &mut map, &mut lines);
    direct(&b, &mut map, lines, gateway);
    map
}

/// Adds what the user wrote down where the switches say nothing.
fn by_hand(b: &Builder, records: &[Record], map: &mut Map, lines: &mut Vec<Line>) {
    for r in records {
        let is_joined = |n: Node| lines.iter().any(|l| l.ends.iter().any(|e| e.node == n));
        let port_of = |node: Node| match node {
            Node::Device(id) => {
                b.gears.get(&id).and_then(|g| port_named(g, &r.port)).map(|p| (id, p.index))
            }
            _ => None,
        };
        if let Node::Device(child) = r.child {
            if let Some(place) = map.places.get(&child) {
                let port = port_of(r.parent);
                let agrees = place.at == r.parent
                    && (r.port.trim().is_empty() || port.is_none() || port == place.seen);
                if let (false, Some(seen)) = (agrees, place.seen) {
                    map.contradicted.push((r.id, seen));
                }
                continue;
            }
            if !b.passes(child) && !records.iter().any(|o| o.parent == r.child) {
                map.places.insert(
                    child,
                    Place {
                        at: r.parent,
                        seen: None,
                        label: r.port.clone(),
                        vlan: None,
                        live: true,
                        how: How::Hand,
                    },
                );
                continue;
            }
            // Two switches that were read say themselves how they are joined.
            if b.is_switch(child) && is_joined(r.child) && is_joined(r.parent) {
                continue;
            }
        }
        let port = port_of(r.parent).map(|(_, p)| p);
        let upper = End { node: r.parent, port, label: r.port.clone() };
        let lower = End { node: r.child, port: None, label: String::new() };
        let ends = [upper, lower];
        lines.push(Line { ends, how: How::Hand, introduced: false, in_tables: false });
    }
}

/// Turns every line so that it leads away from the gateway.
fn direct(b: &Builder, map: &mut Map, lines: Vec<Line>, gateway: Option<i64>) {
    let mut nodes: BTreeSet<Node> = b.gears.keys().map(|g| Node::Device(*g)).collect();
    nodes.extend(lines.iter().flat_map(|l| l.ends.iter().map(|e| e.node)));
    nodes.extend(map.places.values().map(|p| p.at));
    let count = |n: &Node| {
        lines.iter().filter(|l| l.ends.iter().any(|e| e.node == *n)).count()
    };
    let mut starts: Vec<Node> = nodes.iter().copied().collect();
    starts.sort_by_key(|n| (gateway.map(Node::Device) != Some(*n), usize::MAX - count(n), *n));
    let mut depth: HashMap<Node, usize> = HashMap::new();
    let mut order: Vec<usize> = Vec::new();
    for start in starts {
        if depth.contains_key(&start) {
            continue;
        }
        map.roots.push(start);
        depth.insert(start, 0);
        let mut queue = VecDeque::from([start]);
        while let Some(node) = queue.pop_front() {
            for (i, l) in lines.iter().enumerate() {
                let Some(at) = l.ends.iter().position(|e| e.node == node) else { continue };
                if !order.contains(&i) {
                    order.push(i);
                }
                let (far, next) = (l.ends[1 - at].node, depth[&node] + 1);
                if let std::collections::hash_map::Entry::Vacant(new) = depth.entry(far) {
                    new.insert(next);
                    queue.push_back(far);
                }
            }
        }
    }
    let mut lines: Vec<Option<Line>> = lines.into_iter().map(Some).collect();
    for i in order {
        let Some(Line { ends: [a, z], how, introduced, in_tables }) = lines[i].take() else {
            continue;
        };
        let (upper, lower) = if depth[&a.node] <= depth[&z.node] { (a, z) } else { (z, a) };
        map.links.push(Link { upper, lower, how, introduced, in_tables });
    }
}

impl Map {
    /// Everything that is a point of the map: no computers and the like.
    pub fn nodes(&self) -> Vec<Node> {
        let mut all = self.roots.clone();
        for l in &self.links {
            for node in [l.upper.node, l.lower.node] {
                if !all.contains(&node) {
                    all.push(node);
                }
            }
        }
        all
    }

    /// The devices that hang on this point and are no points themselves.
    pub fn on(&self, node: Node) -> impl Iterator<Item = (i64, &Place)> {
        let is_point = |id: i64| {
            let n = Node::Device(id);
            let is_end = |l: &Link| l.upper.node == n || l.lower.node == n;
            self.roots.contains(&n) || self.links.iter().any(is_end)
        };
        let here = move |(id, p): &(&i64, &Place)| p.at == node && !is_point(**id);
        self.places.iter().filter(here).map(|(id, p)| (*id, p))
    }

    /// The links from the gateway down to this point.
    pub fn down_to(&self, node: Node) -> Vec<&Link> {
        let (mut path, mut at): (Vec<&Link>, Node) = (vec![], node);
        while let Some(link) = self.links.iter().find(|l| l.lower.node == at) {
            if path.len() > self.links.len() {
                break;
            }
            path.push(link);
            at = link.upper.node;
        }
        path.reverse();
        path
    }

    /// The link at a port of a device that was read.
    pub fn link_at(&self, gear: i64, port: u32) -> Option<&Link> {
        let is_it = |e: &End| e.node == Node::Device(gear) && e.port == Some(port);
        self.links.iter().find(|l| is_it(&l.upper) || is_it(&l.lower))
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::Learned;
    use super::*;

    pub fn mac(n: u8) -> Mac {
        Mac([0x3C, 0x52, 0x82, 0, 0, n])
    }

    pub fn known(n: u8, kind: Option<Kind>) -> Known {
        Known {
            id: n.into(),
            ip: [192, 168, 1, n].into(),
            mac: Some(mac(n)),
            name: format!("D{n}"),
            kind,
            state: State::Approved,
            allowed_vlans: vec![],
            online: true,
        }
    }

    /// A switch with so many ports that sees these devices at these ports.
    pub fn switch(id: u8, ports: u32, sees: &[(u32, u8)]) -> Reading {
        let port = |index| Port {
            index,
            name: format!("gi{index}"),
            up: true,
            enabled: true,
            native: Some(1),
            ..Port::default()
        };
        let learned = |(port, n): &(u32, u8)| Learned { mac: mac(*n), port: *port, vlan: Some(1) };
        let mut r = Reading { own: vec![mac(id)], ..Reading::default() };
        r.about.name = format!("D{id}");
        r.ports = (1..=ports).map(port).collect();
        r.learned = sees.iter().map(learned).collect();
        r
    }

    pub fn gears(all: &[(i64, Reading)]) -> Vec<Gear<'_>> {
        all.iter().map(|(device, reading)| Gear { device: *device, reading }).collect()
    }

    const SWITCH: Option<Kind> = Some(Kind::Switch);
    const PC: Option<Kind> = Some(Kind::Computer);
    const D: fn(i64) -> Node = Node::Device;

    /// Gateway 1 - switch 2 - switch 3 - switch 4, with computers from 10 on.
    fn chain() -> (Vec<Known>, Vec<(i64, Reading)>) {
        let mut all = vec![known(1, Some(Kind::Router))];
        all.extend([2, 3, 4].map(|n| known(n, SWITCH)));
        all.extend((10..20).map(|n| known(n, PC)));
        let two = switch(2, 8, &[(8, 1), (7, 3), (7, 4), (1, 10), (7, 11), (7, 12)]);
        let three = switch(3, 8, &[(8, 1), (8, 2), (7, 4), (8, 10), (1, 11), (7, 12)]);
        let four = switch(4, 8, &[(8, 1), (8, 2), (8, 3), (8, 10), (8, 11), (1, 12)]);
        (all, vec![(2, two), (3, three), (4, four)])
    }

    fn pairs(map: &Map) -> Vec<(Node, String, Node, String)> {
        let row = |l: &Link| {
            (l.upper.node, l.upper.label.clone(), l.lower.node, l.lower.label.clone())
        };
        map.links.iter().map(row).collect()
    }

    #[test]
    fn tables_alone_give_the_order_of_the_switches() {
        let (all, read) = chain();
        let map = build(&all, &gears(&read), &[], &[], Some(1));
        assert_eq!(map.roots, [D(1)]);
        let link = |a, p: &str, b, q: &str| (D(a), p.to_string(), D(b), q.to_string());
        let expected = [
            link(1, "", 2, "gi8"),
            link(2, "gi7", 3, "gi8"),
            link(3, "gi7", 4, "gi8"),
        ];
        assert_eq!(pairs(&map), expected);
        assert!(map.links.iter().all(|l| l.how == How::Told && !l.introduced && l.in_tables));
        for (device, at) in [(10, (2, 1)), (11, (3, 1)), (12, (4, 1))] {
            assert_eq!(map.places[&device].seen, Some(at));
        }
        assert!(!map.places.contains_key(&13), "nobody sees it");
        let path: Vec<Node> = map.down_to(D(4)).iter().map(|l| l.lower.node).collect();
        assert_eq!(path, [D(2), D(3), D(4)]);
        assert_eq!(map.on(D(3)).map(|(id, _)| id).collect::<Vec<_>>(), [11]);
    }

    #[test]
    fn devices_that_introduce_themselves_are_believed() {
        let (all, mut read) = chain();
        let near = |port, name: &str, far_port: &str| Neighbour {
            port,
            name: name.into(),
            far_port: far_port.into(),
            ..Neighbour::default()
        };
        // Both ends say it, one with a long name; the tables are empty.
        read.iter_mut().for_each(|(_, r)| r.learned.retain(|l| l.port == 1));
        read[0].1.near = vec![near(7, "D3.example", "GigabitEthernet8")];
        read[1].1.near = vec![near(8, "d2", "7")];
        let map = build(&all, &gears(&read), &[], &[], None);
        assert_eq!(pairs(&map), [(D(2), "gi7".into(), D(3), "gi8".into())]);
        assert!(map.links[0].introduced && !map.links[0].in_tables);
        assert_eq!(map.roots, [D(2), D(4)], "the third is joined to nothing");
    }

    #[test]
    fn a_ring_ends() {
        let (all, mut read) = chain();
        let near = |port, name: &str, far: &str| Neighbour {
            port,
            name: name.into(),
            far_port: far.into(),
            ..Neighbour::default()
        };
        read[0].1.near = vec![near(7, "D3", "gi8"), near(6, "D4", "gi6")];
        read[1].1.near = vec![near(7, "D4", "gi8")];
        let map = build(&all, &gears(&read), &[], &[], Some(1));
        assert_eq!(map.links.len(), 4);
        assert_eq!(map.down_to(D(4)).len(), 2);
    }

    #[test]
    fn a_crowd_behind_one_port_is_a_switch_that_nobody_told_about() {
        let mut all: Vec<Known> = (10..16).map(|n| known(n, PC)).collect();
        all.push(known(20, Some(Kind::AccessPoint)));
        all.push(known(2, SWITCH));
        let sees = [(1, 10), (1, 11), (2, 12), (2, 13), (2, 99), (3, 14), (3, 15), (3, 20)];
        let read = [(2, switch(2, 8, &sees))];
        let map = build(&all, &gears(&read), &[], &[], None);
        // Two are a telephone with a computer; the access point has its own guests.
        assert_eq!(map.places[&10].at, D(2));
        let hidden = Node::Hidden { gear: 2, port: 2 };
        assert_eq!(map.places[&12].at, hidden);
        assert_eq!(map.hidden, [Hidden { gear: 2, port: 2, devices: vec![12, 13], strangers: 1 }]);
        assert_eq!((map.places[&14].at, map.places[&20].at), (D(20), D(2)));
        let how: Vec<How> = map.links.iter().map(|l| l.how).collect();
        assert_eq!(how, [How::Inferred, How::Told]);
    }

    #[test]
    fn a_device_that_is_off_keeps_its_place() {
        let all = [known(2, SWITCH), known(10, PC), known(11, PC)];
        let read = [(2, switch(2, 8, &[(1, 10)]))];
        let seat = |device, port| Seat {
            device,
            gear: 2,
            port,
            vlan: Some(1),
            wireless: false,
            since: 5,
            last: 9,
        };
        let seats = [seat(10, 4), seat(11, 3), seat(12, 3)];
        let map = build(&all, &gears(&read), &seats, &[], None);
        assert_eq!((map.places[&10].seen, map.places[&10].live), (Some((2, 1)), true));
        assert_eq!((map.places[&11].seen, map.places[&11].live), (Some((2, 3)), false));
        assert!(!map.places.contains_key(&12), "it was deleted");
    }

    #[test]
    fn what_the_user_wrote_fills_the_gaps_only() {
        let all = [known(1, Some(Kind::Router)), known(2, SWITCH), known(10, PC), known(11, PC)];
        let read = [(2, switch(2, 8, &[(1, 10)]))];
        let record =
            |id, child, parent, port: &str| Record { id, child, parent, port: port.into() };
        let records = [
            record(1, D(2), D(1), "LAN1"),
            record(2, D(10), D(2), "gi3"),
            record(3, Node::Box(7), D(2), "gi5"),
            record(4, D(11), Node::Box(7), ""),
        ];
        let map = build(&all, &gears(&read), &[], &records, Some(1));
        assert_eq!(map.contradicted, [(2, (2, 1))]);
        assert_eq!(map.places[&10].how, How::Told);
        assert_eq!((map.places[&11].at, map.places[&11].how), (Node::Box(7), How::Hand));
        assert_eq!(map.roots, [D(1)]);
        assert_eq!(map.links.len(), 2);
        assert_eq!((map.links[1].upper.port, map.links[1].how), (Some(5), How::Hand));
        let agrees = [record(2, D(10), D(2), "1")];
        assert!(build(&all, &gears(&read), &[], &agrees, None).contradicted.is_empty());
    }

    #[test]
    fn names_of_ports_in_other_words() {
        let mut r = switch(2, 30, &[]);
        let find = |r: &Reading, name: &str| port_named(r, name).map(|p| p.index);
        assert_eq!(find(&r, "GI24"), Some(24));
        assert_eq!(find(&r, "GigabitEthernet24"), Some(24));
        assert_eq!(find(&r, "24"), Some(24));
        assert_eq!(find(&r, "te24"), None);
        assert_eq!(find(&r, ""), None);
        r.ports[0].name = "gi24".into();
        assert_eq!(find(&r, "24"), None, "two have this name");
    }
}
