//! Where the computer is. Only the network of a site that the user turned on is ever measured.

use crate::network::Connection;
use bsip_core::mac::Mac;
use bsip_core::net::Adapter;
use bsip_core::site::{Presence, Site};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// At this site.
    At(i64),
    /// This computer has no network.
    NoNetwork,
    Elsewhere,
    /// The gateway does not answer, so nobody knows which network this is.
    Unclear,
    /// Nothing changed on this computer, but the gateway of the site has another MAC address.
    GatewayChanged(i64, Mac),
}

/// The same network as before, as far as this computer can see.
fn same(a: &Adapter, b: &Adapter) -> bool {
    let of = |a: &Adapter| (a.name.clone(), a.ip, a.prefix, a.mac, a.gateway);
    of(a) == of(b)
}

/// Remembers where the computer was, because a gateway that is down cannot say it.
#[derive(Debug, Default)]
pub struct Finder {
    last: Option<(i64, Adapter)>,
}

impl Finder {
    /// Is the network of the last answer still there? Quick, but it does not see everything.
    pub fn is_still_there(&self, now: &[Adapter]) -> bool {
        self.last.as_ref().is_some_and(|(_, own)| now.iter().any(|a| same(a, own)))
    }

    /// `sites` are those whose monitoring is on.
    pub fn find(&mut self, sites: &[Site], all: &[Connection]) -> Place {
        if all.is_empty() {
            return Place::NoNetwork;
        }
        let is_here = |site: &Site, c: &Connection| match site.presence(c.gateway_mac) {
            Presence::Here => true,
            Presence::Elsewhere => false,
            // An address shared by routers, or none saved: the IP address has to be the right one.
            Presence::Unclear => {
                c.gateway_mac.is_some() && site.gateway_ip.is_some()
                    && c.adapter.gateway == site.gateway_ip
            }
        };
        let found = sites.iter().find_map(|s| Some((s, all.iter().find(|c| is_here(s, c))?)));
        if let Some((site, c)) = found {
            self.last = Some((site.id, c.adapter.clone()));
            return Place::At(site.id);
        }
        let site = self.last.as_ref().and_then(|(id, _)| sites.iter().find(|s| s.id == *id));
        if let (Some(site), Some((_, adapter))) = (site, &self.last) {
            if let Some(c) = all.iter().find(|c| same(&c.adapter, adapter)) {
                match c.gateway_mac {
                    None => return Place::At(site.id),
                    Some(mac) => {
                        let id = site.id;
                        self.last = None;
                        return Place::GatewayChanged(id, mac);
                    }
                }
            }
        }
        self.last = None;
        let silent = |c: &Connection| c.adapter.gateway.is_some() && c.gateway_mac.is_none();
        let expected = |c: &Connection| sites.iter().any(|s| s.gateway_ip == c.adapter.gateway);
        if all.iter().any(|c| silent(c) && expected(c)) {
            Place::Unclear
        } else {
            Place::Elsewhere
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(n: u8) -> Mac {
        Mac([0, 0x1D, 0xAA, 0, 0, n])
    }

    fn site(id: i64, n: u8) -> Site {
        let gateway_ip = Some([192, 168, 1, 1].into());
        Site { id, gateway_ip, gateway_mac: Some(mac(n)), ..Site::default() }
    }

    fn at(ip: u8, gateway_mac: Option<u8>) -> Connection {
        let adapter = Adapter {
            name: "Ethernet".into(),
            ip: [192, 168, 1, ip].into(),
            prefix: 24,
            mac: Some(mac(200)),
            gateway: Some([192, 168, 1, 1].into()),
            dns: vec![],
            dhcp: None,
            wireless: false,
        };
        Connection { adapter, gateway_mac: gateway_mac.map(mac) }
    }

    #[test]
    fn a_silent_gateway_does_not_move_the_computer() {
        let sites = [site(1, 1), site(2, 2)];
        let mut f = Finder::default();
        assert_eq!(f.find(&sites, &[at(9, None)]), Place::Unclear, "never seen it answer");
        assert_eq!(f.find(&sites, &[at(9, Some(2))]), Place::At(2));
        assert_eq!(f.find(&sites, &[at(9, None)]), Place::At(2));
        assert_eq!(f.find(&sites, &[at(8, None)]), Place::Unclear, "another address, another net");
        assert_eq!(f.find(&sites, &[at(9, None)]), Place::Unclear, "and it is forgotten");
        assert_eq!(f.find(&sites, &[]), Place::NoNetwork);
    }

    #[test]
    fn another_gateway_is_told_once() {
        let sites = [site(1, 1)];
        let mut f = Finder::default();
        assert_eq!(f.find(&sites, &[at(9, Some(1))]), Place::At(1));
        assert_eq!(f.find(&sites, &[at(9, Some(7))]), Place::GatewayChanged(1, mac(7)));
        assert_eq!(f.find(&sites, &[at(9, Some(7))]), Place::Elsewhere);
        assert_eq!(f.find(&sites, &[at(9, Some(1))]), Place::At(1));
        // Moved to another place: nothing to report.
        assert_eq!(f.find(&sites, &[at(50, Some(7))]), Place::Elsewhere);
    }

    #[test]
    fn a_shared_gateway_address_needs_the_right_ip() {
        let virtual_mac = Some("00:00:5E:00:01:0A".parse().unwrap());
        let mut shared = site(1, 1);
        shared.gateway_mac = virtual_mac;
        let mut c = at(9, None);
        c.gateway_mac = virtual_mac;
        assert_eq!(Finder::default().find(&[shared.clone()], &[c.clone()]), Place::At(1));
        shared.gateway_ip = Some([10, 0, 0, 1].into());
        assert_eq!(Finder::default().find(&[shared], &[c]), Place::Elsewhere);
        let unknown = Site { gateway_mac: None, gateway_ip: None, ..site(1, 1) };
        assert_eq!(Finder::default().find(&[unknown], &[at(9, Some(1))]), Place::Elsewhere);
    }
}
