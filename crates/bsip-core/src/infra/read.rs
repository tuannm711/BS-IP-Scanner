//! Asks one device everything. The numbers are those of the standards named beside them.

use super::{About, Learned, Neighbour, Port, Reading};
use crate::mac::Mac;
use crate::snmp::{Agent, Cells, Oid, Trouble, Value};
use crate::text::clean;
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;

// SNMPv2-MIB: description, number of the maker, uptime, contact, name, place.
const SYSTEM: [&[u32]; 6] = [
    &[1, 3, 6, 1, 2, 1, 1, 1, 0],
    &[1, 3, 6, 1, 2, 1, 1, 2, 0],
    &[1, 3, 6, 1, 2, 1, 1, 3, 0],
    &[1, 3, 6, 1, 2, 1, 1, 4, 0],
    &[1, 3, 6, 1, 2, 1, 1, 5, 0],
    &[1, 3, 6, 1, 2, 1, 1, 6, 0],
];
// IF-MIB.
const IF: &[u32] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];
const IF_X: &[u32] = &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1];
// ENTITY-MIB.
const ENTITY: &[u32] = &[1, 3, 6, 1, 2, 1, 47, 1, 1, 1, 1];
// IP-MIB: the network mask of its own addresses, and the addresses of others.
const IP_MASK: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 20, 1, 3];
const ARP: &[u32] = &[1, 3, 6, 1, 2, 1, 4, 22, 1, 2];
// BRIDGE-MIB: its own address, the port of the interface, the table of addresses.
const BRIDGE_MAC: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 1, 1, 0];
const BRIDGE_PORT: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 1, 4, 1, 2];
const TABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 4, 3, 1, 2];
// Q-BRIDGE-MIB.
const VLAN_TABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 2, 2, 1, 2];
const VLAN_NOW: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 2, 1];
const VLAN_SET: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 3, 1];
const PVID: &[u32] = &[1, 3, 6, 1, 2, 1, 17, 7, 1, 4, 5, 1, 1];
// IEEE8023-LAG-MIB: the group a port is in.
const GROUP: &[u32] = &[1, 2, 840, 10006, 300, 43, 1, 2, 1, 1, 13];
// MAU-MIB: what a port can do.
const ABLE: &[u32] = &[1, 3, 6, 1, 2, 1, 26, 5, 1, 1, 9];
// LLDP-MIB: its own ports, and what is at the other end.
const LLDP_OWN: &[u32] = &[1, 0, 8802, 1, 1, 2, 1, 3, 7, 1];
const LLDP_FAR: &[u32] = &[1, 0, 8802, 1, 1, 2, 1, 4, 1, 1];
const LLDP_IP: &[u32] = &[1, 0, 8802, 1, 1, 2, 1, 4, 2, 1, 3];
// POWER-ETHERNET-MIB.
const FEEDS: &[u32] = &[1, 3, 6, 1, 2, 1, 105, 1, 1, 1, 6];
const POWER: &[u32] = &[1, 3, 6, 1, 2, 1, 105, 1, 3, 1, 1];
// Cisco: neighbours, power per port, VLANs, and the VLANs of ports.
const CISCO: u32 = 9;
const CDP: &[u32] = &[1, 3, 6, 1, 4, 1, 9, 9, 23, 1, 2, 1, 1];
const CISCO_POWER: &[u32] = &[1, 3, 6, 1, 4, 1, 9, 9, 402, 1, 2, 1, 10];
const VTP_STATE: &[u32] = &[1, 3, 6, 1, 4, 1, 9, 9, 46, 1, 3, 1, 1, 2];
const VTP_NAME: &[u32] = &[1, 3, 6, 1, 4, 1, 9, 9, 46, 1, 3, 1, 1, 4];
const TRUNK: &[u32] = &[1, 3, 6, 1, 4, 1, 9, 9, 46, 1, 6, 1, 1];
const MEMBER: &[u32] = &[1, 3, 6, 1, 4, 1, 9, 9, 68, 1, 2, 2, 1, 2];

/// The makers of network devices by their number in `sysObjectID`.
const MAKERS: [(u32, &str); 22] = [
    (9, "Cisco"),
    (11, "HP"),
    (171, "D-Link"),
    (207, "Allied Telesis"),
    (674, "Dell"),
    (890, "Zyxel"),
    (1916, "Extreme Networks"),
    (1991, "Ruckus"),
    (2011, "Huawei"),
    (2636, "Juniper"),
    (3955, "Linksys"),
    (4526, "Netgear"),
    (4881, "Ruijie"),
    (6296, "Dasan"),
    (7367, "DrayTek"),
    (11863, "TP-Link"),
    (12356, "Fortinet"),
    (14823, "Aruba"),
    (14988, "MikroTik"),
    (25506, "H3C"),
    (41112, "Ubiquiti"),
    (47196, "Aruba"),
];

struct Asker<'a>(&'a mut dyn Agent);

type Numbers = HashMap<u32, i64>;

