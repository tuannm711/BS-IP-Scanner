//! Network adapters of this computer.

use crate::mac::Mac;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub mac: Option<Mac>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
}

impl Adapter {
    /// True when ARP can reach `ip`. VPN adapters have no MAC address and do not use ARP.
    pub fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        self.mac.is_some() && self.contains(ip)
    }

    /// True when `ip` is in the subnet of this adapter.
    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        let mask = u32::MAX.checked_shl(32 - u32::from(self.prefix)).unwrap_or(0);
        u32::from(ip) & mask == u32::from(self.ip) & mask
    }
}
