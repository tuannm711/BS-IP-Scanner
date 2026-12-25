//! What is dangerous about the services of a site. Works on what was saved, so it can be done
//! again at any time: when the file of weaknesses is new, or when a certificate comes to its end.

use super::known::{Fit, Flaw, Known};
use super::product::{self, Product};
use super::{Kind, Mark, Service};
use crate::identify;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Only for what is being used in attacks, and for what lets everybody in.
    High,
    Warning,
    Advice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Issue {
    /// A weakness that is being used in attacks, in exactly this version.
    Exploited,
    NoPassword,
    Telnet,
    Ftp,
    Smb1,
    /// Any other known weakness.
    Flaw,
    /// It has ended or ends soon.
    Certificate,
    OldTls,
    WeakKey,
    /// A device is managed over a page without encryption.
    PlainPage,
    Ssh1,
    NoNla,
    Rdp,
    Vnc,
    Unsigned,
    Database,
}

/// Days before its end at which a certificate is reported.
pub const CERTIFICATE_DAYS: i64 = 30;

impl Issue {
    /// In the order of the list on the screen.
    pub const ALL: [Issue; 16] = [
        Issue::Exploited,
        Issue::NoPassword,
        Issue::Telnet,
        Issue::Ftp,
        Issue::Smb1,
        Issue::Flaw,
        Issue::Certificate,
        Issue::OldTls,
        Issue::WeakKey,
        Issue::PlainPage,
        Issue::Ssh1,
        Issue::NoNla,
        Issue::Rdp,
        Issue::Vnc,
        Issue::Unsigned,
        Issue::Database,
    ];

    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            Issue::Exploited => "exploited",
            Issue::NoPassword => "no_password",
            Issue::Telnet => "telnet",
            Issue::Ftp => "ftp",
            Issue::Smb1 => "smb1",
            Issue::Flaw => "flaw",
            Issue::Certificate => "certificate",
            Issue::OldTls => "old_tls",
            Issue::WeakKey => "weak_key",
            Issue::PlainPage => "plain_page",
            Issue::Ssh1 => "ssh1",
            Issue::NoNla => "no_nla",
            Issue::Rdp => "rdp",
            Issue::Vnc => "vnc",
            Issue::Unsigned => "unsigned",
            Issue::Database => "database",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.code() == code)
    }

    pub fn level(self) -> Level {
        match self {
            Issue::Exploited | Issue::NoPassword => Level::High,
            Issue::Rdp | Issue::Vnc | Issue::Unsigned | Issue::Database => Level::Advice,
            _ => Level::Warning,
        }
    }

    /// Is it news when a port like this is open that was not before?
    pub fn is_risky_port(self) -> bool {
        matches!(self, Issue::Telnet | Issue::Ftp | Issue::Rdp | Issue::Vnc)
    }
}

/// One danger at one port of one device.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Danger {
    pub issue: Issue,
    pub device: i64,
    /// 0 when it is about the device as a whole.
    pub port: u16,
    /// The number of the weakness, or the end of the certificate in seconds since 1970.
    pub mark: String,
}

impl Danger {
    /// What tells it from the others with the same issue and device.
    pub fn sign(&self) -> String {
        format!("{}/{}", self.port, self.mark)
    }

    /// When the certificate ends that this is about.
    pub fn until(&self) -> Option<i64> {
        Some(self.issue).filter(|i| *i == Issue::Certificate).and_then(|_| self.mark.parse().ok())
    }
}

/// A weakness that a program of a device has or may have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weakness {
    pub device: i64,
    pub port: u16,
    pub product: Product,
    /// The system that may have repaired it.
    pub system: String,
    pub flaw: Flaw,
    pub fit: Fit,
}

impl Weakness {
    pub fn is_high(&self) -> bool {
        self.flaw.exploited && self.fit == Fit::Version
    }
}

