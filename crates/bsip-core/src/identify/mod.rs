//! What a device is. Everything it said is a clue; `conclude` weighs them.

pub mod ipp;
pub mod multicast;
mod rules;
pub mod smb;
pub mod web;

use crate::oui;
use crate::scan::Host;
use crate::text::clean;
use rules::{same_text, Rules};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Router,
    Switch,
    AccessPoint,
    Firewall,
    Computer,
    Server,
    Phone,
    Printer,
    /// Also a recorder.
    Camera,
    Nas,
    /// Also a media player.
    Tv,
    IpPhone,
    SmartHome,
    VirtualMachine,
    Other,
}

const KINDS: [(Kind, &str); 15] = [
    (Kind::Router, "router"),
    (Kind::Switch, "switch"),
    (Kind::AccessPoint, "ap"),
    (Kind::Firewall, "firewall"),
    (Kind::Computer, "computer"),
    (Kind::Server, "server"),
    (Kind::Phone, "phone"),
    (Kind::Printer, "printer"),
    (Kind::Camera, "camera"),
    (Kind::Nas, "nas"),
    (Kind::Tv, "tv"),
    (Kind::IpPhone, "ipphone"),
    (Kind::SmartHome, "smart"),
    (Kind::VirtualMachine, "vm"),
    (Kind::Other, "other"),
];

impl Kind {
    pub fn all() -> impl Iterator<Item = Kind> {
        KINDS.into_iter().map(|(kind, _)| kind)
    }

    /// The name in the rules and in the data file.
    pub fn code(self) -> &'static str {
        KINDS.iter().find(|(kind, _)| *kind == self).map_or("", |(_, code)| code)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        KINDS.iter().find(|(_, c)| *c == code).map(|(kind, _)| *kind)
    }

    /// True when `self` says more than `other` and both can be right.
    fn refines(self, other: Self) -> bool {
        use Kind::*;
        matches!(
            (self, other),
            (Server | Nas | VirtualMachine, Computer)
                // A NAS runs services and stores what cameras see.
                | (Nas, Server | Camera)
                | (Server | Nas, VirtualMachine)
                | (Firewall, Router)
                | (Router | Firewall, AccessPoint)
                | (Camera | Tv, SmartHome)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Confidence {
    /// Concluded from the maker, open ports and the like.
    Guess,
    /// A product name was recognised.
    Likely,
    /// The device says so in a field made for it.
    Confirmed,
}

/// Where a clue comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    WebTitle,
    WebServer,
    /// The name a web page gives when it asks for a password.
    WebRealm,
    /// The page to which the first page leads.
    WebGoto,
    Ssh,
    UpnpType,
    UpnpMaker,
    UpnpModel,
    UpnpName,
    UpnpSerial,
    MdnsService,
    MdnsMaker,
    MdnsModel,
    /// A printer that is offered; it may hang on a computer.
    MdnsPrinter,
    MdnsName,
    /// The number of a HomeKit category.
    MdnsCategory,
    MdnsSerial,
    MdnsFirmware,
    OnvifName,
    OnvifHardware,
    WsdType,
    /// The version of Windows, such as 10.0.22631.
    SmbVersion,
    SmbName,
    SmbDomain,
    IppModel,
    IppFirmware,
    // What the scan itself saw.
    Mac,
    MacVendor,
    RandomMac,
    Name,
    Port,
    Ttl,
    Gateway,
}

const FIELDS: [(Field, &str); 33] = [
    (Field::WebTitle, "web.title"),
    (Field::WebServer, "web.server"),
    (Field::WebRealm, "web.realm"),
    (Field::WebGoto, "web.goto"),
    (Field::Ssh, "ssh"),
    (Field::UpnpType, "upnp.type"),
    (Field::UpnpMaker, "upnp.maker"),
    (Field::UpnpModel, "upnp.model"),
    (Field::UpnpName, "upnp.name"),
    (Field::UpnpSerial, "upnp.serial"),
    (Field::MdnsService, "mdns.service"),
    (Field::MdnsMaker, "mdns.maker"),
    (Field::MdnsModel, "mdns.model"),
    (Field::MdnsPrinter, "mdns.printer"),
    (Field::MdnsName, "mdns.name"),
    (Field::MdnsCategory, "mdns.category"),
    (Field::MdnsSerial, "mdns.serial"),
    (Field::MdnsFirmware, "mdns.firmware"),
    (Field::OnvifName, "onvif.name"),
    (Field::OnvifHardware, "onvif.hardware"),
    (Field::WsdType, "wsd.type"),
    (Field::SmbVersion, "smb.version"),
    (Field::SmbName, "smb.name"),
    (Field::SmbDomain, "smb.domain"),
    (Field::IppModel, "ipp.model"),
    (Field::IppFirmware, "ipp.firmware"),
    (Field::Mac, "mac"),
    (Field::MacVendor, "mac.vendor"),
    (Field::RandomMac, "mac.random"),
    (Field::Name, "name"),
    (Field::Port, "port"),
    (Field::Ttl, "ttl"),
    (Field::Gateway, "gateway"),
];

enum States {
    Nothing,
    Vendor,
    Model,
    /// A model that starts with the maker.
    FullModel,
    Serial,
    Firmware,
}

impl Field {
    pub fn code(self) -> &'static str {
        FIELDS.iter().find(|(f, _)| *f == self).map_or("", |(_, code)| code)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        FIELDS.iter().find(|(_, c)| *c == code).map(|(field, _)| *field)
    }

    /// How sure the best conclusion from this field is.
    pub fn confidence(self) -> Confidence {
        use Field::*;
        match self {
            UpnpType | UpnpMaker | UpnpModel | UpnpSerial | MdnsMaker | MdnsModel
            | MdnsCategory | MdnsSerial | MdnsFirmware | OnvifName | OnvifHardware | WsdType
            | SmbVersion | IppModel | IppFirmware => Confidence::Confirmed,
            WebTitle | WebServer | WebRealm | WebGoto | Ssh | UpnpName | MdnsService
            | MdnsPrinter | MdnsName | SmbName | SmbDomain | Name => Confidence::Likely,
            Mac | MacVendor | RandomMac | Port | Ttl | Gateway => Confidence::Guess,
        }
    }

    /// True for what [`observed`] finds; the rest was told by the device.
    pub fn is_observed(self) -> bool {
        use Field::*;
        matches!(self, Mac | MacVendor | RandomMac | Name | Port | Ttl | Gateway)
    }

    fn states(self) -> States {
        use Field::*;
        match self {
            UpnpMaker | MdnsMaker | MacVendor => States::Vendor,
            UpnpModel | MdnsModel | OnvifHardware => States::Model,
            MdnsPrinter | IppModel => States::FullModel,
            UpnpSerial | MdnsSerial => States::Serial,
            MdnsFirmware | IppFirmware => States::Firmware,
            _ => States::Nothing,
        }
    }
}

