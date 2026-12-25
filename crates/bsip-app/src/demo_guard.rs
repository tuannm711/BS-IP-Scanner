//! The security of the made-up office: what its services say, and a list of weaknesses. The
//! numbers of the weaknesses are real, everything else is invented.

use crate::demo::is_filler;
use crate::flaws::{self, made_up};
use crate::i18n::now;
use crate::shield;
use crate::update::made_up::Shelf;
use bsip_core::monitor::Monitor;
use bsip_core::security::cert::Certificate;
use bsip_core::security::judge::Issue;
use bsip_core::security::known::Known;
use bsip_core::security::product::Product;
use bsip_core::security::tls::Version as V;
use bsip_core::security::{Kind, Mark, Service, Tls};
use bsip_core::store::{Result, Status, Store};
use bsip_core::win::inspect::Outcome;
use std::net::Ipv4Addr;
use std::path::Path;

const DAY: i64 = 86_400;

const FLAWS: &str = "data\n2026-12-20\n\
    dropbear|<2016.74|CVE-2016-7406|98|-|run|open|Format string in messages\n\
    hikvision|<210628|CVE-2021-36260|98|x|run|open|Command injection in the web page\n\
    openssh|<=7.7|CVE-2018-15473|53|-|read|open|Tells which user names exist\n\
    openssh|<9.6|CVE-2023-48795|59|-|change|open hard|Terrapin attack\n\
    openssh|>=8.5p1,<9.8|CVE-2024-6387|81|-|run|open hard|regreSSHion\n";

/// The known weaknesses.
pub fn known() -> Option<Known> {
    Known::read(FLAWS.into())
}

/// The file on this computer, and a newer one on the page of releases. The owner of the page has
/// a new key at every start.
pub fn stock(shelf: &Shelf, folder: &Path, has_old: bool) {
    let signer = shelf.signer.lock().expect("nobody else has it yet");
    let old = made_up::pack(&signer, FLAWS);
    if has_old {
        std::fs::write(flaws::place(folder), old).expect("the demonstration can be saved");
    }
    let new = made_up::pack(&signer, &FLAWS.replace("2026-12-20", "2026-12-25"));
    for (path, data) in made_up::shelve(&new) {
        shelf.put(&path, data);
    }
}

fn at(year: i32, month: u32, day: u32) -> i64 {
    let day = chrono::NaiveDate::from_ymd_opt(year, month, day).expect("a real day");
    day.and_hms_opt(5, 0, 0).expect("a real time").and_utc().timestamp()
}

fn paper(name: &str, by: Option<&str>, until: i64, key: (&str, u32)) -> Option<Certificate> {
    Some(Certificate {
        subject: name.into(),
        issuer: by.unwrap_or(name).into(),
        own: by.is_none(),
        from: until - 3_650 * DAY,
        until,
        key: key.0.into(),
        bits: key.1,
        names: vec![],
    })
}

type Program<'a> = Option<(&'a str, &'a str)>;

fn say(port: u16, kind: Kind, text: &str, product: Program, marks: &[Mark]) -> Service {
    Service {
        text: text.into(),
        products: product.iter().map(|(name, version)| Product::new(name, version)).collect(),
        marks: marks.to_vec(),
        ..Service::new(port, kind)
    }
}

fn ssh(text: &str, name: &str, version: &str) -> Service {
    say(22, Kind::Ssh, text, Some((name, version)), &[])
}

fn page(port: u16, text: &str, marks: &[Mark]) -> Service {
    let line = format!("HTTP/1.1 200 OK\nServer: {text}");
    let (name, version) = text.split_once('/').unwrap_or((text, ""));
    say(port, Kind::Web, &line, Some((name, version)), marks)
}

fn secure(text: &str, versions: &[V], certificate: Option<Certificate>) -> Service {
    let tls = Some(Tls { versions: versions.to_vec(), certificate });
    Service { tls, ..page(443, text, &[Mark::Login]) }
}

fn files(marks: &[Mark]) -> Service {
    let text = if marks.contains(&Mark::Smb1) { "SMB 1, 2.1, 3.1.1" } else { "SMB 3.1.1" };
    say(445, Kind::Smb, text, None, marks)
}

