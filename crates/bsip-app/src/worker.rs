//! Everything that takes time: the database on one thread, a scan on others. The window sends
//! commands and gets messages, and never waits.

use crate::attach;
use crate::book::{self, Ask, News as BookNews, Shared};
use crate::i18n::{now, tr};
use crate::infra::Infra;
use crate::measure::{self, News};
use crate::network::{connections, Connection, Network};
use crate::reading::{self, Answer, Fault, Refusal};
use crate::run::{identities, known, run_scan, save_clues, Step};
use crate::service::control::Control;
use crate::service::watch::{Post, SendError};
use crate::service::secret::{self, Purpose};
use crate::service::{switch, tray::GO};
use crate::settings::Settings;
use crate::update::{self, Shop, Version};
use crate::watching::{History, ServiceNow, Setup, Watching};
use bsip_core::identify::Identity;
use bsip_core::diff::{compare, Change};
use bsip_core::export::{self, Table};
use bsip_core::device::{Details, Device, State};
use bsip_core::infra::map::{Node, Record};
use bsip_core::mac::Mac;
use bsip_core::monitor::{Goal, Hours};
use bsip_core::scan::{self, Clues, Host, ScanOptions, StopFlag};
use bsip_core::site::Site;
use bsip_core::store::{
    Access, HandledFinding, OpenFinding, ScanLine, Sighting, SiteNumbers, Store, StoreError,
    Summary,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const DAY: i64 = 86_400;
/// How often to look whether the service wrote something.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Seconds after which a running scan says that it still runs.
const CLAIM_EVERY: i64 = 10;
/// Seconds between two readings of the strips, with and without something new.
const SHOW_EVERY: i64 = 10;
const SHOW_AT_LEAST: i64 = 60;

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
    TurnOn(i64),
    TurnOff { only: Option<i64>, delete: bool },
    SaveSetup(i64, Box<Setup>),
    SetWatched(i64, Vec<(i64, Hours)>),
    Pause(i64),
    HandleOutages(Vec<i64>, String),
    History(i64, Goal, u32),
    HistorySize,
    /// Encrypts the token of the bot.
    Seal(Zeroizing<String>),
    /// The access, and the devices that are asked with it. Then they are asked.
    SaveAccess(i64, Box<NewAccess>, Vec<i64>, StopFlag),
    DeleteAccess(i64, i64),
    /// Asks the switches, or only these.
    ReadSwitches(i64, Option<Vec<i64>>, StopFlag),
    /// What they answered.
    SwitchesTold(i64, Vec<(i64, Answer)>),
    SaveRecord(i64, Box<NewRecord>),
    DeleteRecord(i64, i64),
    /// Something outside of the database may have changed.
    LookAgain,
    Close,
}

/// Fills a file that the user chose.
pub type Writer = Box<dyn FnOnce(&std::path::Path) -> std::io::Result<()> + Send>;

/// An access as the user typed it. A secret that is None stays as it was saved.
pub struct NewAccess {
    /// Without its secrets.
    pub access: Access,
    pub secret: Option<Zeroizing<String>>,
    pub privacy: Option<Zeroizing<String>>,
}

/// A connection as the user wrote it down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRecord {
    /// The device; None for a new switch of this name that has no address.
    pub child: Option<Node>,
    pub name: String,
    pub parent: Node,
    pub port: String,
}

/// How far the questions to the switches are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadNews {
    /// So many are asked now.
    Begun(usize),
    /// One has answered, or not.
    Told(i64, Option<Fault>),
    /// All of them. So many things are different from before.
    Ended(usize),
    Refused(Refusal),
}

/// What was asked of Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Restart,
    Update,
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
    pub infra: Arc<Infra>,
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
    /// About the switches of this site.
    Reading(i64, ReadNews),
    Book(BookNews),
    /// The name of the file that was written, nothing when the user left the dialog.
    Exported(Result<Option<String>, String>),
    /// A Wake-on-LAN packet was sent, or why not.
    Woken(Result<(), String>),
    Service(Box<ServiceNow>),
    Watching(Box<Watching>),
    History(Box<History>),
    /// About how many bytes the history has.
    HistorySize(u64),
    /// Monitoring was turned on or off, or why not, and where the data is now.
    Switched { on: bool, result: Result<(), String>, folder: PathBuf },
    Asked(Asked, Result<(), String>),
    /// The service scans now, so the window must wait.
    Busy,
    /// The token of the bot as it may be saved.
    Sealed(Option<String>),
    /// A message was sent with the bot, or why not.
    Tested(Result<(), SendError>),
    /// The icon in the corner or a notice wants this screen.
    Go(String),
    /// About a newer version of the app.
    Update(update::News),
    /// Something could not be read or saved.
    Failed(String),
}

