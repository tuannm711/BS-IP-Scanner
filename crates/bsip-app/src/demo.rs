//! A made-up network for trying the app and for pictures. Only in debug builds, and only when
//! `BSIP_DEMO` is set. Names and addresses are invented; nothing is sent anywhere.

use crate::i18n::now;
use crate::network::Network;
use crate::screens::tools::Target;
use bsip_core::device::{Details, State};
use bsip_core::identify::{observed, Clue, Field, Question};
use bsip_core::mac::Mac;
use bsip_core::net::Adapter;
use bsip_core::probe::{Echo, Names, PingReply, Prober};
use bsip_core::scan::Host;
use bsip_core::site::{Range, Site, Vlan};
use bsip_core::store::{Status, Store, StoreError};
use bsip_core::target::{parse_targets, COMMON_PORTS};
use std::io;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::{Duration, Instant};

const GATEWAY: &str = "00:1D:AA:4F:12:08";

/// Last part of the address, MAC, name, open ports.
type Entry = (u8, &'static str, &'static str, &'static [u16]);

const KNOWN: [Entry; 13] = [
    (1, GATEWAY, "GW-VIGOR", &[22, 53, 80, 443]),
    (2, "00:1B:54:10:20:30", "SW-TANG-1", &[22, 80, 443]),
    (10, "00:15:5D:01:0A:10", "SRV-FILE01", &[135, 139, 445, 3389]),
    (15, "00:11:32:5A:77:01", "NAS-BACKUP", &[22, 80, 139, 443, 445]),
    (21, "3C:52:82:11:22:01", "PC-KETOAN-01", &[135, 139, 445]),
    (22, "3C:52:82:11:22:02", "PC-KETOAN-02", &[135, 139, 445]),
    (24, "3C:52:82:11:22:09", "LAPTOP-GIAMDOC", &[445]),
    (34, "44:19:B6:0A:7C:31", "CAM-CONG", &[80, 443, 554, 8000]),
    (50, "3C:D9:2B:44:55:66", "IN-KETOAN", &[80, 443, 631, 9100]),
    (63, "78:8A:20:0B:0C:0D", "AP-TANG-2", &[22]),
    (109, "24:0A:C4:99:88:77", "ESP-CU-BAO-VE", &[80]),
    (120, "8C:79:F5:01:02:03", "TV-PHONG-HOP", &[8080, 8443]),
    (142, "3C:52:82:11:22:30", "PC-KHO-02", &[135, 139, 445]),
];
/// Another address than today, a port that is closed now, and ports that are open now.
fn earlier(mut host: Host) -> Host {
    let ports = &mut host.open_ports;
    match host.ip.octets()[3] {
        22 => host.ip = ip(47),
        10 => ports.retain(|p| *p != 3389),
        50 => ports.retain(|p| *p != 631),
        15 => ports.insert(0, 21),
        _ => {}
    }
    host
}

const NEW: [Entry; 3] = [
    (77, "D6:3A:91:0C:5E:22", "", &[]),
    (88, "5C:A6:E6:21:9B:40", "TL-WA1201", &[22, 80, 443]),
    (96, "24:0A:C4:3F:91:A2", "ESP_3F91A2", &[80]),
];
/// Offline today.
const OFF: [u8; 2] = [24, 109];

fn ip(n: u8) -> Ipv4Addr {
    Ipv4Addr::new(192, 168, 1, n)
}

/// Ordinary computers that fill the map.
fn filler(n: u8) -> bool {
    !KNOWN.iter().chain(&NEW).any(|e| e.0 == n) && n > 2 && n < 250 && (n % 5 < 2 && n % 7 != 3)
}

fn host_at(n: u8) -> Option<Host> {
    let entry = KNOWN.iter().chain(&NEW).find(|e| e.0 == n);
    let (mac, name, ports) = match entry {
        Some((_, mac, name, ports)) => (mac.parse().ok()?, name.to_string(), ports.to_vec()),
        None if filler(n) => {
            (Mac([0x3C, 0x52, 0x82, 0x20, 0, n]), format!("PC-{n:03}"), vec![135, 445])
        }
        None => return None,
    };
    let names = Names { dns: Some(name).filter(|n| !n.is_empty()), ..Names::default() };
    let ping = Some(PingReply { rtt_ms: u32::from(n % 4) + 1, ttl: 64 });
    Some(Host { ip: ip(n), mac: Some(mac), arp: true, ping, tcp: None, open_ports: ports, names })
}

/// What a device says when it is asked.
fn told(n: u8) -> Vec<Clue> {
    use Field::*;
    let clues: &[(Field, &str)] = match n {
        1 => &[(WebTitle, "Vigor2927"), (Ssh, "SSH-2.0-DraySSH_2.0")],
        2 => &[(WebTitle, "CBS350-24P")],
        10 => &[(SmbVersion, "10.0.20348"), (SmbName, "SRV-FILE01")],
        15 => &[
            (UpnpMaker, "Synology"),
            (UpnpModel, "DS923+"),
            (UpnpSerial, "2350SBR000001"),
            (MdnsService, "_smb._tcp"),
        ],
        22 => &[(SmbVersion, "10.0.19041")],
        24 => &[(SmbVersion, "10.0.22621")],
        34 => &[
            (OnvifName, "HIKVISION DS-2CD2143G2-I"),
            (OnvifHardware, "DS-2CD2143G2-I"),
            (WsdType, "dn:NetworkVideoTransmitter"),
        ],
        50 => &[(IppModel, "HP LaserJet M404dn"), (WebTitle, "HP LaserJet M404dn")],
        63 => &[(UpnpMaker, "Ubiquiti"), (UpnpModel, "U6-Lite")],
        88 => &[(WebTitle, "TL-WA1201")],
        77 | 96 | 109 => &[],
        120 => &[
            (UpnpMaker, "Samsung Electronics"),
            (UpnpModel, "QA55Q60"),
            (UpnpType, "urn:samsung.com:device:RemoteControlReceiver:1"),
        ],
        _ => &[(SmbVersion, "10.0.22621")],
    };
    clues.iter().filter_map(|(field, text)| Clue::new(*field, text)).collect()
}

fn is_online(n: u8) -> bool {
    !OFF.contains(&n) && host_at(n).is_some()
}

pub struct Demo {
    /// The computer is at another place than the site that is open.
    pub elsewhere: bool,
    /// Answers at once, for tests.
    pub quick: bool,
}

impl Demo {
    fn wait(&self, ms: u64) {
        if !self.quick {
            std::thread::sleep(Duration::from_millis(ms));
        }
    }
}

impl Network for Demo {
    fn adapters(&self) -> io::Result<Vec<Adapter>> {
        Ok(vec![Adapter {
            name: "Ethernet".into(),
            ip: ip(37),
            prefix: 24,
            mac: Some(Mac([0x3C, 0x52, 0x82, 0x20, 0, 37])),
            gateway: Some(ip(1)),
            dns: vec![ip(1)],
        }])
    }

    fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
        Ok(Box::new(Demo { elsewhere: self.elsewhere, quick: self.quick }))
    }
}

