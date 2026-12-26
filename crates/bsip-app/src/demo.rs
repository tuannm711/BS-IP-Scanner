//! A made-up network for trying the app and for pictures. Only in debug builds, and only when
//! `BSIP_DEMO` is set. Names and addresses are invented; nothing is sent anywhere.

use crate::i18n::now;
use crate::network::{Network, Pair, Waiting};
use crate::screens::tools::Target;
use crate::service::control::{Control, Status as Installed};
use crate::service::watch::{Post, SendError};
use bsip_core::device::{Details, State};
use bsip_core::dhcp::Offer;
use bsip_core::identify::{observed, Clue, Field, Question};
use bsip_core::infra::Reading;
use bsip_core::mac::Mac;
use bsip_core::net::Adapter;
use bsip_core::probe::{Echo, Names, PingReply, Prober};
use bsip_core::profile::vault::{Cost, Vault};
use bsip_core::profile::{
    history, new_id, Account, Contact, Customer, Dhcp, FileInfo, Forward, Internet, Item,
    Network as Settings, Profile, Remote, Wifi,
};
use bsip_core::scan::{Host, StopFlag};
use bsip_core::site::{Range, Site, Vlan};
use bsip_core::monitor::schedule::{How, Repeat, Schedule};
use bsip_core::monitor::track::{Answer, Event};
use bsip_core::monitor::{Goal, Hours, Monitor};
use bsip_core::snmp::{Login, Trouble};
use bsip_core::speed::{Progress, Speed, Trouble as NoSpeed};
use bsip_core::store::{Beat, Files, Sample, State as Watched, Status, Store, StoreError};
use bsip_core::win::inspect::{Manner, Outcome};
use bsip_core::target::{parse_targets, COMMON_PORTS};
use std::io;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const GATEWAY: &str = "00:1D:AA:4F:12:08";

/// Sends nothing, and is content.
pub struct Nowhere;

impl Post for Nowhere {
    fn send(&self, _: &str, _: &str, _: &str) -> Result<(), SendError> {
        Ok(())
    }
}

/// A Windows that puts no service in.
pub struct Windows {
    home: PathBuf,
    status: Mutex<Installed>,
}

impl Windows {
    /// The filled office is watched from the start.
    pub fn new(home: PathBuf) -> Self {
        let kind = std::env::var("BSIP_DEMO").unwrap_or_default();
        let status = match kind.as_str() {
            "new" | "first" => Installed::NotInstalled,
            _ => Installed::Running,
        };
        Self { home, status: Mutex::new(status) }
    }

    fn set(&self, status: Installed) -> Result<(), String> {
        *self.status.lock().unwrap() = status;
        Ok(())
    }
}