/// Something a device said, or that the scan saw.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Clue {
    pub field: Field,
    pub text: String,
}

impl Clue {
    /// Nothing when no readable text is left.
    pub fn new(field: Field, text: &str) -> Option<Self> {
        Some(Self { field, text: clean(text)? })
    }
}

/// What a scan without questions says about a host.
pub fn observed(host: &Host, is_gateway: bool) -> Vec<Clue> {
    let mut out = vec![];
    let mut add = |field, text: &str| out.extend(Clue::new(field, text));
    if let Some(mac) = host.mac.or(host.names.netbios_mac) {
        add(Field::Mac, &mac.to_string());
        if let Some(vendor) = oui::vendor(mac) {
            add(Field::MacVendor, vendor);
        }
        // Some routers use such addresses too.
        if mac.is_randomised() && !is_gateway {
            add(Field::RandomMac, "yes");
        }
    }
    for name in [&host.names.dns, &host.names.netbios, &host.names.mdns].into_iter().flatten() {
        // The domain says nothing about the device.
        add(Field::Name, name.split('.').next().unwrap_or(name));
    }
    for port in &host.open_ports {
        add(Field::Port, &port.to_string());
    }
    if let Some(ping) = host.ping {
        // The value the device started with; every router on the way takes one off.
        let start = [32, 64, 128, 255].into_iter().find(|start| ping.ttl <= *start);
        add(Field::Ttl, &start.unwrap_or(255).to_string());
    }
    if is_gateway {
        add(Field::Gateway, "yes");
    }
    out.sort();
    out.dedup();
    out
}

/// One answer, and the clue that led to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<T> {
    pub value: T,
    /// Another answer that is just as likely.
    pub or: Option<T>,
    pub confidence: Confidence,
    pub clue: Clue,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Identity {
    pub kind: Option<Found<Kind>>,
    pub vendor: Option<Found<String>>,
    pub model: Option<Found<String>>,
    pub system: Option<Found<String>>,
    pub serial: Option<Found<String>>,
    pub firmware: Option<Found<String>>,
}

