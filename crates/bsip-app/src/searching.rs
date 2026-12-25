//! Looks who hands out addresses at a site, for the window as well as for the service. Asked is
//! only while the computer is at the site, and no address is ever taken.

use crate::network::{connections, Network};
use crate::reading::{is_here, Refusal};
use bsip_core::dhcp::{judge, size, Offer, Stand};
use bsip_core::findings::Kind;
use bsip_core::net::Adapter;
use bsip_core::scan::StopFlag;
use bsip_core::site::{Presence, Site};
use bsip_core::store::{Line, Server, Store, StoreError};
use std::net::Ipv4Addr;

const DAY: i64 = 86_400;
/// An address counts as used for so long after its device was seen.
const USED: i64 = 7 * DAY;
/// Above this share the range is nearly used up.
const TIGHT: f64 = 0.8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub offers: Vec<Offer>,
    /// Nobody answered although this computer has its address from a server, or it could not even
    /// ask: something on this computer is in the way, mostly the firewall of Windows.
    pub blocked: bool,
}

/// Asks in every network of this computer that belongs to the site. Takes ten seconds.
pub fn search(network: &dyn Network, site: &Site, stop: &StopFlag) -> Result<Found, Refusal> {
    let all = connections(network).unwrap_or_default();
    is_here(site, &all)?;
    let here = all.iter().filter(|c| site.presence(c.gateway_mac) == Presence::Here);
    let here: Vec<&Adapter> = here.map(|c| &c.adapter).collect();
    let answers: Vec<std::io::Result<Vec<Offer>>> = std::thread::scope(|scope| {
        let ask = |a| scope.spawn(move || network.offers(a, stop));
        let threads: Vec<_> = here.iter().copied().map(ask).collect();
        threads.into_iter().filter_map(|t| t.join().ok()).collect()
    });
    let has_failed = answers.iter().any(|a| a.is_err());
    let mut offers: Vec<Offer> = vec![];
    for offer in answers.into_iter().flatten().flatten() {
        if !offers.iter().any(|o| o.server == offer.server) {
            offers.push(offer);
        }
    }
    offers.sort_by_key(|o| o.server);
    let blocked = offers.is_empty() && (has_failed || here.iter().any(|a| a.dhcp.is_some()));
    Ok(Found { offers, blocked })
}

/// The servers that answered the last search, and whether they belong here.
pub fn last<'a>(servers: &'a [Server], line: &Line, site: &Site) -> Vec<(&'a Server, Stand)> {
    let here: Vec<&Server> = servers.iter().filter(|s| Some(s.last) == line.searched).collect();
    let offers: Vec<Offer> = here.iter().map(|s| s.offer.clone()).collect();
    let allowed: Vec<Ipv4Addr> =
        here.iter().filter(|s| s.allowed).map(|s| s.offer.server).collect();
    let stands = judge(&offers, site.gateway_ip, &allowed);
    here.into_iter().zip(stands).collect()
}

/// Saves what a search found. Returns the servers that do not belong here and are new.
pub fn keep(
    store: &mut Store,
    site: &Site,
    found: &Found,
    now: i64,
) -> Result<Vec<Offer>, StoreError> {
    if found.blocked {
        // It says nothing about the servers.
        return Ok(vec![]);
    }
    store.save_offers(site.id, &found.offers, now)?;
    let (servers, line) = (store.servers(site.id)?, store.line(site.id)?);
    let here = last(&servers, &line, site);
    let mut new = vec![];
    for (server, stand) in &here {
        let (ip, offer) = (server.offer.server, &server.offer);
        if *stand == Stand::Stranger {
            let gateway = offer.gateway.map(|g| g.to_string()).unwrap_or_default();
            let place = ip.to_string();
            if store.add_news(site.id, Kind::DhcpServer, Some(ip), &place, &gateway, now)? {
                new.push(offer.clone());
            }
        }
    }
    for s in &servers {
        let is_strange = here
            .iter()
            .any(|(h, stand)| h.offer.server == s.offer.server && *stand == Stand::Stranger);
        // When nobody at all answers, the network may be down.
        if !is_strange && !here.is_empty() {
            store.end_news(site.id, Kind::DhcpServer, &s.offer.server.to_string(), now)?;
        }
    }
    Ok(new)
}

/// How much of the range that is handed out is used.
pub fn used(store: &Store, site: i64, line: &Line, now: i64) -> Result<Option<usize>, StoreError> {
    line.range.map(|range| store.used_since(site, range, now - USED)).transpose()
}

pub fn is_tight(used: usize, range: (Ipv4Addr, Ipv4Addr)) -> bool {
    used as f64 >= size(range) as f64 * TIGHT
}