impl Asker<'_> {
    /// A table that a device answers with nonsense is one that it does not have.
    fn table(&mut self, table: &[u32], column: &[u32]) -> Result<Cells, Trouble> {
        match self.0.table(&Oid::new(table).with(column)) {
            Err(Trouble::Broken) => Ok(vec![]),
            answer => answer,
        }
    }

    /// Of tables whose rows have one number.
    fn numbers(&mut self, table: &[u32], column: &[u32]) -> Result<Numbers, Trouble> {
        let rows = self.table(table, column)?.into_iter();
        Ok(rows.filter_map(|(at, v)| Some((single(&at)?, number(&v)?))).collect())
    }

    fn texts(&mut self, table: &[u32], column: &[u32]) -> Result<HashMap<u32, String>, Trouble> {
        let rows = self.table(table, column)?.into_iter();
        Ok(rows.filter_map(|(at, v)| Some((single(&at)?, text(&v)))).collect())
    }
}

fn single(at: &[u32]) -> Option<u32> {
    match at {
        [n] => Some(*n),
        _ => None,
    }
}

fn number(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

fn bytes(value: &Value) -> &[u8] {
    match value {
        Value::Bytes(b) => b,
        _ => &[],
    }
}

fn text(value: &Value) -> String {
    let text = String::from_utf8_lossy(bytes(value));
    clean(&text.replace(['\r', '\n'], " ")).unwrap_or_default()
}

fn mac(bytes: &[u8]) -> Option<Mac> {
    Mac::from_device(bytes.try_into().ok()?)
}

fn mac_at(at: &[u32]) -> Option<Mac> {
    let bytes: Option<Vec<u8>> = at.iter().map(|n| u8::try_from(*n).ok()).collect();
    mac(&bytes?)
}

fn ip_at(at: &[u32]) -> Option<Ipv4Addr> {
    let [a, b, c, d] = at else { return None };
    let part = |n: &u32| u8::try_from(*n).ok();
    Some(Ipv4Addr::new(part(a)?, part(b)?, part(c)?, part(d)?))
}

fn vlan(n: i64) -> Option<u16> {
    u16::try_from(n).ok().filter(|n| (1..=4094).contains(n))
}

/// The numbers whose bits are set. The first bit is `first`.
fn bits(bytes: &[u8], first: u32) -> impl Iterator<Item = u32> + '_ {
    let set = |b: &u8, i: u32| b & (0x80 >> i) != 0;
    (0u32..).zip(bytes).flat_map(move |(n, b)| {
        (0..8).filter(move |i| set(b, *i)).map(move |i| first + n * 8 + i)
    })
}

/// The first text of something like "Version 15.0(2)SE, RELEASE" behind "Version".
fn version_in(description: &str) -> String {
    let lower = description.to_ascii_lowercase();
    let Some(at) = lower.find("version") else { return String::new() };
    let rest = description[at + 7..].trim_start_matches([':', ' ', '=']);
    let end = rest.find([' ', ',', ';']).unwrap_or(rest.len());
    let word = &rest[..end];
    if word.contains(|c: char| c.is_ascii_digit()) { word.into() } else { String::new() }
}

/// What the name of a port says about its speed.
fn speed_of_name(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let is = |start: &str| lower.starts_with(start);
    if is("te") || is("xg") || is("xe-") {
        Some(10_000)
    } else if is("gi") || is("ge-") || is("ge0") || is("ge1") {
        Some(1_000)
    } else if is("fa") {
        Some(100)
    } else {
        None
    }
}

/// IANA-MAU-MIB: 10 Mbps up to bit 2, 100 up to 7, 1000 from 12 to 15.
fn speed_of_bits(list: &[u8]) -> Option<u32> {
    let last = bits(list, 0).filter(|b| !(8..12).contains(b)).max()?;
    match last {
        1..=2 => Some(10),
        3..=7 => Some(100),
        12..=15 => Some(1_000),
        _ => None,
    }
}

pub fn read(agent: &mut dyn Agent) -> Result<Reading, Trouble> {
    let mut ask = Asker(agent);
    let system: Vec<Oid> = SYSTEM.iter().map(|o| Oid::new(o)).collect();
    let system = ask.0.get(&system)?;
    let part = |i: usize| system.get(i).cloned().unwrap_or(Value::Missing);
    let maker = match part(1) {
        Value::Oid(oid) => {
            oid.below(&Oid::new(&[1, 3, 6, 1, 4, 1])).and_then(|o| o.first().copied())
        }
        _ => None,
    };
    let mut out = Reading {
        about: About {
            description: text(&part(0)),
            uptime: number(&part(2)).unwrap_or(0) / 100,
            contact: text(&part(3)),
            name: text(&part(4)),
            place: text(&part(5)),
            maker: maker
                .and_then(|n| MAKERS.iter().find(|m| m.0 == n))
                .map_or("", |m| m.1)
                .into(),
            ..About::default()
        },
        ..Reading::default()
    };
    entity(&mut ask, &mut out.about)?;
    let is_cisco = maker == Some(CISCO);
    ports(&mut ask, &mut out)?;
    let groups = groups(&mut ask, &mut out)?;
    let bridge = ask.numbers(BRIDGE_PORT, &[])?;
    // Small switches do not say which port is which; then the numbers are the same.
    let port_of = |n: u32| match bridge.get(&n) {
        Some(index) => *index as u32,
        None => n,
    };
    standard_vlans(&mut ask, &mut out, &port_of)?;
    if is_cisco && !out.knows_vlans() {
        cisco_vlans(&mut ask, &mut out)?;
    }
    tables(&mut ask, &mut out, &port_of, is_cisco)?;
    // What is known about a group is known about its ports.
    for l in &mut out.learned {
        l.port = groups.get(&l.port).copied().unwrap_or(l.port);
    }
    let known: Vec<u32> = out.ports.iter().map(|p| p.index).collect();
    out.learned.retain(|l| known.contains(&l.port));
    out.learned.sort_unstable();
    out.learned.dedup();
    near(&mut ask, &mut out, &port_of)?;
    if is_cisco {
        cdp(&mut ask, &mut out)?;
    }
    power(&mut ask, &mut out, is_cisco)?;
    addresses(&mut ask, &mut out)?;
    Ok(out)
}

