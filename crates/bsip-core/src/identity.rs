//! Decides which known device a scanned host is.

use crate::mac::Mac;
use std::collections::HashMap;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    Known(i64),
    /// A device known only by this IP, which now shows its MAC address for the first time.
    Adopt(i64),
    New,
}

/// The devices of one site. Add them in the order they were last seen, oldest first.
#[derive(Debug, Default)]
pub struct Index {
    by_mac: HashMap<Mac, i64>,
    by_ip: HashMap<Ipv4Addr, i64>,
    without_mac: HashMap<Ipv4Addr, i64>,
}

impl Index {
    pub fn add(&mut self, device: i64, ip: Ipv4Addr, mac: Option<Mac>) {
        self.by_ip.insert(ip, device);
        match mac {
            Some(mac) => {
                self.by_mac.insert(mac, device);
                self.without_mac.remove(&ip);
            }
            None => {
                self.without_mac.insert(ip, device);
            }
        }
    }

    /// A known MAC address means the same device, whatever its IP is. Without a MAC address only
    /// the IP is left, so the device that had it last is taken.
    pub fn find(&self, ip: Ipv4Addr, mac: Option<Mac>) -> Match {
        match mac {
            Some(mac) => match (self.by_mac.get(&mac), self.without_mac.get(&ip)) {
                (Some(id), _) => Match::Known(*id),
                (None, Some(id)) => Match::Adopt(*id),
                (None, None) => Match::New,
            },
            None => self.by_ip.get(&ip).map_or(Match::New, |id| Match::Known(*id)),
        }
    }
}
