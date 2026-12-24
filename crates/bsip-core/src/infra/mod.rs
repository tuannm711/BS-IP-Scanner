//! Switches and routers: what they tell, how they hang together, and what is wrong with it.
//! Nothing here waits for the network but [`read::read`], and nothing keeps data.

pub mod change;
pub mod map;
pub mod read;
pub mod review;

use crate::mac::Mac;
use std::collections::BTreeMap;
use std::net::Ipv4Addr;

/// What a device says about itself. Empty texts mean that it does not say it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub description: String,
    pub contact: String,
    pub place: String,
    /// Seconds since it was turned on.
    pub uptime: i64,
    pub maker: String,
    pub model: String,
    pub serial: String,
    pub firmware: String,
    /// Power over Ethernet in watts: used, and the most it can give.
    pub power: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Port {
    /// The number the device gives it (ifIndex).
    pub index: u32,
    pub name: String,
    /// The text an administrator gave it.
    pub text: String,
    pub up: bool,
    /// False when an administrator turned it off.
    pub enabled: bool,
    /// Megabits per second; 0 when nothing is connected or it does not say.
    pub speed: u32,
    /// The fastest it could do.
    pub fastest: Option<u32>,
    /// Damaged packets since the counter began.
    pub errors: i64,
    /// The VLAN of packets without a number.
    pub native: Option<u16>,
    /// The VLANs whose packets carry their number.
    pub tagged: Vec<u16>,
    /// The port that stands for the group this one is in.
    pub group: Option<u32>,
    /// It feeds a device now.
    pub feeds: Option<bool>,
    /// In milliwatts.
    pub power: Option<u32>,
}

impl Port {
    pub fn carries(&self, vlan: u16) -> bool {
        self.native == Some(vlan) || self.tagged.contains(&vlan)
    }

    /// All its VLANs in order.
    pub fn vlans(&self) -> Vec<u16> {
        let mut all: Vec<u16> = self.native.iter().chain(&self.tagged).copied().collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Slower than both ends could do, as far as this end knows.
    pub fn is_slow(&self) -> bool {
        self.up && self.speed > 0 && self.speed <= 100 && self.fastest.is_some_and(|f| f >= 1_000)
    }
}

/// A MAC address in the table of a switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Learned {
    pub mac: Mac,
    pub port: u32,
    pub vlan: Option<u16>,
}

/// Another device that introduced itself at a port (LLDP or CDP).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Neighbour {
    pub port: u32,
    pub name: String,
    pub mac: Option<Mac>,
    pub ip: Option<Ipv4Addr>,
    /// The name of its own port.
    pub far_port: String,
    pub model: String,
}

/// Everything one device told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reading {
    pub about: About,
    /// Sockets only: no VLAN interfaces and no groups.
    pub ports: Vec<Port>,
    pub vlans: BTreeMap<u16, String>,
    pub learned: Vec<Learned>,
    pub near: Vec<Neighbour>,
    /// Its own MAC addresses.
    pub own: Vec<Mac>,
    /// Its own addresses with the length of the network part.
    pub addresses: Vec<(Ipv4Addr, u8)>,
    /// Which MAC address it knows for an address.
    pub arp: Vec<(Ipv4Addr, Mac)>,
}

impl Reading {
    pub fn port(&self, index: u32) -> Option<&Port> {
        self.ports.iter().find(|p| p.index == index)
    }

    /// Does it pass packets on between its ports, and say so?
    pub fn is_switch(&self) -> bool {
        !self.learned.is_empty()
    }

    /// Does it tell the VLANs of its ports at all?
    pub fn knows_vlans(&self) -> bool {
        self.ports.iter().any(|p| p.native.is_some() || !p.tagged.is_empty())
    }
}
