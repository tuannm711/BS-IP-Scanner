use bsip_core::identify::{Clue, Field, Heard, Question, Told};
use bsip_core::mac::Mac;
use bsip_core::probe::{Names, PingReply, Prober};
use bsip_core::scan::{run, Phase, ScanEvent, ScanOptions, ScanReport, StopFlag};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::Duration;

/// A network in memory. Addresses in 10.0.0.0/24 are on link.
#[derive(Default)]
struct Fake {
    macs: HashMap<Ipv4Addr, Mac>,
    /// How many ARP questions each sleeping host misses before it answers.
    asleep: Mutex<HashMap<Ipv4Addr, u32>>,
    pings: Vec<Ipv4Addr>,
    open: Vec<(Ipv4Addr, u16)>,
    /// Connections now and the most seen at once, per host.
    busy: Mutex<HashMap<Ipv4Addr, (usize, usize)>>,
    delay: Duration,
    stop_after_connects: Option<(usize, StopFlag)>,
    connects: Mutex<Vec<(Ipv4Addr, u16)>>,
}

impl Prober for Fake {
    fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        ip.octets()[..3] == [10, 0, 0]
    }
    fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
        if let Some(misses @ 1..) = self.asleep.lock().unwrap().get_mut(&ip) {
            *misses -= 1;
            return None;
        }
        self.macs.get(&ip).copied()
    }
    fn ping(&self, ip: Ipv4Addr, _: Duration) -> Option<PingReply> {
        self.pings.contains(&ip).then_some(PingReply { rtt_ms: 1, ttl: 64 })
    }
    fn connects(&self, ip: Ipv4Addr, port: u16, _: Duration) -> bool {
        let count = {
            let mut all = self.connects.lock().unwrap();
            all.push((ip, port));
            all.len()
        };
        if let Some((limit, flag)) = &self.stop_after_connects {
            if count >= *limit {
                flag.stop();
            }
        }
        {
            let mut busy = self.busy.lock().unwrap();
            let slot = busy.entry(ip).or_default();
            slot.0 += 1;
            slot.1 = slot.1.max(slot.0);
        }
        std::thread::sleep(self.delay);
        self.busy.lock().unwrap().get_mut(&ip).unwrap().0 -= 1;
        self.open.contains(&(ip, port))
    }
    fn names(&self, ip: Ipv4Addr, _: Duration) -> Names {
        Names { netbios: Some(format!("HOST-{}", ip.octets()[3])), ..Names::default() }
    }
}

fn ip(d: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 0, 0, d)
}
fn far(d: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 9, 9, d)
}
fn mac(n: u8) -> Mac {
    Mac([0, 0x1D, 0xAA, 0, 0, n])
}
fn scan(o: &ScanOptions, net: &Fake) -> (ScanReport, Vec<ScanEvent>) {
    let (tx, rx) = channel();
    let report = run(o, net, &StopFlag::default(), &tx);
    drop(tx);
    (report, rx.into_iter().collect())
}

#[test]
fn finds_hosts_ports_and_names() {
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1)), (ip(2), mac(2))]),
        pings: vec![ip(1), far(7)],
        open: vec![(ip(1), 443), (ip(1), 80), (far(7), 22)],
        ..Fake::default()
    };
    let o = ScanOptions::new(vec![ip(1), ip(2), ip(3), far(7), far(8)], vec![22, 80, 443]);
    let (report, events) = scan(&o, &net);

    let online: Vec<_> = report.hosts.iter().map(|h| h.ip).collect();
    assert_eq!(online, [ip(1), ip(2), far(7)]);
    assert!(!report.stopped);
    let (first, quiet, remote) = (&report.hosts[0], &report.hosts[1], &report.hosts[2]);
    assert_eq!(first.open_ports, [80, 443]);
    assert_eq!(first.names.best(), Some("HOST-1"));
    assert!(quiet.arp && quiet.ping.is_none(), "found by ARP although it ignores ping");
    assert_eq!((remote.mac, remote.arp), (None, false));

    assert_eq!(events.iter().filter(|e| matches!(e, ScanEvent::Found(_))).count(), 3);
    assert!(events.contains(&ScanEvent::PortOpen(ip(1), 443)));
    for (phase, total) in [(Phase::Discovery, 5), (Phase::Ports, 9), (Phase::Names, 3)] {
        assert!(events.contains(&ScanEvent::Progress { phase, done: total, total }), "{phase:?}");
    }
}

