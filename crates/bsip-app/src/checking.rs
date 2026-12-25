//! Asks the open ports of the devices of a site what they are, for the window as well as for the
//! service. Only ports that a scan found open are asked, and only while the computer is at the
//! site. What the answers mean is worked out in `shield`.

use crate::network::Network;
use crate::run::{identities, is_lost};
use bsip_core::device::Device;
use bsip_core::identify::{is_silent, Identity, Kind};
use bsip_core::scan::StopFlag;
use bsip_core::security::Service;
use bsip_core::target::COMMON_PORTS;
use bsip_core::store::{Sighting, Store, StoreError, Told};
use bsip_core::win::inspect::{Manner, Outcome};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// So many devices are asked at the same time, and so many ports of a sturdy one.
const TOGETHER: usize = 16;
const PORTS: usize = 4;
/// After so many connections without any answer the device is looked at more closely.
const DOUBT: usize = 2;
const ALIVE: Duration = Duration::from_secs(3);
/// How often to look whether the network is still there.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// What the user wants to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Topics {
    pub versions: bool,
    /// Telnet, FTP, SMB, remote control.
    pub protocols: bool,
    pub encryption: bool,
}

impl Default for Topics {
    fn default() -> Self {
        Self { versions: true, protocols: true, encryption: true }
    }
}

