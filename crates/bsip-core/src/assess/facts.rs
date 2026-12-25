//! What the checks look at. The app collects it from the database; None means that nobody
//! measured it.

use super::wiring::Wiring;
use crate::identify::Kind;
use crate::security::judge::Issue;
use std::net::Ipv4Addr;

/// A device that was there at the last scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: i64,
    pub ip: Ipv4Addr,
    pub kind: Option<Kind>,
    pub has_name: bool,
    pub is_unknown: bool,
    pub is_banned: bool,
    pub fixed_ip: Option<Ipv4Addr>,
    /// The VLAN, or when no switch and no site tells it, the first three numbers of the address.
    pub net: u32,
}

/// How a target was reached in the last 30 days.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Presence {
    /// None for the gateway and the internet.
    pub device: Option<i64>,
    pub kind: Option<Kind>,
    /// From 0 to 1.
    pub share: f64,
    pub average_ms: Option<f32>,
    pub outages: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Watching {
    pub gateway: Option<Presence>,
    pub internet: Option<Presence>,
    pub devices: Vec<Presence>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Search {
    /// Servers that do not belong here: the device, when it is known.
    pub strangers: Vec<Option<i64>>,
    pub servers: usize,
}

/// The range that is handed out, and how many of its addresses are used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub first: Ipv4Addr,
    pub last: Ipv4Addr,
    pub used: usize,
}

/// Of the last measurement that is not too old.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Line {
    pub down: f32,
    pub delay: Option<f32>,
    pub busy: Option<f32>,
    pub loss: Option<f32>,
    pub plan: Option<f32>,
    pub time: i64,
}

/// What the profile says, without any of its texts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Papers {
    /// Switches and gateways without a file, and without a login.
    pub without_config: Vec<i64>,
    pub without_login: Vec<i64>,
    pub gear: usize,
    pub has_provider: bool,
    pub contacts: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// Every danger with its device. None when the security was never checked.
    pub dangers: Option<Vec<(Issue, i64)>>,
    /// Empty when there was no scan.
    pub members: Vec<Member>,
    pub wiring: Option<Wiring>,
    pub watching: Option<Watching>,
    pub search: Option<Search>,
    pub room: Option<Room>,
    /// Devices of which another one took the address in the last 30 days.
    pub conflicts: Vec<i64>,
    pub line: Option<Line>,
    /// The slower direction between two computers, and when.
    pub floors: Option<(f32, i64)>,
    /// None while the profile is locked, or there is none.
    pub papers: Option<Papers>,
    /// VLANs of the switches, and how many of them have a name and a subnet at the site.
    pub vlans: Option<(usize, usize)>,
    /// Days since the last backup of the profiles. None when there never was one.
    pub backup: Option<i64>,
    pub has_profiles: bool,
}
