//! What the user should look at after a scan.

use crate::device::State;
use crate::mac::Mac;
use crate::site::Site;
use std::collections::HashMap;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    High,
    Warning,
    Information,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A device marked "not allowed" is online.
    NotAllowed,
    /// The gateway's IP answers with another MAC address.
    GatewayChanged,
    NewDevice,
    /// An approved device is outside its allowed VLANs.
    WrongVlan,
    /// Another device uses an address that is some device's fixed IP.
    FixedIpTaken,
    /// Another device than before uses an address. Normal with DHCP.
    MacChanged,
    /// A device is at another port of a switch than before.
    Moved,
    /// A port receives many damaged packets.
    PortErrors,
    /// Several devices are behind a port that had none or one.
    HiddenSwitch,
    /// The line to another switch is down.
    LineDown,
    /// The VLANs of a line between switches are others than before.
    PortVlans,
    Firmware,
    /// A device can be attacked in a way that is really being used, or lets everybody in.
    Danger,
    /// A port for remote control or files is open that was not before.
    RiskyPort,
    /// The certificate of a service ends soon.
    Certificate,
    /// The day has come to which the user accepted a danger.
    AcceptedDue,
    /// Somebody hands out addresses who does not belong here. The detail is its gateway.
    DhcpServer,
    /// The range of the DHCP server is nearly used up. The detail is "used/all".
    DhcpRoom,
    /// The internet is slower than what was bought. The detail is "Mbps/plan".
    SlowInternet,
    /// The score of the site changed. The detail is "before/now".
    Score,
}

impl Kind {
    pub const ALL: [Kind; 20] = [
        Kind::NotAllowed,
        Kind::GatewayChanged,
        Kind::NewDevice,
        Kind::WrongVlan,
        Kind::FixedIpTaken,
        Kind::MacChanged,
        Kind::Moved,
        Kind::PortErrors,
        Kind::HiddenSwitch,
        Kind::LineDown,
        Kind::PortVlans,
        Kind::Firmware,
        Kind::Danger,
        Kind::RiskyPort,
        Kind::Certificate,
        Kind::AcceptedDue,
        Kind::DhcpServer,
        Kind::DhcpRoom,
        Kind::SlowInternet,
        Kind::Score,
    ];

    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            Kind::NotAllowed => "not_allowed",
            Kind::GatewayChanged => "gateway_changed",
            Kind::NewDevice => "new_device",
            Kind::WrongVlan => "wrong_vlan",
            Kind::FixedIpTaken => "fixed_ip_taken",
            Kind::MacChanged => "mac_changed",
            Kind::Moved => "moved",
            Kind::PortErrors => "port_errors",
            Kind::HiddenSwitch => "hidden_switch",
            Kind::LineDown => "line_down",
            Kind::PortVlans => "port_vlans",
            Kind::Firmware => "firmware",
            Kind::Danger => "danger",
            Kind::RiskyPort => "risky_port",
            Kind::Certificate => "certificate",
            Kind::AcceptedDue => "accepted_due",
            Kind::DhcpServer => "dhcp_server",
            Kind::DhcpRoom => "dhcp_room",
            Kind::SlowInternet => "slow_internet",
            Kind::Score => "score",
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            Kind::NotAllowed | Kind::GatewayChanged => Severity::High,
            Kind::HiddenSwitch | Kind::LineDown | Kind::Danger => Severity::High,
            Kind::DhcpServer => Severity::High,
            Kind::DhcpRoom | Kind::SlowInternet => Severity::Warning,
            Kind::RiskyPort | Kind::Certificate => Severity::Warning,
            Kind::NewDevice | Kind::WrongVlan | Kind::FixedIpTaken => Severity::Warning,
            Kind::Moved | Kind::PortErrors | Kind::PortVlans => Severity::Warning,
            Kind::MacChanged | Kind::Firmware | Kind::AcceptedDue => Severity::Information,
            Kind::Score => Severity::Information,
        }
    }
}

/// One host of the finished scan with the device it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub device: i64,
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    pub is_new: bool,
    pub state: State,
    pub allowed_vlans: Vec<u16>,
}

/// What was known before the scan.
#[derive(Debug, Default)]
pub struct Before {
    /// The MAC address that used each IP last.
    pub macs: HashMap<Ipv4Addr, Mac>,
    /// The device each fixed IP belongs to.
    pub fixed: HashMap<Ipv4Addr, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: Kind,
    pub device: i64,
    pub ip: Ipv4Addr,
    /// The earlier MAC address, or the number of the wrong VLAN. For the findings of switches: the
    /// port before (moved), the number (errors, devices), the other end (line), the VLANs taken
    /// away and added, with a tab between, or the version before. For dangers: the number of the
    /// weakness, or the end of the certificate in seconds since 1970.
    pub detail: String,
    /// The port, for the findings of switches. For dangers: the code of the issue, a colon, and
    /// the number of the port.
    pub place: String,
}

pub fn check(site: &Site, seen: &[Seen], before: &Before) -> Vec<Finding> {
    let mut out = Vec::new();
    for s in seen {
        let mut add = |kind, detail: String| {
            out.push(Finding { kind, device: s.device, ip: s.ip, detail, place: String::new() });
        };
        if s.state == State::NotAllowed {
            add(Kind::NotAllowed, String::new());
        }
        if s.is_new {
            add(Kind::NewDevice, String::new());
        }
        if s.state == State::Approved && !s.allowed_vlans.is_empty() {
            if let Some(vlan) = site.vlan_of(s.ip) {
                if !s.allowed_vlans.contains(&vlan.number) {
                    add(Kind::WrongVlan, vlan.number.to_string());
                }
            }
        }
        let Some(mac) = s.mac else { continue };
        let previous = before.macs.get(&s.ip).filter(|m| **m != mac);
        if site.gateway_ip == Some(s.ip) {
            if let Some(own) = site.gateway_mac.filter(|own| *own != mac) {
                add(Kind::GatewayChanged, own.to_string());
            }
        } else if before.fixed.get(&s.ip).is_some_and(|owner| *owner != s.device) {
            add(Kind::FixedIpTaken, String::new());
        } else if let Some(previous) = previous {
            add(Kind::MacChanged, previous.to_string());
        }
    }
    out
}
