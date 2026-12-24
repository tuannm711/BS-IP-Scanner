//! Runs one scan and saves what it finds, for the window as well as for the service.

use crate::i18n::now;
use crate::network::Network;
use bsip_core::device::Device;
use bsip_core::identify::{conclude, observed, Clue, Identity};
use bsip_core::probe::Names;
use bsip_core::scan::{self, Clues, Host, Phase, ScanEvent, ScanOptions, StopFlag};
use bsip_core::store::{Hosts, Sighting, Status, Store, StoreError, Summary};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often a running scan tells what is new, saves, and looks at the adapters.
const SHOW_EVERY: Duration = Duration::from_millis(100);
const SAVE_EVERY: Duration = Duration::from_secs(1);
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// A device that told what it is gets the same questions again after this time.
const IDENTIFY_EVERY: i64 = 7 * 86_400;

/// What happens while a scan runs.
pub enum Step {
    Show(Live),
    /// Hosts to save at once, so that a crash loses little.
    Save(Vec<Host>),
}

/// A scan that has ended, before it is saved.
pub struct Finish {
    pub site: i64,
    pub scan: i64,
    pub hosts: Vec<Host>,
    pub clues: Clues,
    pub end: End,
    pub seconds: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Complete,
    Stopped,
    /// The adapter went away during the scan.
    NetworkLost,
}

#[derive(Debug, Clone)]
pub struct Live {
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
    /// Hosts that are new or changed since the last message.
    pub hosts: Vec<Host>,
    /// What hosts turned out to be since the last message.
    pub identities: Vec<(Ipv4Addr, Arc<Identity>)>,
}

impl Finish {
    /// Saves everything and finds out which devices these are.
    pub fn save(&self, store: &mut Store, now: i64) -> Result<Summary, StoreError> {
        let status = match self.end {
            End::Complete => Status::Complete,
            End::Stopped | End::NetworkLost => Status::Stopped,
        };
        store.save_hosts(self.scan, &self.hosts)?;
        let summary = store.finish_scan(self.scan, status, now)?;
        save_clues(store, self.site, store.scan_hosts(self.scan)?, &self.clues, now)?;
        Ok(summary)
    }
}

/// Saves what the devices of these hosts said, together with what the scan saw of them.
pub fn save_clues(
    store: &mut Store,
    site: i64,
    hosts: Hosts,
    clues: &Clues,
    now: i64,
) -> Result<(), StoreError> {
    let gateway = gateway(store, site)?;
    let mut devices: BTreeMap<i64, Vec<Clue>> = BTreeMap::new();
    for (host, device) in hosts {
        let all = devices.entry(device.unwrap_or_default()).or_default();
        all.extend(observed(&host, gateway == Some(host.ip)));
        all.extend(clues.get(&host.ip).into_iter().flatten().cloned());
    }
    store.save_clues(&devices.into_iter().collect::<Vec<_>>(), now)
}

pub fn gateway(store: &Store, site: i64) -> Result<Option<Ipv4Addr>, StoreError> {
    Ok(store.sites()?.into_iter().find(|s| s.id == site).and_then(|s| s.gateway_ip))
}

/// Hosts that said lately what they are.
pub fn known(store: &Store, site: i64) -> Result<Vec<Host>, StoreError> {
    let since = now() - IDENTIFY_EVERY;
    let devices = store.devices(site)?;
    let fresh = devices.iter().filter(|d| d.identified.is_some_and(|time| time >= since));
    let fresh: BTreeSet<i64> = fresh.map(|d| d.id).collect();
    let picture = store.picture(site)?.into_iter();
    Ok(picture.filter(|s| s.device.is_some_and(|d| fresh.contains(&d))).map(|s| s.host).collect())
}

/// Weighs what every device said, and what was seen of it last.
pub fn identities(
    store: &Store,
    site: i64,
    devices: &[Device],
    picture: &[Sighting],
) -> Result<HashMap<i64, Arc<Identity>>, StoreError> {
    let gateway = gateway(store, site)?;
    let mut saved = store.clues(site)?;
    let mut seen: HashMap<i64, Vec<Clue>> = HashMap::new();
    for s in picture {
        let clues = observed(&s.host, gateway == Some(s.host.ip));
        seen.entry(s.device.unwrap_or_default()).or_default().extend(clues);
    }
    let identity = |d: &Device| {
        let mut clues = saved.remove(&d.id).unwrap_or_default();
        if let Some(seen) = seen.remove(&d.id) {
            clues.retain(|c| !c.field.is_observed());
            clues.extend(seen);
        } else if clues.is_empty() {
            // Seen before this was saved: at least its address and its name are known.
            let names = Names { dns: d.network_name.clone(), ..Names::default() };
            let host = Host {
                ip: d.ip,
                mac: d.mac,
                arp: false,
                ping: None,
                tcp: None,
                open_ports: vec![],
                names,
            };
            clues = observed(&host, gateway == Some(d.ip));
        }
        (d.id, Arc::new(conclude(&clues)))
    };
    Ok(devices.iter().map(identity).collect())
}

