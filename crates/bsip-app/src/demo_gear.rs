//! The made-up switches of the demonstration: what they tell now, and what they told yesterday.

use crate::i18n::now;
use crate::reading;
use crate::service::secret::{seal, Purpose};
use bsip_core::device::{Details, State};
use bsip_core::identify::{observed, Clue, Field, Kind};
use bsip_core::infra::{About, Learned, Neighbour, Port, Reading};
use bsip_core::mac::Mac;
use bsip_core::probe::Names;
use bsip_core::scan::Host;
use bsip_core::store::{Access, Status, Store, StoreError};
use bsip_core::target::{parse_targets, COMMON_PORTS};
use std::net::Ipv4Addr;
use std::path::Path;

/// Devices in the other VLANs: address, name, type, and the port of the switch.
type Far = ([u8; 2], &'static str, Kind, u32);

const STORE: [Far; 5] = [
    ([20, 11], "PC-KHO-01", Kind::Computer, 1),
    ([20, 13], "PC-KHO-03", Kind::Computer, 2),
    ([20, 21], "MAY-QUET-01", Kind::Computer, 3),
    ([20, 22], "MAY-QUET-02", Kind::Computer, 5),
    ([20, 30], "IN-TEM-KHO", Kind::Printer, 6),
];
const CAMERAS: [Far; 7] = [
    ([30, 11], "CAM-SANH", Kind::Camera, 8),
    ([30, 12], "CAM-HANH-LANG-1", Kind::Camera, 9),
    ([30, 13], "CAM-HANH-LANG-2", Kind::Camera, 10),
    ([30, 14], "CAM-THANG-MAY", Kind::Camera, 11),
    ([30, 15], "CAM-BAI-XE", Kind::Camera, 13),
    ([30, 16], "CAM-KY-THUAT", Kind::Camera, 14),
    ([30, 20], "DAU-GHI", Kind::Camera, 15),
];
/// Behind the access points.
const GUESTS: [Far; 6] = [
    ([40, 21], "", Kind::Phone, 3),
    ([40, 22], "", Kind::Phone, 3),
    ([40, 23], "", Kind::Phone, 3),
    ([40, 24], "", Kind::Phone, 12),
    ([40, 25], "", Kind::Phone, 12),
    ([40, 26], "", Kind::Phone, 12),
];

fn far_ip([a, b]: [u8; 2]) -> Ipv4Addr {
    Ipv4Addr::new(192, 168, a, b)
}

fn far_mac([a, b]: [u8; 2]) -> Mac {
    match a {
        30 => Mac([0x44, 0x19, 0xB6, 0x0A, a, b]),
        40 => Mac([0x3C, 0x22, 0xFB, 0x10, a, b]),
        _ => Mac([0x3C, 0x52, 0x82, 0x31, a, b]),
    }
}

/// The MAC address of a device in the first VLAN.
fn mac(n: u8) -> Mac {
    super::demo::mac_at(n).unwrap_or(Mac([0x3C, 0x52, 0x82, 0x20, 0, n]))
}

fn blank(count: u32, name: impl Fn(u32) -> String, fastest: u32) -> Vec<Port> {
    let port = |index| Port {
        index,
        name: name(index),
        enabled: true,
        fastest: Some(fastest),
        native: Some(1),
        ..Port::default()
    };
    (1..=count).map(port).collect()
}

/// A switch while it is being made up.
struct Maker(Reading);

impl Maker {
    fn port(&mut self, port: u32) -> &mut Port {
        &mut self.0.ports[port as usize - 1]
    }
    fn up(&mut self, port: u32, speed: u32) -> &mut Port {
        let p = self.port(port);
        (p.up, p.speed) = (true, speed);
        p
    }
    /// A device at a port. Its VLAN is that of the port when it is alone there.
    fn sees(&mut self, port: u32, mac: Mac, vlan: u16) {
        self.0.learned.push(Learned { mac, port, vlan: Some(vlan) });
    }
    fn sees_all(&mut self, port: u32, all: &[(Mac, u16)]) {
        all.iter().for_each(|(mac, vlan)| self.sees(port, *mac, *vlan));
    }
    fn near(&mut self, port: u32, n: u8, name: &str, far_port: &str) {
        self.0.near.push(Neighbour {
            port,
            name: name.into(),
            mac: Some(mac(n)),
            ip: Some([192, 168, 1, n].into()),
            far_port: far_port.into(),
            model: String::new(),
        });
    }
}

/// Everybody at a switch, with the VLAN: what the other switches see at the cable to it.
type Crew = Vec<(u32, Mac, u16)>;

fn crew(far: &[Far], vlan: u16) -> Crew {
    far.iter().map(|(ip, _, _, port)| (*port, far_mac(*ip), vlan)).collect()
}

fn ordinary() -> Vec<u8> {
    (5..250).filter(|n| super::demo::is_filler(*n)).collect()
}

/// Who is where: at the first switch, the second, the store room.
fn crews(yesterday: bool) -> [Crew; 3] {
    let mut one: Crew = vec![(3, mac(62), 1)];
    let printer = if yesterday { 7 } else { 17 };
    let known = [(2, 10), (4, 15), (1, 21), (5, 22), (6, 120), (16, 34), (printer, 50)];
    one.extend(known.map(|(port, n)| (port, mac(n), 1)));
    one.extend(crew(&CAMERAS, 30));
    one.extend(crew(&GUESTS[..3], 40));
    let mut two: Crew = vec![(12, mac(63), 1), (20, mac(88), 1)];
    two.extend(crew(&GUESTS[3..], 40));
    let mut rest = ordinary().into_iter();
    one.extend(rest.by_ref().take(3).zip([12, 18, 19]).map(|(n, port)| (port, mac(n), 1)));
    let direct = (1..=19).filter(|p| ![7, 12].contains(p));
    two.extend(direct.zip(rest.by_ref()).map(|(port, n)| (port, mac(n), 1)));
    // Yesterday the unknown switch was not there yet.
    let hidden: Vec<u8> = rest.by_ref().take(6).collect();
    two.extend(hidden.iter().take(if yesterday { 1 } else { 6 }).map(|n| (7, mac(*n), 1)));
    for (i, n) in rest.enumerate() {
        let (crew, port) = if i % 2 == 0 { (&mut one, 3) } else { (&mut two, 12) };
        crew.push((port, mac(n), 1));
    }
    let mut three = crew(&STORE, 20);
    three.push((4, mac(142), 1));
    [one, two, three]
}

fn others(crews: &[&Crew], switches: &[u8]) -> Vec<(Mac, u16)> {
    let devices = crews.iter().flat_map(|c| c.iter().map(|(_, mac, vlan)| (*mac, *vlan)));
    devices.chain(switches.iter().map(|n| (mac(*n), 1))).collect()
}

/// What a device tells. None for one that does not answer.
pub fn reading(n: u8, yesterday: bool) -> Option<Reading> {
    let [one, two, three] = crews(yesterday);
    let day = 86_400;
    let about = |name: &str, maker: &str, model: &str, firmware: &str, serial: &str| About {
        name: name.into(),
        maker: maker.into(),
        model: model.into(),
        firmware: firmware.into(),
        serial: serial.into(),
        uptime: 41 * day + 5 * 3_600,
        ..About::default()
    };
    let names = |r: &mut Reading, all: &[(u16, &str)]| {
        r.vlans = all.iter().map(|(n, name)| (*n, name.to_string())).collect();
    };
    let mut m = Maker(Reading { own: vec![mac(n)], ..Reading::default() });
    match n {
        1 => {
            m.0.about = about("GW-VIGOR", "DrayTek", "Vigor2927", "4.4.5.1", "DEMO2927A001");
            m.0.about.place = "Tủ mạng tầng 1".into();
            let name = |i| if i < 6 { format!("LAN{i}") } else { format!("WAN{}", i - 5) };
            m.0.ports = blank(7, name, 1_000);
            m.up(1, 1_000).tagged = vec![20, 30, 40];
            m.up(6, 1_000).native = None;
            m.port(7).native = None;
            m.0.addresses = [1, 20, 30, 40].map(|v| ([192, 168, v, 1].into(), 24)).to_vec();
            let far = STORE.iter().chain(&CAMERAS).chain(&GUESTS);
            m.0.arp = far.map(|(ip, ..)| (far_ip(*ip), far_mac(*ip))).collect();
            names(&mut m.0, &[(1, "LAN"), (20, "Kho"), (30, "Camera"), (40, "Khach")]);
        }
        2 => {
            let firmware = "3.4.0.17";
            m.0.about = about("SW-TANG-1", "Cisco", "CBS350-24P", firmware, "DEMO2350A001");
            m.0.about.place = "Tủ mạng tầng 1".into();
            m.0.about.power = Some((36, 195));
            m.0.ports = blank(28, |i| format!("gi{i}"), 1_000);
            for (port, mac, vlan) in &one {
                m.sees(*port, *mac, *vlan);
                let p = m.up(*port, 1_000);
                if *port != 3 {
                    p.native = Some(*vlan);
                }
            }
            for (port, watts) in [(3, 9), (8, 4), (9, 4), (10, 4), (11, 4), (13, 5), (14, 6)] {
                let p = m.port(port);
                (p.feeds, p.power) = (Some(true), Some(watts * 1_000));
            }
            m.port(3).tagged = vec![40];
            m.port(5).speed = 100;
            m.port(12).errors = if yesterday { 40 } else { 1_324 };
            m.port(20).enabled = false;
            let texts = [(2, "May chu"), (3, "AP tang 1"), (4, "NAS"), (16, "Camera cong"),
                (22, "Den kho"), (23, "Den tang 2"), (24, "Router")];
            texts.iter().for_each(|(port, text)| m.port(*port).text = text.to_string());
            for port in [22, 23, 24] {
                m.up(port, 1_000).tagged = vec![20, 30, 40];
            }
            m.sees_all(24, &[(mac(1), 1)]);
            m.sees_all(23, &others(&[&two], &[3]));
            m.sees_all(22, &others(&[&three], &[4]));
            m.near(24, 1, "GW-VIGOR", "LAN1");
            m.near(23, 3, "SW-TANG-2", "gigabitEthernet 1/0/24");
            m.near(22, 4, "SW-KHO", "gi9");
            m.near(3, 62, "AP-TANG-1", "eth0");
            names(&mut m.0, &[(1, "default"), (20, "Kho"), (30, "Camera"), (40, "Khach")]);
        }
        3 => {
            m.0.about = about("SW-TANG-2", "TP-Link", "TL-SG3428", "2.0.12", "DEMO2241B002");
            m.0.about.place = "Tủ mạng tầng 2".into();
            m.0.ports = blank(28, |i| format!("gigabitEthernet 1/0/{i}"), 1_000);
            for (port, mac, vlan) in &two {
                m.sees(*port, *mac, *vlan);
                m.up(*port, 1_000);
            }
            m.port(12).tagged = vec![40];
            m.up(24, 1_000).tagged = if yesterday { vec![20, 30, 40] } else { vec![30, 40] };
            m.sees_all(24, &others(&[&one, &three], &[1, 2, 4]));
            m.near(24, 2, "SW-TANG-1", "gi23");
            m.near(12, 63, "AP-TANG-2", "eth0");
            names(&mut m.0, &[(1, "System-VLAN"), (20, "Kho"), (30, "Camera"), (40, "Khach")]);
        }
        4 => {
            let firmware = if yesterday { "3.3.0.16" } else { "3.4.0.17" };
            m.0.about = about("SW-KHO", "Cisco", "CBS250-8T", firmware, "DEMO2350C003");
            m.0.about.place = "Kho, cạnh cửa cuốn".into();
            m.0.ports = blank(10, |i| format!("gi{i}"), 1_000);
            for (port, mac, vlan) in &three {
                m.sees(*port, *mac, *vlan);
                m.up(*port, 1_000).native = Some(*vlan);
            }
            m.port(7).native = Some(99);
            m.up(9, 1_000).tagged = vec![20, 30, 40];
            m.sees_all(9, &others(&[&one, &two], &[1, 2, 3]));
            m.near(9, 2, "SW-TANG-1", "gi22");
            let all = [(1, "default"), (20, "Kho"), (30, "Camera"), (40, "Khach"), (99, "Cu")];
            names(&mut m.0, &all);
        }
        _ => return None,
    }
    Some(m.0)
}

/// Saves the devices of the other VLANs, how the switches are read, and two readings.
pub fn fill(path: &Path) -> bsip_core::store::Result<()> {
    let mut store = Store::open(path)?;
    let sites = store.sites()?;
    let site = sites.iter().find(|s| s.name == "Văn phòng chính").map_or(0, |s| s.id);
    let (day, minute) = (86_400, 60);
    let far = || STORE.iter().chain(&CAMERAS).chain(&GUESTS);
    let targets = parse_targets("192.168.20.0/24, 192.168.30.0/24, 192.168.40.0/24", "");
    let id = store.begin_scan(site, &targets.expect("valid"), &COMMON_PORTS, now() - 9 * day)?;
    let host = |(ip, name, ..): &Far| Host {
        ip: far_ip(*ip),
        mac: None,
        arp: false,
        ping: Some(bsip_core::probe::PingReply { rtt_ms: 2, ttl: 63 }),
        tcp: None,
        open_ports: vec![],
        names: Names { dns: Some(name.to_string()).filter(|n| !n.is_empty()), ..Names::default() },
    };
    store.save_hosts(id, &far().map(host).collect::<Vec<_>>())?;
    store.finish_scan(id, Status::Complete, now() - 9 * day)?;
    let clues = store.scan_hosts(id)?.into_iter().filter_map(|(host, device)| {
        let mut clues = observed(&host, false);
        if host.ip.octets()[2] == 30 {
            clues.extend(Clue::new(Field::WsdType, "dn:NetworkVideoTransmitter"));
        }
        Some((device?, clues))
    });
    store.save_clues(&clues.collect::<Vec<_>>(), now() - 9 * day)?;
    let devices = store.devices(site)?;
    let device = |ip: Ipv4Addr| devices.iter().find(|d| d.ip == ip).map_or(0, |d| d.id);
    let new: Vec<i64> = far().map(|(ip, ..)| device(far_ip(*ip))).collect();
    store.set_state(&new, State::Approved, now() - 9 * day)?;
    for (ip, _, kind, _) in far() {
        let details = Details { kind: Some(*kind), ..Details::default() };
        store.save_details(device(far_ip(*ip)), &details)?;
    }
    for f in store.open_findings(site)? {
        if new.contains(&f.finding.device) {
            store.handle_finding(f.id, "", now() - 9 * day)?;
        }
    }

    let near = |n: u8| device([192, 168, 1, n].into());
    let sealed = |text| seal(Purpose::Snmp, text).ok_or(StoreError::from(
        std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    ));
    let switches = Access {
        name: "Switch và router".into(),
        version: 3,
        user: "giamsat".into(),
        hash: "sha256".into(),
        secret: sealed("mau-xac-thuc")?,
        privacy_secret: sealed("mau-ma-hoa")?,
        ..Access::default()
    };
    store.save_access(site, &switches, &[1, 2, 3, 4].map(near))?;
    let points = Access {
        name: "Bộ phát Wi-Fi".into(),
        version: 2,
        secret: sealed("mau-chi-doc")?,
        ..Access::default()
    };
    store.save_access(site, &points, &[near(62)])?;
    let silent = || Err(reading::Fault::Snmp(bsip_core::snmp::Trouble::Silent));
    for (time, yesterday) in [(23 * 60 * minute, true), (8 * minute, false)] {
        let mut answers: Vec<_> = [1, 2, 3, 4]
            .into_iter()
            .filter_map(|n| Some((near(n), Ok(reading(n, yesterday)?))))
            .collect();
        answers.push((near(62), silent()));
        reading::keep(&mut store, site, &answers, now() - time)?;
    }
    Ok(())
}
