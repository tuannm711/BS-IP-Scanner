//! Everything that takes time: the database on one thread, a scan on others. The window sends
//! commands and gets messages, and never waits.

use crate::i18n::now;
use crate::network::{connections, Connection, Network};
use crate::settings::Settings;
use bsip_core::device::{Details, Device, State};
use bsip_core::mac::Mac;
use bsip_core::scan::{self, Host, Phase, ScanEvent, ScanOptions, StopFlag};
use bsip_core::site::Site;
use bsip_core::store::{
    HandledFinding, OpenFinding, Sighting, SiteNumbers, Status, Store, StoreError, Summary,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often a running scan tells the window what is new, saves, and looks at the adapters.
const SHOW_EVERY: Duration = Duration::from_millis(100);
const SAVE_EVERY: Duration = Duration::from_secs(1);
const LOOK_EVERY: Duration = Duration::from_secs(2);
const DAY: i64 = 86_400;

enum Cmd {
    Load(i64),
    SaveSite(Site),
    DeleteSite(i64),
    SetState(i64, Vec<i64>, State),
    SaveDetails(i64, i64, Details),
    HandleFinding(i64, i64, String),
    SaveSettings(Settings),
    Scan(i64, Box<ScanOptions>, StopFlag),
    SaveHosts(i64, Vec<Host>),
    Finish(Box<Finish>),
    Close,
}

struct Finish {
    site: i64,
    scan: i64,
    hosts: Vec<Host>,
    end: End,
    seconds: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Complete,
    Stopped,
    /// The adapter went away during the scan.
    NetworkLost,
}

/// Everything about one site that the screens show.
#[derive(Debug, Clone, Default)]
pub struct SiteData {
    pub site: i64,
    pub devices: Vec<Device>,
    pub picture: Vec<Sighting>,
    pub open: Vec<OpenFinding>,
    pub handled: Vec<HandledFinding>,
}

#[derive(Debug, Clone)]
pub struct Live {
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
    /// Hosts that are new or changed since the last message.
    pub hosts: Vec<Host>,
}

#[derive(Debug)]
pub enum Msg {
    Sites(Vec<Site>, HashMap<i64, SiteNumbers>),
    /// A site was saved; its id.
    SiteSaved(i64),
    SiteDeleted(i64),
    Data(Box<SiteData>),
    Connections(Result<Vec<Connection>, String>),
    Live(Live),
    Ended { site: i64, end: End, saved: Result<Summary, String>, seconds: f32 },
    /// A Wake-on-LAN packet was sent, or why not.
    Woken(Result<(), String>),
    /// Something could not be read or saved.
    Failed(String),
}

/// What is needed to paint the first picture.
#[derive(Debug)]
pub struct Opened {
    pub settings: Settings,
    pub sites: Vec<Site>,
    pub numbers: HashMap<i64, SiteNumbers>,
}

/// Sends messages to the window and wakes it up.
#[derive(Clone)]
struct Out {
    tx: Sender<Msg>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Out {
    fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        (self.wake)();
    }
}

pub struct Worker {
    tx: Sender<Cmd>,
    out: Out,
    network: Arc<dyn Network>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    pub fn start(
        path: PathBuf,
        network: Arc<dyn Network>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Receiver<Msg>, Opened), StoreError> {
        let (tx, commands) = channel();
        let (out_tx, messages) = channel();
        let (opened_tx, opened) = channel();
        let out = Out { tx: out_tx, wake };
        let mut keeper =
            Keeper { out: out.clone(), network: network.clone(), tx: tx.clone(), error: None };
        let thread = std::thread::spawn(move || match open(&path) {
            Ok((mut store, start)) => {
                let _ = opened_tx.send(Ok(start));
                for cmd in commands {
                    if matches!(cmd, Cmd::Close) {
                        break;
                    }
                    if let Err(e) = keeper.handle(&mut store, cmd) {
                        keeper.out.send(Msg::Failed(e.to_string()));
                    }
                }
            }
            Err(e) => {
                let _ = opened_tx.send(Err(e));
            }
        });
        let start = opened.recv().expect("the thread answers before it ends")?;
        Ok((Self { tx, out, network, thread: Some(thread) }, messages, start))
    }

    fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn load(&self, site: i64) {
        self.send(Cmd::Load(site));
    }
    pub fn save_site(&self, site: Site) {
        self.send(Cmd::SaveSite(site));
    }
    pub fn delete_site(&self, site: i64) {
        self.send(Cmd::DeleteSite(site));
    }
    pub fn set_state(&self, site: i64, devices: Vec<i64>, state: State) {
        self.send(Cmd::SetState(site, devices, state));
    }
    pub fn save_details(&self, site: i64, device: i64, details: Details) {
        self.send(Cmd::SaveDetails(site, device, details));
    }
    pub fn handle_finding(&self, site: i64, finding: i64, note: String) {
        self.send(Cmd::HandleFinding(site, finding, note));
    }
    pub fn save_settings(&self, settings: Settings) {
        self.send(Cmd::SaveSettings(settings));
    }

    /// Starts a scan. Set the flag to stop it.
    pub fn scan(&self, site: i64, options: ScanOptions) -> StopFlag {
        let stop = StopFlag::default();
        self.send(Cmd::Scan(site, Box::new(options), stop.clone()));
        stop
    }

    /// Asks a computer to start; [`Msg::Woken`] tells whether the packet left.
    pub fn wake(&self, mac: Mac) {
        let (network, out) = (self.network.clone(), self.out.clone());
        std::thread::spawn(move || {
            let sent = network.adapters().and_then(|a| bsip_core::wake::send(mac, &a));
            out.send(Msg::Woken(sent.map_err(|e| e.to_string())));
        });
    }

    /// Reads the networks of this computer; [`Msg::Connections`] brings the answer.
    pub fn read_connections(&self) {
        let (network, out) = (self.network.clone(), self.out.clone());
        std::thread::spawn(move || {
            let answer = connections(network.as_ref()).map_err(|e| e.to_string());
            out.send(Msg::Connections(answer));
        });
    }
}

impl Drop for Worker {
    /// Waits until everything sent before is saved.
    fn drop(&mut self) {
        self.send(Cmd::Close);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn open(path: &std::path::Path) -> Result<(Store, Opened), StoreError> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let store = Store::open(path)?;
    let settings = Settings::load(|key| store.setting(key).ok().flatten());
    if settings.delete_old_scans {
        store.delete_scans_before(now() - i64::from(settings.keep_days) * DAY)?;
    }
    let (sites, numbers) = (store.sites()?, store.site_numbers()?);
    Ok((store, Opened { settings, sites, numbers }))
}

/// Works on the thread that owns the database.
struct Keeper {
    out: Out,
    network: Arc<dyn Network>,
    tx: Sender<Cmd>,
    /// Why the running scan cannot be saved: the first thing that went wrong.
    error: Option<String>,
}

impl Keeper {
    fn handle(&mut self, store: &mut Store, cmd: Cmd) -> Result<(), StoreError> {
        match cmd {
            Cmd::Close => {}
            Cmd::Load(site) => self.send_data(store, site)?,
            Cmd::SaveSite(site) => {
                let id = store.save_site(&site)?;
                self.send_sites(store)?;
                self.out.send(Msg::SiteSaved(id));
            }
            Cmd::DeleteSite(site) => {
                store.delete_site(site)?;
                self.send_sites(store)?;
                self.out.send(Msg::SiteDeleted(site));
            }
            Cmd::SetState(site, devices, state) => {
                store.set_state(&devices, state, now())?;
                self.send_data(store, site)?;
            }
            Cmd::SaveDetails(site, device, details) => {
                store.save_details(device, &details)?;
                self.send_data(store, site)?;
            }
            Cmd::HandleFinding(site, finding, note) => {
                store.handle_finding(finding, &note, now())?;
                self.send_data(store, site)?;
            }
            Cmd::SaveSettings(settings) => {
                for (key, value) in settings.save() {
                    store.set_setting(key, &value)?;
                }
            }
            Cmd::Scan(site, options, stop) => {
                // When the scan cannot be saved it still runs, and its result can be seen.
                let begun = store.begin_scan(site, &options.targets, &options.ports, now());
                self.error = begun.as_ref().err().map(|e| e.to_string());
                let scan = begun.unwrap_or(0);
                let (tx, out, network) = (self.tx.clone(), self.out.clone(), self.network.clone());
                std::thread::spawn(move || {
                    let finish = run_scan(site, scan, *options, &stop, network.as_ref(), &tx, &out);
                    let _ = tx.send(Cmd::Finish(Box::new(finish)));
                });
            }
            Cmd::SaveHosts(scan, hosts) => {
                if let Err(e) = store.save_hosts(scan, &hosts) {
                    self.error.get_or_insert(e.to_string());
                }
            }
            Cmd::Finish(f) => {
                let status = match f.end {
                    End::Complete => Status::Complete,
                    End::Stopped | End::NetworkLost => Status::Stopped,
                };
                let saved = store
                    .save_hosts(f.scan, &f.hosts)
                    .and_then(|()| store.finish_scan(f.scan, status, now()));
                let saved = saved.map_err(|e| self.error.take().unwrap_or(e.to_string()));
                if saved.is_ok() {
                    self.send_data(store, f.site)?;
                    self.send_sites(store)?;
                }
                let (site, end, seconds) = (f.site, f.end, f.seconds);
                self.out.send(Msg::Ended { site, end, saved, seconds });
            }
        }
        Ok(())
    }

    fn send_sites(&self, store: &Store) -> Result<(), StoreError> {
        self.out.send(Msg::Sites(store.sites()?, store.site_numbers()?));
        Ok(())
    }

    fn send_data(&self, store: &Store, site: i64) -> Result<(), StoreError> {
        self.out.send(Msg::Data(Box::new(SiteData {
            site,
            devices: store.devices(site)?,
            picture: store.picture(site)?,
            open: store.open_findings(site)?,
            handled: store.handled_findings(site, 20)?,
        })));
        Ok(())
    }
}

/// True when an adapter that the scan uses is no longer there.
fn is_lost(used: &[Ipv4Addr], network: &dyn Network) -> bool {
    let now = network.adapters().unwrap_or_default();
    used.iter().any(|ip| !now.iter().any(|a| a.ip == *ip))
}

fn run_scan(
    site: i64,
    scan: i64,
    mut options: ScanOptions,
    stop: &StopFlag,
    network: &dyn Network,
    tx: &Sender<Cmd>,
    out: &Out,
) -> Finish {
    let start = Instant::now();
    let finish = |hosts, end| {
        Finish { site, scan, hosts, end, seconds: start.elapsed().as_secs_f32() }
    };
    let adapters = network.adapters().unwrap_or_default();
    let first = options.targets.first().copied().unwrap_or(Ipv4Addr::UNSPECIFIED);
    let near = adapters.iter().find(|a| a.contains(first));
    let used = near.or_else(|| adapters.iter().find(|a| a.gateway.is_some()));
    let (Some(used), Ok(prober)) = (used, network.prober()) else {
        return finish(vec![], End::NetworkLost);
    };
    options.gateway = used.gateway;
    let used = [used.ip];

    let mut hosts: BTreeMap<Ipv4Addr, Host> = BTreeMap::new();
    let total = options.targets.len();
    let mut live = Live { phase: Phase::Discovery, done: 0, total, hosts: vec![] };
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
                out.send(Msg::Live(Live { hosts: pick(&mut to_show), ..live.clone() }));
            }
            if saved.elapsed() >= SAVE_EVERY && !to_save.is_empty() {
                saved = Instant::now();
                let _ = tx.send(Cmd::SaveHosts(scan, pick(&mut to_save)));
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
    let Ok(report) = report else { return finish(hosts.into_values().collect(), End::Stopped) };
    // A cable that was pulled out at the very end must not make devices look offline.
    let end = match report.stopped {
        _ if lost || is_lost(&used, network) => End::NetworkLost,
        true => End::Stopped,
        false => End::Complete,
    };
    finish(report.hosts, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::net::Adapter;
    use bsip_core::probe::{Names, PingReply, Prober};
    use bsip_core::site::Range;
    use bsip_core::target::parse_targets;
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// `.1` is the gateway; `.1` to `.5` are online.
    #[derive(Default)]
    struct Fake {
        unplugged: AtomicBool,
        slow: bool,
    }
    struct FakeProber(Duration);

    fn ip(n: u8) -> Ipv4Addr {
        Ipv4Addr::new(10, 0, 0, n)
    }

    impl Prober for FakeProber {
        fn is_on_link(&self, _: Ipv4Addr) -> bool {
            true
        }
        fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
            std::thread::sleep(self.0);
            let n = ip.octets()[3];
            (n <= 5).then_some(Mac([0, 0x1D, 0xAA, 0, 0, n]))
        }
        fn ping(&self, ip: Ipv4Addr, _: Duration) -> Option<PingReply> {
            (ip.octets()[3] <= 5).then_some(PingReply { rtt_ms: 1, ttl: 64 })
        }
        fn connects(&self, _: Ipv4Addr, port: u16, _: Duration) -> bool {
            port == 80
        }
        fn names(&self, ip: Ipv4Addr, _: Duration) -> Names {
            Names { dns: Some(format!("pc-{}", ip.octets()[3])), ..Names::default() }
        }
    }

    impl Network for Fake {
        fn adapters(&self) -> io::Result<Vec<Adapter>> {
            if self.unplugged.load(Ordering::Relaxed) {
                return Ok(vec![]);
            }
            Ok(vec![Adapter {
                name: "Ethernet".into(),
                ip: ip(200),
                prefix: 24,
                mac: Some(Mac([0, 1, 2, 3, 4, 5])),
                gateway: Some(ip(1)),
                dns: vec![],
            }])
        }
        fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
            let wait = if self.slow { 40 } else { 0 };
            Ok(Box::new(FakeProber(Duration::from_millis(wait))))
        }
    }

    struct Test {
        folder: PathBuf,
        worker: Option<Worker>,
        rx: Receiver<Msg>,
        fake: Arc<Fake>,
    }

    impl Test {
        fn new(name: &str, slow: bool) -> Self {
            let folder = format!("bsip-app-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = std::fs::remove_dir_all(&folder);
            let fake = Arc::new(Fake { slow, ..Fake::default() });
            let path = folder.join("data.db");
            let (worker, rx, opened) =
                Worker::start(path, fake.clone(), Arc::new(|| {})).unwrap();
            assert!(opened.sites.is_empty());
            Self { folder, worker: Some(worker), rx, fake }
        }
        fn worker(&self) -> &Worker {
            self.worker.as_ref().unwrap()
        }
        /// Waits for the message that `pick` wants.
        fn wait<T>(&self, mut pick: impl FnMut(Msg) -> Option<T>) -> T {
            loop {
                let msg = self.rx.recv_timeout(Duration::from_secs(20)).expect("a message");
                if let Some(value) = pick(msg) {
                    return value;
                }
            }
        }
        fn site(&self) -> i64 {
            let range = Range { include: "10.0.0.0/24".into(), exclude: String::new() };
            let site = Site { name: "A".into(), ranges: vec![range], ..Site::default() };
            self.worker().save_site(site);
            self.wait(|m| if let Msg::SiteSaved(id) = m { Some(id) } else { None })
        }
        fn data(&self) -> SiteData {
            self.wait(|m| if let Msg::Data(d) = m { Some(*d) } else { None })
        }
        fn end(&self) -> (End, Option<Summary>) {
            self.wait(|m| match m {
                Msg::Ended { end, saved, .. } => Some((end, saved.ok())),
                Msg::Failed(e) => panic!("{e}"),
                _ => None,
            })
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            self.worker = None;
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn options(ports: &[u16]) -> ScanOptions {
        ScanOptions::new(parse_targets("10.0.0.0/24", "").unwrap(), ports.to_vec())
    }

    #[test]
    fn a_scan_is_shown_saved_and_can_be_approved() {
        let t = Test::new("scan", false);
        let site = t.site();
        t.worker().scan(site, options(&[22, 80]));
        let data = t.data();
        let (end, summary) = t.end();
        assert_eq!(end, End::Complete);
        assert_eq!(summary.unwrap().online, 5);
        assert_eq!((data.devices.len(), data.picture.len(), data.open.len()), (5, 5, 5));
        assert_eq!(data.picture[2].host.open_ports, [80]);
        assert_eq!(data.devices[2].name(), Some("pc-3"));

        let ids = data.devices.iter().map(|d| d.id).collect();
        t.worker().set_state(site, ids, State::Approved);
        let data = t.data();
        assert!(data.open.is_empty() && data.handled.len() == 5);
        assert!(data.devices.iter().all(|d| d.state == State::Approved));
    }

    #[test]
    fn a_scan_that_cannot_be_saved_says_why() {
        let t = Test::new("unsaved", false);
        t.worker().scan(77, options(&[]));
        let saved = t.wait(|m| if let Msg::Ended { saved, .. } = m { Some(saved) } else { None });
        assert!(saved.unwrap_err().contains("FOREIGN KEY"), "there is no site 77");
    }

    #[test]
    fn a_deleted_site_is_gone() {
        let t = Test::new("delete", false);
        let site = t.site();
        t.worker().delete_site(site);
        let left = t.wait(|m| if let Msg::Sites(s, _) = m { Some(s.len()) } else { None });
        assert_eq!(left, 0);
        assert_eq!(t.wait(|m| if let Msg::SiteDeleted(id) = m { Some(id) } else { None }), site);
    }

    #[test]
    fn a_stopped_scan_keeps_what_it_found() {
        let t = Test::new("stop", true);
        let site = t.site();
        let mut o = options(&[]);
        o.discovery_workers = 2;
        let stop = t.worker().scan(site, o);
        t.wait(|m| matches!(m, Msg::Live(live) if !live.hosts.is_empty()).then_some(()));
        stop.stop();
        let (end, summary) = t.end();
        assert_eq!(end, End::Stopped);
        assert!((1..=5).contains(&summary.unwrap().online));
    }

    #[test]
    fn a_pulled_cable_ends_the_scan() {
        let t = Test::new("cable", true);
        let site = t.site();
        let mut o = options(&[]);
        o.discovery_workers = 1;
        t.worker().scan(site, o);
        t.wait(|m| matches!(m, Msg::Live(live) if !live.hosts.is_empty()).then_some(()));
        t.fake.unplugged.store(true, Ordering::Relaxed);
        assert_eq!(t.end().0, End::NetworkLost);
        // Without any network a scan ends at once.
        t.worker().scan(site, options(&[]));
        assert_eq!(t.end().0, End::NetworkLost);
    }

    #[test]
    fn the_gateway_tells_where_the_computer_is() {
        let t = Test::new("gateway", false);
        t.worker().read_connections();
        let all = t.wait(|m| if let Msg::Connections(c) = m { Some(c) } else { None }).unwrap();
        assert_eq!(all[0].gateway_mac, Some(Mac([0, 0x1D, 0xAA, 0, 0, 1])));
        assert_eq!(all[0].subnet(), "10.0.0.0/24");
    }

    #[test]
    fn closing_the_app_saves_first() {
        let mut t = Test::new("close", false);
        let site = t.site();
        let settings = Settings { site, english: true, ..Settings::default() };
        t.worker().save_settings(settings.clone());
        t.worker = None;
        let path = t.folder.join("data.db");
        let (worker, _rx, opened) =
            Worker::start(path, t.fake.clone(), Arc::new(|| {})).unwrap();
        assert_eq!(opened.settings, settings);
        assert_eq!(opened.sites[0].name, "A");
        t.worker = Some(worker);
    }
}