impl Identity {
    /// The clues that decided, without repeats, the most important first.
    pub fn reasons(&self) -> Vec<&Clue> {
        let kind = self.kind.iter().map(|f| &f.clue);
        let texts = [&self.model, &self.system, &self.vendor];
        let mut out: Vec<&Clue> = vec![];
        for clue in kind.chain(texts.into_iter().flatten().map(|f| &f.clue)) {
            if !out.contains(&clue) {
                out.push(clue);
            }
        }
        out
    }
}

/// How two answers of the same confidence go together.
enum Match {
    Keep,
    Replace,
    Differ,
}

fn kinds(a: &Kind, b: &Kind) -> Match {
    match () {
        _ if a == b || a.refines(*b) => Match::Keep,
        _ if b.refines(*a) => Match::Replace,
        _ => Match::Differ,
    }
}

/// A text that holds the other one says more: "Ubuntu Linux" and "Linux".
#[allow(clippy::ptr_arg)] // `choose` passes references to its own type.
fn texts(a: &String, b: &String) -> Match {
    let plain = |t: &str| {
        let letters = t.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect::<String>()
    };
    let (a, b) = (plain(a), plain(b));
    match () {
        _ if a.contains(&b) => Match::Keep,
        _ if b.contains(&a) => Match::Replace,
        _ => Match::Differ,
    }
}

/// Linux is the base of many systems, so the name of the other one says more.
fn systems(a: &String, b: &String) -> Match {
    match (a.as_str(), b.as_str()) {
        ("Linux", other) if !other.starts_with("Windows") => Match::Replace,
        (other, "Linux") if !other.starts_with("Windows") => Match::Keep,
        _ => texts(a, b),
    }
}

type Answers<T> = Vec<(T, Confidence, Clue)>;

fn choose<T: Clone>(answers: Answers<T>, compare: impl Fn(&T, &T) -> Match) -> Option<Found<T>> {
    let best = answers.iter().map(|(_, confidence, _)| *confidence).max()?;
    let mut answers = answers.into_iter().filter(|(_, confidence, _)| *confidence == best);
    let (value, confidence, clue) = answers.next()?;
    let mut found = Found { value, or: None, confidence, clue };
    for (value, _, clue) in answers {
        match compare(&found.value, &value) {
            Match::Keep => {}
            Match::Replace => (found.value, found.clue) = (value, clue),
            Match::Differ => found.or = Some(value),
        }
    }
    // An exact answer that came later may cover both.
    if let Some(or) = &found.or {
        if matches!(compare(&found.value, or), Match::Keep) {
            found.or = None;
        }
    }
    if found.or.is_some() {
        found.confidence = match found.confidence {
            Confidence::Confirmed => Confidence::Likely,
            Confidence::Likely => Confidence::Guess,
            Confidence::Guess => return None,
        };
    }
    Some(found)
}

/// Weighs all clues of one device. Without a good reason a part stays empty.
pub fn conclude(clues: &[Clue]) -> Identity {
    let rules = Rules::get();
    let ports: Vec<u16> = clues
        .iter()
        .filter(|c| c.field == Field::Port)
        .filter_map(|c| c.text.parse().ok())
        .collect();
    let mut kind: Answers<Kind> = vec![];
    let [mut vendor, mut model, mut system, mut serial, mut firmware]: [Answers<String>; 5] =
        Default::default();
    for clue in clues {
        let meaning = rules.read(clue, &ports).map(|(_, meaning)| meaning).unwrap_or_default();
        if meaning.ignore {
            continue;
        }
        let stated = clue.field.confidence();
        let sure = stated.min(meaning.at_most.unwrap_or(stated));
        kind.extend(meaning.kind.map(|k| (k, sure, clue.clone())));
        system.extend(meaning.system.map(|s| (s, sure, clue.clone())));
        let mut by_rule = (meaning.vendor, meaning.model);
        let say = |list: &mut Answers<String>, text: &str| {
            if !text.is_empty() {
                list.push((text.to_string(), stated, clue.clone()));
            }
        };
        match clue.field.states() {
            States::Nothing => {}
            States::Vendor if by_rule.0.is_none() => say(&mut vendor, &rules.vendor(&clue.text)),
            States::Model | States::FullModel if by_rule.1.is_none() => {
                let (maker, rest) = rules.split_vendor(&clue.text);
                say(&mut model, rest);
                if let (Some(maker), None) = (maker, &by_rule.0) {
                    say(&mut vendor, maker);
                }
            }
            States::Vendor | States::Model | States::FullModel => {}
            States::Serial => say(&mut serial, &clue.text),
            States::Firmware => say(&mut firmware, &clue.text),
        }
        vendor.extend(by_rule.0.take().map(|v| (v, sure, clue.clone())));
        model.extend(by_rule.1.take().map(|m| (m, sure, clue.clone())));
    }
    let vendor = choose(vendor, texts);
    let model = choose(model, texts).filter(|m| {
        // "Hikvision" alone is a maker, not a model.
        !vendor.as_ref().is_some_and(|v| same_text(&v.value, &m.value))
    });
    Identity {
        kind: choose(kind, kinds),
        vendor,
        model,
        system: choose(system, systems),
        serial: choose(serial, texts),
        firmware: choose(firmware, texts),
    }
}

