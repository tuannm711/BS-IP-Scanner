//! Runs one scan: find hosts, try ports, ask for names, ask what they are.

use crate::identify::{questions, Clue, Heard, Question};
use crate::mac::Mac;
use crate::probe::{Names, PingReply, Prober};
use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Ports tried on silent hosts in other subnets when the user turned that on.
pub const FALLBACK_PORTS: [u16; 5] = [80, 443, 445, 22, 3389];

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub targets: Vec<Ipv4Addr>,
    pub ports: Vec<u16>,
    /// Its MAC address answering for other addresses means proxy ARP, not a host.
    pub gateway: Option<Ipv4Addr>,
    pub discovery_workers: usize,
    pub port_workers: usize,
    pub per_host: usize,
    /// Phones and other sleeping devices often miss the first question.
    pub arp_attempts: u32,
    pub ping_timeout: Duration,
    pub ping_attempts: u32,
    pub tcp_timeout: Duration,
    pub name_timeout: Duration,
    pub tcp_fallback: bool,
    pub identify: bool,
    /// Hosts that were identified lately. They are asked again only when something changed.
    pub known: Vec<Host>,
    /// For one question to one host.
    pub ask_timeout: Duration,
}

impl ScanOptions {
    pub fn new(targets: Vec<Ipv4Addr>, ports: Vec<u16>) -> Self {
        Self {
            targets,
            ports,
            gateway: None,
            discovery_workers: 256,
            port_workers: 256,
            per_host: 8,
            arp_attempts: 2,
            ping_timeout: Duration::from_secs(1),
            ping_attempts: 2,
            tcp_timeout: Duration::from_millis(500),
            name_timeout: Duration::from_secs(1),
            tcp_fallback: false,
            identify: true,
            known: vec![],
            ask_timeout: Duration::from_secs(3),
        }
    }

    /// Slower, for old or fragile equipment.
    pub fn gentle(mut self) -> Self {
        (self.discovery_workers, self.port_workers, self.per_host) = (16, 16, 2);
        self
    }
}

/// Ends a running scan from another thread.
#[derive(Debug, Clone, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// One online host. `arp`, `ping` and `tcp` are the evidence that it is online.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    /// The host answered ARP itself.
    pub arp: bool,
    pub ping: Option<PingReply>,
    /// The port that answered when nothing else did.
    pub tcp: Option<u16>,
    pub open_ports: Vec<u16>,
    pub names: Names,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Discovery,
    Ports,
    Names,
    Identify,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEvent {
    Progress { phase: Phase, done: usize, total: usize },
    /// A host was found; its ports and names follow.
    Found(Host),
    PortOpen(Ipv4Addr, u16),
    Named(Ipv4Addr, Names),
    /// Everything the host said about itself.
    Identified(Ipv4Addr, Vec<Clue>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub hosts: Vec<Host>,
    /// What the hosts said that were asked.
    pub clues: Clues,
    /// The user ended the scan, so missing hosts and ports mean nothing.
    pub stopped: bool,
}

pub type Clues = BTreeMap<Ipv4Addr, Vec<Clue>>;

/// Calls `work` for every item on up to `workers` threads until done or stopped.
fn pool<T: Sync>(workers: usize, items: &[T], stop: &StopFlag, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1).min(items.len()) {
            scope.spawn(|| {
                while !stop.is_set() {
                    match items.get(next.fetch_add(1, Ordering::Relaxed)) {
                        Some(item) => work(item),
                        None => break,
                    }
                }
            });
        }
    });
}

struct Progress<'a> {
    phase: Phase,
    done: AtomicUsize,
    total: usize,
    events: &'a Sender<ScanEvent>,
}

impl<'a> Progress<'a> {
    fn new(phase: Phase, total: usize, events: &'a Sender<ScanEvent>) -> Self {
        let _ = events.send(ScanEvent::Progress { phase, done: 0, total });
        Self { phase, done: AtomicUsize::new(0), total, events }
    }

    fn step(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        let event = ScanEvent::Progress { phase: self.phase, done, total: self.total };
        let _ = self.events.send(event);
    }
}

fn discover(
    ip: Ipv4Addr,
    gateway_mac: Option<Mac>,
    o: &ScanOptions,
    prober: &dyn Prober,
    stop: &StopFlag,
) -> Option<Host> {
    let on_link = prober.is_on_link(ip);
    let mac = (0..if on_link { o.arp_attempts.max(1) } else { 0 })
        .take_while(|_| !stop.is_set())
        .find_map(|_| prober.arp(ip));
    let proxied = mac.is_some() && mac == gateway_mac && o.gateway != Some(ip);
    if on_link && mac.is_none() {
        // Without an ARP answer nothing else can reach a host in our own subnet.
        return None;
    }
    let mac = mac.filter(|_| !proxied);
    let ping = (0..o.ping_attempts.max(1))
        .take_while(|_| !stop.is_set())
        .find_map(|_| prober.ping(ip, o.ping_timeout));
    let silent = mac.is_none() && ping.is_none();
    let tcp = if silent && o.tcp_fallback {
        FALLBACK_PORTS
            .into_iter()
            .take_while(|_| !stop.is_set())
            .find(|port| prober.connects(ip, *port, o.tcp_timeout))
    } else {
        None
    };
    (!silent || tcp.is_some()).then(|| Host {
        ip,
        mac,
        arp: mac.is_some(),
        ping,
        tcp,
        open_ports: vec![],
        names: Names::default(),
    })
}