/// What the ports of a device say.
fn services(n: u8) -> Vec<Service> {
    use Mark::*;
    let rsa = ("RSA", 2_048);
    let new = [V::Tls12, V::Tls13];
    let old = [V::Tls10, V::Tls11, V::Tls12];
    let desk = |name: &str, until| {
        let certificate = paper(name, None, until, rsa);
        let tls = Some(Tls { versions: vec![V::Tls12], certificate });
        Service { tls, ..say(3389, Kind::Rdp, "NLA", None, &[]) }
    };
    match n {
        1 => vec![
            ssh("SSH-2.0-DraySSH_2.0", "DraySSH", "2.0"),
            page(80, "DrayTek", &[ToSecure]),
            secure("DrayTek", &old, paper("Vigor Router", None, at(2036, 3, 14), rsa)),
        ],
        2 => vec![
            ssh("SSH-2.0-Cisco-1.25", "Cisco SSH", "1.25"),
            page(80, "GoAhead-Webs", &[ToSecure]),
            secure("GoAhead-Webs", &new, paper("SW-TANG-1", None, at(2027, 8, 2), rsa)),
        ],
        3 => vec![
            say(23, Kind::Telnet, "TL-SG3428 login:", None, &[Login]),
            page(80, "TP-LINK", &[Login]),
        ],
        4 => vec![
            page(80, "GoAhead-Webs", &[ToSecure]),
            secure("GoAhead-Webs", &old, paper("SW-KHO", None, at(2027, 11, 20), rsa)),
        ],
        10 => vec![files(&[]), desk("SRV-FILE01", at(2027, 5, 11))],
        15 => {
            let mut shell = ssh("SSH-2.0-OpenSSH_8.9p1 Ubuntu-3ubuntu0.6", "OpenSSH", "8.9p1");
            shell.system = "Ubuntu".into();
            let until = now() + 12 * DAY + 60;
            let paper = paper("nas.congty.local", Some("Let's Encrypt"), until, rsa);
            vec![shell, page(80, "nginx", &[ToSecure]), secure("nginx", &new, paper),
                files(&[Smb1, Unsigned])]
        }
        34 => vec![
            say(80, Kind::Web, "HTTP/1.1 200 OK\nServer: App-webs/\nbuild 190120",
                Some(("Hikvision", "190120")), &[Login]),
            say(554, Kind::Camera, "RTSP/1.0 401 Unauthorized", None, &[Login]),
        ],
        50 => vec![
            say(23, Kind::Telnet, "HP JetDirect", None, &[]),
            page(80, "HP HTTP Server", &[]),
            secure("HP HTTP Server", &old,
                paper("HP LaserJet M404dn", None, at(2022, 1, 1), ("RSA", 1_024))),
        ],
        62 | 63 => vec![ssh("SSH-2.0-dropbear_2022.83", "Dropbear", "2022.83")],
        77 => vec![],
        88 => vec![
            ssh("SSH-2.0-dropbear_2012.55", "Dropbear", "2012.55"),
            page(80, "TP-LINK", &[Login]),
        ],
        96 => vec![page(80, "ESP8266", &[])],
        120 => vec![page(8080, "Samsung", &[])],
        142 => vec![
            files(&[Unsigned]),
            say(5900, Kind::Vnc, "RFB 003.008", Some(("TightVNC", "")), &[NoPassword]),
        ],
        21 | 22 => {
            let name = format!("PC-KETOAN-0{}", n - 20);
            vec![files(&[Unsigned]), desk(&name, at(2027, 4, 6 + u32::from(n)))]
        }
        n if is_filler(n) && n < 45 => vec![files(&[Unsigned])],
        n if is_filler(n) => vec![files(&[])],
        _ => vec![],
    }
}

pub fn inspect(ip: Ipv4Addr, port: u16) -> Outcome {
    let mut all = services(ip.octets()[3]).into_iter();
    all.find(|s| s.port == port).map_or(Outcome::Closed, |s| Outcome::Found(Box::new(s)))
}

/// Two checks: last week's, and one of this morning that found more and missed something.
pub fn fill(path: &Path) -> Result<()> {
    let known = known();
    let mut store = Store::open(path)?;
    let site = store.sites()?.iter().find(|s| s.name == "Văn phòng chính").map_or(0, |s| s.id);
    let monitor = store.monitor(site)?;
    store.save_monitor(site, &Monitor { safety: true, ..monitor })?;
    let devices: Vec<_> = store.picture(site)?.iter()
        .filter_map(|s| Some((s.device?, s.host.ip.octets()[3], s.host.open_ports.clone())))
        .collect();
    for time in [now() - 7 * DAY, now() - 35 * 60] {
        let is_old = time < now() - DAY;
        let id = store.begin_safety(site, time)?;
        let mut count = 0;
        for (device, n, ports) in &devices {
            if is_old && [77, 88, 96].contains(n) {
                continue;
            }
            let mut told = services(*n);
            if is_old {
                told.retain(|s| (*n, s.port) != (142, 5900));
                if *n == 2 {
                    told.push(say(23, Kind::Telnet, "User Access Verification", None, &[]));
                }
            }
            let mut asked: Vec<u16> = ports.iter().copied().filter(|p| *p != 9100).collect();
            asked.extend([23, 5900].into_iter().chain(told.iter().map(|s| s.port)));
            store.save_services(*device, &asked, &told, false, time + 60)?;
            count += 1;
        }
        shield::settle(&mut store, site, known.as_ref(), time + 170)?;
        store.finish_safety(id, Status::Complete, count, time + 170)?;
        if is_old {
            let dangers = store.dangers(site)?;
            let old = [
                (Issue::Rdp, 21, "Kế toán cần làm việc từ xa, chỉ mở trong mạng nội bộ"),
                (Issue::Rdp, 22, "Kế toán cần làm việc từ xa, chỉ mở trong mạng nội bộ"),
                (Issue::WeakKey, 50, "Máy in cũ, sẽ thay trong quý sau"),
            ];
            for (issue, n, reason) in old {
                let is = |device| devices.iter().any(|(d, last, _)| *d == device && *last == n);
                let mine: Vec<_> = dangers.keys()
                    .filter(|d| d.issue == issue && is(d.device)).cloned().collect();
                store.accept(&mine, reason, time + 90 * DAY, time + 3_600)?;
            }
        }
    }
    let text = "Hẹn khách nâng phần mềm camera vào thứ Bảy, ngoài giờ làm việc.";
    store.save_danger_note(site, Issue::Exploited, text)
}