/// A device with everything that is known about it.
#[derive(Debug, Clone, Default)]
pub struct Subject<'a> {
    pub device: i64,
    pub kind: Option<identify::Kind>,
    pub vendor: &'a str,
    pub model: &'a str,
    pub firmware: &'a str,
    pub services: Vec<&'a Service>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judged {
    pub dangers: Vec<Danger>,
    /// The worst first.
    pub weaknesses: Vec<Weakness>,
    /// Services that could not be compared: no version, or the file does not know them.
    pub uncompared: Vec<(i64, u16)>,
}

/// People change the settings of these over their web page.
pub fn is_managed(kind: Option<identify::Kind>) -> bool {
    use identify::Kind as K;
    let managed = [
        K::Router, K::Switch, K::AccessPoint, K::Firewall, K::Printer, K::Camera, K::Nas,
        K::IpPhone, K::SmartHome,
    ];
    kind.is_some_and(|k| managed.contains(&k))
}

fn weaknesses(s: &Subject, known: &Known, out: &mut Judged) {
    let mut seen = BTreeSet::new();
    let mut of_device = BTreeSet::new();
    let own = product::device(s.vendor, s.model, s.firmware);
    let own = own.into_iter().map(|p| (0, p, String::new()));
    let of_services = s.services.iter().flat_map(|service| {
        let all = service.products.iter();
        all.map(|p| (service.port, p.clone(), service.system.clone()))
    });
    let all: Vec<_> = of_services.chain(own).collect();
    let versions: BTreeSet<_> =
        all.iter().filter(|(_, p, _)| !p.version.is_empty()).map(|(_, p, _)| p.key()).collect();
    for (port, product, system) in all {
        // One place that tells the version is enough.
        if product.version.is_empty() && versions.contains(&product.key()) {
            continue;
        }
        // The same program at two ports has its weaknesses once.
        if !seen.insert((product.key(), product.version.clone())) {
            continue;
        }
        for (flaw, fit) in known.flaws(&product, product::patches_quietly(&system)) {
            // A camera is looked up by its maker and by its model.
            if port == 0 && !of_device.insert(flaw.number.clone()) {
                continue;
            }
            let (product, system) = (product.clone(), system.clone());
            out.weaknesses.push(Weakness { device: s.device, port, product, system, flaw, fit });
        }
    }
    for service in &s.services {
        let compared = |p: &Product| !p.version.is_empty() && known.has(&p.key());
        if !service.products.iter().any(compared) {
            out.uncompared.push((s.device, service.port));
        }
    }
}

