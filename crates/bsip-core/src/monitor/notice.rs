//! What the user can be told, and when not to.

use crate::findings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    NewDevice,
    NotAllowed,
    /// A watched device is gone, and is back.
    Lost,
    /// The internet or the gateway is gone, and is back.
    Internet,
    /// The gateway answers with another MAC address.
    GatewayMac,
    FixedIpTaken,
    WrongVlan,
    Slow,
    /// A line between switches is down.
    LineDown,
    /// A switch that nobody knows is behind a port.
    NewSwitch,
    VlanChanged,
    Moved,
    PortErrors,
    /// A new danger that is critical.
    Danger,
    Certificate,
    RiskyPort,
    AcceptedDue,
    /// Somebody hands out addresses who does not belong here.
    DhcpServer,
    DhcpRoom,
    SlowInternet,
    Score,
}

impl Kind {
    pub const ALL: [Kind; 21] = [
        Kind::NewDevice,
        Kind::NotAllowed,
        Kind::Lost,
        Kind::Internet,
        Kind::GatewayMac,
        Kind::FixedIpTaken,
        Kind::WrongVlan,
        Kind::Slow,
        Kind::LineDown,
        Kind::NewSwitch,
        Kind::VlanChanged,
        Kind::Moved,
        Kind::PortErrors,
        Kind::Danger,
        Kind::Certificate,
        Kind::RiskyPort,
        Kind::AcceptedDue,
        Kind::DhcpServer,
        Kind::DhcpRoom,
        Kind::SlowInternet,
        Kind::Score,
    ];

    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            Kind::NewDevice => "new_device",
            Kind::NotAllowed => "not_allowed",
            Kind::Lost => "lost",
            Kind::Internet => "internet",
            Kind::GatewayMac => "gateway_mac",
            Kind::FixedIpTaken => "fixed_ip",
            Kind::WrongVlan => "wrong_vlan",
            Kind::Slow => "slow",
            Kind::LineDown => "line_down",
            Kind::NewSwitch => "new_switch",
            Kind::VlanChanged => "vlan_changed",
            Kind::Moved => "moved",
            Kind::PortErrors => "port_errors",
            Kind::Danger => "danger",
            Kind::Certificate => "certificate",
            Kind::RiskyPort => "risky_port",
            Kind::AcceptedDue => "accepted_due",
            Kind::DhcpServer => "dhcp_server",
            Kind::DhcpRoom => "dhcp_room",
            Kind::SlowInternet => "slow_internet",
            Kind::Score => "score",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.code() == code)
    }

    pub fn is_on_at_first(self) -> bool {
        use Kind::{AcceptedDue, Moved, PortErrors, Slow, WrongVlan};
        !matches!(self, WrongVlan | Slow | Moved | PortErrors | AcceptedDue)
    }

    /// What a finding of a scan is told as. Another MAC address with DHCP is not worth a notice.
    pub fn of(finding: findings::Kind) -> Option<Self> {
        match finding {
            findings::Kind::NotAllowed => Some(Kind::NotAllowed),
            findings::Kind::GatewayChanged => Some(Kind::GatewayMac),
            findings::Kind::NewDevice => Some(Kind::NewDevice),
            findings::Kind::WrongVlan => Some(Kind::WrongVlan),
            findings::Kind::FixedIpTaken => Some(Kind::FixedIpTaken),
            findings::Kind::HiddenSwitch => Some(Kind::NewSwitch),
            findings::Kind::LineDown => Some(Kind::LineDown),
            findings::Kind::PortVlans => Some(Kind::VlanChanged),
            findings::Kind::Moved => Some(Kind::Moved),
            findings::Kind::PortErrors => Some(Kind::PortErrors),
            findings::Kind::Danger => Some(Kind::Danger),
            findings::Kind::Certificate => Some(Kind::Certificate),
            findings::Kind::RiskyPort => Some(Kind::RiskyPort),
            findings::Kind::AcceptedDue => Some(Kind::AcceptedDue),
            findings::Kind::DhcpServer => Some(Kind::DhcpServer),
            findings::Kind::DhcpRoom => Some(Kind::DhcpRoom),
            findings::Kind::SlowInternet => Some(Kind::SlowInternet),
            findings::Kind::Score => Some(Kind::Score),
            findings::Kind::MacChanged | findings::Kind::Firmware => None,
        }
    }

    /// Is it found by the checks of the security?
    pub fn is_of_security(self) -> bool {
        use Kind::{AcceptedDue, Certificate, Danger, RiskyPort};
        matches!(self, AcceptedDue | Certificate | Danger | RiskyPort)
    }

    /// Is it found by the measurements of the tools and the assessment?
    pub fn is_of_assessment(self) -> bool {
        use Kind::{DhcpRoom, DhcpServer, Score, SlowInternet};
        matches!(self, DhcpRoom | DhcpServer | Score | SlowInternet)
    }

    /// Is it about switches, and needs them to be read?
    pub fn is_of_switches(self) -> bool {
        use Kind::{LineDown, Moved, NewSwitch, PortErrors, VlanChanged};
        matches!(self, LineDown | Moved | NewSwitch | PortErrors | VlanChanged)
    }
}

/// Is this minute of the day in the quiet hours? They may go over midnight. Two equal times mean
/// no quiet hours.
pub fn is_quiet(minute: u16, from: u16, to: u16) -> bool {
    if from <= to {
        (from..to).contains(&minute)
    } else {
        minute >= from || minute < to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_go_over_midnight() {
        let night = |m| is_quiet(m, 1_320, 360);
        assert!(night(1_320) && night(1_439) && night(0) && night(359));
        assert!(!night(360) && !night(1_319));
        assert!(is_quiet(700, 600, 800) && !is_quiet(800, 600, 800));
        assert!((0..1_440).all(|m| !is_quiet(m, 60, 60)));
    }

    #[test]
    fn codes_are_different() {
        for k in Kind::ALL {
            assert_eq!(Kind::from_code(k.code()), Some(k));
        }
    }
}
