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
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::NewDevice,
        Kind::NotAllowed,
        Kind::Lost,
        Kind::Internet,
        Kind::GatewayMac,
        Kind::FixedIpTaken,
        Kind::WrongVlan,
        Kind::Slow,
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
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.code() == code)
    }

    pub fn is_on_at_first(self) -> bool {
        !matches!(self, Kind::WrongVlan | Kind::Slow)
    }

    /// What a finding of a scan is told as. Another MAC address with DHCP is not worth a notice.
    pub fn of(finding: findings::Kind) -> Option<Self> {
        match finding {
            findings::Kind::NotAllowed => Some(Kind::NotAllowed),
            findings::Kind::GatewayChanged => Some(Kind::GatewayMac),
            findings::Kind::NewDevice => Some(Kind::NewDevice),
            findings::Kind::WrongVlan => Some(Kind::WrongVlan),
            findings::Kind::FixedIpTaken => Some(Kind::FixedIpTaken),
            findings::Kind::MacChanged => None,
        }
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