/// True when an adapter that the scan uses is no longer there.
fn is_lost(used: &[Ipv4Addr], network: &dyn Network) -> bool {
    let now = network.adapters().unwrap_or_default();
    used.iter().any(|ip| !now.iter().any(|a| a.ip == *ip))
}

pub fn run_scan(
    site: i64,
    scan: i64,
    mut options: ScanOptions,
    stop: &StopFlag,
    network: &dyn Network,
    tell: &dyn Fn(Step),
) -> Finish {
    let start = Instant::now();
    let finish = |hosts, clues, end| {
        Finish { site, scan, hosts, clues, end, seconds: start.elapsed().as_secs_f32() }
    };
    let adapters = network.adapters().unwrap_or_default();
    let first = options.targets.first().copied().unwrap_or(Ipv4Addr::UNSPECIFIED);
    let near = adapters.iter().find(|a| a.contains(first));
    let used = near.or_else(|| adapters.iter().find(|a| a.gateway.is_some()));
    let (Some(used), Ok(prober)) = (used, network.prober()) else {
        return finish(vec![], Clues::new(), End::NetworkLost);
    };
    options.gateway = used.gateway;
    let used = [used.ip];

    let mut hosts: BTreeMap<Ipv4Addr, Host> = BTreeMap::new();
    let total = options.targets.len();
    let phase = Phase::Discovery;
    let mut live = Live { phase, done: 0, total, hosts: vec![], identities: vec![] };
    let (mut to_show, mut to_save) = (BTreeSet::new(), BTreeSet::new());
    let (mut shown, mut saved, mut looked) = (start, start, start);
    let mut lost = false;
    let (events_tx, events) = channel();
    let report = std::thread::scope(|scope| {
        let runner = {
            let (options, prober) = (&options, prober.as_ref());
            scope.spawn(move || scan::run(options, prober, stop, &events_tx))
        };
        loop {
            let event = match events.recv_timeout(SHOW_EVERY) {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let changed = match event {
                Some(ScanEvent::Progress { phase, done, total }) => {
                    if phase != live.phase || done > live.done {
                        (live.phase, live.done, live.total) = (phase, done, total);
                    }
                    None
                }
                Some(ScanEvent::Found(host)) => {
                    let ip = host.ip;
                    hosts.insert(ip, host);
                    Some(ip)
                }
                Some(ScanEvent::PortOpen(ip, port)) => hosts.get_mut(&ip).map(|h| {
                    h.open_ports.push(port);
                    h.open_ports.sort_unstable();
                    ip
                }),
                Some(ScanEvent::Named(ip, names)) => hosts.get_mut(&ip).map(|h| {
                    h.names = names;
                    ip
                }),
                Some(ScanEvent::Identified(ip, told)) => {
                    if let Some(host) = hosts.get(&ip) {
                        let mut clues = observed(host, options.gateway == Some(ip));
                        clues.extend(told);
                        live.identities.push((ip, Arc::new(conclude(&clues))));
                    }
                    None
                }
                None => None,
            };
            if let Some(ip) = changed {
                to_show.insert(ip);
                to_save.insert(ip);
            }
            let pick = |set: &mut BTreeSet<Ipv4Addr>| -> Vec<Host> {
                std::mem::take(set).iter().map(|ip| hosts[ip].clone()).collect()
            };
            if shown.elapsed() >= SHOW_EVERY {
                shown = Instant::now();
                let identities = std::mem::take(&mut live.identities);
                let hosts = pick(&mut to_show);
                tell(Step::Show(Live { hosts, identities, ..live.clone() }));
            }
            if saved.elapsed() >= SAVE_EVERY && !to_save.is_empty() {
                saved = Instant::now();
                tell(Step::Save(pick(&mut to_save)));
            }
            if looked.elapsed() >= LOOK_EVERY && !lost {
                looked = Instant::now();
                lost = is_lost(&used, network);
                if lost {
                    stop.stop();
                }
            }
        }
        runner.join()
    });
    // The rest is shown too: it stays on the screen when it cannot be saved.
    live.hosts = to_show.iter().map(|ip| hosts[ip].clone()).collect();
    tell(Step::Show(live));
    let Ok(report) = report else {
        return finish(hosts.into_values().collect(), Clues::new(), End::Stopped);
    };
    // A cable that was pulled out at the very end must not make devices look offline.
    let end = match report.stopped {
        _ if lost || is_lost(&used, network) => End::NetworkLost,
        true => End::Stopped,
        false => End::Complete,
    };
    finish(report.hosts, report.clues, end)
}