impl Prober for Demo {
    fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        ip.octets()[..3] == [192, 168, 1]
    }

    fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
        let n = ip.octets()[3];
        if n == 1 && self.elsewhere {
            return "D4:CA:6D:80:3E:55".parse().ok();
        }
        self.wait(u64::from(n) * 9 + 50);
        host_at(n).filter(|_| self.is_on_link(ip) && is_online(n))?.mac
    }

    fn ping(&self, ip: Ipv4Addr, _: Duration) -> Option<PingReply> {
        host_at(ip.octets()[3]).filter(|_| self.is_on_link(ip) && is_online(ip.octets()[3]))?.ping
    }

    fn connects(&self, ip: Ipv4Addr, port: u16, _: Duration) -> bool {
        self.wait(60);
        host_at(ip.octets()[3]).is_some_and(|h| h.open_ports.contains(&port))
    }

    fn names(&self, ip: Ipv4Addr, _: Duration) -> Names {
        self.wait(400);
        host_at(ip.octets()[3]).map(|h| h.names).unwrap_or_default()
    }

    fn dns_name(&self, ip: Ipv4Addr, _: Duration) -> Option<String> {
        (ip == Ipv4Addr::new(8, 8, 8, 8)).then(|| "dns.google".into())
    }

    fn echo(&self, ip: Ipv4Addr, ttl: u8, _: Duration) -> Option<(Ipv4Addr, f32, Echo)> {
        self.wait(20);
        let time = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().subsec_nanos();
        let ms = |base: f32| base + (time / 100 % 7) as f32 * 0.1;
        if self.is_on_link(ip) {
            let n = ip.octets()[3];
            return is_online(n).then(|| (ip, ms(0.6 + f32::from(n) * 0.08), Echo::Target));
        }
        let hop = |ip: [u8; 4], base| Some((ip.into(), ms(base), Echo::Passed));
        match ttl {
            1 => hop([192, 168, 1, 1], 0.6),
            2 => hop([100, 64, 0, 1], 2.9),
            3 => hop([10, 20, 4, 1], 4.0),
            4 => None,
            5 => hop([10, 20, 9, 14], 21.7),
            _ => Some((ip, ms(23.6), Echo::Target)),
        }
    }

    fn ask(&self, ip: Ipv4Addr, question: &Question, _: Duration) -> Vec<Clue> {
        self.wait(300);
        // Every device is asked this one.
        if *question == Question::Mdns { told(ip.octets()[3]) } else { vec![] }
    }
}

/// A whole minute of pings, so that a picture need not wait for it.
pub fn fill_minute(targets: &mut [Target]) {
    let now = Instant::now();
    for (i, target) in targets.iter_mut().enumerate() {
        let (base, wave) = [(0.8, 0.6), (4.0, 6.0), (22.6, 2.6)][i % 3];
        target.samples = (0..60u32)
            .map(|n| {
                let ms = base + wave * ((n * n * 7 + n * 13) % 11) as f32 / 10.0;
                let ms = if i == 2 && n == 33 { 32.2 } else { ms };
                let lost = i == 1 && [18, 19, 20, 43].contains(&n);
                (now - Duration::from_secs(u64::from(59 - n)), (!lost).then_some(ms))
            })
            .collect();
    }
}