impl Topics {
    fn wants(self, port: u16) -> bool {
        match port {
            21 | 23 | 445 | 5_900..=5_903 => self.protocols,
            // It has a certificate as well.
            3_389 => self.protocols || self.encryption,
            _ => self.versions || self.encryption,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub topics: Topics,
    /// One connection at a time for devices that may be fragile.
    pub gentle: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self { topics: Topics::default(), gentle: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub device: i64,
    ip: Ipv4Addr,
    ports: Vec<u16>,
    gentle: bool,
}

/// What one device told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub device: i64,
    /// The ports that answered, or were closed. The others keep what they told before.
    pub asked: Vec<u16>,
    pub services: Vec<Service>,
    /// It answered at first, and then nothing more came.
    pub silent: bool,
}

/// Printers and cameras can hang when much is asked at once, and nobody knows what an unknown
/// device can stand.
pub fn is_fragile(kind: Option<Kind>) -> bool {
    use Kind::{Camera, IpPhone, Printer, SmartHome};
    kind.is_none_or(|k| matches!(k, Printer | Camera | IpPhone | SmartHome | Kind::Other))
}

/// The devices that are online, or only some of them, with the ports that are worth a question:
/// those the last scan found open, and those that told something before.
pub fn jobs(
    store: &Store,
    site: i64,
    only: Option<&[i64]>,
    order: Order,
) -> Result<Vec<Job>, StoreError> {
    let (devices, picture) = (store.devices(site)?, store.picture(site)?);
    let found = identities(store, site, &devices, &picture)?;
    Ok(jobs_of((&devices, &picture, &found), &store.services(site)?, only, order))
}

/// Devices, where they were seen last, and what they are.
pub type Known<'a> = (&'a [Device], &'a [Sighting], &'a HashMap<i64, Arc<Identity>>);

/// The same from what was read already.
pub fn jobs_of(
    (devices, picture, found): Known,
    told: &[Told],
    only: Option<&[i64]>,
    order: Order,
) -> Vec<Job> {
    let mut ports: BTreeMap<i64, (Ipv4Addr, BTreeSet<u16>)> = BTreeMap::new();
    for s in picture {
        let Some(device) = s.device else { continue };
        let known = ports.entry(device).or_insert((s.host.ip, BTreeSet::new()));
        known.1.extend(&s.host.open_ports);
    }
    // Nobody looked for open ports here, and then silence would look like safety.
    if ports.values().all(|(_, open)| open.is_empty()) {
        ports.values_mut().for_each(|(_, open)| open.extend(COMMON_PORTS));
    }
    for told in told {
        if let Some((_, ports)) = ports.get_mut(&told.device) {
            ports.insert(told.service.port);
        }
    }
    let wanted = |device: &i64| only.is_none_or(|o| o.contains(device));
    let job = |(device, (ip, ports)): (i64, (Ipv4Addr, BTreeSet<u16>))| {
        let own = devices.iter().find(|d| d.id == device).and_then(|d| d.details.kind);
        let kind = own.or_else(|| found.get(&device)?.kind.as_ref().map(|k| k.value));
        let ports = ports.into_iter().filter(|p| !is_silent(*p) && order.topics.wants(*p));
        let gentle = order.gentle && is_fragile(kind);
        Job { device, ip, ports: ports.collect(), gentle }
    };
    ports.into_iter().filter(|(device, _)| wanted(device)).map(job).collect()
}

/// About how many seconds it takes.
pub fn seconds(jobs: &[Job]) -> u64 {
    // One port takes about a second, and three when nothing is hurried.
    let one = |j: &Job| {
        let ports = j.ports.len() as u64;
        if j.gentle { ports * 3 } else { ports.div_ceil(PORTS as u64) * 2 }
    };
    let (all, longest) = jobs.iter().map(one).fold((0, 0), |(a, l), n| (a + n, l.max(n)));
    longest.max(all / TOGETHER as u64)
}

/// Asks all of them, and tells every device as it ends. Devices that answered nothing at all are
/// left out: they are off. It ends as well when the network of this computer goes away, and then
/// it returns false.
pub fn ask(
    network: &dyn Network,
    jobs: &[Job],
    order: Order,
    stop: &StopFlag,
    mut tell: impl FnMut(usize, Option<Answer>),
) -> bool {
    let adapters = network.adapters().unwrap_or_default();
    let near = adapters.iter().filter(|a| jobs.iter().any(|j| a.contains(j.ip)));
    let used: Vec<Ipv4Addr> = near.map(|a| a.ip).collect();
    let mut there = true;
    let queue = Mutex::new(jobs.iter());
    let (tx, rx) = channel();
    std::thread::scope(|scope| {
        for _ in 0..jobs.len().min(TOGETHER) {
            let (tx, queue) = (tx.clone(), &queue);
            scope.spawn(move || loop {
                let job = queue.lock().ok().and_then(|mut q| q.next());
                let Some(job) = job.filter(|_| !stop.is_set()) else { break };
                let _ = tx.send(one(network, job, order, stop));
            });
        }
        drop(tx);
        let (mut done, mut looked) = (0, Instant::now());
        loop {
            match rx.recv_timeout(LOOK_EVERY) {
                Ok(answer) => {
                    done += 1;
                    tell(done, answer);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if looked.elapsed() >= LOOK_EVERY {
                looked = Instant::now();
                if is_lost(&used, network) {
                    there = false;
                    stop.stop();
                }
            }
        }
    });
    there
}

fn one(network: &dyn Network, job: &Job, order: Order, stop: &StopFlag) -> Option<Answer> {
    let manner = Manner { tls: order.topics.encryption, gentle: job.gentle, ..Manner::default() };
    let mut out = Answer { device: job.device, asked: vec![], services: vec![], silent: false };
    let (mut open, mut in_vain) = (None, 0);
    let together = if job.gentle { 1 } else { PORTS };
    for ports in job.ports.chunks(together) {
        if stop.is_set() {
            break;
        }
        let ask = |port: &u16| (*port, network.inspect(job.ip, *port, manner));
        let answers: Vec<_> = match ports {
            [port] => vec![ask(port)],
            _ => std::thread::scope(|scope| {
                let all: Vec<_> = ports.iter().map(|p| scope.spawn(move || ask(p))).collect();
                all.into_iter().filter_map(|t| t.join().ok()).collect()
            }),
        };
        for (port, outcome) in answers {
            match outcome {
                Outcome::Silent => {
                    in_vain += 1;
                    continue;
                }
                Outcome::Closed => {}
                Outcome::Found(service) => {
                    open = Some(port);
                    out.services.push(*service);
                }
            }
            in_vain = 0;
            out.asked.push(port);
        }
        if in_vain >= DOUBT {
            // A firewall may swallow these ports, or the device hangs. One that spoke before is
            // asked at that port again, with nothing but a connection.
            let Some(port) = open else {
                if out.asked.is_empty() {
                    return None;
                }
                break;
            };
            let prober = network.prober().ok();
            if !prober.is_some_and(|p| p.connects(job.ip, port, ALIVE)) {
                out.silent = true;
                break;
            }
            in_vain = 0;
        }
    }
    let is_off = out.asked.is_empty() && !job.ports.is_empty();
    (!is_off).then_some(out)
}

/// Saves what a device told.
pub fn keep(
    store: &mut Store,
    site: i64,
    mut answer: Answer,
    topics: Topics,
    now: i64,
) -> Result<(), StoreError> {
    if !topics.encryption {
        // Nobody looked at it, so what is known of it stays.
        for old in store.services(site)?.into_iter().filter(|t| t.device == answer.device) {
            let same = |s: &&mut Service| s.port == old.service.port && s.kind == old.service.kind;
            if let Some(new) = answer.services.iter_mut().find(same) {
                new.tls = old.service.tls;
            }
        }
    }
    store.save_services(answer.device, &answer.asked, &answer.services, answer.silent, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::net::Adapter;
    use bsip_core::probe::{Names, PingReply, Prober};
    use bsip_core::security::Kind as Speaks;
    use std::io;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Port 22 answers. From port 1000 on nothing answers, and `.9` hangs after that.
    #[derive(Default)]
    struct Fake {
        now: AtomicUsize,
        most: AtomicUsize,
        asked: Mutex<Vec<(u8, u16)>>,
        hangs: Arc<AtomicBool>,
    }

    struct FakeProber(Arc<AtomicBool>);

    impl Prober for FakeProber {
        fn is_on_link(&self, _: Ipv4Addr) -> bool {
            true
        }
        fn arp(&self, _: Ipv4Addr) -> Option<bsip_core::mac::Mac> {
            None
        }
        fn ping(&self, _: Ipv4Addr, _: Duration) -> Option<PingReply> {
            None
        }
        fn connects(&self, _: Ipv4Addr, _: u16, _: Duration) -> bool {
            !self.0.load(Ordering::SeqCst)
        }
        fn names(&self, _: Ipv4Addr, _: Duration) -> Names {
            Names::default()
        }
    }

    impl Network for Fake {
        fn adapters(&self) -> io::Result<Vec<Adapter>> {
            Ok(vec![])
        }
        fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
            Ok(Box::new(FakeProber(self.hangs.clone())))
        }
        fn inspect(&self, ip: Ipv4Addr, port: u16, _: Manner) -> Outcome {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            self.asked.lock().unwrap().push((ip.octets()[3], port));
            std::thread::sleep(Duration::from_millis(15));
            self.now.fetch_sub(1, Ordering::SeqCst);
            match port {
                1_000.. => Outcome::Silent,
                100..1_000 => Outcome::Closed,
                _ => Outcome::Found(Box::new(Service::new(port, Speaks::Ssh))),
            }
        }
    }

    fn job(n: u8, ports: &[u16], gentle: bool) -> Job {
        Job { device: n.into(), ip: [127, 0, 0, n].into(), ports: ports.to_vec(), gentle }
    }

    fn run(fake: &Fake, jobs: &[Job]) -> Vec<Answer> {
        let mut out = vec![];
        ask(fake, jobs, Order::default(), &StopFlag::default(), |_, a| out.extend(a));
        out.sort_by_key(|a| a.device);
        out
    }

    #[test]
    fn a_fragile_device_gets_one_connection_at_a_time() {
        let ports = [21, 22, 23, 80];
        let fake = Fake::default();
        assert_eq!(run(&fake, &[job(1, &ports, true)])[0].asked, ports);
        assert_eq!(fake.most.load(Ordering::SeqCst), 1);
        let fake = Fake::default();
        assert_eq!(run(&fake, &[job(1, &ports, false)])[0].services.len(), 4);
        assert!(fake.most.load(Ordering::SeqCst) > 1);
        assert!(is_fragile(None) && is_fragile(Some(Kind::Printer)));
        assert!(!is_fragile(Some(Kind::Server)));
        assert_eq!(seconds(&[job(1, &ports, true), job(2, &ports, false)]), 12);
    }

    #[test]
    fn a_device_that_hangs_is_left_alone() {
        let ports = [22, 1_001, 1_002, 80, 443];
        // A firewall that swallows two ports is no reason to stop.
        let fake = Fake::default();
        let answer = &run(&fake, &[job(9, &ports, true)])[0];
        assert_eq!((answer.asked.as_slice(), answer.silent), (&[22, 80, 443][..], false));
        let fake = Fake::default();
        fake.hangs.store(true, Ordering::SeqCst);
        let answer = &run(&fake, &[job(9, &ports, true)])[0];
        assert_eq!((answer.asked.as_slice(), answer.silent), (&[22][..], true));
        assert_eq!(fake.asked.lock().unwrap().len(), 3, "nothing is asked after that");
        // One that never says anything is off, and one without open ports has nothing to say.
        assert_eq!(run(&fake, &[job(9, &[1_001, 1_002, 80], true)]), []);
        assert_eq!(run(&fake, &[job(9, &[1_001], true)]), []);
        assert_eq!(run(&fake, &[job(9, &[], true)]).len(), 1);
    }

    #[test]
    fn a_stop_ends_it() {
        let (fake, stop) = (Fake::default(), StopFlag::default());
        stop.stop();
        let mut told = 0;
        ask(&fake, &[job(1, &[22], true)], Order::default(), &stop, |_, _| told += 1);
        assert_eq!((told, fake.asked.lock().unwrap().len()), (0, 0));
    }

    #[test]
    fn topics_choose_the_ports() {
        let all = [21, 22, 23, 80, 443, 445, 3_389, 5_900];
        let of = |versions, protocols, encryption| {
            let topics = Topics { versions, protocols, encryption };
            all.into_iter().filter(|p| topics.wants(*p)).collect::<Vec<_>>()
        };
        assert_eq!(of(true, true, true), all);
        assert_eq!(of(false, true, false), [21, 23, 445, 3_389, 5_900]);
        assert_eq!(of(false, false, true), [22, 80, 443, 3_389]);
        assert_eq!(of(false, false, false), []);
    }
}