#[test]
fn a_sleeping_host_gets_a_second_chance() {
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1)), (ip(2), mac(2))]),
        asleep: Mutex::new(HashMap::from([(ip(1), 1), (ip(2), 9)])),
        ..Fake::default()
    };
    let hosts = scan(&ScanOptions::new(vec![ip(1), ip(2)], vec![]), &net).0.hosts;
    assert_eq!(hosts.iter().map(|h| h.ip).collect::<Vec<_>>(), [ip(1)]);
}

#[test]
fn proxy_arp_does_not_make_hosts() {
    let everyone = (1..=20).map(|d| (ip(d), mac(1))).collect();
    let net = Fake { macs: everyone, pings: vec![ip(1), ip(9)], ..Fake::default() };
    let mut o = ScanOptions::new((1..=20).map(ip).collect(), vec![]);
    o.gateway = Some(ip(1));
    let hosts = scan(&o, &net).0.hosts;
    let found: Vec<_> = hosts.iter().map(|h| (h.ip, h.mac)).collect();
    assert_eq!(found, [(ip(1), Some(mac(1))), (ip(9), None)]);
}

#[test]
fn silent_hosts_need_the_tcp_option() {
    let net = Fake { open: vec![(far(5), 445)], ..Fake::default() };
    let mut o = ScanOptions::new(vec![far(5)], vec![]);
    assert!(scan(&o, &net).0.hosts.is_empty());
    o.tcp_fallback = true;
    assert_eq!(scan(&o, &net).0.hosts[0].tcp, Some(445));
}

#[test]
fn connections_per_host_are_limited() {
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1)), (ip(2), mac(2))]),
        delay: Duration::from_millis(3),
        ..Fake::default()
    };
    let mut o = ScanOptions::new(vec![ip(1), ip(2)], (1..=60).collect());
    o.per_host = 4;
    scan(&o, &net);
    assert!(net.busy.lock().unwrap().values().all(|(now, most)| *now == 0 && *most <= 4));
    let mut tried = net.connects.lock().unwrap().clone();
    tried.sort_unstable();
    tried.dedup();
    assert_eq!(tried.len(), 120, "every port of both hosts was tried once");
}

#[test]
fn stop_ends_the_scan_early() {
    let stop = StopFlag::default();
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1))]),
        stop_after_connects: Some((10, stop.clone())),
        ..Fake::default()
    };
    let o = ScanOptions::new(vec![ip(1)], (1..=5000).collect());
    let (tx, _rx) = channel();
    let report = run(&o, &net, &stop, &tx);
    assert!(report.stopped);
    assert_eq!(report.hosts.len(), 1, "what was found is kept");
    assert!(net.connects.lock().unwrap().len() < 100);
}

#[test]
fn nobody_has_to_listen() {
    let net = Fake { macs: HashMap::from([(ip(1), mac(1))]), ..Fake::default() };
    let (tx, rx) = channel();
    drop(rx);
    let o = ScanOptions::new(vec![ip(1)], vec![80]);
    assert_eq!(run(&o, &net, &StopFlag::default(), &tx).hosts.len(), 1);
}

#[test]
fn stop_also_ends_the_search_for_hosts() {
    let net = Fake { macs: (1..=50).map(|d| (ip(d), mac(d))).collect(), ..Fake::default() };
    let stop = StopFlag::default();
    stop.stop();
    let (tx, _rx) = channel();
    let report = run(&ScanOptions::new((1..=50).map(ip).collect(), vec![]), &net, &stop, &tx);
    assert!(report.stopped && report.hosts.is_empty());
}

/// Answers every question and remembers what was asked.
#[derive(Default)]
struct Talker {
    net: Fake,
    asked: Mutex<Vec<(Ipv4Addr, Question)>>,
    stop_after: Option<StopFlag>,
}