/// Remembers a range that is nearly used up. Returns what is to be told when that is new.
pub fn settle_room(store: &mut Store, site: i64, now: i64) -> Result<Option<String>, StoreError> {
    let line = store.line(site)?;
    let Some((range, used)) = line.range.zip(used(store, site, &line, now)?) else {
        return Ok(None);
    };
    if !is_tight(used, range) {
        store.end_news(site, Kind::DhcpRoom, "", now)?;
        return Ok(None);
    }
    let detail = format!("{used}/{}", size(range));
    let is_new = store.add_news(site, Kind::DhcpRoom, None, "", &detail, now)?;
    Ok(is_new.then_some(detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Demo;
    use bsip_core::site::Range;
    use std::path::PathBuf;

    fn ip(n: u8) -> Ipv4Addr {
        [192, 168, 1, n].into()
    }

    fn open(name: &str) -> (PathBuf, Store, Site) {
        let folder = format!("bsip-search-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut store = Store::open(&folder.join("data.db")).unwrap();
        let site = Site {
            name: "Office".into(),
            gateway_ip: Some(ip(1)),
            gateway_mac: "00:1D:AA:4F:12:08".parse().ok(),
            ranges: vec![Range { include: "192.168.1.0/24".into(), exclude: String::new() }],
            ..Site::default()
        };
        let id = store.save_site(&site).unwrap();
        // The gateway is known; news of the site hang on it.
        let host = bsip_core::scan::Host {
            ip: ip(1),
            mac: site.gateway_mac,
            arp: true,
            ping: None,
            tcp: None,
            open_ports: vec![],
            names: Default::default(),
        };
        let scan = store.begin_scan(id, &[ip(1)], &[], 100).unwrap();
        store.save_hosts(scan, &[host]).unwrap();
        store.finish_scan(scan, bsip_core::store::Status::Complete, 200).unwrap();
        (folder, store, Site { id, ..site })
    }

    #[test]
    fn nobody_is_asked_elsewhere() {
        let (folder, store, site) = open("place");
        let stop = StopFlag::default();
        let here = search(&Demo { elsewhere: false, quick: true }, &site, &stop).unwrap();
        assert_eq!((here.offers.len(), here.blocked), (2, false));
        let far = search(&Demo { elsewhere: true, quick: true }, &site, &stop);
        assert_eq!(far, Err(Refusal::Elsewhere));
        drop(store);
        let _ = std::fs::remove_dir_all(folder);
    }

    /// The office, where the question cannot be sent.
    struct Mute(Demo);

    impl Network for Mute {
        fn adapters(&self) -> std::io::Result<Vec<Adapter>> {
            // An address that nobody handed out.
            let mut all = self.0.adapters()?;
            all.iter_mut().for_each(|a| a.dhcp = None);
            Ok(all)
        }
        fn prober(&self) -> std::io::Result<Box<dyn bsip_core::probe::Prober + Send>> {
            self.0.prober()
        }
        fn offers(&self, _: &Adapter, _: &StopFlag) -> std::io::Result<Vec<Offer>> {
            Err(std::io::ErrorKind::AddrInUse.into())
        }
    }

    #[test]
    fn a_question_that_was_not_sent_is_not_silence() {
        let (folder, store, site) = open("mute");
        let network = Mute(Demo { elsewhere: false, quick: true });
        assert!(search(&network, &site, &StopFlag::default()).unwrap().blocked);
        drop(store);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_stranger_is_new_once_and_can_be_allowed() {
        let (folder, mut store, site) = open("keep");
        let both = Found { offers: crate::demo_rate::offers(), blocked: false };
        let new = keep(&mut store, &site, &both, 1_000).unwrap();
        assert_eq!(new.iter().map(|o| o.server).collect::<Vec<_>>(), [ip(88)]);
        assert!(keep(&mut store, &site, &both, 2_000).unwrap().is_empty());
        let open = |store: &Store| {
            let all = store.open_findings(site.id).unwrap();
            all.iter().filter(|f| f.finding.kind == Kind::DhcpServer).count()
        };
        assert_eq!(open(&store), 1);
        // Answers that were kept away say nothing.
        let blocked = Found { offers: vec![], blocked: true };
        keep(&mut store, &site, &blocked, 3_000).unwrap();
        assert_eq!(store.line(site.id).unwrap().searched, Some(2_000));
        assert_eq!(open(&store), 1);

        store.allow_server(site.id, ip(88), true, "Guests", 3_500).unwrap();
        keep(&mut store, &site, &both, 4_000).unwrap();
        assert_eq!(open(&store), 0);
        let (servers, line) = (store.servers(site.id).unwrap(), store.line(site.id).unwrap());
        let here = last(&servers, &line, &site);
        assert!(here.len() == 2 && here.iter().all(|(_, s)| *s == Stand::Right));
        // One that does not answer any more is not there.
        let alone = Found { offers: both.offers[..1].to_vec(), blocked: false };
        keep(&mut store, &site, &alone, 5_000).unwrap();
        let (servers, line) = (store.servers(site.id).unwrap(), store.line(site.id).unwrap());
        assert_eq!(last(&servers, &line, &site).len(), 1);
        drop(store);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_range_is_tight_from_four_fifths_on() {
        let range = (ip(100), ip(140));
        assert!(!is_tight(32, range) && is_tight(33, range));
        let (folder, mut store, site) = open("room");
        assert_eq!(settle_room(&mut store, site.id, 1_000).unwrap(), None, "no range is known");
        store.save_range(site.id, Some(range)).unwrap();
        assert_eq!(settle_room(&mut store, site.id, 1_000).unwrap(), None);
        drop(store);
        let _ = std::fs::remove_dir_all(folder);
    }
}
