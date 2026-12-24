//! Everything that takes time: the database on one thread, a scan on others. The window sends
//! commands and gets messages, and never waits.

use crate::attach;
use crate::book::{self, Ask, News as BookNews, Shared};
use crate::i18n::now;
use crate::measure::{self, News};
use crate::network::{connections, Connection, Network};
use crate::run::{identities, known, run_scan, save_clues, Step};
use crate::settings::Settings;
use bsip_core::identify::Identity;
use bsip_core::diff::{compare, Change};
use bsip_core::export::{self, Table};
use bsip_core::device::{Details, Device, State};
use bsip_core::mac::Mac;
use bsip_core::scan::{self, Clues, Host, ScanOptions, StopFlag};
use bsip_core::site::Site;
use bsip_core::store::{
    HandledFinding, OpenFinding, ScanLine, Sighting, SiteNumbers, Store, StoreError, Summary,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

const DAY: i64 = 86_400;

pub use crate::run::{End, Finish, Live};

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
    Identify(i64, Box<ScanOptions>, Vec<(i64, Host)>),
    Compare(i64, i64),
    /// Something about the customer profiles.
    Book(Box<Ask>),
    /// The hosts that were asked again, and what they said.
    Told(i64, Vec<(i64, Host)>, Clues),
    Close,
}