impl Prober for Talker {
    fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        self.net.is_on_link(ip)
    }
    fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
        self.net.arp(ip)
    }
    fn ping(&self, ip: Ipv4Addr, timeout: Duration) -> Option<PingReply> {
        self.net.ping(ip, timeout)
    }
    fn connects(&self, ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
        self.net.connects(ip, port, timeout)
    }
    fn names(&self, ip: Ipv4Addr, timeout: Duration) -> Names {
        self.net.names(ip, timeout)
    }
    fn ask_all(&self, hosts: &[Ipv4Addr], _: Duration) -> Told {
        let clue = Clue::new(Field::WsdType, "wsdp:Device").unwrap();
        let page = |port| Heard::Upnp { port, path: "/d.xml".into() };
        let answers = [Heard::Clue(clue), page(5000), page(5000), page(9100)];
        answers.map(|answer| (hosts[0], answer)).to_vec()
    }
    fn ask(&self, ip: Ipv4Addr, question: &Question, _: Duration) -> Vec<Clue> {
        self.asked.lock().unwrap().push((ip, question.clone()));
        if let Some(stop) = &self.stop_after {
            stop.stop();
        }
        Clue::new(Field::MdnsModel, "X").into_iter().collect()
    }
}

fn talker() -> Talker {
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1)), (ip(2), mac(2))]),
        open: vec![(ip(1), 80), (ip(1), 9100), (ip(2), 22)],
        ..Fake::default()
    };
    Talker { net, ..Talker::default() }
}

#[test]
fn hosts_are_asked_what_their_ports_allow() {
    let net = talker();
    let mut o = ScanOptions::new(vec![ip(1), ip(2)], vec![22, 80, 9100]);
    let (tx, rx) = channel();
    let report = run(&o, &net, &StopFlag::default(), &tx);
    drop(tx);
    let asked = std::mem::take(&mut *net.asked.lock().unwrap());
    let of = |d: u8| asked.iter().filter(|(i, _)| *i == ip(d)).map(|(_, q)| q).collect::<Vec<_>>();
    assert_eq!(of(1).len(), 3);
    for question in [
        Question::Mdns,
        Question::Web { port: 80 },
        Question::Upnp { port: 5000, path: "/d.xml".into() },
    ] {
        assert!(of(1).contains(&&question), "{question:?}");
    }
    assert_eq!(of(2).len(), 2);
    assert_eq!(report.clues[&ip(1)].len(), 2, "without repeats");
    let events: Vec<ScanEvent> = rx.into_iter().collect();
    assert!(events.contains(&ScanEvent::Identified(ip(2), report.clues[&ip(2)].clone())));
    let progress = ScanEvent::Progress { phase: Phase::Identify, done: 2, total: 2 };
    assert!(events.contains(&progress));

    // A host that did not change is left alone; one with another port is asked again.
    o.known = report.hosts.clone();
    o.known[1].open_ports = vec![22, 80];
    let (tx, _rx) = channel();
    let again = run(&o, &net, &StopFlag::default(), &tx);
    assert_eq!(again.clues.keys().collect::<Vec<_>>(), [&ip(2)]);

    // Without ports nothing looks different, so nobody is asked.
    let all = std::mem::replace(&mut o.known, report.hosts.clone());
    let ports = std::mem::take(&mut o.ports);
    assert!(run(&o, &net, &StopFlag::default(), &tx).clues.is_empty());
    (o.known, o.ports) = (all, ports);

    net.asked.lock().unwrap().clear();
    o.identify = false;
    assert!(run(&o, &net, &StopFlag::default(), &tx).clues.is_empty());
    assert!(net.asked.lock().unwrap().is_empty());
}

#[test]
fn a_stop_ends_the_questions() {
    let stop = StopFlag::default();
    let net = Talker { stop_after: Some(stop.clone()), ..talker() };
    let mut o = ScanOptions::new(vec![ip(1), ip(2)], vec![22, 80]).gentle();
    (o.port_workers, o.per_host) = (1, 1);
    let (tx, _rx) = channel();
    let report = run(&o, &net, &stop, &tx);
    assert!(report.stopped && report.clues.is_empty(), "half an answer is none");
    assert_eq!((report.hosts.len(), net.asked.lock().unwrap().len()), (2, 1));
}
