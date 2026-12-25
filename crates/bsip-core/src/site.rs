//! A place whose network is scanned. Data of two sites never mixes.

use crate::mac::Mac;
use crate::target::{bounds, parse_targets, TargetError, MAX_ADDRESSES};
use std::collections::BTreeSet;
use std::net::Ipv4Addr;

/// Addresses to scan and to leave alone, as the user typed them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Range {
    pub include: String,
    pub exclude: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Vlan {
    pub number: u16,
    pub name: String,
    pub subnet: String,
    pub purpose: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Site {
    /// 0 until the site is saved.
    pub id: i64,
    /// A random number that no other site ever gets. Ids are given again after a deletion.
    pub key: i64,
    pub name: String,
    pub notes: String,
    pub gateway_ip: Option<Ipv4Addr>,
    pub gateway_mac: Option<Mac>,
    pub ranges: Vec<Range>,
    pub vlans: Vec<Vlan>,
}

/// Is the computer at this site now?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Here,
    Elsewhere,
    /// The gateway MAC address is unknown, or it is one that other networks have as well.
    Unclear,
}

impl Site {
    /// All addresses of all ranges, sorted. An exclusion counts only for its own range.
    pub fn targets(&self) -> Result<Vec<Ipv4Addr>, TargetError> {
        let mut all = BTreeSet::new();
        for range in &self.ranges {
            all.extend(parse_targets(&range.include, &range.exclude)?);
        }
        match all.len() {
            0 => Err(TargetError::Empty),
            n if n > MAX_ADDRESSES => Err(TargetError::TooMany),
            _ => Ok(all.into_iter().collect()),
        }
    }

    /// The VLAN whose subnet holds the address; the smallest subnet wins. This is only derived
    /// from the address, not read from a switch.
    pub fn vlan_of(&self, ip: Ipv4Addr) -> Option<&Vlan> {
        let ip = u32::from(ip);
        self.vlans
            .iter()
            .filter_map(|v| bounds(v.subnet.trim()).ok().map(|(first, last)| (v, first, last)))
            .filter(|(_, first, last)| (*first..=*last).contains(&ip))
            .min_by_key(|(_, first, last)| last - first)
            .map(|(v, _, _)| v)
    }

    /// Compares the gateway of the network the computer is in with the one of the site.
    pub fn presence(&self, gateway_mac: Option<Mac>) -> Presence {
        match (self.gateway_mac, gateway_mac) {
            (Some(own), Some(now)) if own != now => Presence::Elsewhere,
            (Some(own), Some(_)) if !own.is_virtual_router() => Presence::Here,
            _ => Presence::Unclear,
        }
    }
}