/// Everything about one site that the screens show.
#[derive(Debug, Clone, Default)]
pub struct SiteData {
    pub site: i64,
    pub devices: Vec<Device>,
    pub picture: Vec<Sighting>,
    pub open: Vec<OpenFinding>,
    pub handled: Vec<HandledFinding>,
    pub identities: HashMap<i64, Arc<Identity>>,
    /// Scans that have ended, the newest first.
    pub scans: Vec<ScanLine>,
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
    /// Devices were asked again: how many, and how many said something.
    Identified { asked: usize, answered: usize },
    /// What is different between two scans.
    Compared { before: i64, after: i64, changes: Vec<Change> },
    Measured(News),
    Book(BookNews),
    /// The name of the file that was written, nothing when the user left the dialog.
    Exported(Result<Option<String>, String>),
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
    pub book: Shared,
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
    book: Shared,
    /// Ends the guard of the profiles when it is dropped.
    guard: Option<(Sender<()>, std::thread::JoinHandle<()>)>,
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
                let book = start.book.clone();
                let _ = opened_tx.send(Ok(start));
                for cmd in commands {
                    if matches!(cmd, Cmd::Close) {
                        break;
                    }
                    let done = match cmd {
                        Cmd::Book(ask) => {
                            keeper.profiles(&mut store, &book, *ask);
                            Ok(())
                        }
                        cmd => keeper.handle(&mut store, cmd),
                    };
                    if let Err(e) = done {
                        keeper.out.send(Msg::Failed(e.to_string()));
                    }
                }
            }
            Err(e) => {
                let _ = opened_tx.send(Err(e));
            }
        });
        let start = opened.recv().expect("the thread answers before it ends")?;
        let book = start.book.clone();
        let (stop, stopped) = channel();
        let guard = {
            let (book, tx, out) = (book.clone(), tx.clone(), out.clone());
            std::thread::spawn(move || {
                // Copies that a crash has left behind.
                attach::remove_all();
                let send = |ask| drop(tx.send(Cmd::Book(Box::new(ask))));
                book::guard(&book, &stopped, send, |news| out.send(Msg::Book(news)));
            })
        };
        let guard = Some((stop, guard));
        Ok((Self { tx, out, network, thread: Some(thread), book, guard }, messages, start))
    }

    /// [`Msg::Book`] brings the answer.
    pub fn ask(&self, ask: Ask) {
        self.send(Cmd::Book(Box::new(ask)));
    }

    /// Something for the profiles that needs a dialog of Windows or a file, on its own thread.
    pub fn aside(&self, work: impl FnOnce(&dyn Fn(Ask), &dyn Fn(BookNews)) + Send + 'static) {
        let (tx, out) = (self.tx.clone(), self.out.clone());
        std::thread::spawn(move || {
            let send = |ask| drop(tx.send(Cmd::Book(Box::new(ask))));
            work(&send, &|news| out.send(Msg::Book(news)));
        });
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

    /// Asks devices once more what they are; [`Msg::Identified`] tells when it is done.
    pub fn identify(&self, site: i64, options: ScanOptions, hosts: Vec<(i64, Host)>) {
        self.send(Cmd::Identify(site, Box::new(options), hosts));
    }

    /// [`Msg::Compared`] brings the answer.
    pub fn compare(&self, before: i64, after: i64) {
        self.send(Cmd::Compare(before, after));
    }

    /// Pings until the sender that is returned is dropped.
    pub fn ping(&self, id: u64, text: String) -> Sender<()> {
        let (stop, stopped) = channel();
        let (network, out) = (self.network.clone(), self.out.clone());
        std::thread::spawn(move || {
            let tell = |news| out.send(Msg::Measured(news));
            measure::ping(id, &text, network.as_ref(), &stopped, tell);
        });
        stop
    }

    pub fn trace(&self, id: u64, text: String) -> StopFlag {
        let stop = StopFlag::default();
        let (network, out, stopped) = (self.network.clone(), self.out.clone(), stop.clone());
        std::thread::spawn(move || {
            let tell = |news| out.send(Msg::Measured(news));
            measure::way(id, &text, network.as_ref(), &stopped, tell);
        });
        stop
    }

    /// Asks for a file and writes the table into it; [`Msg::Exported`] tells the end.
    pub fn export(&self, files: rfd::FileDialog, table: Table) {
        let out = self.out.clone();
        std::thread::spawn(move || {
            let files = files.add_filter("Excel", &["xlsx"]).add_filter("CSV", &["csv"]);
            let answer = files.save_file().map(|path| {
                export::write(&table, &path).map_err(|e| e.to_string())?;
                Ok(path.file_name().unwrap_or_default().to_string_lossy().into_owned())
            });
            out.send(Msg::Exported(answer.transpose()));
        });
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
        if let Some((stop, guard)) = self.guard.take() {
            drop(stop);
            let _ = guard.join();
        }
        let draft = self.book.close();
        draft.into_iter().for_each(|ask| self.ask(ask));
        if let Some(clip) = self.book.lock().clip.take() {
            clip.clear();
        }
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
    let book = Shared::new(book::load(&store)?);
    Ok((store, Opened { settings, sites, numbers, book }))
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
    fn profiles(&self, store: &mut Store, book: &Shared, ask: Ask) {
        let imports = matches!(ask, Ask::Import(..));
        let tell = |news| self.out.send(Msg::Book(news));
        if let Err(e) = book::answer(store, book, ask, &tell) {
            tell(BookNews::Failed(e.to_string()));
        }
        // It may have created sites.
        if imports {
            if let Err(e) = self.send_sites(store) {
                self.out.send(Msg::Failed(e.to_string()));
            }
        }
    }

    fn handle(&mut self, store: &mut Store, cmd: Cmd) -> Result<(), StoreError> {
        match cmd {
            Cmd::Close | Cmd::Book(_) => {}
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
            Cmd::Scan(site, mut options, stop) => {
                if options.identify {
                    options.known = known(store, site).unwrap_or_default();
                }
                // When the scan cannot be saved it still runs, and its result can be seen.
                let begun = store.begin_scan(site, &options.targets, &options.ports, now());
                self.error = begun.as_ref().err().map(|e| e.to_string());
                let scan = begun.unwrap_or(0);
                let (tx, out, network) = (self.tx.clone(), self.out.clone(), self.network.clone());
                std::thread::spawn(move || {
                    let tell = |step| match step {
                        Step::Show(live) => out.send(Msg::Live(live)),
                        Step::Save(hosts) => drop(tx.send(Cmd::SaveHosts(scan, hosts))),
                    };
                    let finish = run_scan(site, scan, *options, &stop, network.as_ref(), &tell);
                    let _ = tx.send(Cmd::Finish(Box::new(finish)));
                });
            }
            Cmd::SaveHosts(scan, hosts) => {
                if let Err(e) = store.save_hosts(scan, &hosts) {
                    self.error.get_or_insert(e.to_string());
                }
            }
            Cmd::Finish(f) => {
                let saved = f.save(store, now());
                let saved = saved.map_err(|e| self.error.take().unwrap_or(e.to_string()));
                if saved.is_ok() {
                    self.send_data(store, f.site)?;
                    self.send_sites(store)?;
                }
                let (site, end, seconds) = (f.site, f.end, f.seconds);
                self.out.send(Msg::Ended { site, end, saved, seconds });
            }
            Cmd::Identify(site, options, hosts) => {
                let (tx, network) = (self.tx.clone(), self.network.clone());
                std::thread::spawn(move || {
                    let all: Vec<Host> = hosts.iter().map(|(_, host)| host.clone()).collect();
                    let (events, _) = channel();
                    let stop = StopFlag::default();
                    let told = network.prober().map(|prober| {
                        scan::identify(&options, &all, prober.as_ref(), &stop, &events)
                    });
                    let _ = tx.send(Cmd::Told(site, hosts, told.unwrap_or_default()));
                });
            }
            Cmd::Compare(before, after) => {
                let sides = store.side(before)?.zip(store.side(after)?);
                let changes = sides.map(|(a, b)| compare(&a, &b)).unwrap_or_default();
                self.out.send(Msg::Compared { before, after, changes });
            }
            Cmd::Told(site, hosts, clues) => {
                let answered = clues.values().filter(|c| !c.is_empty()).count();
                let asked = hosts.len();
                let hosts = hosts.into_iter().map(|(device, host)| (host, Some(device)));
                let saved = save_clues(store, site, hosts.collect(), &clues, now());
                // The window waits for this message, also when saving failed.
                self.out.send(Msg::Identified { asked, answered });
                saved?;
                self.send_data(store, site)?;
            }
        }
        Ok(())
    }

    fn send_sites(&self, store: &Store) -> Result<(), StoreError> {
        self.out.send(Msg::Sites(store.sites()?, store.site_numbers()?));
        Ok(())
    }

    fn send_data(&self, store: &Store, site: i64) -> Result<(), StoreError> {
        let (devices, picture) = (store.devices(site)?, store.picture(site)?);
        self.out.send(Msg::Data(Box::new(SiteData {
            site,
            identities: identities(store, site, &devices, &picture)?,
            devices,
            picture,
            open: store.open_findings(site)?,
            handled: store.handled_findings(site, 20)?,
            scans: store.scan_list(site)?,
        })));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::identify::{Clue, Field, Kind, Question};
    use bsip_core::net::Adapter;
    use bsip_core::probe::{Names, PingReply, Prober};
    use bsip_core::site::Range;
    use bsip_core::target::parse_targets;
    use std::collections::BTreeMap;
    use std::io;
    use std::net::Ipv4Addr;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    /// `.1` is the gateway; `.1` to `.5` are online.
    #[derive(Default)]
    struct Fake {
        unplugged: AtomicBool,
        slow: bool,
        asked: Arc<AtomicUsize>,
    }
    /// Waits so long for an answer, and counts the questions.
    struct FakeProber(Duration, Arc<AtomicUsize>);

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
        /// The third host says nothing.
        fn ask(&self, ip: Ipv4Addr, question: &Question, _: Duration) -> Vec<Clue> {
            self.1.fetch_add(1, Ordering::Relaxed);
            let is_web = matches!(question, Question::Web { .. }) && ip.octets()[3] != 3;
            is_web.then(|| Clue::new(Field::WebTitle, "TL-WA1201")).flatten().into_iter().collect()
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
            Ok(Box::new(FakeProber(Duration::from_millis(wait), self.asked.clone())))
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
    fn devices_are_identified_once_and_again_when_asked() {
        let t = Test::new("identify", false);
        let site = t.site();
        let asked = || t.fake.asked.swap(0, Ordering::Relaxed);
        t.worker().scan(site, options(&[80]));
        let mut live = BTreeMap::new();
        let data = t.wait(|m| match m {
            Msg::Live(l) => {
                live.extend(l.identities);
                None
            }
            Msg::Data(d) => Some(*d),
            _ => None,
        });
        t.end();
        let kind = |identity: &Identity| identity.kind.as_ref().map(|k| k.value);
        let of = |data: &SiteData, n: usize| kind(&data.identities[&data.devices[n].id]);
        assert_eq!(live.len(), 5);
        assert_eq!(of(&data, 0), Some(Kind::AccessPoint));
        assert_eq!(kind(&live[&ip(1)]), Some(Kind::AccessPoint));
        assert_ne!(of(&data, 2), Some(Kind::AccessPoint));
        assert_eq!(asked(), 10);

        // The next scan asks only the one that said nothing, and forgets nobody.
        t.worker().scan(site, options(&[80]));
        let data = t.data();
        t.end();
        assert_eq!((asked(), of(&data, 0)), (2, Some(Kind::AccessPoint)));

        let hosts = data.picture[1..3].iter().map(|s| (s.device.unwrap(), s.host.clone()));
        t.worker().identify(site, options(&[]), hosts.collect());
        let count = t.wait(|m| match m {
            Msg::Identified { asked, answered } => Some((asked, answered)),
            _ => None,
        });
        assert_eq!((count, asked()), ((2, 1), 4));
        assert_eq!(of(&t.data(), 1), Some(Kind::AccessPoint));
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