/// `BSIP_DEMO=1` opens a filled office, `new` an empty app, `elsewhere` the wrong place.
pub fn from_env(folder: &Path) -> Option<Demo> {
    let kind = std::env::var("BSIP_DEMO").ok()?;
    let path = folder.join("bs-ip-scanner.db");
    if kind != "new" && !path.exists() {
        fill(&path).expect("the demonstration can be saved");
    }
    Some(Demo { elsewhere: kind == "elsewhere", quick: false })
}

pub fn fill(path: &Path) -> bsip_core::store::Result<()> {
    let mut store = Store::open(path)?;
    let range = |include: &str, exclude: &str| Range {
        include: include.into(),
        exclude: exclude.into(),
    };
    let vlan = |number, name: &str, subnet: &str, purpose: &str| Vlan {
        number,
        name: name.into(),
        subnet: subnet.into(),
        purpose: purpose.into(),
    };
    let office = store.save_site(&Site {
        name: "Văn phòng chính".into(),
        notes: "Tầng 1 đến tầng 3, tủ mạng ở phòng kỹ thuật".into(),
        gateway_ip: Some(ip(1)),
        gateway_mac: GATEWAY.parse().ok(),
        ranges: vec![range("192.168.1.0/24", "")],
        vlans: vec![
            vlan(1, "Văn phòng", "192.168.1.0/24", "Máy tính, máy in, máy chủ"),
            vlan(20, "Kho", "192.168.20.0/24", "Máy quét mã vạch, máy tính kho"),
            vlan(30, "Camera", "192.168.30.0/24", "Camera và đầu ghi"),
            vlan(40, "Khách", "192.168.40.0/24", "Wi-Fi cho khách"),
        ],
        ..Site::default()
    })?;
    store.save_site(&Site {
        name: "Chi nhánh Đà Nẵng".into(),
        gateway_ip: Some(ip(1)),
        gateway_mac: "D4:CA:6D:80:3E:55".parse().ok(),
        ranges: vec![range("192.168.1.0/24", "")],
        ..Site::default()
    })?;
    store.save_site(&Site {
        name: "Kho Bình Dương".into(),
        gateway_ip: Some([10, 10, 0, 1].into()),
        gateway_mac: "18:FD:74:0A:0B:0C".parse().ok(),
        ranges: vec![range("10.10.0.0/22", "10.10.3.200-10.10.3.210")],
        ..Site::default()
    })?;

    let targets = parse_targets("192.168.1.0/24", "").expect("a valid range");
    let scan = |store: &mut Store, hosts: Vec<Host>, time| {
        let id = store.begin_scan(office, &targets, &COMMON_PORTS, time)?;
        store.save_hosts(id, &hosts)?;
        let summary = store.finish_scan(id, Status::Complete, time + 31)?;
        let clues = store.scan_hosts(id)?.into_iter().filter_map(|(host, device)| {
            let mut clues = observed(&host, host.ip == ip(1));
            clues.extend(told(host.ip.octets()[3]));
            Some((device?, clues))
        });
        store.save_clues(&clues.collect::<Vec<_>>(), time + 31)?;
        Ok::<_, StoreError>(summary)
    };
    let day = 86_400;
    let all = |take: &dyn Fn(u8) -> bool| -> Vec<Host> {
        (1..255).filter(|n| take(*n)).filter_map(host_at).collect()
    };
    let is_new = |n: u8| NEW.iter().any(|e| e.0 == n);
    let old = |take: &dyn Fn(u8) -> bool| all(take).into_iter().map(earlier).collect::<Vec<_>>();
    scan(&mut store, old(&|n| !is_new(n)), now() - 10 * day)?;
    let devices = store.devices(office)?;
    let id = |n: u8| devices.iter().find(|d| d.ip == ip(n)).map_or(0, |d| d.id);
    let approved = devices.iter().map(|d| d.id).filter(|d| *d != id(109)).collect::<Vec<_>>();
    store.set_state(&approved, State::Approved, now() - 10 * day)?;
    store.set_state(&[id(109)], State::NotAllowed, now() - 10 * day)?;
    store.save_details(
        id(34),
        &Details {
            name: "CAM-CONG".into(),
            kind: None,
            owner: "Tổ bảo vệ".into(),
            location: "Cổng chính, trụ bên trái".into(),
            notes: "Lắp tháng 3/2025, nguồn PoE".into(),
            allowed_vlans: vec![1, 30],
            fixed_ip: Some(ip(34)),
        },
    )?;
    let only_store = Details { allowed_vlans: vec![20], ..Details::default() };
    store.save_details(id(142), &only_store)?;
    scan(&mut store, old(&|n| n == 24 || is_online(n) && !is_new(n)), now() - 5 * day)?;
    for f in store.open_findings(office)? {
        store.handle_finding(f.id, "đã rút nguồn, chờ thu hồi", now() - 5 * day)?;
    }
    scan(&mut store, all(&is_online), now() - 600)?;
    Ok(())
}