impl Control for Windows {
    fn status(&self) -> Installed {
        *self.status.lock().unwrap()
    }
    fn home(&self) -> Option<PathBuf> {
        Some(self.home.clone())
    }
    fn install(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.home).map_err(|e| e.to_string())?;
        self.set(Installed::Stopped)
    }
    fn remove(&self) -> Result<(), String> {
        self.set(Installed::NotInstalled)
    }
    fn start(&self) -> Result<(), String> {
        self.set(Installed::Running)
    }
    fn tray(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// Last part of the address, MAC, name, open ports.
type Entry = (u8, &'static str, &'static str, &'static [u16]);

const KNOWN: [Entry; 16] = [
    (1, GATEWAY, "GW-VIGOR", &[22, 53, 80, 443]),
    (2, "00:1B:54:10:20:30", "SW-TANG-1", &[22, 80, 443]),
    (3, "78:8C:B5:10:20:03", "SW-TANG-2", &[22, 80, 443]),
    (4, "00:1B:54:10:20:44", "SW-KHO", &[80, 443]),
    (10, "00:15:5D:01:0A:10", "SRV-FILE01", &[135, 139, 445, 3389]),
    (15, "00:11:32:5A:77:01", "NAS-BACKUP", &[22, 80, 139, 443, 445]),
    (21, "3C:52:82:11:22:01", "PC-KETOAN-01", &[135, 139, 445]),
    (22, "3C:52:82:11:22:02", "PC-KETOAN-02", &[135, 139, 445]),
    (24, "3C:52:82:11:22:09", "LAPTOP-GIAMDOC", &[445]),
    (34, "44:19:B6:0A:7C:31", "CAM-CONG", &[80, 443, 554, 8000]),
    (50, "3C:D9:2B:44:55:66", "IN-KETOAN", &[80, 443, 631, 9100]),
    (62, "78:8A:20:0B:0C:62", "AP-TANG-1", &[22]),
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

pub fn is_filler(n: u8) -> bool {
    filler(n)
}

pub fn mac_at(n: u8) -> Option<Mac> {
    host_at(n)?.mac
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
        3 => &[(WebTitle, "TL-SG3428")],
        4 => &[(WebTitle, "CBS250-8T")],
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
        62 | 63 => &[(UpnpMaker, "Ubiquiti"), (UpnpModel, "U6-Lite")],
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
            dhcp: None,
            wireless: false,
        }])
    }

    fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
        Ok(Box::new(Demo { elsewhere: self.elsewhere, quick: self.quick }))
    }

    /// Only the four switches answer.
    fn read(&self, ip: Ipv4Addr, _: Login, stop: &StopFlag) -> Result<Reading, Trouble> {
        let n = ip.octets()[3];
        for _ in 0..n {
            self.wait(700);
            if stop.is_set() {
                return Err(Trouble::Stopped);
            }
            if n > 4 {
                break;
            }
        }
        crate::demo_gear::reading(n, false).ok_or(Trouble::Silent)
    }

    fn inspect(&self, ip: Ipv4Addr, port: u16, _: Manner) -> Outcome {
        self.wait(700);
        crate::demo_guard::inspect(ip, port)
    }

    fn offers(&self, _: &Adapter, stop: &StopFlag) -> io::Result<Vec<Offer>> {
        for _ in 0..40 {
            self.wait(100);
            if stop.is_set() {
                return Ok(vec![]);
            }
        }
        Ok(crate::demo_rate::offers())
    }

    fn internet(&self, stop: &StopFlag, tell: &dyn Fn(Progress)) -> Result<Speed, NoSpeed> {
        crate::demo_rate::internet(if self.quick { 0 } else { 8 }, stop, tell)
    }

    fn measure_with(
        &self,
        ip: Ipv4Addr,
        code: &str,
        stop: &StopFlag,
        tell: &dyn Fn(Progress),
    ) -> Pair {
        let seconds = if self.quick { 0 } else { 8 };
        crate::demo_rate::measure_with(ip, code, seconds, stop, tell)
    }

    fn wait_for(&self, _: Ipv4Addr, stop: &StopFlag, tell: &(dyn Fn(Waiting) + Sync)) -> Pair {
        crate::demo_rate::wait_for(stop, tell)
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

/// `BSIP_DEMO_SETUP` says what is installed: `none`, `old`, `newer`, or this one, which runs. With
/// `trial` real programs are started, see [`crate::setup::made_up::Trial`].
pub fn place(folder: &Path) -> std::sync::Arc<dyn crate::setup::Place> {
    use crate::setup::made_up::{Pretend, Trial};
    let root = folder.join("windows");
    std::sync::Arc::new(match std::env::var("BSIP_DEMO_SETUP").as_deref() {
        Ok("trial") => return std::sync::Arc::new(Trial(root)),
        Ok("none") => Pretend::new(&root),
        Ok("old") => Pretend::with(&root, "0.1.0"),
        Ok("newer") => Pretend::with(&root, "9.2.0"),
        _ => Pretend::with(&root, env!("CARGO_PKG_VERSION")).installed_runs(),
    })
}

/// The master password of the made-up profiles.
pub const PASSWORD: &str = "mot cau de thu phan mem";

/// `BSIP_DEMO=1` opens a filled office, `new` an empty app, `elsewhere` the wrong place, and
/// `first` an office before the first master password.
pub fn from_env(folder: &Path) -> Option<Demo> {
    let kind = std::env::var("BSIP_DEMO").ok()?;
    let path = folder.join("bs-ip-scanner.db");
    if kind != "new" && !path.exists() {
        fill(&path).expect("the demonstration can be saved");
        if kind != "first" {
            fill_profiles(&path).expect("the demonstration can be saved");
            fill_monitoring(&path, kind == "elsewhere").expect("the demonstration can be saved");
            crate::demo_gear::fill(&path).expect("the demonstration can be saved");
            crate::demo_guard::fill(&path).expect("the demonstration can be saved");
            crate::demo_rate::fill(&path).expect("the demonstration can be saved");
        }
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

/// The office with its switches, for tests of the map.
#[cfg(test)]
pub fn fill_for_map(path: &Path) {
    fill(path).expect("the demonstration can be saved");
    crate::demo_gear::fill(path).expect("the demonstration can be saved");
}

/// A change of a profile that its history remembers.
type Step = fn(&mut Profile);

/// A week of monitoring the office: what was lost, how long ago it began and how long it took.
pub fn fill_monitoring(path: &Path, elsewhere: bool) -> bsip_core::store::Result<()> {
    const EVERY: i64 = 300;
    const HOUR: i64 = 3_600;
    let mut store = Store::open(path)?;
    let sites = store.sites()?;
    let site = sites.iter().find(|s| s.name == "Văn phòng chính").map_or(0, |s| s.id);
    let devices = store.devices(site)?;
    let id = |n: u8| devices.iter().find(|d| d.ip == ip(n)).map_or(0, |d| d.id);
    store.save_monitor(site, &Monitor { on: true, ..Monitor::default() })?;
    let often = Repeat::Often { every: 30, from: 7 * 60, to: 19 * 60, days: 0b011_1111 };
    let plans = [
        (How::Find, often, true),
        (How::Full, Repeat::Daily { at: 18 * 60 }, true),
        (How::Gentle, Repeat::Weekly { day: 6, at: 120 }, false),
    ];
    for (how, repeat, on) in plans {
        let plan = Schedule { id: 0, on, how, range: String::new(), repeat };
        store.save_schedule(site, &plan, now())?;
    }
    let work = [24, 120, 142];
    let watched = [2, 10, 15, 21, 22, 24, 34, 50, 63, 109, 120, 142];
    let hours = |n: &u8| if work.contains(n) { Hours::Work } else { Hours::Always };
    let list: Vec<_> = watched.iter().map(|n| (id(*n), hours(n))).collect();
    store.set_watched(site, &list)?;
    let watches = store.watches(site)?;

    let (end, minute) = (now() - 20, 60);
    let nas = Goal::Device(id(15));
    let lost = [
        (nas, 12 * minute, i64::MAX),
        (nas, 50 * HOUR, 15 * minute),
        (nas, 98 * HOUR, 41 * minute),
        (nas, 125 * HOUR, 7 * minute),
        (Goal::Internet, 7 * HOUR, 7 * minute),
        (Goal::Device(id(34)), 20 * HOUR, 5 * minute),
        (Goal::Device(id(63)), 20 * HOUR, 5 * minute),
        (Goal::Device(id(50)), 20 * HOUR, 5 * minute),
    ];
    let slow = (Goal::Device(id(63)), 40 * minute);
    let first = end - 7 * 24 * HOUR;
    let mut before = first;
    for round in 1..=7 * 24 * HOUR / EVERY {
        let time = first + round * EVERY;
        // The computer slept for some hours.
        if (60 * HOUR..69 * HOUR).contains(&(end - time)) {
            before = time;
            continue;
        }
        let (mut samples, mut events) = (vec![], vec![]);
        for (i, w) in watches.iter().enumerate() {
            if !w.hours.contains(crate::i18n::local_seconds(time)) {
                continue;
            }
            let mut gone = false;
            for (goal, ago, long) in lost {
                let since = end - ago;
                let until = since.saturating_add(long);
                if goal != w.goal {
                    continue;
                }
                gone |= (since..until).contains(&time);
                if (before..time).contains(&since) {
                    events.push((w.id, Event::Lost { since }));
                }
                if (before..time).contains(&until) {
                    events.push((w.id, Event::Back { since, until }));
                }
            }
            let since = end - slow.1;
            let slowly = w.goal == slow.0 && time >= since;
            if slowly && (before..time).contains(&since) {
                events.push((w.id, Event::Slow { since }));
            }
            let wave = (round * round * 7 + round * 13 + i as i64 * 5) % 11;
            let ms = match w.goal {
                Goal::Internet => 12 + wave / 2,
                Goal::Gateway => 1,
                _ if slowly => 340 + 10 * wave,
                _ if w.goal == nas => 4 + wave + if wave == 10 { 40 } else { 0 },
                _ => 1 + wave / 3,
            };
            let answer = Answer { here: !gone, ms: (!gone).then_some(ms as u32) };
            samples.push(Sample { watch: w.id, answer, slow: slowly, lost: gone });
        }
        store.save_round(time, EVERY, &samples, &events)?;
        before = time;
    }
    let old = store.outages(site, first)?.into_iter().filter(|o| o.goal == nas);
    let old: Vec<i64> = old.filter(|o| o.end.is_some()).map(|o| o.id).collect();
    store.handle_outages(&old, "Đã đổi ổ cắm nguồn", now() - 26 * HOUR)?;

    store.service_started(env!("CARGO_PKG_VERSION"), now() - 23 * HOUR)?;
    let local = crate::i18n::local_seconds(now());
    let next = Repeat::Daily { at: 18 * 60 }.next(local).map(|time| time - local + now());
    let state = if elsewhere { Watched::Elsewhere } else { Watched::Running };
    let next_scan = next.filter(|_| !elsewhere).map(|time| (time, How::Full));
    // It would go silent after a minute; nobody writes the next one.
    store.beat(now() + 90 * 24 * HOUR, Beat { state, site, next_scan, ..Beat::default() })
}

fn change_all(customer: &mut Customer, change: impl Fn(&mut Profile)) {
    customer.profiles.iter_mut().for_each(change);
}

/// Two customers with their profiles, encrypted with [`PASSWORD`]. Everything is invented.
pub fn fill_profiles(path: &Path) -> bsip_core::store::Result<()> {
    let mut store = Store::open(path)?;
    store.save_site(&Site { name: "Phòng khám Quận 3".into(), ..Site::default() })?;
    let sites = store.sites()?;
    let key = |name: &str| sites.iter().find(|s| s.name == name).map_or(0, |s| s.key);
    let (header, vault, _) = Vault::create(PASSWORD, Cost { kib: 64, passes: 1 })?;
    store.create_vault(&header)?;
    let day = 86_400;
    store.set_setting("master_password_time", &(now() - 40 * day).to_string())?;
    store.set_setting("profile_backup_time", &(now() - 4 * day).to_string())?;

    let contact = |name: &str, role: &str, phone: &str, email: &str| Contact {
        id: new_id(),
        name: name.into(),
        role: role.into(),
        phone: phone.into(),
        email: email.into(),
    };
    let account = |user: &str, password: &str, pinned| Account {
        id: new_id(),
        user: user.into(),
        password: password.into(),
        pinned,
        ..Account::default()
    };
    let devices = store.devices(sites.iter().find(|s| s.key == key("Văn phòng chính"))
        .map_or(0, |s| s.id))?;
    let item = |n: u8, name: &str, model: &str, place: &str, accounts: Vec<Account>| Item {
        id: new_id(),
        linked: true,
        mac: devices.iter().find(|d| d.ip == ip(n)).and_then(|d| d.mac)
            .map(|m| m.to_string()).unwrap_or_default(),
        name: name.into(),
        model: model.into(),
        place: place.into(),
        address: ip(n).to_string(),
        accounts,
        ..Item::default()
    };
    let wifi = |name: &str, password: &str, vlan: &str, pinned| Wifi {
        id: new_id(),
        name: name.into(),
        password: password.into(),
        security: "WPA2/WPA3".into(),
        vlan: vlan.into(),
        pinned,
    };

    let mut office = Profile::new(key("Văn phòng chính"), "Văn phòng chính");
    office.installed = "12/03/2025".into();
    office.installer = "Tổ kỹ thuật 1".into();
    office.warranty = crate::i18n::date(now() + 78 * day);
    office.notes = "Tủ mạng ở phòng kỹ thuật tầng 1, chìa khoá gửi lễ tân. Camera ghi hình 15 \
                    ngày. Hẹn vệ sinh tủ mạng 6 tháng một lần."
        .into();
    office.lines.push(Internet {
        id: new_id(),
        provider: "Nhà mạng Mẫu".into(),
        contract: "HD-000123".into(),
        support: "1800 0000".into(),
        plan: "Doanh nghiệp 300 Mbps".into(),
        way: "PPPoE".into(),
        vlan: "35".into(),
        user: "minhphat_ftth".into(),
        password: "mau-PPPoE-cu".into(),
        address: "203.0.113.25".into(),
        gateway: "203.0.113.1".into(),
        dns: "203.0.113.53".into(),
        notes: "Modem để chế độ bridge, router quay số.".into(),
        pinned: true,
        ..Internet::default()
    });
    let mut router = item(1, "GW-VIGOR", "Vigor2927", "Tủ mạng tầng 1",
        vec![account("admin", "mau-GW-cu", true)]);
    router.serial = "MAU-0001".into();
    router.web = "https://192.168.1.1".into();
    router.notes = "Lịch khởi động lại: Chủ nhật 3 giờ sáng.".into();
    let mut access = item(63, "AP-TANG-2", "U6-Lite", "Trần hành lang tầng 2", vec![]);
    access.accounts.push(account("quanly", "mau-AP", false));
    office.items = vec![
        router,
        item(2, "SW-TANG-1", "Catalyst 2960", "Tủ mạng tầng 1",
            vec![account("admin", "mau-SW", false)]),
        access,
        item(15, "NAS-BACKUP", "DS920+", "Phòng kỹ thuật",
            vec![account("admin", "mau-NAS", true), account("saoluu", "mau-NAS-2", false)]),
        item(34, "CAM-CONG", "DS-2CD2143G2-I", "Cổng chính",
            vec![account("admin", "mau-CAM", false)]),
        item(50, "IN-KETOAN", "LaserJet M404dn", "Phòng kế toán", vec![]),
        item(10, "SRV-FILE01", "PowerEdge T150", "Phòng kỹ thuật", vec![]),
        item(24, "LAPTOP-GIAMDOC", "ThinkPad X1", "Phòng giám đốc", vec![]),
        Item {
            id: new_id(),
            name: "UPS tủ mạng".into(),
            model: "Smart-UPS 1000".into(),
            place: "Tủ mạng tầng 1".into(),
            ..Item::default()
        },
    ];
    let range = |vlan: &str, range: &str| Dhcp {
        id: new_id(),
        vlan: vlan.into(),
        range: range.into(),
    };
    let open = |outside: &str, inside: &str| Forward {
        id: new_id(),
        outside: outside.into(),
        inside: inside.into(),
    };
    office.network = Settings {
        wifi: vec![
            wifi("MinhPhat-NoiBo", "mau-Wifi-cu", "1", true),
            wifi("MinhPhat-Khach", "mau-Khach-24", "40", true),
            wifi("MinhPhat-Kho", "mau-Kho-24", "20", false),
        ],
        dhcp: vec![
            range("1", "192.168.1.100 - 192.168.1.200"),
            range("20", "192.168.20.50 - 192.168.20.99"),
            range("40", "192.168.40.10 - 192.168.40.250"),
        ],
        forwards: vec![open("TCP 8000", "192.168.1.34:8000"), open("TCP 443", "192.168.1.15:443")],
        remote: Remote {
            way: "VPN IKEv2 tới router".into(),
            host: "minhphat.example.net".into(),
            user: "kythuat".into(),
            password: "mau-VPN".into(),
            pinned: true,
        },
    };
    let mut files = Files::default();
    let names = ["vigor2927-2026-11-02.cfg", "so-do-mang.png", "tu-mang-tang-1.jpg",
        "bien-ban-nghiem-thu.pdf", "sw-tang-1.txt"];
    for (n, name) in names.into_iter().enumerate() {
        let id = new_id();
        let content = vec![b'x'; 24_000 * (n + 1) + 700];
        let size = content.len() as u64;
        let item = [office.items[0].id, 0, 0, 0, office.items[1].id][n];
        let added = now() - (50 + 30 * n as i64) * day;
        office.files.push(FileInfo { id, name: name.into(), size, added, item });
        files.add.push((id, content.into()));
    }
    let mut store_room = Profile::new(key("Kho Bình Dương"), "Kho Bình Dương");
    store_room.installed = "20/08/2025".into();
    store_room.items = vec![Item { id: new_id(), name: "GW-KHO".into(), address: "10.10.0.1".into(),
        accounts: vec![account("admin", "mau-GW-KHO", false)], ..Item::default() }];

    let mut firm = Customer::new("Công ty Minh Phát");
    firm.address = "25 đường Số Mẫu, Quận 1".into();
    firm.contacts = vec![
        contact("Chị Lan", "Kế toán trưởng", "0900 000 001", "lan@example.com"),
        contact("Anh Bình", "Quản lý kho", "0900 000 002", "binh@example.com"),
    ];
    firm.profiles = vec![office, store_room];
    history::note(None, &mut firm, now() - 280 * day);
    let steps: [(i64, Step); 3] = [
        (120, |p| {
            let wifi = p.network.wifi.iter_mut().take(1);
            wifi.for_each(|w| w.password = "mau-Wifi-25".into());
        }),
        (60, |p| {
            p.lines.iter_mut().for_each(|l| {
                l.password = "mau-PPPoE".into();
                l.plan = "Doanh nghiệp 500 Mbps".into();
            });
        }),
        (6, |p| {
            let router = p.items.iter_mut().find(|i| i.name == "GW-VIGOR");
            router.into_iter().flat_map(|i| &mut i.accounts).for_each(|a| {
                a.password = "mau-GW-moi".into();
            });
        }),
    ];
    for (days, step) in steps {
        let before = firm.clone();
        change_all(&mut firm, step);
        history::note(Some(&before), &mut firm, now() - days * day);
    }
    let mut restaurant = Customer::new("Nhà hàng Sông Hàn");
    restaurant.address = "8 đường Ví Dụ, Đà Nẵng".into();
    restaurant.contacts = vec![contact("Anh Phúc", "Chủ quán", "0900 000 003", "")];
    let mut branch = Profile::new(key("Chi nhánh Đà Nẵng"), "Chi nhánh Đà Nẵng");
    branch.installed = "05/06/2025".into();
    branch.network.wifi = vec![wifi("SongHan-Khach", "mau-SongHan", "", true)];
    restaurant.profiles = vec![branch];
    history::note(None, &mut restaurant, now() - 200 * day);
    store.save_customer(&vault, &firm, &files)?;
    store.save_customer(&vault, &restaurant, &Files::default())
}
