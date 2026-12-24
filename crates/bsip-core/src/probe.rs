//! What the scanner can ask a host. The real answers come from `win`, test answers from fakes.

use crate::identify::{Clue, Question, Told};
use crate::mac::Mac;
use std::net::Ipv4Addr;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingReply {
    pub rtt_ms: u32,
    pub ttl: u8,
}

/// Who answered a ping that may end on the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echo {
    Target,
    /// A router where the packet had made enough hops.
    Passed,
    /// Somebody says that the target cannot be reached.
    Refused,
}

/// Names of one host, by source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    pub dns: Option<String>,
    pub netbios: Option<String>,
    pub mdns: Option<String>,
    /// MAC address told by NetBIOS; the only source for hosts in other subnets.
    pub netbios_mac: Option<Mac>,
}

impl Names {
    /// The name to show when the user has not typed one.
    pub fn best(&self) -> Option<&str> {
        [&self.dns, &self.netbios, &self.mdns].into_iter().find_map(|n| n.as_deref())
    }
}

/// Every call blocks until there is an answer or the time is up.
pub trait Prober: Sync {
    /// True when ARP can reach the address.
    fn is_on_link(&self, ip: Ipv4Addr) -> bool;
    fn arp(&self, ip: Ipv4Addr) -> Option<Mac>;
    fn ping(&self, ip: Ipv4Addr, timeout: Duration) -> Option<PingReply>;
    /// True when the port accepts a connection. Sends no data.
    fn connects(&self, ip: Ipv4Addr, port: u16, timeout: Duration) -> bool;
    fn names(&self, ip: Ipv4Addr, timeout: Duration) -> Names;
    /// Only the name that the DNS server knows. Sends nothing to the host.
    fn dns_name(&self, _ip: Ipv4Addr, _timeout: Duration) -> Option<String> {
        None
    }
    /// A ping that ends after `ttl` hops: who answered, and after how many milliseconds.
    fn echo(&self, _ip: Ipv4Addr, _ttl: u8, _timeout: Duration) -> Option<(Ipv4Addr, f32, Echo)> {
        None
    }
    /// Asks everybody in the subnets of `hosts` once. Answers of others are left out.
    fn ask_all(&self, _hosts: &[Ipv4Addr], _timeout: Duration) -> Told {
        vec![]
    }
    /// Asks one host. Only reads, never logs in.
    fn ask(&self, _ip: Ipv4Addr, _question: &Question, _timeout: Duration) -> Vec<Clue> {
        vec![]
    }
}