fn entity(ask: &mut Asker, about: &mut About) -> Result<(), Trouble> {
    let class = ask.numbers(ENTITY, &[5])?;
    // The whole device: the first box (3), or the first of a stack (11).
    let first = |n: i64| class.iter().filter(|(_, c)| **c == n).map(|(i, _)| *i).min();
    let mut firmware = String::new();
    if let Some(at) = first(3).or(first(11)) {
        let cells: Vec<Oid> =
            [9, 10, 11, 12, 13].iter().map(|c| Oid::new(ENTITY).with(&[*c, at])).collect();
        let values: Vec<String> = ask.0.get(&cells)?.iter().map(text).collect();
        if let [firm, soft, serial, maker, model] = values.as_slice() {
            firmware = if soft.is_empty() { firm.clone() } else { soft.clone() };
            about.serial.clone_from(serial);
            about.model.clone_from(model);
            if about.maker.is_empty() {
                about.maker.clone_from(maker);
            }
        }
    }
    about.firmware =
        if firmware.is_empty() { version_in(&about.description) } else { firmware };
    Ok(())
}

fn ports(ask: &mut Asker, out: &mut Reading) -> Result<(), Trouble> {
    let kinds = ask.numbers(IF, &[3])?;
    let descriptions = ask.texts(IF, &[2])?;
    let names = ask.texts(IF_X, &[1])?;
    let texts = ask.texts(IF_X, &[18])?;
    let (speeds, fast) = (ask.numbers(IF, &[5])?, ask.numbers(IF_X, &[15])?);
    let (enabled, up) = (ask.numbers(IF, &[7])?, ask.numbers(IF, &[8])?);
    let (bad_in, bad_out) = (ask.numbers(IF, &[14])?, ask.numbers(IF, &[20])?);
    let sockets = ask.numbers(IF_X, &[17])?;
    for (_, value) in ask.table(IF, &[6])? {
        out.own.extend(mac(bytes(&value)));
    }
    let able: HashMap<u32, u32> = ask
        .table(ABLE, &[])?
        .iter()
        .filter_map(|(at, v)| Some((*at.first()?, speed_of_bits(bytes(v))?)))
        .collect();
    // Some devices say of every port that it has no socket.
    let believes_sockets = sockets.values().any(|v| *v == 1);
    let mut all: Vec<u32> = kinds.keys().copied().collect();
    all.sort_unstable();
    for index in all {
        // Ethernet, and two older numbers for it.
        let is_ethernet = matches!(kinds[&index], 6 | 62 | 117);
        if !is_ethernet || believes_sockets && sockets.get(&index) == Some(&2) {
            continue;
        }
        let name = [&names, &descriptions].into_iter().filter_map(|n| n.get(&index));
        let name = name.into_iter().find(|n| !n.is_empty()).cloned();
        let name = name.unwrap_or_else(|| index.to_string());
        let is_up = up.get(&index) == Some(&1);
        let speed = match fast.get(&index) {
            Some(n) if *n > 0 => *n,
            _ => speeds.get(&index).copied().unwrap_or(0) / 1_000_000,
        };
        let count = |from: &Numbers| from.get(&index).copied().unwrap_or(0);
        out.ports.push(Port {
            index,
            text: texts.get(&index).filter(|t| **t != name).cloned().unwrap_or_default(),
            up: is_up,
            enabled: enabled.get(&index) != Some(&2),
            speed: if is_up { u32::try_from(speed).unwrap_or(0) } else { 0 },
            fastest: able.get(&index).copied().or_else(|| speed_of_name(&name)),
            errors: count(&bad_in) + count(&bad_out),
            name,
            ..Port::default()
        });
    }
    Ok(())
}

/// Which port stands for each group.
fn groups(ask: &mut Asker, out: &mut Reading) -> Result<HashMap<u32, u32>, Trouble> {
    let mut first: HashMap<u32, u32> = HashMap::new();
    let mut groups: Vec<_> = ask.numbers(GROUP, &[])?.into_iter().collect();
    groups.sort_unstable();
    for (port, group) in groups {
        let group = u32::try_from(group).unwrap_or(0);
        if group == 0 || group == port {
            continue;
        }
        if let Some(p) = out.ports.iter_mut().find(|p| p.index == port) {
            p.group = Some(*first.entry(group).or_insert(port));
        }
    }
    Ok(first)
}