/// The short name of a maker: "Hewlett Packard" is "HP".
pub fn short_vendor(name: &str) -> String {
    Rules::get().vendor(name)
}

/// Ports that never get any data: printers print what arrives there.
pub fn is_silent(port: u16) -> bool {
    matches!(port, 515 | 9100..=9107)
}

/// One question to one device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// Names, models and services over mDNS, asked directly.
    Mdns,
    Web { port: u16 },
    /// The UPnP description at the address that the device announced.
    Upnp { port: u16, path: String },
    Ssh,
    Smb,
    Ipp,
}

/// What a device answered to a question that went to everybody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Clue(Clue),
    Upnp { port: u16, path: String },
}

/// Ports where a web page is likely, and whether it is encrypted.
pub const WEB_PORTS: [(u16, bool); 11] = [
    (80, false),
    (443, true),
    (8080, false),
    (8443, true),
    (8000, false),
    (8081, false),
    (8888, false),
    (5000, false),
    (5001, true),
    (8006, true),
    (10000, true),
];

/// What to ask a host with these open ports.
pub fn questions(open_ports: &[u16], upnp: Vec<(u16, String)>) -> Vec<Question> {
    let mut out = vec![Question::Mdns];
    let web = WEB_PORTS.iter().filter(|(port, _)| open_ports.contains(port));
    out.extend(web.map(|(port, _)| Question::Web { port: *port }));
    for (port, question) in [(22, Question::Ssh), (445, Question::Smb), (631, Question::Ipp)] {
        if open_ports.contains(&port) {
            out.push(question);
        }
    }
    let upnp = upnp.into_iter().filter(|(port, _)| !is_silent(*port));
    out.extend(upnp.map(|(port, path)| Question::Upnp { port, path }));
    out
}