/// Finds everything that is dangerous now.
pub fn judge(subjects: &[Subject], known: Option<&Known>, now: i64) -> Judged {
    let mut out = Judged::default();
    for s in subjects {
        let mut add = |issue, port, mark: String| {
            out.dangers.push(Danger { issue, device: s.device, port, mark });
        };
        let has_secure_page =
            s.services.iter().any(|x| x.kind == Kind::Web && x.tls.is_some());
        for x in &s.services {
            let is_plain = x.tls.is_none() && !has_secure_page && !x.has(Mark::ToSecure);
            let mut found = vec![];
            let open = x.has(Mark::NoPassword);
            match x.kind {
                _ if open => found.push(Issue::NoPassword),
                Kind::Telnet => found.push(Issue::Telnet),
                Kind::Ftp => found.push(Issue::Ftp),
                Kind::Rdp => found.push(Issue::Rdp),
                Kind::Vnc => found.push(Issue::Vnc),
                Kind::Database => found.push(Issue::Database),
                Kind::Web if is_plain && (x.has(Mark::Login) || is_managed(s.kind)) => {
                    found.push(Issue::PlainPage);
                }
                _ => {}
            }
            let marks = [
                (Mark::Smb1, Issue::Smb1),
                (Mark::Unsigned, Issue::Unsigned),
                (Mark::Ssh1, Issue::Ssh1),
                (Mark::NoNla, Issue::NoNla),
            ];
            found.extend(marks.iter().filter(|(mark, _)| x.has(*mark)).map(|(_, issue)| *issue));
            if let Some(tls) = &x.tls {
                if tls.versions.iter().any(|v| v.is_old()) {
                    found.push(Issue::OldTls);
                }
                if let Some(c) = &tls.certificate {
                    if c.is_weak() {
                        found.push(Issue::WeakKey);
                    }
                    if c.days_left(now) <= CERTIFICATE_DAYS {
                        add(Issue::Certificate, x.port, c.until.to_string());
                    }
                }
            }
            for issue in found {
                add(issue, x.port, String::new());
            }
        }
    }
    if let Some(known) = known {
        for s in subjects {
            weaknesses(s, known, &mut out);
        }
        for w in &out.weaknesses {
            let issue = if w.is_high() { Issue::Exploited } else { Issue::Flaw };
            let mark = w.flaw.number.clone();
            out.dangers.push(Danger { issue, device: w.device, port: w.port, mark });
        }
        out.weaknesses.sort_by(|a, b| {
            let key = |w: &Weakness| (!w.is_high(), !w.flaw.exploited, u8::MAX - w.flaw.points);
            key(a).cmp(&key(b)).then_with(|| a.flaw.number.cmp(&b.flaw.number))
        });
    }
    out.dangers.sort_unstable();
    out.dangers.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::super::cert::Certificate;
    use super::super::known::sample;
    use super::super::tls::Version;
    use super::super::Tls;
    use super::*;

    const DAY: i64 = 86_400;

    fn service(port: u16, kind: Kind, marks: &[Mark]) -> Service {
        Service { marks: marks.to_vec(), ..Service::new(port, kind) }
    }

    fn issues(kind: identify::Kind, services: &[Service]) -> Vec<(Issue, u16)> {
        let services = services.iter().collect();
        let subject = Subject { device: 1, kind: Some(kind), services, ..Subject::default() };
        judge(&[subject], None, 100 * DAY).dangers.iter().map(|d| (d.issue, d.port)).collect()
    }

    #[test]
    fn open_doors_are_found() {
        use identify::Kind::{Computer, Server, Switch};
        assert_eq!(issues(Computer, &[service(5900, Kind::Vnc, &[Mark::NoPassword])]),
            [(Issue::NoPassword, 5900)]);
        assert_eq!(issues(Computer, &[service(5900, Kind::Vnc, &[Mark::Login])]),
            [(Issue::Vnc, 5900)]);
        assert_eq!(issues(Switch, &[service(23, Kind::Telnet, &[])]), [(Issue::Telnet, 23)]);
        assert_eq!(issues(Server, &[service(3389, Kind::Rdp, &[Mark::NoNla])]),
            [(Issue::NoNla, 3389), (Issue::Rdp, 3389)]);
        assert_eq!(issues(Server, &[service(445, Kind::Smb, &[Mark::Smb1, Mark::Unsigned])]),
            [(Issue::Smb1, 445), (Issue::Unsigned, 445)]);
        assert_eq!(issues(Server, &[service(22, Kind::Ssh, &[])]), []);
        assert_eq!(issues(Server, &[service(6379, Kind::Database, &[Mark::NoPassword])]),
            [(Issue::NoPassword, 6379)]);
    }

    #[test]
    fn a_plain_page_counts_only_where_something_is_managed() {
        use identify::Kind::{Server, Switch};
        let page = |marks: &[Mark]| service(80, Kind::Web, marks);
        let secure = Service { tls: Some(Tls::default()), ..service(443, Kind::Web, &[]) };
        assert_eq!(issues(Switch, &[page(&[])]), [(Issue::PlainPage, 80)]);
        assert_eq!(issues(Server, &[page(&[])]), []);
        assert_eq!(issues(Server, &[page(&[Mark::Login])]), [(Issue::PlainPage, 80)]);
        assert_eq!(issues(Switch, &[page(&[Mark::ToSecure])]), []);
        assert_eq!(issues(Switch, &[page(&[]), secure]), []);
    }

    #[test]
    fn old_encryption_and_ending_certificates_are_found() {
        let with = |days: i64, bits, version| {
            let (until, key) = ((100 + days) * DAY, "RSA".into());
            let certificate = Certificate { until, key, bits, ..Certificate::default() };
            let tls = Tls { versions: vec![version], certificate: Some(certificate) };
            let page = Service { tls: Some(tls), ..service(443, Kind::Web, &[]) };
            issues(identify::Kind::Nas, &[page]).into_iter().map(|(i, _)| i).collect::<Vec<_>>()
        };
        assert_eq!(with(400, 2048, Version::Tls12), []);
        assert_eq!(with(31, 2048, Version::Tls12), []);
        assert_eq!(with(30, 2048, Version::Tls12), [Issue::Certificate]);
        assert_eq!(with(-900, 1024, Version::Tls10),
            [Issue::Certificate, Issue::OldTls, Issue::WeakKey]);
    }

    #[test]
    fn weaknesses_are_critical_only_when_they_fit_and_are_used() {
        let known = Known::read(sample::TEXT.into()).unwrap();
        let ssh = |version: &str, system: &str| Service {
            products: vec![Product::new("OpenSSH", version)],
            system: system.into(),
            ..service(22, Kind::Ssh, &[])
        };
        let (a, b) = (ssh("8.9p1", "Ubuntu"), Service { port: 2222, ..ssh("8.9p1", "Ubuntu") });
        let vendor = "Hikvision";
        let camera = |firmware| Subject { device: 2, vendor, firmware, ..Subject::default() };
        let server = Subject { device: 1, services: vec![&a, &b], ..Subject::default() };
        let quiet = service(8000, Kind::Other, &[]);
        let silent = Subject { device: 3, services: vec![&quiet], ..Subject::default() };
        let all = judge(&[server, camera("V5.5.82 build 190120"), silent], Some(&known), 0);
        assert_eq!(all.dangers.iter().map(|d| (d.issue, d.device, d.port)).collect::<Vec<_>>(),
            [(Issue::Exploited, 2, 0), (Issue::Flaw, 1, 22), (Issue::Flaw, 1, 22)]);
        assert_eq!(all.weaknesses[0].flaw.number, "CVE-2021-36260");
        assert_eq!(all.weaknesses[1].fit, Fit::MaybeRepaired);
        assert_eq!(all.uncompared, [(3, 8000)]);
        // Without a version it is only a hint.
        let vague = judge(&[camera("")], Some(&known), 0);
        assert_eq!(vague.dangers[0].issue, Issue::Flaw);
        // Its page tells the version, even when nobody else does.
        let page = Service {
            products: vec![Product::new("Hikvision", "190120")],
            ..service(80, Kind::Web, &[Mark::ToSecure])
        };
        let told = Subject { services: vec![&page], ..camera("") };
        let told = judge(&[told], Some(&known), 0);
        assert_eq!(told.dangers.iter().map(|d| (d.issue, d.port)).collect::<Vec<_>>(),
            [(Issue::Exploited, 80)]);
        assert!(judge(&[camera("V5 build 210628")], Some(&known), 0).dangers.is_empty());
    }

    #[test]
    fn a_camera_has_each_weakness_once() {
        let text = "data\n2026-12-20\n\
            ds2cd2043firmware|<5.6|CVE-2021-36260|98|x|run|open|Command injection\n\
            hikvision|<210628|CVE-2021-36260|98|x|run|open|Command injection\n";
        let known = Known::read(text.into()).unwrap();
        let s = Subject {
            device: 2,
            vendor: "Hikvision",
            model: "DS-2CD2043",
            firmware: "V5.5.82 build 190120",
            ..Subject::default()
        };
        assert_eq!(judge(&[s], Some(&known), 0).weaknesses.len(), 1);
    }

    #[test]
    fn codes_are_read_back() {
        for issue in Issue::ALL {
            assert_eq!(Issue::from_code(issue.code()), Some(issue));
        }
    }
}