fn standard_vlans(
    ask: &mut Asker,
    out: &mut Reading,
    port_of: &dyn Fn(u32) -> u32,
) -> Result<(), Trouble> {
    for (at, name) in ask.table(VLAN_SET, &[1])? {
        if let Some(n) = single(&at).and_then(|n| vlan(n.into())) {
            out.vlans.insert(n, text(&name));
        }
    }
    // What is true now has one more number, for the time; else what was set.
    let mut all = ask.table(VLAN_NOW, &[4])?;
    let mut plain = ask.table(VLAN_NOW, &[5])?;
    if all.is_empty() {
        (all, plain) = (ask.table(VLAN_SET, &[2])?, ask.table(VLAN_SET, &[4])?);
    }
    let sets = |cells: Cells| -> BTreeMap<u16, Vec<u32>> {
        let row = |(at, v): (Vec<u32>, Value)| {
            let ports = bits(bytes(&v), 1).map(port_of).collect();
            Some((vlan((*at.last()?).into())?, ports))
        };
        cells.into_iter().filter_map(row).collect()
    };
    let (all, plain) = (sets(all), sets(plain));
    let natives = ask.numbers(PVID, &[])?;
    // A group is the only member; its ports have the same VLANs.
    let agg: HashMap<u32, u32> = ask
        .numbers(GROUP, &[])?
        .into_iter()
        .filter_map(|(port, group)| Some((port, u32::try_from(group).ok()?)))
        .filter(|(port, group)| *group != 0 && group != port)
        .collect();
    for p in &mut out.ports {
        let own = [Some(p.index), agg.get(&p.index).copied()];
        let own: Vec<u32> = own.into_iter().flatten().collect();
        let has = |ports: &Vec<u32>| own.iter().any(|i| ports.contains(i));
        let native = natives.iter().find(|(n, _)| own.contains(&port_of(**n)));
        p.native = native.and_then(|(_, v)| vlan(*v));
        for (vlan, ports) in &all {
            if has(ports) && !plain.get(vlan).is_some_and(has) {
                p.tagged.push(*vlan);
            } else if has(ports) && p.native.is_none() {
                p.native = Some(*vlan);
            }
        }
        // It throws away what has no number.
        if p.native.is_some_and(|n| all.get(&n).is_some_and(|ports| !has(ports))) {
            p.native = None;
        }
    }
    for vlan in all.keys() {
        out.vlans.entry(*vlan).or_default();
    }
    Ok(())
}

fn cisco_vlans(ask: &mut Asker, out: &mut Reading) -> Result<(), Trouble> {
    let names = ask.table(VTP_NAME, &[])?;
    for (at, state) in ask.table(VTP_STATE, &[])? {
        let Some(n) = at.last().and_then(|n| vlan((*n).into())) else { continue };
        // The four that every such switch has for old networks.
        if number(&state) == Some(1) && !(1002..=1005).contains(&n) {
            let name = names.iter().find(|(i, _)| *i == at).map(|(_, v)| text(v));
            out.vlans.insert(n, name.unwrap_or_default());
        }
    }
    let members = ask.numbers(MEMBER, &[])?;
    let (is_trunk, natives) = (ask.numbers(TRUNK, &[14])?, ask.numbers(TRUNK, &[5])?);
    let mut allowed: HashMap<u32, Vec<u16>> = HashMap::new();
    // Four lists of 1024 VLANs each.
    for (i, column) in [4, 17, 18, 19].into_iter().enumerate() {
        for (at, list) in ask.table(TRUNK, &[column])? {
            let Some(port) = single(&at) else { continue };
            let numbers = bits(bytes(&list), i as u32 * 1024).filter_map(|n| vlan(n.into()));
            allowed.entry(port).or_default().extend(numbers);
        }
    }
    for p in &mut out.ports {
        if is_trunk.get(&p.index) == Some(&1) {
            p.native = natives.get(&p.index).and_then(|n| vlan(*n));
            let list = allowed.remove(&p.index).unwrap_or_default();
            let real = |v: &u16| out.vlans.contains_key(v) && Some(*v) != p.native;
            p.tagged = list.into_iter().filter(real).collect();
        } else {
            p.native = members.get(&p.index).and_then(|n| vlan(*n));
        }
    }
    Ok(())
}