/// True when nothing changed that could make another device of it. Only ports that this scan
/// tried are compared: a scan without ports must not ask everybody again and learn less.
fn is_same(known: &Host, now: &Host, tried: &[u16]) -> bool {
    let ports: Vec<_> = known.open_ports.iter().filter(|p| tried.contains(p)).collect();
    (known.ip, known.mac, &known.names) == (now.ip, now.mac, &now.names)
        && ports.into_iter().eq(&now.open_ports)
}

/// Asks hosts what they are. A host that is cut off by a stop is left out.
pub fn identify(
    o: &ScanOptions,
    hosts: &[Host],
    prober: &dyn Prober,
    stop: &StopFlag,
    events: &Sender<ScanEvent>,
) -> Clues {
    let progress = Progress::new(Phase::Identify, hosts.len(), events);
    if hosts.is_empty() || stop.is_set() {
        return Clues::new();
    }
    let all: Vec<Ipv4Addr> = hosts.iter().map(|h| h.ip).collect();
    let mut heard: Clues = Clues::new();
    let mut pages: BTreeMap<Ipv4Addr, Vec<(u16, String)>> = BTreeMap::new();
    for (ip, answer) in prober.ask_all(&all, o.ask_timeout) {
        match answer {
            Heard::Clue(clue) => heard.entry(ip).or_default().push(clue),
            Heard::Upnp { port, path } => {
                let pages = pages.entry(ip).or_default();
                if pages.len() < 4 && !pages.contains(&(port, path.clone())) {
                    pages.push((port, path));
                }
            }
        }
    }
    let out = Mutex::new(Clues::new());
    let per_host = o.per_host.max(1);
    pool((o.port_workers / per_host).max(1), hosts, stop, |host| {
        let pages = pages.get(&host.ip).cloned().unwrap_or_default();
        let questions: Vec<Question> = questions(&host.open_ports, pages);
        let clues = Mutex::new(heard.get(&host.ip).cloned().unwrap_or_default());
        pool(per_host, &questions, stop, |question| {
            let answer = prober.ask(host.ip, question, o.ask_timeout);
            clues.lock().unwrap().extend(answer);
        });
        if stop.is_set() {
            return;
        }
        let mut clues = clues.into_inner().unwrap();
        clues.sort();
        clues.dedup();
        let _ = events.send(ScanEvent::Identified(host.ip, clues.clone()));
        out.lock().unwrap().insert(host.ip, clues);
        progress.step();
    });
    out.into_inner().unwrap()
}

/// Runs the whole scan on the calling thread and its workers. Events arrive while it runs; it is
/// fine when nobody listens.
pub fn run(
    o: &ScanOptions,
    prober: &dyn Prober,
    stop: &StopFlag,
    events: &Sender<ScanEvent>,
) -> ScanReport {
    let gateway_mac = o.gateway.filter(|g| prober.is_on_link(*g)).and_then(|g| prober.arp(g));
    let found = Mutex::new(BTreeMap::new());

    let progress = Progress::new(Phase::Discovery, o.targets.len(), events);
    pool(o.discovery_workers, &o.targets, stop, |ip| {
        if let Some(host) = discover(*ip, gateway_mac, o, prober, stop) {
            let _ = events.send(ScanEvent::Found(host.clone()));
            found.lock().unwrap().insert(*ip, host);
        }
        progress.step();
    });
    let online: Vec<Ipv4Addr> = found.lock().unwrap().keys().copied().collect();

    // Each host gets `per_host` lanes that try their ports one after the other, so no host ever
    // sees more connections at once.
    let lanes: Vec<(Ipv4Addr, usize)> = (0..o.per_host.max(1).min(o.ports.len()))
        .flat_map(|lane| online.iter().map(move |ip| (*ip, lane)))
        .collect();
    let progress = Progress::new(Phase::Ports, online.len() * o.ports.len(), events);
    pool(o.port_workers, &lanes, stop, |(ip, lane)| {
        for port in o.ports.iter().skip(*lane).step_by(o.per_host.max(1)) {
            if stop.is_set() {
                return;
            }
            if prober.connects(*ip, *port, o.tcp_timeout) {
                let _ = events.send(ScanEvent::PortOpen(*ip, *port));
                found.lock().unwrap().get_mut(ip).expect("host is online").open_ports.push(*port);
            }
            progress.step();
        }
    });

    let progress = Progress::new(Phase::Names, online.len(), events);
    pool(o.discovery_workers, &online, stop, |ip| {
        let names = prober.names(*ip, o.name_timeout);
        let _ = events.send(ScanEvent::Named(*ip, names.clone()));
        found.lock().unwrap().get_mut(ip).expect("host is online").names = names;
        progress.step();
    });

    let mut hosts: Vec<Host> = found.into_inner().unwrap().into_values().collect();
    for host in &mut hosts {
        host.open_ports.sort_unstable();
    }
    let mut clues = Clues::new();
    if o.identify {
        let unknown = |h: &&Host| !o.known.iter().any(|k| is_same(k, h, &o.ports));
        let new: Vec<Host> = hosts.iter().filter(unknown).cloned().collect();
        clues = identify(o, &new, prober, stop, events);
    }
    ScanReport { hosts, clues, stopped: stop.is_set() }
}
