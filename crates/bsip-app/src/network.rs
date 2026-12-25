//! The network this computer is in. A trait, so that tests and the demonstration need no network.

use bsip_core::mac::Mac;
use bsip_core::infra::read::read;
use bsip_core::dhcp::{Offer, CLIENT_PORT, SERVER_PORT};
use bsip_core::infra::Reading;
use bsip_core::net::Adapter;
use bsip_core::probe::Prober;
use bsip_core::scan::StopFlag;
use bsip_core::site::{Presence, Site};
use bsip_core::speed::{Partner, Progress, Speed, Trouble as SpeedTrouble};
use bsip_core::win::inspect::{inspect, Manner, Outcome};
use bsip_core::win::speed::{self, Host, HostNews};
use bsip_core::snmp::{self, Limits, Login, Session, Trouble, Udp};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

/// How long to wait for servers that hand out addresses.
pub const SEARCH: Duration = Duration::from_secs(10);

/// What the computer that waits for another one tells.
#[derive(Debug, Clone, PartialEq)]
pub enum Waiting {
    /// The code that the other one needs.
    Code(String),
    Came(Partner),
}

pub type Pair = Result<(Partner, Speed), SpeedTrouble>;

pub trait Network: Send + Sync {
    fn adapters(&self) -> io::Result<Vec<Adapter>>;
    fn prober(&self) -> io::Result<Box<dyn Prober + Send>>;
    /// Everything a switch or router tells over SNMP. A network of tests has none that answers.
    fn read(&self, _: Ipv4Addr, _: Login, _: &StopFlag) -> Result<Reading, Trouble> {
        Err(Trouble::Silent)
    }
    /// Asks an open port what it is. In a network of tests every port is closed.
    fn inspect(&self, _: Ipv4Addr, _: u16, _: Manner) -> Outcome {
        Outcome::Closed
    }
    /// Who hands out addresses in the network of this adapter? In a network of tests nobody.
    fn offers(&self, _: &Adapter, _: &StopFlag) -> io::Result<Vec<Offer>> {
        Ok(vec![])
    }
    /// Measures the internet. A network of tests has none.
    fn internet(&self, _: &StopFlag, _: &dyn Fn(Progress)) -> Result<Speed, SpeedTrouble> {
        Err(SpeedTrouble::NoAnswer)
    }
    /// Measures with the computer that waits at this address with this code.
    fn measure_with(&self, _: Ipv4Addr, _: &str, _: &StopFlag, _: &dyn Fn(Progress)) -> Pair {
        Err(SpeedTrouble::NoAnswer)
    }
    /// Waits at this address until another computer has measured.
    fn wait_for(&self, _: Ipv4Addr, _: &StopFlag, _: &(dyn Fn(Waiting) + Sync)) -> Pair {
        Err(SpeedTrouble::Busy)
    }
}

pub struct WindowsNetwork;

impl Network for WindowsNetwork {
    fn adapters(&self) -> io::Result<Vec<Adapter>> {
        bsip_core::win::adapters()
    }

    fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
        Ok(Box::new(bsip_core::win::WindowsProber::new()?))
    }

    fn read(&self, ip: Ipv4Addr, login: Login, stop: &StopFlag) -> Result<Reading, Trouble> {
        let wire = Udp::new(ip, snmp::PORT).map_err(|_| Trouble::Silent)?;
        read(&mut Session::new(wire, login, Limits::default(), stop.clone()))
    }

    fn inspect(&self, ip: Ipv4Addr, port: u16, manner: Manner) -> Outcome {
        inspect(ip, port, manner)
    }

    fn offers(&self, adapter: &Adapter, stop: &StopFlag) -> io::Result<Vec<Offer>> {
        let Some(mac) = adapter.mac else { return Ok(vec![]) };
        let own = SocketAddrV4::new(adapter.ip, CLIENT_PORT);
        let to = SocketAddrV4::new(Ipv4Addr::BROADCAST, SERVER_PORT);
        bsip_core::win::dhcp::offers(own, mac, to, SEARCH, stop)
    }

    fn internet(
        &self,
        stop: &StopFlag,
        tell: &dyn Fn(Progress),
    ) -> Result<Speed, SpeedTrouble> {
        speed::internet(stop, tell)
    }

    fn measure_with(
        &self,
        ip: Ipv4Addr,
        code: &str,
        stop: &StopFlag,
        tell: &dyn Fn(Progress),
    ) -> Pair {
        speed::measure_with(ip, code, stop, tell)
    }

    fn wait_for(&self, own: Ipv4Addr, stop: &StopFlag, tell: &(dyn Fn(Waiting) + Sync)) -> Pair {
        let host = Host::open(own, speed::PORT)?;
        tell(Waiting::Code(host.code.clone()));
        host.run(speed::VALID, &speed::own_name(), stop, &|HostNews::Came(partner)| {
            tell(Waiting::Came(partner));
        })
    }
}