fn tables(
    ask: &mut Asker,
    out: &mut Reading,
    port_of: &dyn Fn(u32) -> u32,
    is_cisco: bool,
) -> Result<(), Trouble> {
    out.own.extend(ask.0.get(&[Oid::new(BRIDGE_MAC)])?.iter().find_map(|v| mac(bytes(v))));
    out.own.sort_unstable();
    out.own.dedup();
    // Tables have their own numbers, which most switches make the same as those of the VLANs.
    let ids = ask.table(VLAN_NOW, &[3])?;
    let vlan_of: HashMap<u32, u16> = ids
        .iter()
        .filter_map(|(at, id)| {
            Some((u32::try_from(number(id)?).ok()?, vlan((*at.last()?).into())?))
        })
        .collect();
    let is_shared = vlan_of.len() < ids.len();
    for (at, port) in ask.table(VLAN_TABLE, &[])? {
        let ([id, mac @ ..], Some(port)) = (at.as_slice(), number(&port)) else { continue };
        let vlan = match vlan_of.get(id) {
            _ if is_shared => None,
            Some(vlan) => Some(*vlan),
            None => vlan((*id).into()),
        };
        if let (Some(mac), true) = (mac_at(mac), port > 0) {
            out.learned.push(Learned { mac, port: port_of(port as u32), vlan });
        }
    }
    if !out.learned.is_empty() {
        return Ok(());
    }
    let add = |out: &mut Reading, rows: Cells, vlan, port_of: &dyn Fn(u32) -> u32| {
        for (at, port) in rows {
            // 0 is the switch itself.
            if let (Some(mac), Some(port @ 1..)) = (mac_at(&at), number(&port)) {
                out.learned.push(Learned { mac, port: port_of(port as u32), vlan });
            }
        }
    };
    if is_cisco {
        let vlans: Vec<u16> = out.vlans.keys().copied().collect();
        for v in vlans {
            ask.0.choose_vlan(Some(v));
            let answer = ask.table(TABLE, &[]);
            let answer = answer.and_then(|t| Ok((t, ask.numbers(BRIDGE_PORT, &[])?)));
            ask.0.choose_vlan(None);
            match answer {
                Ok((rows, ports)) => {
                    let port_of = |n: u32| ports.get(&n).map_or_else(|| port_of(n), |i| *i as u32);
                    add(out, rows, Some(v), &port_of);
                }
                Err(e @ (Trouble::Stopped | Trouble::TooMuch)) => return Err(e),
                // This device does not have such tables; asking for the others would take long.
                Err(_) => break,
            }
        }
    }
    if out.learned.is_empty() {
        let rows = ask.table(TABLE, &[])?;
        add(out, rows, None, port_of);
        // The table has no VLANs, but a port that has only one says it.
        for l in &mut out.learned {
            let port = out.ports.iter().find(|p| p.index == l.port);
            l.vlan = port.filter(|p| p.tagged.is_empty()).and_then(|p| p.native);
        }
    }
    Ok(())
}

fn near(
    ask: &mut Asker,
    out: &mut Reading,
    port_of: &dyn Fn(u32) -> u32,
) -> Result<(), Trouble> {
    let names = ask.table(LLDP_FAR, &[9])?;
    let boxes = ask.table(LLDP_FAR, &[5])?;
    if boxes.is_empty() {
        return Ok(());
    }
    let kinds = ask.table(LLDP_FAR, &[4])?;
    let (far_kinds, far) = (ask.table(LLDP_FAR, &[6])?, ask.table(LLDP_FAR, &[7])?);
    let (far_texts, models) = (ask.table(LLDP_FAR, &[8])?, ask.table(LLDP_FAR, &[10])?);
    let ips = ask.table(LLDP_IP, &[])?;
    let (own_kinds, own) = (ask.numbers(LLDP_OWN, &[2])?, ask.table(LLDP_OWN, &[3])?);
    let own_texts = ask.texts(LLDP_OWN, &[4])?;
    let macs: HashMap<u32, Vec<u8>> = ask
        .table(IF, &[6])?
        .into_iter()
        .filter_map(|(at, v)| Some((single(&at)?, bytes(&v).to_vec())))
        .collect();
    // LLDP counts ports in its own way; only the name of a port is certain.
    let local = |n: u32| -> Option<u32> {
        let id = own.iter().find(|(at, _)| at == &[n]).map(|(_, v)| v);
        let name = id.map(text).unwrap_or_default();
        let by_name = |name: &str| {
            let same = |p: &&Port| !name.is_empty() && p.name.eq_ignore_ascii_case(name);
            out.ports.iter().find(same).map(|p| p.index)
        };
        let by_mac = || {
            let id = id.filter(|_| own_kinds.get(&n) == Some(&3)).map(bytes)?;
            let mut same = out.ports.iter().filter(|p| {
                macs.get(&p.index).is_some_and(|m| m.as_slice() == id)
            });
            // Many switches give all ports one address.
            same.next().filter(|_| same.next().is_none()).map(|p| p.index)
        };
        let by_number = || {
            let index = name.parse().ok().filter(|i| out.port(*i).is_some());
            index.or_else(|| Some(port_of(n)).filter(|i| out.port(*i).is_some()))
        };
        by_name(&name)
            .or_else(by_mac)
            .or_else(|| by_name(own_texts.get(&n).map_or("", String::as_str)))
            .or_else(by_number)
    };
    let mut found = Vec::new();
    for (at, id) in &boxes {
        let [_, port, _] = at.as_slice() else { continue };
        let Some(port) = local(*port) else { continue };
        let of = |cells: &Cells| cells.iter().find(|(i, _)| i == at).map(|(_, v)| v.clone());
        let kind = |cells: &Cells| of(cells).as_ref().and_then(number);
        let far_text = of(&far_texts).as_ref().map(text).unwrap_or_default();
        let far_id = of(&far);
        let far_port = match (kind(&far_kinds), &far_id) {
            // Its MAC address is no name.
            (Some(3), _) | (_, None) => far_text,
            (_, Some(id)) => text(id),
        };
        let ip = ips.iter().find_map(|(i, _)| match i.as_slice() {
            // An IPv4 address of four bytes.
            [a, b, c, 1, 4, ip @ ..] if [*a, *b, *c] == at[..] => ip_at(ip),
            _ => None,
        });
        found.push(Neighbour {
            port,
            name: of(&names).as_ref().map(text).unwrap_or_default(),
            mac: mac(bytes(id)).filter(|_| kind(&kinds) == Some(4)),
            ip,
            far_port,
            model: of(&models).as_ref().map(text).unwrap_or_default(),
        });
    }
    out.near = found;
    Ok(())
}