/// What the app needs from outside. Tests and the demonstration bring their own.
#[derive(Clone)]
pub struct Outside {
    pub network: Arc<dyn Network>,
    pub control: Arc<dyn Control>,
    pub post: Arc<dyn Post>,
    pub shop: Arc<dyn Shop>,
    /// The folder of this user, where the data is without monitoring.
    pub own: PathBuf,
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
    outside: Outside,
    thread: Option<std::thread::JoinHandle<()>>,
    book: Shared,
    /// Ends the guard of the profiles when it is dropped.
    guard: Option<(Sender<()>, std::thread::JoinHandle<()>)>,
}

impl Worker {
    pub fn start(
        path: PathBuf,
        outside: Outside,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Receiver<Msg>, Opened), StoreError> {
        let (tx, commands) = channel();
        let (out_tx, messages) = channel();
        let (opened_tx, opened) = channel();
        let out = Out { tx: out_tx, wake };
        let mut keeper = Keeper {
            out: out.clone(),
            outside: outside.clone(),
            tx: tx.clone(),
            error: None,
            site: 0,
            claimed: None,
            version: None,
            service: None,
            shown: 0,
            old: false,
        };
        let thread = std::thread::spawn(move || match open(&path) {
            Ok((store, start)) => {
                let book = start.book.clone();
                let _ = opened_tx.send(Ok(start));
                keeper.run(Data { store: Some(store), path }, &book, &commands);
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
        Ok((Self { tx, out, outside, thread: Some(thread), book, guard }, messages, start))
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
    pub fn handle_outages(&self, outages: Vec<i64>, note: String) {
        self.send(Cmd::HandleOutages(outages, note));
    }

    /// [`Msg::Switched`] tells how it ended. Windows may ask the user first.
    pub fn turn_on(&self, site: i64) {
        self.send(Cmd::TurnOn(site));
    }
    /// For one site, or everywhere: then the service goes as well.
    pub fn turn_off(&self, only: Option<i64>, delete: bool) {
        self.send(Cmd::TurnOff { only, delete });
    }
    pub fn save_setup(&self, site: i64, setup: Setup) {
        self.send(Cmd::SaveSetup(site, Box::new(setup)));
    }
    pub fn set_watched(&self, site: i64, devices: Vec<(i64, Hours)>) {
        self.send(Cmd::SetWatched(site, devices));
    }
    /// 0 goes on at once.
    pub fn pause(&self, until: i64) {
        self.send(Cmd::Pause(until));
    }
    pub fn read_history(&self, site: i64, goal: Goal, days: u32) {
        self.send(Cmd::History(site, goal, days));
    }
    pub fn read_history_size(&self) {
        self.send(Cmd::HistorySize);
    }
    pub fn seal(&self, token: Zeroizing<String>) {
        self.send(Cmd::Seal(token));
    }

    /// Asks Windows for something that takes a while; [`Msg::Asked`] tells how it ended.
    pub fn ask_windows(&self, what: Asked) {
        let (control, out, tx) = (self.outside.control.clone(), self.out.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let result = match what {
                Asked::Restart => control.start(),
                Asked::Update => switch::update(control.as_ref()),
            };
            let _ = tx.send(Cmd::LookAgain);
            out.send(Msg::Asked(what, result));
        });
    }

    /// Asks for the newest version of the app; [`Msg::Update`] brings this and the next answers.
    pub fn check_update(&self) {
        self.beside(|shop, out| {
            out.send(Msg::Update(update::News::Checked(update::ask(shop))));
        });
    }

    pub fn fetch_update(&self, folder: PathBuf, version: Version) -> StopFlag {
        let stop = StopFlag::default();
        let stopped = stop.clone();
        self.beside(move |shop, out| {
            let shown = std::cell::Cell::new(Instant::now());
            let tell = |have| {
                if shown.get().elapsed() > Duration::from_millis(100) {
                    shown.set(Instant::now());
                    out.send(Msg::Update(update::News::Loaded(have)));
                }
            };
            let done = update::fetch(shop, &folder, version, &stopped, tell);
            out.send(Msg::Update(update::News::Fetched(done)));
        });
        stop
    }

    pub fn install_update(&self, folder: PathBuf) {
        self.beside(move |shop, out| {
            let done = update::install(shop, &folder);
            out.send(Msg::Update(update::News::Installed(done)));
        });
    }

    /// Deletes what earlier versions have left.
    pub fn clean_up(&self, folder: PathBuf) {
        let own = self.outside.own.clone();
        self.beside(move |shop, _| update::clean_up(shop.exe(), &[folder, own]));
    }

    pub fn shop(&self) -> &dyn Shop {
        self.outside.shop.as_ref()
    }

    fn beside(&self, work: impl FnOnce(&dyn Shop, &Out) + Send + 'static) {
        let (shop, out) = (self.outside.shop.clone(), self.out.clone());
        std::thread::spawn(move || work(shop.as_ref(), &out));
    }

    /// Sends one message with the bot; [`Msg::Tested`] tells whether it arrived. Without a new
    /// token the saved one is used.
    pub fn test_telegram(&self, token: Zeroizing<String>, saved: String, to: String, text: String) {
        let (post, out) = (self.outside.post.clone(), self.out.clone());
        std::thread::spawn(move || {
            let token = match token.is_empty() {
                true => secret::reveal(Purpose::Telegram, &saved),
                false => Some(token),
            };
            let answer = match token {
                Some(token) => post.send(&token, &to, &text),
                None => Err(SendError::Refused(
                    tr("Không đọc được mã đã lưu.", "The saved token cannot be read.").into(),
                )),
            };
            out.send(Msg::Tested(answer));
        });
    }
    pub fn save_settings(&self, settings: Settings) {
        self.send(Cmd::SaveSettings(settings));
    }

    /// Saves an access and asks its devices. Set the flag to stop asking.
    pub fn save_access(&self, site: i64, access: NewAccess, devices: Vec<i64>) -> StopFlag {
        let stop = StopFlag::default();
        self.send(Cmd::SaveAccess(site, Box::new(access), devices, stop.clone()));
        stop
    }
    pub fn delete_access(&self, site: i64, access: i64) {
        self.send(Cmd::DeleteAccess(site, access));
    }
    /// Asks all switches that have an access, or only these. [`Msg::Reading`] tells the rest.
    pub fn read_switches(&self, site: i64, only: Option<Vec<i64>>) -> StopFlag {
        let stop = StopFlag::default();
        self.send(Cmd::ReadSwitches(site, only, stop.clone()));
        stop
    }
    pub fn save_record(&self, site: i64, record: NewRecord) {
        self.send(Cmd::SaveRecord(site, Box::new(record)));
    }
    pub fn delete_record(&self, site: i64, record: i64) {
        self.send(Cmd::DeleteRecord(site, record));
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
        let (network, out) = (self.outside.network.clone(), self.out.clone());
        std::thread::spawn(move || {
            let tell = |news| out.send(Msg::Measured(news));
            measure::ping(id, &text, network.as_ref(), &stopped, tell);
        });
        stop
    }

    pub fn trace(&self, id: u64, text: String) -> StopFlag {
        let stop = StopFlag::default();
        let (network, out) = (self.outside.network.clone(), self.out.clone());
        let stopped = stop.clone();
        std::thread::spawn(move || {
            let tell = |news| out.send(Msg::Measured(news));
            measure::way(id, &text, network.as_ref(), &stopped, tell);
        });
        stop
    }

    /// Asks for a file and lets `write` fill it; [`Msg::Exported`] tells the end.
    pub fn write_file(&self, files: rfd::FileDialog, write: Writer) {
        let out = self.out.clone();
        std::thread::spawn(move || {
            let answer = files.save_file().map(|path| {
                write(&path).map_err(|e| e.to_string())?;
                Ok(path.file_name().unwrap_or_default().to_string_lossy().into_owned())
            });
            out.send(Msg::Exported(answer.transpose()));
        });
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
        let (network, out) = (self.outside.network.clone(), self.out.clone());
        std::thread::spawn(move || {
            let sent = network.adapters().and_then(|a| bsip_core::wake::send(mac, &a));
            out.send(Msg::Woken(sent.map_err(|e| e.to_string())));
        });
    }

    /// Reads the networks of this computer; [`Msg::Connections`] brings the answer.
    pub fn read_connections(&self) {
        let (network, out) = (self.outside.network.clone(), self.out.clone());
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

fn open(path: &Path) -> Result<(Store, Opened), StoreError> {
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

/// The database, wherever it is now.
struct Data {
    /// None only when it could not be opened again after a move.
    store: Option<Store>,
    path: PathBuf,
}

impl Data {
    fn store(&mut self) -> Result<&mut Store, StoreError> {
        let store = match self.store.take() {
            Some(store) => store,
            None => Store::open(&self.path)?,
        };
        Ok(self.store.insert(store))
    }

    fn folder(&self) -> PathBuf {
        self.path.parent().unwrap_or(Path::new("")).to_path_buf()
    }
}

/// Works on the thread that owns the database.
struct Keeper {
    out: Out,
    outside: Outside,
    tx: Sender<Cmd>,
    /// Why the running scan cannot be saved: the first thing that went wrong.
    error: Option<String>,
    /// The site that the window shows.
    site: i64,
    /// When the running scan last said that it runs.
    claimed: Option<i64>,
    /// Of the database, to see what others changed.
    version: Option<i64>,
    /// What the window knows about the service.
    service: Option<ServiceNow>,
    /// When the window got the strips, and whether there is something newer.
    shown: i64,
    old: bool,
}

impl Keeper {
    fn run(&mut self, mut data: Data, book: &Shared, commands: &Receiver<Cmd>) {
        let mut next = Instant::now();
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            let done = match commands.recv_timeout(wait) {
                Ok(Cmd::Close) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Cmd::TurnOn(site)) => self.turn_on(&mut data, site),
                Ok(Cmd::TurnOff { only, delete }) => self.turn_off(&mut data, only, delete),
                Ok(Cmd::Book(ask)) => data.store().map(|store| self.profiles(store, book, *ask)),
                Ok(cmd) => data.store().and_then(|store| self.handle(store, cmd)),
                Err(RecvTimeoutError::Timeout) => Ok(()),
            };
            if let Err(e) = done {
                self.out.send(Msg::Failed(e.to_string()));
            }
            if Instant::now() >= next {
                next = Instant::now() + LOOK_EVERY;
                // Trouble here comes back every second; the user hears of it with the next command.
                let _ = data.store().and_then(|store| self.look(store));
            }
        }
        if let Some(store) = data.store.filter(|_| self.claimed.is_some()) {
            let _ = store.release_scan();
        }
    }

    /// Tells the window what the service did in the meantime.
    fn look(&mut self, store: &Store) -> Result<(), StoreError> {
        let now = now();
        if self.claimed.is_some_and(|time| (now - time).abs() >= CLAIM_EVERY) {
            self.claimed = Some(now);
            store.claim_scan(now)?;
        }
        let version = store.data_version()?;
        if self.version != Some(version) {
            self.version = Some(version);
            self.old = true;
            let before = self.service.as_ref().map(|s| s.service.revision);
            self.send_service(store)?;
            let after = self.service.as_ref().map(|s| s.service.revision);
            if before.is_some() && before != after {
                self.send_sites(store)?;
                self.send_data(store, self.site)?;
                self.send_watching(store)?;
            }
            if let Some(screen) = store.setting(GO)?.filter(|s| !s.is_empty()) {
                store.set_setting(GO, "")?;
                self.out.send(Msg::Go(screen));
            }
        }
        let age = (now - self.shown).abs();
        let watched = self.service.as_ref().is_some_and(|s| s.on.contains(&self.site));
        if watched && (age >= SHOW_AT_LEAST || self.old && age >= SHOW_EVERY) {
            self.send_watching(store)?;
        }
        Ok(())
    }

    fn send_service(&mut self, store: &Store) -> Result<(), StoreError> {
        let (service, on) = (store.service()?, store.monitored()?);
        let new = ServiceNow { service, on, status: self.outside.control.status() };
        if self.service.as_ref() != Some(&new) {
            self.service = Some(new.clone());
            self.out.send(Msg::Service(Box::new(new)));
        }
        Ok(())
    }

    fn send_watching(&mut self, store: &Store) -> Result<(), StoreError> {
        (self.shown, self.old) = (now(), false);
        let watching = Watching::read(store, self.site, self.shown)?;
        self.out.send(Msg::Watching(Box::new(watching)));
        Ok(())
    }

    /// Both, after the window itself changed something.
    fn send_monitor(&mut self, store: &Store) -> Result<(), StoreError> {
        self.send_service(store)?;
        self.send_watching(store)
    }

    fn turn_on(&mut self, data: &mut Data, site: i64) -> Result<(), StoreError> {
        use crate::service::control::Status;
        let control = self.outside.control.clone();
        let store = data.store()?;
        if store.watches(site)?.is_empty() && store.schedules(site)?.is_empty() {
            Setup::first(store, site)?.save(store, site, now())?;
        }
        let result = match control.status() {
            Status::Running => Ok(()),
            Status::Stopped => control.start(),
            Status::NotInstalled => {
                let store = data.store.take().expect("it was opened above");
                let done = switch::turn_on(control.as_ref(), store, &data.path);
                data.path = done.path;
                data.store = Some(done.store?);
                done.result
            }
        };
        let store = data.store()?;
        // A service that is there but did not start is shown with a button to start it.
        if control.status() != Status::NotInstalled {
            let monitor = store.monitor(site)?;
            store.save_monitor(site, &bsip_core::monitor::Monitor { on: true, ..monitor })?;
        }
        self.version = None;
        self.send_monitor(store)?;
        self.out.send(Msg::Switched { on: true, result, folder: data.folder() });
        Ok(())
    }

    fn turn_off(
        &mut self,
        data: &mut Data,
        only: Option<i64>,
        delete: bool,
    ) -> Result<(), StoreError> {
        let store = data.store()?;
        let mut result = Ok(());
        if let Some(site) = only {
            let monitor = store.monitor(site)?;
            store.save_monitor(site, &bsip_core::monitor::Monitor { on: false, ..monitor })?;
        } else {
            let store = data.store.take().expect("it was opened above");
            let (control, own) = (self.outside.control.clone(), self.outside.own.clone());
            let done = switch::turn_off(control.as_ref(), store, (&data.path, &own));
            data.path = done.path;
            data.store = Some(done.store?);
            result = done.result;
            // The service can be gone although the data could not be moved back.
            if result.is_ok() || control.status() != crate::service::control::Status::Running {
                let store = data.store()?;
                store.stop_monitoring()?;
                if delete {
                    store.delete_history()?;
                }
            }
        }
        self.version = None;
        self.send_monitor(data.store()?)?;
        self.out.send(Msg::Switched { on: false, result, folder: data.folder() });
        Ok(())
    }

    /// False when the service scans; then the window is told.
    fn claim(&mut self, store: &Store) -> bool {
        // A database that cannot be written does not keep the user from scanning.
        let free = store.claim_scan(now()).unwrap_or(true);
        if free {
            self.claimed = Some(now());
        } else {
            self.out.send(Msg::Busy);
        }
        free
    }

    fn release(&mut self, store: &Store) {
        if self.claimed.take().is_some() {
            let _ = store.release_scan();
        }
    }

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
            // The loop does these itself.
            Cmd::Close | Cmd::Book(_) | Cmd::TurnOn(_) | Cmd::TurnOff { .. } => {}
            Cmd::Load(site) => {
                self.site = site;
                self.send_data(store, site)?;
                self.send_monitor(store)?;
            }
            Cmd::SaveSetup(site, setup) => {
                setup.save(store, site, now())?;
                self.send_monitor(store)?;
            }
            Cmd::SetWatched(site, devices) => {
                store.set_watched(site, &devices)?;
                self.send_monitor(store)?;
            }
            Cmd::Pause(until) => {
                store.pause(until)?;
                self.send_service(store)?;
            }
            Cmd::HandleOutages(outages, note) => {
                store.handle_outages(&outages, &note, now())?;
                self.send_watching(store)?;
            }
            Cmd::History(site, goal, days) => {
                let history = History::read(store, (site, goal, days), now())?;
                self.out.send(Msg::History(Box::new(history)));
            }
            Cmd::HistorySize => self.out.send(Msg::HistorySize(store.history_size()?)),
            Cmd::Seal(token) => self.out.send(Msg::Sealed(secret::seal(Purpose::Telegram, &token))),
            Cmd::LookAgain => self.send_service(store)?,
            Cmd::SaveSite(site) => {
                let id = store.save_site(&site)?;
                self.send_sites(store)?;
                self.out.send(Msg::SiteSaved(id));
                if id == self.site {
                    // The review of the VLANs depends on what the site declares.
                    self.send_data(store, id)?;
                }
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
                if !self.claim(store) {
                    return Ok(());
                }
                if options.identify {
                    options.known = known(store, site).unwrap_or_default();
                }
                // When the scan cannot be saved it still runs, and its result can be seen.
                let begun = store.begin_scan(site, &options.targets, &options.ports, now());
                self.error = begun.as_ref().err().map(|e| e.to_string());
                let scan = begun.unwrap_or(0);
                let (tx, out) = (self.tx.clone(), self.out.clone());
                let network = self.outside.network.clone();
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
                self.release(store);
                let saved = saved.map_err(|e| self.error.take().unwrap_or(e.to_string()));
                if saved.is_ok() {
                    self.send_data(store, f.site)?;
                    self.send_sites(store)?;
                }
                let (site, end, seconds) = (f.site, f.end, f.seconds);
                self.out.send(Msg::Ended { site, end, saved, seconds });
            }
            Cmd::Identify(site, options, hosts) => {
                if !self.claim(store) {
                    return Ok(());
                }
                let (tx, network) = (self.tx.clone(), self.outside.network.clone());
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
            Cmd::SaveAccess(site, new, devices, stop) => {
                let Some(access) = sealed(store, site, *new)? else {
                    self.out.send(Msg::Reading(site, ReadNews::Ended(0)));
                    let text = tr(
                        "Windows không mã hoá được mật khẩu, nên chưa lưu.",
                        "Windows could not encrypt the password, so it is not saved.",
                    );
                    self.out.send(Msg::Failed(text.into()));
                    return Ok(());
                };
                let saved = store.save_access(site, &access, &devices);
                if saved.is_err() {
                    self.out.send(Msg::Reading(site, ReadNews::Ended(0)));
                }
                saved?;
                self.send_data(store, site)?;
                self.read_switches(store, site, Some(&devices), stop)?;
            }
            Cmd::DeleteAccess(site, access) => {
                store.delete_access(access)?;
                self.send_data(store, site)?;
            }
            Cmd::ReadSwitches(site, only, stop) => {
                self.read_switches(store, site, only.as_deref(), stop)?;
            }
            Cmd::SwitchesTold(site, answers) => {
                let kept = reading::keep(store, site, &answers, now());
                // The window waits for this message, also when saving failed.
                let new = kept.as_ref().map_or(0, Vec::len);
                self.out.send(Msg::Reading(site, ReadNews::Ended(new)));
                kept?;
                self.send_data(store, site)?;
            }
            Cmd::SaveRecord(site, new) => {
                let child = match new.child {
                    Some(child) => child,
                    None => Node::Box(store.save_box(site, &new.name)?),
                };
                let (parent, port) = (new.parent, new.port);
                store.save_record(site, &Record { id: 0, child, parent, port })?;
                self.send_data(store, site)?;
            }
            Cmd::DeleteRecord(site, record) => {
                let all = store.records(site)?;
                store.delete_record(record)?;
                // A switch that only this connection told about goes with it.
                if let Some(Node::Box(id)) = all.iter().find(|r| r.id == record).map(|r| r.child) {
                    store.delete_box(id)?;
                }
                self.send_data(store, site)?;
            }
            Cmd::Compare(before, after) => {
                let sides = store.side(before)?.zip(store.side(after)?);
                let changes = sides.map(|(a, b)| compare(&a, &b)).unwrap_or_default();
                self.out.send(Msg::Compared { before, after, changes });
            }
            Cmd::Told(site, hosts, clues) => {
                self.release(store);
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

    /// Asks switches on a thread of its own, when the computer is at the site.
    fn read_switches(
        &self,
        store: &Store,
        site: i64,
        only: Option<&[i64]>,
        stop: StopFlag,
    ) -> Result<(), StoreError> {
        let read = reading::jobs(store, site, only);
        let found = store.sites().map(|all| all.into_iter().find(|s| s.id == site));
        let (jobs, found) = match (read, found) {
            (Ok(jobs), Ok(Some(found))) => (jobs, found),
            (read, found) => {
                self.out.send(Msg::Reading(site, ReadNews::Ended(0)));
                return read.map(|_| ()).and(found.map(|_| ()));
            }
        };
        let (tx, out) = (self.tx.clone(), self.out.clone());
        let network = self.outside.network.clone();
        std::thread::spawn(move || {
            if let Err(refusal) = reading::may_ask(network.as_ref(), &found) {
                return out.send(Msg::Reading(site, ReadNews::Refused(refusal)));
            }
            out.send(Msg::Reading(site, ReadNews::Begun(jobs.len())));
            let answers = reading::ask(network.as_ref(), jobs, &stop, |device, answer| {
                let fault = answer.as_ref().err().copied();
                out.send(Msg::Reading(site, ReadNews::Told(device, fault)));
            });
            let _ = tx.send(Cmd::SwitchesTold(site, answers));
        });
        Ok(())
    }

    fn send_sites(&self, store: &Store) -> Result<(), StoreError> {
        self.out.send(Msg::Sites(store.sites()?, store.site_numbers()?));
        Ok(())
    }

    fn send_data(&self, store: &Store, site: i64) -> Result<(), StoreError> {
        let (devices, picture) = (store.devices(site)?, store.picture(site)?);
        let identities = identities(store, site, &devices, &picture)?;
        let infra = Infra::with(store, site, (&devices, &picture, &identities), now())?;
        self.out.send(Msg::Data(Box::new(SiteData {
            site,
            infra: Arc::new(infra),
            identities,
            devices,
            picture,
            open: store.open_findings(site)?,
            handled: store.handled_findings(site, 20)?,
            scans: store.scan_list(site)?,
        })));
        Ok(())
    }
}

/// The access as it may be saved. None when Windows does not encrypt.
fn sealed(store: &Store, site: i64, new: NewAccess) -> Result<Option<Access>, StoreError> {
    let old = store.accesses(site)?.into_iter().find(|a| a.id == new.access.id);
    let old = old.unwrap_or_default();
    let seal = |text: Option<Zeroizing<String>>, old: String| match text {
        None => Some(old),
        Some(text) if text.is_empty() => Some(String::new()),
        Some(text) => secret::seal(Purpose::Snmp, &text),
    };
    let secrets = seal(new.secret, old.secret).zip(seal(new.privacy, old.privacy_secret));
    Ok(secrets.map(|(secret, privacy_secret)| Access { secret, privacy_secret, ..new.access }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::identify::{Clue, Field, Kind, Question};
    use bsip_core::net::Adapter;
    use bsip_core::probe::{Names, PingReply, Prober};
    use bsip_core::infra::{About, Reading};
    use bsip_core::site::Range;
    use bsip_core::snmp::{Login, Trouble};
    use bsip_core::store::Owner;
    use bsip_core::target::parse_targets;
    use std::collections::BTreeMap;
    use std::io;
    use std::net::Ipv4Addr;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// `.1` is the gateway; `.1` to `.5` are online.
    #[derive(Default)]
    struct Fake {
        unplugged: AtomicBool,
        slow: bool,
        asked: Arc<AtomicUsize>,
        /// Questions over SNMP.
        read: AtomicUsize,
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
        fn read(&self, at: Ipv4Addr, login: Login, _: &StopFlag) -> Result<Reading, Trouble> {
            assert_eq!(at, ip(2));
            assert!(matches!(login, Login::V2c { community } if *community == "mau-doc"));
            self.read.fetch_add(1, Ordering::Relaxed);
            let about = About { name: "SW-MAU".into(), ..About::default() };
            Ok(Reading { about, ..Reading::default() })
        }
    }

    fn outside(folder: &Path, network: Arc<Fake>) -> Outside {
        let control = Arc::new(switch::tests::Fake::new(folder.join("shared")));
        let shop = Arc::new(update::made_up::Shelf::empty());
        Outside { network, control, post: Arc::new(NoPost), shop, own: folder.into() }
    }

    struct NoPost;

    impl Post for NoPost {
        fn send(&self, token: &str, _: &str, _: &str) -> Result<(), SendError> {
            if token == "good" { Ok(()) } else { Err(SendError::NotReached) }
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
                Worker::start(path, outside(&folder, fake.clone()), Arc::new(|| {})).unwrap();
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
    fn switches_are_read_at_their_site_only() {
        let t = Test::new("switches", false);
        let site = t.site();
        t.worker().scan(site, options(&[]));
        let device = t.data().devices[1].id;
        t.end();
        let news = || {
            t.wait(|m| match m {
                Msg::Reading(_, news @ (ReadNews::Ended(_) | ReadNews::Refused(_))) => Some(news),
                Msg::Failed(e) => panic!("{e}"),
                _ => None,
            })
        };
        let access = |secret: &str| NewAccess {
            access: Access { name: "Rack".into(), version: 2, ..Access::default() },
            secret: Some(secret.to_string().into()),
            privacy: None,
        };
        // The site does not say which gateway it has, so nothing may be sent.
        t.worker().save_access(site, access("mau-doc"), vec![device]);
        assert_eq!(news(), ReadNews::Refused(Refusal::Unclear));
        assert_eq!(t.fake.read.load(Ordering::Relaxed), 0);
        let of = |mac: u8| Site {
            id: site,
            name: "A".into(),
            gateway_ip: Some(ip(1)),
            gateway_mac: Some(Mac([0, 0x1D, 0xAA, 0, 0, mac])),
            ..Site::default()
        };
        t.worker().save_site(of(9));
        t.worker().read_switches(site, None);
        assert_eq!(news(), ReadNews::Refused(Refusal::Elsewhere));
        assert_eq!(t.fake.read.load(Ordering::Relaxed), 0);
        t.worker().save_site(of(1));
        t.worker().read_switches(site, None);
        assert_eq!(news(), ReadNews::Ended(0));
        let data = t.data();
        assert_eq!(data.infra.saved.len(), 1);
        assert_eq!(data.infra.saved[0].reading.about.name, "SW-MAU");
        // What is saved is not what was typed.
        let sealed = data.infra.accesses[0].secret.clone();
        assert!(!sealed.is_empty() && !sealed.contains("mau-doc"));

        let (child, parent) = (None, Node::Device(device));
        let record = NewRecord { child, name: "Hub".into(), parent, port: "3".into() };
        t.worker().save_record(site, record);
        let data = t.data();
        assert_eq!((data.infra.records.len(), data.infra.boxes.len()), (1, 1));
        t.worker().delete_record(site, data.infra.records[0].id);
        let data = t.data();
        assert_eq!((data.infra.records.len(), data.infra.boxes.len()), (0, 0));
        t.worker().delete_access(site, data.infra.accesses[0].id);
        let data = t.data();
        assert!(data.infra.accesses.is_empty() && data.infra.saved.is_empty());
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
            Worker::start(path, outside(&t.folder, t.fake.clone()), Arc::new(|| {})).unwrap();
        assert_eq!(opened.settings, settings);
        assert_eq!(opened.sites[0].name, "A");
        t.worker = Some(worker);
    }

    #[test]
    fn monitoring_is_turned_on_and_off_and_the_data_moves_along() {
        let t = Test::new("switch", false);
        let site = t.site();
        t.worker().scan(site, options(&[]));
        assert_eq!(t.end().0, End::Complete);
        let switched = |t: &Test| {
            t.wait(|m| match m {
                Msg::Switched { on, result, folder } => Some((on, result, folder)),
                _ => None,
            })
        };
        t.worker().turn_on(site);
        let (on, result, folder) = switched(&t);
        assert_eq!((on, result, folder.clone()), (true, Ok(()), t.folder.join("shared")));
        assert!(folder.join(crate::DATA_FILE).exists());
        let store = Store::open(&folder.join(crate::DATA_FILE)).unwrap();
        assert_eq!(store.monitored().unwrap(), [site]);
        assert_eq!(store.devices(site).unwrap().len(), 5, "the devices came along");
        drop(store);

        t.worker().turn_off(None, false);
        let (on, result, folder) = switched(&t);
        assert_eq!((on, result), (false, Ok(())));
        assert_eq!(folder, t.folder);
        let store = Store::open(&folder.join(crate::DATA_FILE)).unwrap();
        assert!(store.monitored().unwrap().is_empty());
        t.worker().load(site);
        assert_eq!(t.data().devices.len(), 5, "and back");
    }

    #[test]
    fn a_scan_waits_for_the_service() {
        let t = Test::new("busy", false);
        let site = t.site();
        let path = t.folder.join("data.db");
        let store = Store::open_as(&path, Owner::Service).unwrap();
        assert!(store.claim_scan(now()).unwrap());
        t.worker().scan(site, options(&[]));
        let busy = t.wait(|m| match m {
            Msg::Busy => Some(true),
            Msg::Ended { .. } => Some(false),
            _ => None,
        });
        assert!(busy);
        store.release_scan().unwrap();
        t.worker().scan(site, options(&[]));
        assert_eq!(t.end().0, End::Complete);
        assert!(store.claim_scan(now()).unwrap(), "it is free again");
    }

    #[test]
    fn telegram_is_tested_with_the_typed_token() {
        let t = Test::new("telegram", false);
        let answer = |token: &str| {
            let token = Zeroizing::new(token.to_string());
            t.worker().test_telegram(token, String::new(), "1".into(), "a".into());
            t.wait(|m| if let Msg::Tested(answer) = m { Some(answer) } else { None })
        };
        assert_eq!(answer("good"), Ok(()));
        assert_eq!(answer("bad"), Err(SendError::NotReached));
    }

    #[test]
    fn what_the_service_changes_reaches_the_window() {
        let t = Test::new("revision", false);
        let site = t.site();
        let store = Store::open(&t.folder.join("data.db")).unwrap();
        t.worker().load(site);
        t.data();
        store.set_setting(crate::service::tray::GO, "changes").unwrap();
        let wish = t.wait(|m| if let Msg::Go(wish) = m { Some(wish) } else { None });
        assert_eq!(wish, "changes");
        store.bump().unwrap();
        assert_eq!(t.data().site, site, "the lists are read again");
    }
}
