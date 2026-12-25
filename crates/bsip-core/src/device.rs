//! A device the app remembers.

use crate::identify::Kind;
use crate::mac::Mac;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum State {
    #[default]
    Unknown,
    Approved,
    /// The user does not want it here. The app reports it but does not block it.
    NotAllowed,
}

/// What the user typed about a device. A scan never changes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub name: String,
    /// The type, when the user knows better than the app.
    pub kind: Option<Kind>,
    pub owner: String,
    pub location: String,
    pub notes: String,
    /// Empty means any VLAN.
    pub allowed_vlans: Vec<u16>,
    pub fixed_ip: Option<Ipv4Addr>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: i64,
    /// Without a MAC address the device is known only by its IP, so its identity is uncertain.
    pub mac: Option<Mac>,
    pub ip: Ipv4Addr,
    /// The best name the network told.
    pub network_name: Option<String>,
    pub state: State,
    pub details: Details,
    /// Seconds since 1970.
    pub first_seen: i64,
    pub last_seen: i64,
    /// When it last said what it is.
    pub identified: Option<i64>,
}

impl Device {
    /// The name to show: the user's, then the one from the network.
    pub fn name(&self) -> Option<&str> {
        let typed = Some(self.details.name.as_str()).filter(|n| !n.is_empty());
        typed.or(self.network_name.as_deref())
    }
}