fn cdp(ask: &mut Asker, out: &mut Reading) -> Result<(), Trouble> {
    let (names, ips) = (ask.table(CDP, &[6])?, ask.table(CDP, &[4])?);
    let (far, models) = (ask.table(CDP, &[7])?, ask.table(CDP, &[8])?);
    for (at, name) in names {
        let Some(port) = at.first().copied().filter(|i| out.port(*i).is_some()) else { continue };
        let name = text(&name);
        // Behind the name some put the serial number in brackets.
        let name = name.split('(').next().unwrap_or_default().trim().to_string();
        let is_known = |n: &Neighbour| n.port == port;
        if out.near.iter().any(is_known) {
            continue;
        }
        let of = |cells: &Cells| cells.iter().find(|(i, _)| *i == at).map(|(_, v)| v.clone());
        let ip = of(&ips).and_then(|v| <[u8; 4]>::try_from(bytes(&v)).ok()).map(Ipv4Addr::from);
        out.near.push(Neighbour {
            port,
            name,
            mac: None,
            ip,
            far_port: of(&far).as_ref().map(text).unwrap_or_default(),
            model: of(&models).as_ref().map(text).unwrap_or_default(),
        });
    }
    Ok(())
}

fn power(ask: &mut Asker, out: &mut Reading, is_cisco: bool) -> Result<(), Trouble> {
    let (most, used) = (ask.table(POWER, &[2])?, ask.table(POWER, &[4])?);
    let sum = |cells: &Cells| {
        let all = cells.iter().filter_map(|(_, v)| number(v));
        u32::try_from(all.fold(0, i64::saturating_add)).unwrap_or(0)
    };
    if sum(&most) > 0 {
        out.about.power = Some((sum(&used), sum(&most)));
    }
    let feeds = ask.table(FEEDS, &[])?;
    let each = if is_cisco && !feeds.is_empty() { ask.table(CISCO_POWER, &[])? } else { vec![] };
    for (at, state) in &feeds {
        let [group, n] = at.as_slice() else { continue };
        // The number is that of the port, or its place in the box.
        let end = [format!("{group}/0/{n}"), format!("0/{n}")];
        let place = |p: &Port| end.iter().any(|e| p.name.ends_with(e.as_str()));
        let by_name = out.ports.iter().position(place);
        let by_index = out.ports.iter().position(|p| p.index == *n);
        let Some(i) = by_index.or(by_name) else { continue };
        let port = &mut out.ports[i];
        port.feeds = Some(number(state) == Some(3));
        let power = each.iter().find(|(i, _)| i == at).and_then(|(_, v)| number(v));
        port.power = power.and_then(|n| u32::try_from(n).ok());
    }
    Ok(())
}