/// The part of an answer that belongs to one device.
pub type Told = Vec<(Ipv4Addr, Heard)>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{Names, PingReply};

    fn clue(field: &str, text: &str) -> Clue {
        Clue::new(Field::from_code(field).unwrap(), text).unwrap()
    }

    fn about(clues: &[(&str, &str)]) -> Identity {
        conclude(&clues.iter().map(|(f, t)| clue(f, t)).collect::<Vec<_>>())
    }

    /// Type, maker, model and system in one line.
    fn short(identity: &Identity) -> String {
        let text = |f: &Option<Found<String>>| f.as_ref().map_or("-".into(), |f| f.value.clone());
        let kind = identity.kind.as_ref().map_or("-".into(), |f| {
            let or = f.or.map_or(String::new(), |or| format!(" or {or:?}"));
            format!("{:?}{or} {:?}", f.value, f.confidence)
        });
        let Identity { vendor, model, system, .. } = identity;
        format!("{kind}, {}, {}, {}", text(vendor), text(model), text(system))
    }

    /// Reads every sample with all rules, so a rule that never gets a chance is found too.
    #[test]
    fn every_rule_reads_its_samples() {
        let mut wrong = vec![];
        let rules = Rules::get();
        assert!(rules.all.len() > 200);
        for rule in &rules.all {
            assert!(!rule.samples[0].is_empty(), "line {} has no sample", rule.line);
            for sample in &rule.samples {
                let (text, model) = match sample.split_once(" => ") {
                    Some((text, model)) => (text, Some(model.to_string())),
                    None => (*sample, None),
                };
                for field in rule.fields() {
                    let clue = Clue { field: *field, text: text.into() };
                    let read = rules.read(&clue, &rule.ports);
                    let Some((by, meaning)) = read else {
                        wrong.push(format!("line {}: “{text}” is not read", rule.line));
                        continue;
                    };
                    if by.line != rule.line || meaning.model != model {
                        let line = rule.line;
                        let by = by.line;
                        wrong.push(format!("line {line}: “{text}” read by {by} {meaning:?}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn devices_from_the_drawings_are_recognised() {
        for (clues, expected) in [
            (
                &[("upnp.type", "urn:schemas-upnp-org:device:InternetGatewayDevice:1"),
                    ("upnp.maker", "DrayTek Corp."), ("upnp.model", "Vigor2927"),
                    ("mac.vendor", "DrayTek Corp."), ("gateway", "yes")][..],
                "Router Confirmed, DrayTek, Vigor2927, -",
            ),
            (
                &[("web.title", "CBS350-24P"), ("mac.vendor", "Cisco Systems, Inc")],
                "Switch Likely, Cisco, CBS350-24P, -",
            ),
            (
                &[("smb.version", "10.0.20348"), ("port", "135"), ("port", "3389"),
                    ("mac", "00:15:5D:01:02:03"), ("ttl", "128")],
                "Server Confirmed, Microsoft, -, Windows Server 2022",
            ),
            (
                &[("mdns.maker", "Synology"), ("mdns.model", "DS923+"), ("mdns.model", "Xserve"),
                    ("mac.vendor", "Synology Incorporated"), ("port", "5432")],
                "Nas Confirmed, Synology, DS923+, DSM",
            ),
            (
                &[("onvif.name", "HIKVISION DS-2CD2143G2-I"), ("onvif.hardware", "DS-2CD2143G2-I"),
                    ("web.goto", "/doc/page/login.asp?_1"), ("port", "554")],
                "Camera Confirmed, Hikvision, DS-2CD2143G2-I, -",
            ),
            (
                &[
                    ("ipp.model", "HP LaserJet M404dn"),
                    ("web.title", "HP LaserJet M404dn  10.0.0.5"),
                    ("mac.vendor", "Hewlett Packard"),
                    ("port", "9100"),
                ],
                "Printer Confirmed, HP, LaserJet M404dn, -",
            ),
            (&[("mac.random", "yes")], "Phone Guess, -, -, -"),
            (
                &[("name", "TL-WA1201"), ("mac.vendor", "TP-LINK TECHNOLOGIES CO.,LTD.")],
                "AccessPoint Likely, TP-Link, TL-WA1201, -",
            ),
            (
                &[("name", "ESP_3F91A2"), ("mac.vendor", "Espressif Inc.")],
                "SmartHome Likely, Espressif, -, -",
            ),
            (
                &[("upnp.type", "urn:samsung.com:device:RemoteControlReceiver:1"),
                    ("upnp.maker", "Samsung Electronics"), ("upnp.model", "QA55Q60")],
                "Tv Confirmed, Samsung, QA55Q60, -",
            ),
        ] {
            assert_eq!(short(&about(clues)), expected);
        }
    }

    #[test]
    fn answers_that_disagree_are_less_sure() {
        let router = ("web.title", "RouterOS");
        let both = about(&[router, ("name", "TL-SG108E")]);
        let kind = both.kind.unwrap();
        assert_eq!((kind.value, kind.or), (Kind::Router, Some(Kind::Switch)));
        assert_eq!(kind.confidence, Confidence::Guess);
        assert_eq!(both.vendor.unwrap().or.as_deref(), Some("TP-Link"));
        // Two guesses that disagree are no answer.
        assert_eq!(about(&[("port", "9100"), ("port", "554")]).kind, None);
        assert_eq!(about(&[]), Identity::default());
    }

    #[test]
    fn the_more_exact_answer_wins() {
        let kind = |clues: &[(&str, &str)]| about(clues).kind.map(|f| (f.value, f.or));
        assert_eq!(kind(&[("gateway", "yes"), ("mac.vendor", "Fortinet, Inc.")]),
            Some((Kind::Firewall, None)));
        assert_eq!(kind(&[("mac", "52:54:00:12:34:56"), ("port", "135"), ("port", "1433")]),
            Some((Kind::Server, None)));
        // Linux is what most of these systems are made of.
        for title in ["OpenWrt - LuCI", "airOS"] {
            let found = about(&[("ssh", "SSH-2.0-dropbear"), ("web.title", title)]);
            let system = found.system.unwrap();
            assert!(title.contains(&system.value), "{}", system.value);
            assert_eq!((system.or, system.confidence), (None, Confidence::Likely));
        }
    }

    /// A program that manages devices of a maker runs on the hardware of another one.
    #[test]
    fn a_program_does_not_name_the_device() {
        let nas = [("mac.vendor", "Synology Incorporated"), ("port", "554"), ("port", "8443")];
        for title in ["UniFi Network", "Omada Controller", "Home Assistant", "3CX"] {
            let mut clues = nas.to_vec();
            clues.push(("web.title", title));
            assert_eq!(short(&about(&clues)), "Nas Guess, Synology, -, -", "{title}");
        }
    }

    #[test]
    fn devices_of_a_real_network_are_recognised() {
        for (clues, expected) in [
            (
                &[("mac.vendor", "Proxmox Server Solutions GmbH"),
                    ("ssh", "SSH-2.0-OpenSSH_9.6p1 Ubuntu-3ubuntu13.20")][..],
                "VirtualMachine Guess, Proxmox, -, Ubuntu Linux",
            ),
            (
                &[("mac.vendor", "Ubiquiti Inc"), ("web.title", "UISP Router")],
                "Router Likely, Ubiquiti, UISP Router, -",
            ),
            (
                &[("gateway", "yes"), ("ssh", "SSH-2.0-dropbear"), ("web.goto", "/cgi-bin/luci/")],
                "Router Likely, -, -, OpenWrt",
            ),
        ] {
            assert_eq!(short(&about(clues)), expected);
        }
    }

    #[test]
    fn a_computer_that_shares_a_printer_is_a_computer() {
        let mac = about(&[
            ("mdns.model", "Mac14,3"),
            ("mdns.printer", "Brother HL-L2350DW series"),
            ("mdns.service", "_ipp._tcp"),
        ]);
        assert_eq!(short(&mac), "Computer Confirmed, Apple, Mac14,3, macOS");
    }

    #[test]
    fn reasons_name_each_clue_once() {
        let found = about(&[("web.title", "TL-WA1201"), ("mac.vendor", "TP-LINK TECHNOLOGIES")]);
        assert_eq!(found.reasons(), [&clue("web.title", "TL-WA1201")]);
    }

    #[test]
    fn what_a_scan_saw_becomes_clues() {
        let mut host = Host {
            ip: [10, 0, 0, 5].into(),
            mac: "D6:3A:91:0C:5E:22".parse().ok(),
            arp: true,
            ping: Some(PingReply { rtt_ms: 1, ttl: 127 }),
            tcp: None,
            open_ports: vec![22],
            names: Names { dns: Some("pc-1.firma.example".into()), ..Names::default() },
        };
        let texts = |host: &Host, gateway| {
            let clues = observed(host, gateway);
            assert!(clues.iter().all(|c| c.field.is_observed()));
            clues.iter().map(|c| format!("{} {}", c.field.code(), c.text)).collect::<Vec<_>>()
        };
        assert_eq!(
            texts(&host, false),
            ["mac D6:3A:91:0C:5E:22", "mac.random yes", "name pc-1", "port 22", "ttl 128"]
        );
        assert!(!texts(&host, true).contains(&"mac.random yes".to_string()));
        host.mac = "00:1D:AA:01:02:03".parse().ok();
        assert!(texts(&host, false).contains(&"mac.vendor DrayTek Corp.".to_string()));
    }

    #[test]
    fn printers_are_never_sent_data() {
        let all: Vec<u16> = (1..=u16::MAX).collect();
        let upnp = vec![(9100, "/a".to_string()), (515, "/a".into()), (80, "/b".into())];
        let questions = questions(&all, upnp);
        assert!(questions.iter().all(|q| match q {
            Question::Web { port } | Question::Upnp { port, .. } => !is_silent(*port),
            _ => true,
        }));
        assert_eq!(questions.len(), 1 + WEB_PORTS.len() + 3 + 1);
    }

    #[test]
    fn every_code_is_read_back() {
        for (field, code) in FIELDS {
            assert_eq!((Field::from_code(code), field.code()), (Some(field), code));
        }
        assert_eq!(Kind::all().filter(|k| KINDS.iter().any(|(kind, _)| kind == k)).count(), 15);
    }
}