/// An adapter and the MAC address of its gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub adapter: Adapter,
    pub gateway_mac: Option<Mac>,
}

impl Connection {
    /// The subnet, such as `192.168.1.0/24`.
    pub fn subnet(&self) -> String {
        let (ip, prefix) = (u32::from(self.adapter.ip), u32::from(self.adapter.prefix));
        let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
        format!("{}/{prefix}", Ipv4Addr::from(ip & mask))
    }
}

/// Asks the gateway of every adapter for its MAC address. Takes some seconds when one is silent.
pub fn connections(network: &dyn Network) -> io::Result<Vec<Connection>> {
    let prober = network.prober()?;
    let mut all: Vec<Connection> = network
        .adapters()?
        .into_iter()
        .map(|adapter| {
            let gateway = adapter.gateway.filter(|g| adapter.is_on_link(*g));
            Connection { gateway_mac: gateway.and_then(|g| prober.arp(g)), adapter }
        })
        .collect();
    // The network with a gateway is the one people mean.
    all.sort_by_key(|c| (c.gateway_mac.is_none(), c.adapter.gateway.is_none()));
    Ok(all)
}

/// Is the computer at this site? It is when any of its networks belongs to the site.
pub fn presence(site: &Site, connections: &[Connection]) -> Presence {
    let all: Vec<_> = connections.iter().map(|c| site.presence(c.gateway_mac)).collect();
    [Presence::Here, Presence::Elsewhere]
        .into_iter()
        .find(|p| all.contains(p))
        .unwrap_or(Presence::Unclear)
}

/// The site the computer is at now.
pub fn site_here<'a>(sites: &'a [Site], connections: &[Connection]) -> Option<&'a Site> {
    sites.iter().find(|s| presence(s, connections) == Presence::Here)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(ip: [u8; 4], prefix: u8, gateway_mac: Option<u8>) -> Connection {
        let adapter = Adapter {
            name: "Ethernet".into(),
            ip: ip.into(),
            prefix,
            mac: None,
            gateway: None,
            dns: vec![],
            dhcp: None,
            wireless: false,
        };
        Connection { adapter, gateway_mac: gateway_mac.map(|n| Mac([0, 0, 0, 0, 1, n])) }
    }

    #[test]
    fn the_subnet_of_an_adapter() {
        assert_eq!(connection([192, 168, 1, 37], 24, None).subnet(), "192.168.1.0/24");
        assert_eq!(connection([10, 10, 3, 200], 22, None).subnet(), "10.10.0.0/22");
        assert_eq!(connection([10, 1, 2, 3], 0, None).subnet(), "0.0.0.0/0");
        assert_eq!(connection([10, 1, 2, 3], 32, None).subnet(), "10.1.2.3/32");
    }

    #[test]
    fn one_matching_network_is_enough() {
        let mac = |n| Some(Mac([0, 0, 0, 0, 1, n]));
        let site = |id, n| Site { id, gateway_mac: mac(n), ..Site::default() };
        let sites = [site(1, 1), site(2, 2)];
        let vpn = connection([10, 0, 0, 1], 24, None);
        let lan = connection([192, 168, 1, 5], 24, Some(2));
        let both = [vpn.clone(), lan];
        assert_eq!(presence(&sites[0], &both), Presence::Elsewhere);
        assert_eq!(presence(&sites[1], &both), Presence::Here);
        assert_eq!(presence(&sites[1], &[vpn]), Presence::Unclear);
        assert_eq!(site_here(&sites, &both).map(|s| s.id), Some(2));
    }
}