fn addresses(ask: &mut Asker, out: &mut Reading) -> Result<(), Trouble> {
    for (at, mask) in ask.table(IP_MASK, &[])? {
        let mask = <[u8; 4]>::try_from(bytes(&mask)).ok().map(u32::from_be_bytes);
        if let (Some(ip), Some(mask)) = (ip_at(&at).filter(|ip| !ip.is_loopback()), mask) {
            out.addresses.push((ip, mask.leading_ones() as u8));
        }
    }
    for (at, value) in ask.table(ARP, &[])? {
        let ip = at.get(1..).and_then(ip_at);
        out.arp.extend(ip.zip(mac(bytes(&value))));
    }
    out.arp.sort_unstable();
    out.arp.dedup();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snmp::Answers;

    fn word(text: &str) -> Value {
        Value::Bytes(text.as_bytes().to_vec())
    }

    fn put(a: &mut Answers, table: &[u32], more: &[u32], value: Value) {
        a.put(table, more, value);
    }

    fn system(a: &mut Answers, description: &str, maker: u32, name: &str) {
        let values = [
            word(description),
            Value::Oid(Oid::new(&[1, 3, 6, 1, 4, 1, maker, 1, 1])),
            Value::Number(8_640_000),
            word(""),
            word(name),
            word("Tủ mạng tầng 1"),
        ];
        for (oid, value) in SYSTEM.iter().zip(values) {
            put(a, oid, &[], value);
        }
    }

    fn port(a: &mut Answers, index: u32, name: &str, up: bool) {
        put(a, IF, &[3, index], Value::Number(6));
        put(a, IF, &[7, index], Value::Number(1));
        put(a, IF, &[8, index], Value::Number(if up { 1 } else { 2 }));
        put(a, IF, &[6, index], Value::Bytes(vec![0, 0x1B, 0x54, 0x10, 0x20, 0x30]));
        put(a, IF_X, &[1, index], word(name));
        put(a, IF_X, &[15, index], Value::Number(1_000));
    }

    const PC: [u32; 6] = [0x3C, 0x52, 0x82, 0, 0, 1];

    /// Four ports with their own numbers in the bridge, one of them a group of two.
    fn standard() -> Answers {
        let mut a = Answers::default();
        system(&mut a, "CBS350-24P 24-Port Switch", 9, "SW-TANG-1");
        for (i, name) in [(49, "gi1"), (50, "gi2"), (51, "gi3"), (52, "gi4")] {
            port(&mut a, i, name, i != 52);
            put(&mut a, BRIDGE_PORT, &[i - 48], Value::Number(i.into()));
        }
        put(&mut a, IF, &[3, 1000], Value::Number(161));
        put(&mut a, BRIDGE_PORT, &[9], Value::Number(1000));
        for i in [50, 51] {
            put(&mut a, GROUP, &[i], Value::Number(1000));
        }
        put(&mut a, IF, &[14, 49], Value::Number(5));
        put(&mut a, IF, &[20, 49], Value::Number(2));
        let set = |ports: &[u32]| {
            let mut bytes = vec![0u8; 2];
            ports.iter().for_each(|p| bytes[(*p as usize - 1) / 8] |= 0x80 >> ((p - 1) % 8));
            Value::Bytes(bytes)
        };
        for (vlan, name, all, plain) in
            [(1, "default", &[1, 4, 9][..], &[1, 4, 9][..]), (20, "Kho", &[9], &[])]
        {
            put(&mut a, VLAN_SET, &[1, vlan], word(name));
            put(&mut a, VLAN_NOW, &[3, 0, vlan], Value::Number(vlan.into()));
            put(&mut a, VLAN_NOW, &[4, 0, vlan], set(all));
            put(&mut a, VLAN_NOW, &[5, 0, vlan], set(plain));
        }
        for n in [1, 4, 9] {
            put(&mut a, PVID, &[n], Value::Number(1));
        }
        let at = |vlan: u32, mac: [u32; 6]| [&[vlan][..], &mac].concat();
        put(&mut a, VLAN_TABLE, &at(1, PC), Value::Number(1));
        put(&mut a, VLAN_TABLE, &at(20, [2, 0, 0, 0, 0, 9]), Value::Number(9));
        put(&mut a, VLAN_TABLE, &at(1, [0, 0x1B, 0x54, 0x10, 0x20, 0x30]), Value::Number(0));
        // LLDP has yet other numbers, and tells the name.
        put(&mut a, LLDP_OWN, &[2, 7], Value::Number(5));
        put(&mut a, LLDP_OWN, &[3, 7], word("gi2"));
        let far = [0, 7, 1];
        let row = |c: u32| [&[c][..], &far].concat();
        put(&mut a, LLDP_FAR, &row(4), Value::Number(4));
        put(&mut a, LLDP_FAR, &row(5), Value::Bytes(vec![0x14, 0xCC, 0x20, 1, 2, 3]));
        put(&mut a, LLDP_FAR, &row(6), Value::Number(5));
        put(&mut a, LLDP_FAR, &row(7), word("24"));
        put(&mut a, LLDP_FAR, &row(9), word("SW-TANG-2"));
        put(&mut a, LLDP_IP, &[0, 7, 1, 1, 4, 192, 168, 1, 3], Value::Number(2));
        put(&mut a, ENTITY, &[5, 67], Value::Number(3));
        put(&mut a, ENTITY, &[10, 67], word("3.4.0.17"));
        put(&mut a, ENTITY, &[11, 67], word("DEMO2350A001"));
        put(&mut a, ENTITY, &[13, 67], word("CBS350-24P"));
        put(&mut a, POWER, &[2, 1], Value::Number(195));
        put(&mut a, POWER, &[4, 1], Value::Number(36));
        put(&mut a, FEEDS, &[1, 49], Value::Number(3));
        put(&mut a, IP_MASK, &[192, 168, 1, 2], Value::Bytes(vec![255, 255, 255, 0]));
        let arp = [49, 192, 168, 1, 21];
        put(&mut a, ARP, &arp, Value::Bytes(vec![0x3C, 0x52, 0x82, 0, 0, 1]));
        a
    }

    #[test]
    fn a_switch_that_follows_the_standards() {
        let r = read(&mut standard()).unwrap();
        let about = &r.about;
        assert_eq!((about.maker.as_str(), about.model.as_str()), ("Cisco", "CBS350-24P"));
        assert_eq!((about.serial.as_str(), about.firmware.as_str()), ("DEMO2350A001", "3.4.0.17"));
        assert_eq!((about.uptime, about.power), (86_400, Some((36, 195))));
        assert_eq!(r.ports.len(), 4, "a group is no socket");
        let p = |i| r.port(i).unwrap();
        assert_eq!((p(49).native, p(49).tagged.as_slice(), p(49).errors), (Some(1), &[][..], 7));
        assert_eq!((p(49).feeds, p(50).feeds), (Some(true), None));
        // Both ports of the group carry its VLANs, and the first one stands for it.
        for i in [50, 51] {
            assert_eq!((p(i).native, p(i).tagged.as_slice()), (Some(1), &[20][..]));
            assert_eq!(p(i).group, Some(50));
        }
        assert_eq!((p(52).up, p(52).speed, p(52).fastest), (false, 0, Some(1_000)));
        let pc = Mac([0x3C, 0x52, 0x82, 0, 0, 1]);
        assert_eq!(r.learned, [
            Learned { mac: Mac([2, 0, 0, 0, 0, 9]), port: 50, vlan: Some(20) },
            Learned { mac: pc, port: 49, vlan: Some(1) },
        ]);
        let n = &r.near[0];
        assert_eq!((n.port, n.name.as_str(), n.far_port.as_str()), (50, "SW-TANG-2", "24"));
        assert_eq!(n.ip, Some([192, 168, 1, 3].into()));
        assert_eq!(r.vlans.get(&20).map(String::as_str), Some("Kho"));
        assert_eq!(r.addresses, [([192, 168, 1, 2].into(), 24)]);
        assert_eq!(r.arp, [([192, 168, 1, 21].into(), pc)]);
        assert_eq!(r.own, [Mac([0, 0x1B, 0x54, 0x10, 0x20, 0x30])]);
    }

    #[test]
    fn a_cisco_with_a_table_for_every_vlan() {
        let mut a = Answers::default();
        system(&mut a, "Cisco IOS Software, Version 15.0(2)SE, RELEASE", 9, "SW-CU");
        port(&mut a, 10_101, "Gi1/0/1", true);
        port(&mut a, 10_102, "Gi1/0/2", true);
        for (vlan, state) in [(1, 1), (20, 1), (30, 2), (1002, 1)] {
            put(&mut a, VTP_STATE, &[1, vlan], Value::Number(state));
            put(&mut a, VTP_NAME, &[1, vlan], word("V"));
        }
        put(&mut a, MEMBER, &[10_101], Value::Number(20));
        put(&mut a, TRUNK, &[14, 10_101], Value::Number(2));
        put(&mut a, TRUNK, &[14, 10_102], Value::Number(1));
        put(&mut a, TRUNK, &[5, 10_102], Value::Number(1));
        put(&mut a, TRUNK, &[4, 10_102], Value::Bytes(vec![0xFF; 128]));
        put(&mut a, FEEDS, &[1, 1], Value::Number(3));
        put(&mut a, CISCO_POWER, &[1, 1], Value::Number(4_100));
        put(&mut a, CDP, &[6, 10_102, 1], word("SW-2.example(FOC1)"));
        put(&mut a, CDP, &[7, 10_102, 1], word("Gi0/1"));
        put(&mut a, CDP, &[4, 10_102, 1], Value::Bytes(vec![10, 0, 0, 3]));
        let mut of_20 = Answers::default();
        put(&mut of_20, TABLE, &PC, Value::Number(1));
        put(&mut of_20, BRIDGE_PORT, &[1], Value::Number(10_101));
        a.of_vlan.insert(20, of_20.all);
        a.of_vlan.insert(1, BTreeMap::new());

        let r = read(&mut a).unwrap();
        assert_eq!(a.vlan, None, "the choice is taken back");
        assert_eq!(r.about.firmware, "15.0(2)SE");
        assert_eq!(r.vlans.keys().copied().collect::<Vec<_>>(), [1, 20]);
        assert_eq!((r.ports[0].native, r.ports[0].power), (Some(20), Some(4_100)));
        assert_eq!((r.ports[1].native, r.ports[1].tagged.as_slice()), (Some(1), &[20][..]));
        assert_eq!(r.learned.len(), 1);
        assert_eq!((r.learned[0].port, r.learned[0].vlan), (10_101, Some(20)));
        let n = &r.near[0];
        assert_eq!((n.name.as_str(), n.far_port.as_str()), ("SW-2.example", "Gi0/1"));
    }

    #[test]
    fn a_device_that_says_little() {
        let mut a = Answers::default();
        system(&mut a, "small switch", 99_999, "");
        put(&mut a, IF, &[3, 1], Value::Number(6));
        put(&mut a, IF, &[2, 1], word("Port 1"));
        put(&mut a, TABLE, &PC, Value::Number(1));
        // Nonsense where numbers and addresses should be.
        put(&mut a, TABLE, &[1, 2, 3], Value::Number(1));
        put(&mut a, TABLE, &[300, 0, 0, 0, 0, 1], word("x"));
        put(&mut a, PVID, &[1], Value::Number(70_000));
        let r = read(&mut a).unwrap();
        assert_eq!((r.about.maker.as_str(), r.ports[0].name.as_str()), ("", "Port 1"));
        assert_eq!((r.learned.len(), r.learned[0].port), (1, 1));
        assert!(!r.knows_vlans() && r.vlans.is_empty());
        assert_eq!(read(&mut Answers::default()).unwrap(), Reading::default());
    }

    #[test]
    fn words_that_tell_versions_and_speeds() {
        assert_eq!(version_in("RouterOS version: 7.1.5 (stable)"), "7.1.5");
        assert_eq!(version_in("a version of it"), "");
        assert_eq!(version_in("nothing"), "");
        assert_eq!(speed_of_name("GigabitEthernet1/0/1"), Some(1_000));
        assert_eq!(speed_of_name("Te1/1"), Some(10_000));
        assert_eq!(speed_of_name("Port 1"), None);
        assert_eq!(speed_of_bits(&[0b0100_1100, 0]), Some(100));
        assert_eq!(speed_of_bits(&[0b0100_1100, 0b0000_0001]), Some(1_000));
        assert_eq!(speed_of_bits(&[]), None);
    }
}
