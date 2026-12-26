//! The work of the service: rounds of questions, scans by schedule, and what to tell. Everything
//! that waits for the network runs on threads of its own; this one owns the database.

use super::log::Log;
use super::place::{Finder, Place};
use crate::i18n::{last_monthly, local_seconds, set_english, tr};
use crate::network::{connections, Connection, Network};
use crate::infra::short_port;
use crate::checking::{self, Order};
use crate::flaws;
use crate::rating;
use crate::reading;
use crate::run::{identities, known, run_scan, End, Finish, Step};
use crate::searching;
use crate::settings::Settings;
use crate::shield;
use crate::trf;
use crate::update::Shop;
use crate::words::{self, tells_address, Fact, Spot, Who};
use bsip_core::findings;
use bsip_core::mac::Mac;
use bsip_core::monitor::incident::{incidents, Kind as Lasting, What};
use bsip_core::monitor::notice::{is_quiet, Kind};
use bsip_core::monitor::schedule::{minute, How, Repeat, Schedule};
use bsip_core::monitor::track::{Answer, Event, Limits, Track};
use bsip_core::monitor::{Goal, Monitor, Watch};
use bsip_core::probe::Prober;
use bsip_core::scan::{Phase, StopFlag};
use bsip_core::site::Site;
use bsip_core::security::known::Known;
use bsip_core::speed::{Speed, Trouble};
use bsip_core::store::{Beat, Notice, Sample, State, Status, Store, StoreError, Way};
use bsip_core::target::{is_internal, parse_targets};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Seconds between two looks at the network this computer is in.
const LOOK_EVERY: i64 = 15;
/// After so long without an answer the computer may have slept, and be anywhere now.
const LOOK_OLD: i64 = 45;
const BEAT_EVERY: i64 = 10;
const CLEAN_EVERY: i64 = 86_400;
/// Certificates come to their end, and somebody may bring a newer file of weaknesses.
const JUDGE_EVERY: i64 = 3_600;
const FILE_EVERY: i64 = 60;
/// The minute of the day at which a site is assessed once a month.
const ASSESS_AT: u16 = 8 * 60;
/// So many targets are asked at the same time.
const TOGETHER: usize = 64;
const PING: Duration = Duration::from_secs(1);
/// How long to wait after Telegram could not be reached, and after it said no.
const SEND_AGAIN: i64 = 60;
const REFUSED_AGAIN: i64 = 900;
/// The topic of everything that the list of outages can say better at the end of quiet hours.
pub const OUTAGES: &str = "outages";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// Telegram answered, and said no. Its words, without the token.
    Refused(String),
    NotReached,
}

/// Sends messages to Telegram.
pub trait Post: Send + Sync {
    fn send(&self, token: &str, to: &str, text: &str) -> Result<(), SendError>;

    /// The number of the person `@name`, when they wrote to the bot lately. A bot can send to the
    /// `@name` of a channel, but never to that of a person.
    fn find(&self, _token: &str, _name: &str) -> Option<String> {
        None
    }
}

/// What the service needs from outside.
#[derive(Clone)]
pub struct Outside {
    pub network: Arc<dyn Network>,
    pub post: Arc<dyn Post>,
    /// Decrypts the token of the bot.
    pub reveal: fn(&str) -> Option<zeroize::Zeroizing<String>>,
    /// Has the key of the file of known weaknesses.
    pub shop: Arc<dyn Shop>,
    /// Where that file is.
    pub folder: PathBuf,
}

/// One question of a round.
#[derive(Debug, Clone, Copy)]
struct Question {
    watch: i64,
    ip: Ipv4Addr,
    mac: Option<Mac>,
    /// Outside of this network: only a ping can reach it.
    far: bool,
}

enum Done {
    Looked(Vec<Connection>),
    Asked { site: i64, time: i64, answers: Vec<(i64, Answer)> },
    Step(Step),
    Scanned(Box<Finish>),
    Read { site: i64, answers: Vec<(i64, reading::Answer)> },
    Sent(Vec<(i64, Result<(), SendError>)>),
    /// What one device told in a check of the security.
    Told { site: i64, answer: checking::Answer },
    Checked { devices: usize },
    /// Who hands out addresses. Nothing when the computer is not at the site any more.
    Searched { site: i64, found: Option<searching::Found> },
    Measured { site: i64, speed: Result<Speed, Trouble>, wireless: bool },
}

/// A check of the security.
struct Check {
    id: i64,
    site: i64,
    stop: StopFlag,
    claimed: i64,
}

struct Scan {
    site: i64,
    stop: StopFlag,
    how: How,
    /// Of all parts of the scan together, in percent.
    done: usize,
    claimed: i64,
}

/// Everything about the site that is watched now.
struct Plan {
    site: Site,
    monitor: Monitor,
    watches: Vec<Watch>,
    schedules: Vec<(Schedule, i64)>,
    devices: HashMap<i64, (Ipv4Addr, Option<Mac>)>,
    /// When the switches were read last, by whomever. None when nobody is to be read.
    last_reading: Option<i64>,
    /// The security is not checked for a time that was before this one.
    checked: i64,
    /// When somebody asked last who hands out addresses.
    searched: i64,
    /// The same as `checked` for the assessment and for the speed of the internet.
    assessed: i64,
    measured: i64,
}

pub struct Service {
    store: Store,
    outside: Outside,
    log: Log,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    settings: Settings,
    /// Sites that are turned on.
    sites: Vec<Site>,
    plan: Option<Plan>,
    paused_until: i64,
    silent_until: i64,
    /// Of the database, to see what others changed.
    version: Option<i64>,
    finder: Finder,
    place: Option<Place>,
    looking: bool,
    next_look: i64,
    /// When the last answer came.
    looked: i64,
    asking: bool,
    next_round: i64,
    tracks: HashMap<i64, Track>,
    scan: Option<Scan>,
    /// Switches are being read.
    reading: Option<StopFlag>,
    next_reading: i64,
    check: Option<Check>,
    /// Somebody is asked who hands out addresses, or the internet is measured.
    searching: Option<StopFlag>,
    next_search: i64,
    measuring: Option<StopFlag>,
    known: Option<Arc<Known>>,
    /// When the file was written that `known` comes from.
    known_from: Option<SystemTime>,
    next_file: i64,
    next_judging: i64,
    sending: bool,
    next_send: i64,
    /// Something may have been kept back in the quiet hours.
    held: bool,
    beat: Beat,
    next_beat: i64,
    next_clean: i64,
    last_tick: i64,
}

impl Service {
    pub fn new(store: Store, outside: Outside, log: Log, now: i64) -> Result<Self, StoreError> {
        store.service_started(env!("CARGO_PKG_VERSION"), now)?;
        // Nobody else scans as the service, so an old claim is one of a crash.
        store.release_scan()?;
        let (tx, rx) = channel();
        Ok(Self {
            store,
            outside,
            log,
            tx,
            rx,
            settings: Settings::default(),
            sites: vec![],
            plan: None,
            paused_until: 0,
            silent_until: 0,
            version: None,
            finder: Finder::default(),
            place: None,
            looking: false,
            next_look: 0,
            looked: 0,
            asking: false,
            next_round: 0,
            tracks: HashMap::new(),
            scan: None,
            reading: None,
            next_reading: 0,
            check: None,
            searching: None,
            next_search: 0,
            measuring: None,
            known: None,
            known_from: None,
            next_file: 0,
            next_judging: 0,
            sending: false,
            next_send: 0,
            held: true,
            beat: Beat::default(),
            next_beat: 0,
            next_clean: 0,
            last_tick: 0,
        })
    }

    /// Works until something comes from `stop`, or it is dropped.
    pub fn run(mut self, stop: &Receiver<()>) {
        self.log.write(tr("Dịch vụ bắt đầu chạy.", "The service has started."));
        let mut trouble = None;
        while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
            stop.recv_timeout(Duration::from_secs(1))
        {
            let answer = self.tick(crate::i18n::now()).err().map(|e| e.to_string());
            // The same trouble every second is one line.
            if answer != trouble {
                if let Some(e) = &answer {
                    self.log.write(&trf!("Lỗi dữ liệu: {}", "Data error: {}", e));
                }
                trouble = answer;
            }
        }
        self.end(crate::i18n::now());
        self.log.write(tr("Dịch vụ dừng.", "The service has stopped."));
    }

    /// Saves what the running scan has found and says goodbye.
    fn end(&mut self, now: i64) {
        if let Some(stop) = &self.reading {
            // The window reads them, or the next service.
            stop.stop();
        }
        self.searching.iter().chain(&self.measuring).for_each(StopFlag::stop);
        if let Some(check) = self.check.take() {
            check.stop.stop();
            let _ = self.store.finish_safety(check.id, Status::Stopped, 0, now);
        }
        if let Some(scan) = &self.scan {
            scan.stop.stop();
            while self.scan.is_some() {
                match self.rx.recv_timeout(Duration::from_secs(15)) {
                    Ok(done) => drop(self.done(done, now)),
                    Err(_) => break,
                }
            }
        }
        let _ = self.store.release_scan();
        let _ = self.store.beat(now, Beat::default());
    }

    /// One step of the work. Called every second.
    pub fn tick(&mut self, now: i64) -> Result<(), StoreError> {
        if now < self.last_tick {
            // Somebody set the clock back.
            (self.next_look, self.next_round, self.next_beat) = (now, now, now);
            self.looked = 0;
            (self.next_send, self.next_clean, self.next_reading) = (now, now, now);
            (self.next_file, self.next_judging, self.next_search) = (now, now, now);
        }
        self.last_tick = now;
        while let Ok(done) = self.rx.try_recv() {
            self.done(done, now)?;
        }
        let version = self.store.data_version()?;
        if self.version != Some(version) {
            self.reload(now)?;
            self.version = Some(version);
        }
        if !self.looking && now >= self.next_look {
            self.next_look = now + LOOK_EVERY;
            self.look();
        }
        let state = self.state(now);
        if state == State::Running {
            self.round(now)?;
            self.schedules(now)?;
            self.read_switches(now)?;
            self.check(now)?;
            self.judge_security(now)?;
            self.search(now)?;
            self.measure(now)?;
            self.assess(now)?;
            self.summary(now)?;
        }
        self.keep_scan(state, now)?;
        self.send(now)?;
        self.tell_state(state, now)?;
        if now >= self.next_clean {
            self.next_clean = now + CLEAN_EVERY;
            self.store.clean_history(now, self.settings.history_days.into())?;
        }
        Ok(())
    }

    fn state(&self, now: i64) -> State {
        match self.place {
            _ if self.sites.is_empty() => State::Idle,
            _ if self.paused_until > now => State::Paused,
            Some(Place::At(_)) if self.plan.is_some() => State::Running,
            Some(Place::NoNetwork) => State::NoNetwork,
            Some(Place::Unclear) => State::Unclear,
            Some(Place::Elsewhere | Place::GatewayChanged(..)) => State::Elsewhere,
            // It has not looked yet.
            _ => State::Unclear,
        }
    }

    /// Reads everything that the user may have changed.
    fn reload(&mut self, now: i64) -> Result<(), StoreError> {
        let service = self.store.service()?;
        (self.paused_until, self.silent_until) = (service.paused_until, service.silent_until);
        self.settings = Settings::load(|key| self.store.setting(key).ok().flatten());
        set_english(self.settings.english);
        let on = self.store.monitored()?;
        self.sites = self.store.sites()?.into_iter().filter(|s| on.contains(&s.id)).collect();
        let site = match self.place {
            Some(Place::At(id)) => Some(id),
            _ => self.plan.as_ref().map(|p| p.site.id),
        };
        self.open(site, now)
    }

    /// Makes the plan for the site where the computer is.
    fn open(&mut self, site: Option<i64>, now: i64) -> Result<(), StoreError> {
        let before = self.plan.take().map(|p| (p.site.id, p.monitor.every));
        let site = site.and_then(|id| self.sites.iter().find(|s| s.id == id).cloned());
        let Some(site) = site else {
            self.tracks.clear();
            return Ok(());
        };
        let id = site.id;
        let monitor = self.store.monitor(id)?;
        let watches = self.store.watches(id)?;
        let devices = self.store.devices(id)?;
        let devices = devices.into_iter().map(|d| (d.id, (d.ip, d.mac))).collect();
        let schedules = self.store.schedules(id)?;
        let last_reading = self.store.last_reading(id)?;
        if before != Some((id, monitor.every)) {
            self.next_round = now;
        }
        if before.map(|(site, _)| site) != Some(id) {
            self.tracks.clear();
            self.next_reading = now;
            self.next_judging = now;
            self.next_search = now;
        }
        // Outages that were open when the service ended go on, and those of targets that nobody
        // watches any more end.
        let latest = self.store.latest(id)?;
        let mut over = Vec::new();
        let outages = self.store.outages(id, i64::MAX)?;
        let open = |watch: i64, kind| {
            let of = |o: &&bsip_core::monitor::incident::Outage| {
                o.watch == watch && o.kind == kind && o.end.is_none()
            };
            outages.iter().find(of).map(|o| o.start)
        };
        for o in outages.iter().filter(|o| o.end.is_none()) {
            if !watches.iter().any(|w| w.id == o.watch) {
                let until = latest.get(&o.watch).map_or(now, |l| l.time.min(now));
                over.push((o.watch, match o.kind {
                    Lasting::Lost => Event::Back { since: o.start, until },
                    Lasting::Slow => Event::Fast { since: o.start, until },
                }));
            }
        }
        self.tracks.retain(|id, _| watches.iter().any(|w| w.id == *id));
        for w in &watches {
            self.tracks.entry(w.id).or_insert_with(|| {
                let last = latest.get(&w.id).map(|l| l.time.min(now));
                Track::resume(open(w.id, Lasting::Lost), open(w.id, Lasting::Slow), last)
            });
        }
        if !over.is_empty() {
            self.store.save_round(now, monitor.every.into(), &[], &over)?;
        }
        let last = self.store.safeties(id, 1)?.first().map_or(0, |c| c.started);
        let from = self.store.setting(&since(id))?.and_then(|t| t.parse().ok()).unwrap_or(now);
        let checked = last.max(from);
        let searched = self.store.line(id)?.searched.unwrap_or(0);
        let last = self.store.assessments(id, 1)?.first().map_or(0, |a| a.time);
        let assessed = last.max(self.begun(&assess_since(id), now)?);
        let speeds = self.store.speeds(id)?;
        let last = speeds.iter().find(|m| m.partner.is_none()).map_or(0, |m| m.time);
        let measured = last.max(self.begun(&speed_since(id), now)?);
        self.plan = Some(Plan {
            site,
            monitor,
            watches,
            schedules,
            devices,
            last_reading,
            checked,
            searched,
            assessed,
            measured,
        });
        Ok(())
    }

    /// Since when a schedule is as it is now. The first time this is asked it begins.
    fn begun(&self, key: &str, now: i64) -> Result<i64, StoreError> {
        if let Some(time) = self.store.setting(key)?.and_then(|t| t.parse().ok()) {
            return Ok(time);
        }
        self.store.set_setting(key, &now.to_string())?;
        Ok(now)
    }

    fn look(&mut self) {
        self.looking = true;
        let (network, tx) = (self.outside.network.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Done::Looked(connections(network.as_ref()).unwrap_or_default()));
        });
    }

    fn done(&mut self, done: Done, now: i64) -> Result<(), StoreError> {
        match done {
            Done::Looked(all) => {
                self.looking = false;
                self.looked = now;
                let place = self.finder.find(&self.sites, &all);
                if self.place != Some(place) {
                    self.moved(place, now)?;
                }
            }
            Done::Asked { site, time, answers } => {
                self.asking = false;
                if self.plan.as_ref().is_some_and(|p| p.site.id == site) {
                    self.judge(time, &answers, now)?;
                }
            }
            Done::Step(Step::Show(live)) => {
                if let Some(scan) = &mut self.scan {
                    let part = live.done * 100 / live.total.max(1);
                    // Looking for hosts is most of the work.
                    scan.done = match live.phase {
                        Phase::Discovery => part * 70 / 100,
                        Phase::Ports => 70 + part * 15 / 100,
                        Phase::Names => 85 + part * 5 / 100,
                        Phase::Identify => 90 + part * 9 / 100,
                    };
                }
            }
            Done::Step(Step::Save(hosts)) => {
                // Everything is saved again at the end.
                if let Some(id) = self.scan.as_ref().and(self.running_scan()) {
                    self.store.save_hosts(id, &hosts)?;
                }
            }
            Done::Scanned(finish) => self.scanned(&finish, now)?,
            Done::Read { site, answers } => {
                self.reading = None;
                let new = reading::keep(&mut self.store, site, &answers, now)?;
                self.store.bump()?;
                self.open(self.plan.as_ref().map(|p| p.site.id), now)?;
                if self.plan.as_ref().is_some_and(|p| p.site.id == site) {
                    self.tell_switches(&new, now)?;
                }
            }
            Done::Told { site, answer } => {
                checking::keep(&mut self.store, site, answer, Order::default().topics, now)?;
            }
            Done::Checked { devices } => {
                let Some(check) = self.check.take() else { return Ok(()) };
                self.store.release_scan()?;
                let stopped = check.stop.is_set();
                let status = if stopped { Status::Stopped } else { Status::Complete };
                self.store.finish_safety(check.id, status, devices, now)?;
                let text = match stopped {
                    true => tr("Kiểm tra bảo mật dừng giữa chừng", "Security check stopped"),
                    false => tr("Kiểm tra bảo mật xong", "Security check complete"),
                };
                self.log.write(&trf!("{}: {} thiết bị.", "{}: {} devices.", text, devices));
                self.store.bump()?;
                self.open(self.plan.as_ref().map(|p| p.site.id), now)?;
                self.next_judging = now + JUDGE_EVERY;
                self.settle(check.site, now)?;
            }
            Done::Searched { site, found } => {
                self.searching = None;
                if let Some(found) = found {
                    self.searched(site, &found, now)?;
                }
            }
            Done::Measured { site, speed, wireless } => {
                self.measuring = None;
                let Ok(speed) = speed else {
                    self.log.write(tr(
                        "Không đo được tốc độ internet.",
                        "The speed of the internet could not be measured.",
                    ));
                    return Ok(());
                };
                let news = rating::keep_internet(&mut self.store, site, &speed, wireless, now)?;
                self.store.bump()?;
                if let Some(detail) = news {
                    self.tell_site(site, Kind::SlowInternet, None, detail, now)?;
                }
            }
            Done::Sent(all) => {
                self.sending = false;
                for (id, answer) in all {
                    match answer {
                        Ok(()) => self.store.notice_sent(id)?,
                        Err(e) => {
                            let wait = match &e {
                                SendError::NotReached => SEND_AGAIN,
                                SendError::Refused(text) => {
                                    let text = trf!(
                                        "Telegram từ chối tin nhắn: {}",
                                        "Telegram refused a message: {}",
                                        text
                                    );
                                    self.log.write(&text);
                                    REFUSED_AGAIN
                                }
                            };
                            self.next_send = now + wait;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The computer is at another place than before.
    fn moved(&mut self, place: Place, now: i64) -> Result<(), StoreError> {
        let text = match place {
            Place::At(_) => tr("Đúng địa điểm, bắt đầu theo dõi.", "At the site; watching."),
            Place::NoNetwork => tr("Máy không có mạng, tạm dừng.", "No network; pausing."),
            Place::Elsewhere => tr("Máy ở nơi khác, tạm dừng.", "At another place; pausing."),
            Place::Unclear => tr(
                "Gateway không trả lời, chưa rõ máy ở đâu.",
                "The gateway is silent; the place is unclear.",
            ),
            Place::GatewayChanged(..) => tr(
                "Gateway trả lời bằng MAC khác, tạm dừng.",
                "The gateway has another MAC address; pausing.",
            ),
        };
        self.log.write(text);
        self.place = Some(place);
        match place {
            Place::At(site) => self.open(Some(site), now)?,
            Place::GatewayChanged(site, _) => {
                let plan = self.plan.as_ref().filter(|p| p.site.id == site);
                let known = plan.and_then(|p| Some((p.site.gateway_ip?, p.site.gateway_mac)));
                if let Some((ip, own)) = known {
                    let kind = findings::Kind::GatewayChanged;
                    let own = own.map(|m| m.to_string()).unwrap_or_default();
                    // Without a device for the gateway there is no finding, but still a notice.
                    let open = self.store.open_findings(site)?;
                    let old = open.iter().any(|f| f.finding.kind == kind && f.finding.ip == ip);
                    self.store.add_finding(site, kind, ip, &own, now)?;
                    if !old {
                        self.tell(Kind::GatewayMac, Fact::GatewayMac, now)?;
                    }
                    self.store.bump()?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn has_looked(&self, now: i64) -> bool {
        now - self.looked <= LOOK_OLD
    }

    /// Between two looks the computer can be taken to another network, where nothing may be asked.
    fn is_still_there(&mut self, now: i64) -> bool {
        let adapters = self.outside.network.adapters().unwrap_or_default();
        let there = self.has_looked(now) && self.finder.is_still_there(&adapters);
        if !there {
            self.next_look = now;
        }
        there
    }

    /// Starts to ask everybody when it is time.
    fn round(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = &self.plan else { return Ok(()) };
        if self.asking || now < self.next_round {
            return Ok(());
        }
        let every = i64::from(plan.monitor.every);
        if !self.is_still_there(now) {
            return Ok(());
        }
        let Some(plan) = &self.plan else { return Ok(()) };
        // Keeps its rhythm, but never runs after lost time.
        self.next_round += every;
        if self.next_round <= now {
            self.next_round = now + every;
        }
        let local = local_seconds(now);
        let mut questions = Vec::new();
        let mut over = Vec::new();
        for w in &plan.watches {
            if !w.hours.contains(local) {
                let track = self.tracks.entry(w.id).or_default();
                over.extend(track.close().into_iter().map(|e| (w.id, e)));
                continue;
            }
            let (ip, mac) = match w.goal {
                Goal::Internet => (Some(plan.monitor.internet), None),
                Goal::Gateway => (plan.site.gateway_ip, plan.site.gateway_mac),
                Goal::Device(id) => match plan.devices.get(&id) {
                    Some((ip, mac)) => (Some(*ip), *mac),
                    None => (None, None),
                },
            };
            let far = w.goal == Goal::Internet;
            questions.extend(ip.map(|ip| Question { watch: w.id, ip, mac, far }));
        }
        if !over.is_empty() {
            self.store.save_round(now, every, &[], &over)?;
        }
        if questions.is_empty() {
            return Ok(());
        }
        self.asking = true;
        let (site, tx) = (plan.site.id, self.tx.clone());
        let network = self.outside.network.clone();
        std::thread::spawn(move || {
            let mut answers = match network.prober() {
                Ok(prober) => ask_all(prober.as_ref(), &questions),
                Err(_) => vec![],
            };
            // A cable that was pulled out in the meantime is no outage of the others.
            if network.adapters().map_or(true, |all| all.is_empty()) {
                answers.clear();
            }
            let _ = tx.send(Done::Asked { site, time: now, answers });
        });
        Ok(())
    }

    /// Saves the answers of a round, and tells what they mean.
    fn judge(&mut self, time: i64, answers: &[(i64, Answer)], now: i64) -> Result<(), StoreError> {
        let Some(plan) = &self.plan else { return Ok(()) };
        let m = &plan.monitor;
        let limits = Limits { every: m.every.into(), fails: m.fails, slow_ms: m.slow_ms };
        let (mut samples, mut events) = (Vec::new(), Vec::new());
        // They came in any order; what is told keeps the order of the list.
        let mut answers = answers.to_vec();
        answers.sort_by_key(|(watch, _)| *watch);
        for (watch, answer) in &answers {
            // Not watched any more since the question was sent.
            let Some(w) = plan.watches.iter().find(|w| w.id == *watch) else { continue };
            let track = self.tracks.entry(w.id).or_default();
            events.extend(track.see(time, *answer, limits).into_iter().map(|e| (w.goal, w.id, e)));
            let (slow, lost) = (track.is_slow(), track.is_lost());
            samples.push(Sample { watch: w.id, answer: *answer, slow, lost });
        }
        let saved: Vec<(i64, Event)> = events.iter().map(|(_, id, e)| (*id, *e)).collect();
        self.store.save_round(time, m.every.into(), &samples, &saved)?;
        if events.is_empty() {
            return Ok(());
        }
        self.store.bump()?;
        self.tell_events(&events.into_iter().map(|(g, _, e)| (g, e)).collect::<Vec<_>>(), now)
    }

    /// One notice for everything of a kind that happened in one round.
    fn tell_events(&mut self, events: &[(Goal, Event)], now: i64) -> Result<(), StoreError> {
        let devices = |pick: fn(&Event) -> Option<(i64, i64)>| -> Vec<(i64, (i64, i64))> {
            let device = |(goal, event): &(Goal, Event)| match goal {
                Goal::Device(id) => Some((*id, pick(event)?)),
                _ => None,
            };
            events.iter().filter_map(device).collect()
        };
        let of = |wanted: Goal| events.iter().filter(move |(goal, _)| *goal == wanted);
        let mut lost = devices(|e| match e {
            Event::Lost { since } => Some((*since, 0)),
            _ => None,
        });
        let back = devices(|e| match e {
            Event::Back { since, until } => Some((*since, *until)),
            _ => None,
        });
        let slow = devices(|e| match e {
            Event::Slow { since } => Some((*since, 0)),
            _ => None,
        });

        let kinds = self.plan.as_ref().map(|p| p.monitor.kinds.clone()).unwrap_or_default();
        let mut internet_told = false;
        for (_, event) in of(Goal::Gateway) {
            match event {
                Event::Lost { since } => {
                    let internet =
                        of(Goal::Internet).any(|(_, e)| matches!(e, Event::Lost { .. }));
                    let fact =
                        Fact::GatewayLost { since: *since, others: lost.len(), internet };
                    self.tell(Kind::Internet, fact, now)?;
                    internet_told = internet;
                    if kinds.contains(&Kind::Internet) {
                        // The notice about the gateway counts them.
                        lost.clear();
                    }
                }
                Event::Back { since, until } => {
                    let fact = Fact::GatewayBack { since: *since, until: *until };
                    self.tell(Kind::Internet, fact, now)?;
                    internet_told =
                        of(Goal::Internet).any(|(_, e)| matches!(e, Event::Back { .. }));
                }
                _ => {}
            }
        }
        for (_, event) in of(Goal::Internet).filter(|_| !internet_told) {
            let gateway = self.goal_is_lost(Goal::Gateway);
            match event {
                // With a silent gateway this is no news.
                Event::Lost { since } if !gateway => {
                    self.tell(Kind::Internet, Fact::InternetLost { since: *since }, now)?;
                }
                Event::Back { since, until } => {
                    let fact = Fact::InternetBack { since: *since, until: *until };
                    self.tell(Kind::Internet, fact, now)?;
                }
                _ => {}
            }
        }
        let first = |all: &[(i64, (i64, i64))]| all.iter().map(|x| x.1 .0).min();
        let ids = |all: &[(i64, (i64, i64))]| all.iter().map(|x| x.0).collect::<Vec<_>>();
        if let Some(since) = first(&lost) {
            let who = self.who(&ids(&lost), true)?;
            self.tell(Kind::Lost, Fact::Lost { who, since }, now)?;
        }
        if let Some(since) = first(&back) {
            let until = back.iter().map(|x| x.1 .1).max().unwrap_or(now);
            let who = self.who(&ids(&back), true)?;
            self.tell(Kind::Lost, Fact::Back { who, since, until }, now)?;
        }
        if let Some(since) = first(&slow) {
            let who = self.who(&ids(&slow), true)?;
            self.tell(Kind::Slow, Fact::Slow { who, since }, now)?;
        }
        Ok(())
    }

    fn goal_is_lost(&self, goal: Goal) -> bool {
        let watch = self.plan.iter().flat_map(|p| &p.watches).find(|w| w.goal == goal);
        watch.and_then(|w| self.tracks.get(&w.id)).is_some_and(Track::is_lost)
    }

    /// What devices are called. `by_ip` names those without a name by their address, on this
    /// computer only.
    fn who(&self, ids: &[i64], by_ip: bool) -> Result<Vec<Who>, StoreError> {
        let Some(plan) = &self.plan else { return Ok(vec![]) };
        let site = plan.site.id;
        let devices = self.store.devices(site)?;
        let picture = self.store.picture(site)?;
        let found = identities(&self.store, site, &devices, &picture)?;
        let one = |id: &i64| {
            let Some(d) = devices.iter().find(|d| d.id == *id) else { return Who::default() };
            let name = d.name().map(str::to_string);
            let kind = d.details.kind.or_else(|| {
                found.get(id).and_then(|i| i.kind.as_ref()).map(|k| k.value)
            });
            let kind = kind.map(|k| crate::screens::about::kind_name(k).to_string());
            let far = if self.settings.telegram_types {
                kind
            } else {
                // A name made of an address must not leave this computer.
                name.clone().filter(|n| !tells_address(n)).or(kind)
            };
            Who { near: name.or_else(|| by_ip.then(|| d.ip.to_string())), far }
        };
        Ok(ids.iter().map(one).collect())
    }

    fn is_quiet(&self, now: i64) -> bool {
        self.plan.as_ref().is_some_and(|p| {
            let m = &p.monitor;
            m.quiet && is_quiet(minute(local_seconds(now)), m.quiet_from, m.quiet_to)
        })
    }

    /// Writes a notice when the user wants this kind. The tray and Telegram fetch it.
    fn tell(&mut self, kind: Kind, fact: Fact, now: i64) -> Result<(), StoreError> {
        let Some(plan) = &self.plan else { return Ok(()) };
        if !plan.monitor.kinds.contains(&kind) || self.silent_until > now {
            return Ok(());
        }
        let held = self.is_quiet(now);
        self.held |= held;
        let topic = match kind {
            Kind::Lost | Kind::Internet | Kind::Slow => OUTAGES.to_string(),
            _ => format!("{} {now}", kind.code()),
        };
        self.add_notice(&fact, topic, held, now)
    }

    fn add_notice(
        &self,
        fact: &Fact,
        topic: String,
        held: bool,
        now: i64,
    ) -> Result<(), StoreError> {
        let Some(plan) = &self.plan else { return Ok(()) };
        let (title, body) = fact.near(&plan.site.name, now);
        let notice = Notice {
            id: 0,
            site: plan.site.id,
            created: now,
            topic,
            look: fact.look().into(),
            title,
            body,
            line: fact.line(false, now),
            far: fact.far(&plan.site.name, now),
            far_line: fact.line(true, now),
        };
        let way = Way { held, windows: true, telegram: self.settings.telegram };
        self.store.add_notice(&notice, way)
    }

    /// Tells in one notice what happened in the quiet hours, when they are over.
    fn summary(&mut self, now: i64) -> Result<(), StoreError> {
        if !self.held || self.is_quiet(now) {
            return Ok(());
        }
        self.held = false;
        let Some(plan) = &self.plan else { return Ok(()) };
        let (site, m) = (plan.site.id, plan.monitor.clone());
        let held = self.store.take_held(site)?;
        let Some(from) = held.iter().map(|n| n.created).min() else { return Ok(()) };
        let (mut near, mut far) = (Vec::new(), Vec::new());
        for n in held.iter().filter(|n| n.topic != OUTAGES) {
            near.push(n.line.clone());
            far.push(n.far_line.clone());
        }
        if held.iter().any(|n| n.topic == OUTAGES) {
            // `take_held` keeps only the last notice about outages; the list knows them all.
            let start = from - i64::from(m.every * (m.fails + 1)) - 12 * 3_600;
            let all = incidents(&self.store.outages(site, start)?);
            let begin = quiet_start(&m, now);
            let new = all.iter().filter(|i| {
                let kind = match i.what {
                    What::Device | What::Many => Kind::Lost,
                    What::Gateway | What::Internet => Kind::Internet,
                    What::Slow => Kind::Slow,
                };
                let ended = i.end.is_some_and(|end| end >= begin);
                m.kinds.contains(&kind) && (i.found >= begin || ended)
            });
            let mut ids: Vec<i64> = Vec::new();
            let new: Vec<_> = new.collect();
            for goal in new.iter().flat_map(|i| i.outages.iter().map(|o| o.goal)) {
                if let Goal::Device(id) = goal {
                    ids.push(id);
                }
            }
            ids.dedup();
            let who = self.who(&ids, true)?;
            for i in new.iter().rev() {
                for (list, is_far) in [(&mut near, false), (&mut far, true)] {
                    let name = |goal: Goal| match goal {
                        Goal::Internet => "Internet".to_string(),
                        Goal::Gateway => "Gateway".to_string(),
                        Goal::Device(id) => {
                            let who = ids.iter().position(|d| *d == id).map(|n| &who[n]);
                            let pick = |w: &Who| match is_far {
                                true => w.far.clone(),
                                false => w.near.clone(),
                            };
                            who.and_then(pick).unwrap_or_else(|| {
                                tr("Một thiết bị chưa rõ tên", "A device without a name").into()
                            })
                        }
                    };
                    list.push(words::sentence(i, &name, now));
                }
            }
        }
        if near.is_empty() {
            return Ok(());
        }
        let night = m.quiet_from > m.quiet_to;
        let fact = Fact::Quiet { night, near, far };
        self.add_notice(&fact, format!("quiet {now}"), false, now)
    }

    /// Starts the scan that is due, or the one the user asked for.
    fn schedules(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = &self.plan else { return Ok(()) };
        // A wish that is taken too early would be lost.
        if self.scan.is_some() || self.check.is_some() || !self.has_looked(now) {
            return Ok(());
        }
        if self.store.take_wanted_scan()? {
            // When the window scans at this moment, its result is as good.
            return self.start_scan(How::Full, "", None, now);
        }
        let local = local_seconds(now);
        let due = plan.schedules.iter().find(|(s, last)| {
            s.on && s.repeat.is_due(local_seconds(*last), local)
        });
        let Some((s, _)) = due else { return Ok(()) };
        let (how, range, id) = (s.how, s.range.clone(), s.id);
        self.start_scan(how, &range, Some(id), now)
    }

    fn start_scan(
        &mut self,
        how: How,
        range: &str,
        schedule: Option<i64>,
        now: i64,
    ) -> Result<(), StoreError> {
        if !self.is_still_there(now) || !self.store.claim_scan(now)? {
            return Ok(());
        }
        if let (Some(id), Some(plan)) = (schedule, &mut self.plan) {
            self.store.schedule_ran(id, now)?;
            plan.schedules.iter_mut().filter(|(s, _)| s.id == id).for_each(|x| x.1 = now);
        }
        let Some(plan) = &self.plan else { return Ok(()) };
        let site = plan.site.id;
        let targets = targets(&plan.site, range);
        if targets.is_empty() {
            let text = tr(
                "Lịch quét không còn địa chỉ nào trong địa điểm.",
                "A schedule has no address of the site any more.",
            );
            self.log.write(text);
            return self.store.release_scan();
        }
        let mut options = self.settings.scan_options(targets);
        match how {
            How::Find => (options.ports, options.identify) = (vec![], false),
            How::Full => {}
            How::Gentle => options = options.gentle(),
        }
        if options.identify {
            options.known = known(&self.store, site).unwrap_or_default();
        }
        let id = self.store.begin_scan(site, &options.targets, &options.ports, now)?;
        let stop = StopFlag::default();
        self.scan = Some(Scan { site, stop: stop.clone(), how, done: 0, claimed: now });
        self.next_beat = now;
        self.log.write(&trf!(
            "Bắt đầu quét {} địa chỉ.",
            "Scanning {} addresses.",
            options.targets.len()
        ));
        let (network, tx) = (self.outside.network.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let steps = Mutex::new(tx.clone());
            let tell = |step| {
                if let Ok(tx) = steps.lock() {
                    let _ = tx.send(Done::Step(step));
                }
            };
            let finish = run_scan(site, id, options, &stop, network.as_ref(), &tell);
            let _ = tx.send(Done::Scanned(Box::new(finish)));
        });
        Ok(())
    }

    /// Asks the switches when it is time. Whoever asked them last, also the window, counts.
    fn read_switches(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = &self.plan else { return Ok(()) };
        let Some(last) = plan.last_reading.filter(|_| plan.monitor.gear) else { return Ok(()) };
        let (site, every) = (plan.site.id, i64::from(plan.monitor.gear_every) * 60);
        let due = self.next_reading.max(last.min(now) + every);
        if self.reading.is_some() || now < due || !self.is_still_there(now) {
            return Ok(());
        }
        // Also when nothing can be saved it is not tried every second.
        self.next_reading = now + every;
        let jobs = reading::jobs(&self.store, site, None)?;
        let stop = StopFlag::default();
        self.reading = Some(stop.clone());
        let (network, tx) = (self.outside.network.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let answers = reading::ask(network.as_ref(), jobs, &stop, |_, _| {});
            let _ = tx.send(Done::Read { site, answers });
        });
        Ok(())
    }

    /// Asks all services what they are, when the user wants it and it is time.
    fn check(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = self.plan.as_ref().filter(|p| p.monitor.safety) else { return Ok(()) };
        if self.scan.is_some() || self.check.is_some() {
            return Ok(());
        }
        let repeat = Repeat::Weekly { day: plan.monitor.safety_day, at: plan.monitor.safety_at };
        let site = plan.site.id;
        if !repeat.is_due(local_seconds(plan.checked), local_seconds(now))
            || !self.is_still_there(now)
            || !self.store.claim_scan(now)?
        {
            return Ok(());
        }
        let order = Order::default();
        let jobs = checking::jobs(&self.store, site, None, order)?;
        let (id, stop) = (self.store.begin_safety(site, now)?, StopFlag::default());
        self.check = Some(Check { id, site, stop: stop.clone(), claimed: now });
        if let Some(plan) = &mut self.plan {
            plan.checked = now;
        }
        self.log.write(tr("Bắt đầu kiểm tra bảo mật.", "Checking the security."));
        let (network, tx) = (self.outside.network.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let mut devices = 0;
            checking::ask(network.as_ref(), &jobs, order, &stop, |_, answer| {
                if let Some(answer) = answer {
                    devices += 1;
                    let _ = tx.send(Done::Told { site, answer });
                }
            });
            let _ = tx.send(Done::Checked { devices });
        });
        Ok(())
    }

    /// Opens a new file of weaknesses, and looks from time to time whether something came to its
    /// end. Nobody is asked for that.
    fn judge_security(&mut self, now: i64) -> Result<(), StoreError> {
        if now >= self.next_file {
            self.next_file = now + FILE_EVERY;
            let place = flaws::place(&self.outside.folder);
            let written = std::fs::metadata(place).and_then(|m| m.modified()).ok();
            if written != self.known_from {
                self.known_from = written;
                self.known = flaws::load(self.outside.shop.as_ref(), &self.outside.folder);
                self.next_judging = now;
            }
        }
        if now < self.next_judging || self.check.is_some() {
            return Ok(());
        }
        self.next_judging = now + JUDGE_EVERY;
        match self.plan.as_ref().map(|p| p.site.id) {
            Some(site) => self.settle(site, now),
            None => Ok(()),
        }
    }

    /// Asks who hands out addresses, when it is time. The window may have asked as well.
    fn search(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = self.plan.as_ref().filter(|p| p.monitor.dhcp) else { return Ok(()) };
        let every = i64::from(plan.monitor.dhcp_every) * 60;
        let due = self.next_search.max(plan.searched.min(now) + every);
        if self.searching.is_some() || now < due || !self.is_still_there(now) {
            return Ok(());
        }
        self.next_search = now + every;
        let Some(site) = self.plan.as_ref().map(|p| p.site.clone()) else { return Ok(()) };
        let stop = StopFlag::default();
        self.searching = Some(stop.clone());
        let (network, tx) = (self.outside.network.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let found = searching::search(network.as_ref(), &site, &stop).ok();
            let found = found.filter(|_| !stop.is_set());
            let _ = tx.send(Done::Searched { site: site.id, found });
        });
        Ok(())
    }

    fn searched(
        &mut self,
        site: i64,
        found: &searching::Found,
        now: i64,
    ) -> Result<(), StoreError> {
        let Some(here) = self.plan.as_ref().filter(|p| p.site.id == site) else { return Ok(()) };
        let here = here.site.clone();
        let new = searching::keep(&mut self.store, &here, found, now)?;
        let room = searching::settle_room(&mut self.store, site, now)?;
        if let Some(plan) = &mut self.plan {
            plan.searched = now;
        }
        if !new.is_empty() || room.is_some() {
            self.store.bump()?;
        }
        for offer in new {
            let gateway = offer.gateway.map(|g| g.to_string()).unwrap_or_default();
            self.tell_site(site, Kind::DhcpServer, Some(offer.server), gateway, now)?;
        }
        if let Some(detail) = room {
            self.tell_site(site, Kind::DhcpRoom, None, detail, now)?;
        }
        Ok(())
    }

    /// Measures the internet once a week, when the user turned that on.
    fn measure(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = self.plan.as_ref().filter(|p| p.monitor.speed) else { return Ok(()) };
        let repeat = Repeat::Weekly { day: plan.monitor.speed_day, at: plan.monitor.speed_at };
        let is_due = repeat.is_due(local_seconds(plan.measured), local_seconds(now));
        let site = plan.site.id;
        // A scan would take its share of the line.
        let busy = self.measuring.is_some() || self.scan.is_some() || self.check.is_some();
        if !is_due || busy || !self.is_still_there(now) {
            return Ok(());
        }
        if let Some(plan) = &mut self.plan {
            plan.measured = now;
        }
        // Also when it fails it is not tried again before the next week.
        self.store.set_setting(&speed_since(site), &now.to_string())?;
        let stop = StopFlag::default();
        self.measuring = Some(stop.clone());
        let (network, tx) = (self.outside.network.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let wireless = rating::is_wireless(network.as_ref());
            let speed = network.internet(&stop, &|_| {});
            let _ = tx.send(Done::Measured { site, speed, wireless });
        });
        Ok(())
    }

    /// Gives the site its score once a month, with what is known. Nobody is asked for that. A day
    /// on which the computer was off is made up for.
    fn assess(&mut self, now: i64) -> Result<(), StoreError> {
        let Some(plan) = self.plan.as_ref().filter(|p| p.monitor.assess) else { return Ok(()) };
        if plan.assessed >= last_monthly(plan.monitor.assess_day, ASSESS_AT, now) {
            return Ok(());
        }
        let site = plan.site.id;
        if let Some(plan) = &mut self.plan {
            plan.assessed = now;
        }
        self.store.set_setting(&assess_since(site), &now.to_string())?;
        if self.store.picture(site)?.is_empty() {
            return Ok(());
        }
        let known = self.known.clone().filter(|_| self.settings.flaws_compare);
        let (before, score) = rating::assess(&mut self.store, site, None, known.as_deref(), now)?;
        self.log.write(tr("Đã đánh giá mạng.", "The network was assessed."));
        if let (Some(before), Some(score)) = (before, score) {
            if before != score {
                let detail = format!("{before}/{score}");
                self.store.add_news(site, findings::Kind::Score, None, "", &detail, now)?;
                self.tell_site(site, Kind::Score, None, detail, now)?;
            }
        }
        self.store.bump()
    }

    /// Something about the whole site: about the device with this address, or the gateway.
    fn tell_site(
        &mut self,
        site: i64,
        kind: Kind,
        about: Option<Ipv4Addr>,
        detail: String,
        now: i64,
    ) -> Result<(), StoreError> {
        let Some(plan) = self.plan.as_ref().filter(|p| p.site.id == site) else { return Ok(()) };
        let ip = about.or(plan.site.gateway_ip);
        let device = plan.devices.iter().find(|(_, (own, _))| Some(*own) == ip).map(|(id, _)| *id);
        let who = self.who(&device.into_iter().collect::<Vec<_>>(), false)?.pop();
        let port = about.map(|ip| ip.to_string()).unwrap_or_default();
        self.tell(kind, Fact::Site(kind, Spot { who: who.unwrap_or_default(), port, detail }), now)
    }

    /// Works out what is dangerous now, and tells what is new.
    fn settle(&mut self, site: i64, now: i64) -> Result<(), StoreError> {
        let known = self.known.clone().filter(|_| self.settings.flaws_compare);
        let new = shield::settle(&mut self.store, site, known.as_deref(), now)?;
        if new.is_empty() {
            return Ok(());
        }
        self.store.bump()?;
        if self.plan.as_ref().is_none_or(|p| p.site.id != site) {
            return Ok(());
        }
        for kind in Kind::ALL.into_iter().filter(|k| k.is_of_security()) {
            let these = || new.iter().filter(|f| Kind::of(f.kind) == Some(kind));
            let ids: Vec<i64> = these().map(|f| f.device).collect();
            if ids.is_empty() {
                continue;
            }
            let spot = |(f, who): (&findings::Finding, Who)| Spot {
                who,
                port: f.place.clone(),
                detail: f.detail.clone(),
            };
            let spots = these().zip(self.who(&ids, true)?).map(spot).collect();
            self.tell(kind, Fact::Dangers(kind, spots), now)?;
        }
        Ok(())
    }

    /// One notice for everything of a kind that the switches told.
    fn tell_switches(
        &mut self,
        new: &[findings::Finding],
        now: i64,
    ) -> Result<(), StoreError> {
        for kind in Kind::ALL.into_iter().filter(|k| k.is_of_switches()) {
            let these = || new.iter().filter(|f| Kind::of(f.kind) == Some(kind));
            let ids: Vec<i64> = these().map(|f| f.device).collect();
            if ids.is_empty() {
                continue;
            }
            let spot = |(f, who): (&findings::Finding, Who)| Spot {
                who,
                port: short_port(&f.place).into(),
                detail: f.detail.clone(),
            };
            let spots = these().zip(self.who(&ids, true)?).map(spot).collect();
            self.tell(kind, Fact::Switches(kind, spots), now)?;
        }
        Ok(())
    }

    /// The scan in the database that this service runs now.
    fn running_scan(&self) -> Option<i64> {
        let site = self.scan.as_ref()?.site;
        self.store.running_scan(site).ok().flatten()
    }

    /// Says that it still scans, or stops when it must not go on here.
    fn keep_scan(&mut self, state: State, now: i64) -> Result<(), StoreError> {
        if state != State::Running {
            let all = [&self.reading, &self.searching, &self.measuring];
            all.into_iter().flatten().for_each(StopFlag::stop);
        }
        if let Some(check) = &mut self.check {
            if state != State::Running {
                check.stop.stop();
            }
            if now - check.claimed >= BEAT_EVERY {
                check.claimed = now;
                self.store.claim_scan(now)?;
            }
        }
        let Some(scan) = &mut self.scan else { return Ok(()) };
        if state != State::Running {
            scan.stop.stop();
        }
        if now - scan.claimed >= BEAT_EVERY {
            scan.claimed = now;
            self.store.claim_scan(now)?;
        }
        Ok(())
    }

    fn scanned(&mut self, finish: &Finish, now: i64) -> Result<(), StoreError> {
        self.scan = None;
        self.next_beat = now;
        let before: Vec<i64> =
            self.store.open_findings(finish.site)?.iter().map(|f| f.id).collect();
        let saved = finish.save(&mut self.store, now);
        self.store.release_scan()?;
        let summary = saved?;
        let how = match finish.end {
            End::Complete => tr("Quét xong", "Scan complete"),
            End::Stopped => tr("Quét dừng giữa chừng", "Scan stopped"),
            End::NetworkLost => tr("Quét dừng vì mất mạng", "Scan ended, no network"),
        };
        self.log.write(&trf!("{}: {} thiết bị.", "{}: {} devices.", how, summary.online));
        self.store.bump()?;
        // Devices may have other addresses now.
        let site = self.plan.as_ref().map(|p| p.site.id);
        self.open(site, now)?;
        if site != Some(finish.site) {
            return Ok(());
        }
        let mut new: HashMap<Kind, Vec<i64>> = HashMap::new();
        for f in self.store.open_findings(finish.site)? {
            if let Some(kind) = Kind::of(f.finding.kind).filter(|_| !before.contains(&f.id)) {
                new.entry(kind).or_default().push(f.finding.device);
            }
        }
        for kind in Kind::ALL {
            let Some(ids) = new.get(&kind) else { continue };
            let who = self.who(ids, kind != Kind::NewDevice)?;
            let fact = match kind {
                Kind::NewDevice => Fact::New(who),
                Kind::NotAllowed => Fact::NotAllowed(who),
                Kind::FixedIpTaken => Fact::FixedIpTaken(who),
                Kind::WrongVlan => Fact::WrongVlan(who),
                _ => Fact::GatewayMac,
            };
            self.tell(kind, fact, now)?;
        }
        Ok(())
    }

    /// Gives what waits to Telegram.
    fn send(&mut self, now: i64) -> Result<(), StoreError> {
        if self.sending || now < self.next_send || !self.settings.telegram {
            return Ok(());
        }
        let waiting = self.store.notices_to_send(now)?;
        if waiting.is_empty() {
            return Ok(());
        }
        let Some(token) = (self.outside.reveal)(&self.settings.telegram_token) else {
            self.log.write(tr(
                "Không đọc được mã của bot Telegram. Hãy nhập lại.",
                "The token of the Telegram bot cannot be read. Please enter it again.",
            ));
            self.next_send = now + REFUSED_AGAIN;
            return Ok(());
        };
        self.sending = true;
        let (post, to) = (self.outside.post.clone(), self.settings.telegram_to.clone());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            for n in waiting {
                let answer = post.send(&token, &to, &n.far);
                let failed = answer.is_err();
                out.push((n.id, answer));
                if failed {
                    break;
                }
            }
            let _ = tx.send(Done::Sent(out));
        });
        Ok(())
    }

    /// The next scan, in real time.
    fn next_scan(&self, now: i64) -> Option<(i64, How)> {
        let local = local_seconds(now);
        let next = |s: &Schedule| Some((s.repeat.next(local)? - local + now, s.how));
        let on = self.plan.iter().flat_map(|p| &p.schedules).filter(|(s, _)| s.on);
        on.filter_map(|(s, _)| next(s)).min_by_key(|(time, _)| *time)
    }

    fn tell_state(&mut self, state: State, now: i64) -> Result<(), StoreError> {
        let site = self.plan.as_ref().map_or(0, |p| p.site.id);
        let (done, total) = self.scan.as_ref().map_or((0, 0), |s| (s.done, 100));
        let next_scan = self.scan.as_ref().map(|s| (now, s.how)).or_else(|| self.next_scan(now));
        let beat = Beat { state, site, done, total, next_scan };
        // While it scans the time of the scan stands still, or every second would be news.
        let news = |b: &Beat| (b.state, b.site, b.done, b.total, b.next_scan.map(|n| n.1));
        if now >= self.next_beat || news(&beat) != news(&self.beat) {
            self.next_beat = now + BEAT_EVERY;
            self.beat = beat;
            self.store.beat(now, beat)?;
        }
        Ok(())
    }
}

/// The setting that says since when a site has the schedule for its security that it has now. An
/// earlier time of the schedule was never missed.
pub fn since(site: i64) -> String {
    format!("safety_since_{site}")
}

/// The same for the monthly assessment, and for the weekly measurement of the internet.
pub fn assess_since(site: i64) -> String {
    format!("assess_since_{site}")
}

pub fn speed_since(site: i64) -> String {
    format!("speed_since_{site}")
}

/// When the quiet hours that are just over began.
fn quiet_start(m: &Monitor, now: i64) -> i64 {
    let local = local_seconds(now);
    let day = local - local.rem_euclid(86_400);
    let start = day + i64::from(m.quiet_from) * 60;
    let start = if start > local { start - 86_400 } else { start };
    now - (local - start)
}

/// The addresses of a schedule: all ranges of the site, or the one that is written like `range`.
/// Every exclusion of the site counts for each of them, and only internal addresses are scanned
/// without the user.
pub fn targets(site: &Site, range: &str) -> Vec<Ipv4Addr> {
    let not: Vec<&str> =
        site.ranges.iter().map(|r| r.exclude.trim()).filter(|e| !e.is_empty()).collect();
    let not = not.join(",");
    let chosen = site.ranges.iter().filter(|r| range.is_empty() || r.include == range);
    let mut all: Vec<Ipv4Addr> = chosen
        .filter_map(|r| parse_targets(&r.include, &not).ok())
        .flatten()
        .filter(|ip| is_internal(*ip))
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn ask_all(prober: &(dyn Prober + Send), questions: &[Question]) -> Vec<(i64, Answer)> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let work = || {
            let one = || questions.get(next.fetch_add(1, Ordering::Relaxed));
            std::iter::from_fn(one).map(|q| (q.watch, ask(prober, q))).collect::<Vec<_>>()
        };
        let threads = questions.len().min(TOGETHER);
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        threads.into_iter().filter_map(|t| t.join().ok()).flatten().collect()
    })
}

/// A device answers ARP itself; an answer of another device with its address does not count.
fn ask(prober: &dyn Prober, q: &Question) -> Answer {
    let ping = || prober.ping(q.ip, PING).map(|r| r.rtt_ms.max(1));
    let is_near = !q.far && prober.is_on_link(q.ip);
    if let Some(mac) = q.mac.filter(|_| is_near) {
        match prober.arp(q.ip) {
            Some(found) if found == mac => return Answer { here: true, ms: ping() },
            Some(_) => return Answer { here: false, ms: None },
            None => {}
        }
    }
    let ms = ping();
    Answer { here: ms.is_some(), ms }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::win::inspect::{Manner, Outcome};
    use bsip_core::device::State as Known;
    use bsip_core::monitor::schedule::Repeat;
    use bsip_core::monitor::Hours;
    use bsip_core::net::Adapter;
    use bsip_core::probe::{Names, PingReply};
    use bsip_core::infra::{Learned, Port, Reading};
    use bsip_core::dhcp::Offer;
    use bsip_core::site::Range;
    use bsip_core::snmp::{Login, Trouble};
    use bsip_core::speed;
    use bsip_core::store::{Owner, Status};
    use std::collections::HashSet;
    use std::io;
    use std::path::PathBuf;

    const OUTSIDE: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);

    fn ip(n: u8) -> Ipv4Addr {
        Ipv4Addr::new(10, 0, 0, n)
    }
    fn mac(n: u8) -> Mac {
        Mac([0, 0x1D, 0xAA, 0, 0, n])
    }

    /// What answers now. `.1` is the gateway.
    #[derive(Default)]
    struct World {
        up: HashSet<Ipv4Addr>,
        cable_out: bool,
        gateway_mac: Option<Mac>,
        asked: usize,
        sent: Vec<String>,
        answer: Option<SendError>,
        /// What the switch at `.2` tells, and how often it was asked.
        switch: Option<Reading>,
        readings: usize,
        /// Whose telnet is open, and how many ports were asked.
        telnet: Vec<Ipv4Addr>,
        inspected: usize,
        /// Who hands out addresses, and how often somebody asked for that.
        offers: Vec<Offer>,
        searches: usize,
        /// How fast the internet is, and how often it was measured.
        down: f32,
        measured: usize,
    }
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<World>>);

    impl Fake {
        fn world(&self) -> std::sync::MutexGuard<'_, World> {
            self.0.lock().unwrap()
        }
    }

    impl Network for Fake {
        fn adapters(&self) -> io::Result<Vec<Adapter>> {
            let adapter = Adapter {
                name: "Ethernet".into(),
                ip: ip(200),
                prefix: 24,
                mac: Some(mac(200)),
                gateway: Some(ip(1)),
                dns: vec![],
                dhcp: None,
                wireless: false,
            };
            Ok(if self.world().cable_out { vec![] } else { vec![adapter] })
        }
        fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
            Ok(Box::new(self.clone()))
        }
        fn read(&self, at: Ipv4Addr, _: Login, _: &StopFlag) -> Result<Reading, Trouble> {
            assert_eq!(at, ip(2), "nobody else has an access");
            let mut w = self.world();
            w.readings += 1;
            w.switch.clone().ok_or(Trouble::Silent)
        }
        fn inspect(&self, ip: Ipv4Addr, port: u16, _: Manner) -> Outcome {
            let mut w = self.world();
            w.inspected += 1;
            if port != 23 || !w.telnet.contains(&ip) {
                return Outcome::Closed;
            }
            let kind = bsip_core::security::Kind::Telnet;
            Outcome::Found(Box::new(bsip_core::security::Service::new(23, kind)))
        }
        fn offers(&self, _: &Adapter, _: &StopFlag) -> io::Result<Vec<Offer>> {
            let mut w = self.world();
            w.searches += 1;
            Ok(w.offers.clone())
        }
        fn internet(
            &self,
            _: &StopFlag,
            _: &dyn Fn(speed::Progress),
        ) -> Result<speed::Speed, speed::Trouble> {
            let mut w = self.world();
            w.measured += 1;
            Ok(speed::Speed { down: w.down, up: w.down, ..Default::default() })
        }
    }

    impl Prober for Fake {
        fn is_on_link(&self, ip: Ipv4Addr) -> bool {
            ip.octets()[0] == 10
        }
        fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
            let w = self.world();
            let own = w.gateway_mac.filter(|_| ip.octets()[3] == 1);
            w.up.contains(&ip).then(|| own.unwrap_or(mac(ip.octets()[3])))
        }
        fn ping(&self, ip: Ipv4Addr, _: Duration) -> Option<PingReply> {
            let mut w = self.world();
            w.asked += 1;
            w.up.contains(&ip).then_some(PingReply { rtt_ms: 3, ttl: 64 })
        }
        fn connects(&self, _: Ipv4Addr, _: u16, _: Duration) -> bool {
            false
        }
        fn names(&self, ip: Ipv4Addr, _: Duration) -> Names {
            Names { dns: Some(format!("pc-{}", ip.octets()[3])), ..Names::default() }
        }
    }

    impl Post for Fake {
        fn send(&self, token: &str, to: &str, text: &str) -> Result<(), SendError> {
            assert_eq!((token, to), ("open sesame", "42"));
            let mut w = self.world();
            if let Some(e) = w.answer.clone() {
                return Err(e);
            }
            w.sent.push(text.into());
            Ok(())
        }
    }

    struct Test {
        folder: PathBuf,
        fake: Fake,
        service: Option<Service>,
        window: Store,
        site: i64,
        now: i64,
        shop: Arc<crate::update::made_up::Shelf>,
    }

    impl Test {
        /// An office with the gateway and `.2` to `.6`, watched since 12:00.
        fn new(name: &str) -> Self {
            set_english(false);
            let folder = format!("bsip-watch-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let mut window = Store::open(&folder.join("data.db")).unwrap();
            let range = Range { include: "10.0.0.0/28".into(), exclude: "10.0.0.9".into() };
            let site = window
                .save_site(&Site {
                    name: "Office".into(),
                    gateway_ip: Some(ip(1)),
                    gateway_mac: Some(mac(1)),
                    ranges: vec![range],
                    ..Site::default()
                })
                .unwrap();
            // Noon of some Monday.
            let now = 1_800_000_000;
            let local = local_seconds(now);
            let monday = local - local.rem_euclid(86_400)
                - i64::from(bsip_core::monitor::schedule::weekday(local)) * 86_400;
            let now = now - local + monday + 12 * 3_600;

            let fake = Fake::default();
            fake.world().up = (1..=6).map(ip).chain([OUTSIDE]).collect();
            let scan = window.begin_scan(site, &[ip(1)], &[80], now - 9_000).unwrap();
            let hosts: Vec<_> = (1..=6)
                .map(|n| bsip_core::scan::Host {
                    ip: ip(n),
                    mac: Some(mac(n)),
                    arp: true,
                    ping: None,
                    tcp: None,
                    open_ports: vec![],
                    names: fake.names(ip(n), PING),
                })
                .collect();
            window.save_hosts(scan, &hosts).unwrap();
            window.finish_scan(scan, Status::Complete, now - 8_999).unwrap();
            let ids: Vec<i64> = window.devices(site).unwrap().iter().map(|d| d.id).collect();
            window.set_state(&ids, Known::Approved, now - 8_000).unwrap();
            let watched: Vec<_> = ids[1..].iter().map(|id| (*id, Hours::Always)).collect();
            window.set_watched(site, &watched).unwrap();
            window.save_monitor(site, &Monitor { on: true, ..Monitor::default() }).unwrap();
            let mut test = Self {
                folder,
                fake,
                service: None,
                window,
                site,
                now,
                shop: Arc::new(crate::update::made_up::Shelf::empty()),
            };
            test.start();
            test
        }

        fn start(&mut self) {
            self.service = None;
            let store = Store::open_as(&self.folder.join("data.db"), Owner::Service).unwrap();
            let outside = Outside {
                network: Arc::new(self.fake.clone()),
                post: Arc::new(self.fake.clone()),
                shop: self.shop.clone(),
                folder: self.folder.clone(),
                reveal: |text| (text == "sealed").then(|| "open sesame".to_string().into()),
            };
            let service = Service::new(store, outside, Log::new(&self.folder), self.now).unwrap();
            self.service = Some(service);
            // The first look tells where it is.
            self.tick();
        }

        fn service(&mut self) -> &mut Service {
            self.service.as_mut().unwrap()
        }

        /// One tick, and everything that it started.
        fn tick(&mut self) {
            let now = self.now;
            let s = self.service.as_mut().unwrap();
            s.tick(now).unwrap();
            let busy = |s: &Service| {
                s.looking || s.asking || s.sending || s.scan.is_some() || s.reading.is_some()
                    || s.check.is_some() || s.searching.is_some() || s.measuring.is_some()
            };
            while busy(s) {
                let done = s.rx.recv_timeout(Duration::from_secs(20)).unwrap();
                s.done(done, now).unwrap();
                // An answer can start the next question.
                if !busy(s) {
                    s.tick(now).unwrap();
                }
            }
        }

        fn minutes(&mut self, n: i64) {
            for _ in 0..n {
                self.now += 60;
                self.tick();
            }
        }

        fn down(&self, hosts: &[Ipv4Addr]) {
            self.fake.world().up.retain(|ip| !hosts.contains(ip));
        }

        fn up(&self, hosts: &[Ipv4Addr]) {
            self.fake.world().up.extend(hosts);
        }

        /// Titles that Windows would show, and forgets them.
        fn told(&self) -> Vec<String> {
            let all = self.window.notices_to_show(self.now).unwrap();
            all.iter().for_each(|n| self.window.notice_shown(n.id).unwrap());
            all.into_iter().map(|n| n.title).collect()
        }

        fn outages(&self) -> usize {
            self.window.outages(self.site, 0).unwrap().len()
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            self.service = None;
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_lost_device_is_told_and_so_is_its_return() {
        let mut t = Test::new("lost");
        t.minutes(5);
        assert_eq!((t.told(), t.outages()), (vec![], 0));
        t.down(&[ip(3)]);
        t.minutes(2);
        assert_eq!(t.outages(), 0, "two silent rounds are not enough");
        t.minutes(1);
        assert_eq!(t.told(), ["pc-3 mất kết nối"]);
        let service = t.window.service().unwrap();
        assert_eq!((service.state, service.site), (State::Running, t.site));
        // Another computer has taken the address: still not this device.
        t.minutes(5);
        assert!(t.told().is_empty(), "told once");
        t.up(&[ip(3)]);
        t.minutes(1);
        let back = t.window.notices_to_show(t.now).unwrap().remove(0);
        assert_eq!(back.title, "pc-3 đã có lại");
        assert_eq!(back.body, "Office. Mất 8 phút, từ 12:06 đến 12:14.");
    }

    #[test]
    fn what_goes_together_is_told_together() {
        let mut t = Test::new("together");
        t.minutes(1);
        t.down(&[ip(3), ip(4), ip(5)]);
        t.minutes(3);
        assert_eq!(t.told(), ["3 thiết bị mất kết nối cùng lúc"]);
        t.up(&[ip(3), ip(4), ip(5)]);
        t.minutes(1);
        assert_eq!(t.told(), ["3 thiết bị đã có lại"]);
        // The gateway goes, and the internet and a device with it.
        t.down(&[ip(1), ip(6), OUTSIDE]);
        t.minutes(3);
        assert_eq!(t.told(), ["Gateway không trả lời"]);
        assert_eq!(t.window.service().unwrap().state, State::Running, "it is still here");
        t.up(&[ip(1), ip(6), OUTSIDE]);
        t.minutes(1);
        assert_eq!(t.told(), ["Gateway đã trả lời lại", "pc-6 đã có lại"]);
        t.down(&[OUTSIDE]);
        t.minutes(3);
        assert_eq!(t.told(), ["Mất internet"]);
    }

    #[test]
    fn nothing_is_asked_in_another_network() {
        let mut t = Test::new("elsewhere");
        t.minutes(1);
        t.fake.world().cable_out = true;
        t.minutes(5);
        assert_eq!(t.window.service().unwrap().state, State::NoNetwork);
        assert_eq!(t.outages(), 0, "a cable that was pulled out is no outage");
        t.fake.world().cable_out = false;
        t.minutes(2);
        t.fake.world().gateway_mac = Some(mac(77));
        t.minutes(1);
        assert_eq!(t.told(), ["Gateway trả lời bằng MAC khác"]);
        let open = t.window.open_findings(t.site).unwrap();
        assert!(open.iter().any(|f| f.finding.kind == findings::Kind::GatewayChanged));
        let asked = t.fake.world().asked;
        t.window.want_scan().unwrap();
        t.minutes(30);
        assert_eq!(t.window.service().unwrap().state, State::Elsewhere);
        assert_eq!(t.fake.world().asked, asked);
        assert!(t.told().is_empty() && t.outages() == 0);
    }

    #[test]
    fn schedules_scan_and_find_strangers() {
        let mut t = Test::new("schedule");
        let repeat = Repeat::Often { every: 30, from: 0, to: 1_439, days: 127 };
        let s = Schedule { id: 0, on: true, how: How::Find, range: String::new(), repeat };
        t.window.save_schedule(t.site, &s, t.now).unwrap();
        t.tick();
        let next = t.window.service().unwrap().next_scan;
        assert_eq!(next, Some((t.now + 1_800, How::Find)));
        t.up(&[ip(7), ip(8), ip(9)]);
        t.minutes(29);
        assert_eq!(t.window.scan_list(t.site).unwrap().len(), 1);
        // The window scans at that moment: the service waits for it.
        t.window.claim_scan(t.now + 50).unwrap();
        t.minutes(1);
        assert_eq!(t.window.scan_list(t.site).unwrap().len(), 1);
        t.window.release_scan().unwrap();
        t.minutes(1);
        assert_eq!(t.window.scan_list(t.site).unwrap()[0].online, 8, ".9 is left out");
        assert_eq!(t.told(), ["2 thiết bị lạ"]);
        assert!(!t.window.other_scans(t.now).unwrap(), "the claim is given back");
        t.window.want_scan().unwrap();
        t.minutes(1);
        assert_eq!(t.window.scan_list(t.site).unwrap().len(), 3);
        assert!(t.told().is_empty(), "nobody is new twice");
    }

    #[test]
    fn switches_are_read_by_schedule_and_only_here() {
        use crate::service::secret::{seal, Purpose};
        let port = |index: u32| Port {
            index,
            name: format!("gi{index}"),
            enabled: true,
            up: true,
            speed: 1_000,
            native: Some(1),
            ..Port::default()
        };
        // A device that has another port each time.
        let reading = |at: u32| Reading {
            ports: (1..=8).map(port).collect(),
            learned: vec![Learned { mac: mac(5), port: at, vlan: Some(1) }],
            ..Reading::default()
        };
        let mut t = Test::new("switches");
        t.minutes(40);
        assert_eq!(t.fake.world().readings, 0, "nobody said how to read a switch");
        t.fake.world().switch = Some(reading(3));
        // This kind of notice is off until the user wants it.
        let all = Monitor { on: true, kinds: Kind::ALL.to_vec(), ..Monitor::default() };
        t.window.save_monitor(t.site, &all).unwrap();
        let gear = t.window.devices(t.site).unwrap().iter().find(|d| d.ip == ip(2)).unwrap().id;
        let access = bsip_core::store::Access {
            name: "Tủ mạng".into(),
            version: 2,
            secret: seal(Purpose::Snmp, "mau-doc").unwrap(),
            ..Default::default()
        };
        t.window.save_access(t.site, &access, &[gear]).unwrap();
        t.minutes(1);
        assert_eq!(t.fake.world().readings, 1);
        assert!(t.told().is_empty(), "the first reading has nothing to compare with");
        t.minutes(29);
        assert_eq!(t.fake.world().readings, 1);
        t.fake.world().switch = Some(reading(7));
        t.minutes(1);
        assert_eq!(t.fake.world().readings, 2);
        assert_eq!(t.told(), ["pc-5 đổi chỗ cắm"]);
        let open = t.window.open_findings(t.site).unwrap();
        assert!(open.iter().any(|f| f.finding.kind == findings::Kind::Moved));
        // The window has just asked.
        t.now += 20 * 60;
        t.window.reading_failed(gear, "silent", t.now).unwrap();
        t.minutes(20);
        assert_eq!(t.fake.world().readings, 2);
        t.fake.world().cable_out = true;
        t.minutes(60);
        assert_eq!(t.fake.world().readings, 2, "nothing is asked elsewhere");
        t.fake.world().cable_out = false;
        let off = Monitor { on: true, gear: false, ..Monitor::default() };
        t.window.save_monitor(t.site, &off).unwrap();
        t.minutes(60);
        assert_eq!(t.fake.world().readings, 2);
    }

    #[test]
    fn the_security_is_checked_once_a_week_and_only_here() {
        let mut t = Test::new("safety");
        t.fake.world().telnet = vec![ip(3)];
        t.minutes(10);
        assert_eq!(t.fake.world().inspected, 0, "nobody turned it on");
        // The clock says Monday noon and ten minutes.
        let monitor = t.window.monitor(t.site).unwrap();
        let on = Monitor { safety: true, safety_day: 0, safety_at: 12 * 60 + 15, ..monitor };
        t.window.save_monitor(t.site, &on).unwrap();
        t.window.set_setting(&since(t.site), &t.now.to_string()).unwrap();
        t.minutes(4);
        assert_eq!(t.fake.world().inspected, 0, "not yet");
        t.minutes(2);
        let asked = t.fake.world().inspected;
        assert!(asked > 0);
        let checks = t.window.safeties(t.site, 9).unwrap();
        assert_eq!((checks.len(), checks[0].by_service), (1, true));
        assert_eq!(t.window.services(t.site).unwrap().len(), 1);
        assert!(!t.window.other_scans(t.now).unwrap(), "the claim is given back");
        t.told();
        t.minutes(60);
        assert_eq!(t.fake.world().inspected, asked, "once is enough");

        // A week later the computer is in another network.
        t.fake.world().telnet.push(ip(4));
        t.fake.world().gateway_mac = Some(mac(99));
        t.now += 7 * 86_400 - 3_600;
        t.minutes(3);
        assert_eq!(t.fake.world().inspected, asked);
        t.fake.world().gateway_mac = None;
        t.minutes(3);
        assert!(t.fake.world().inspected > asked);
        let told = t.told();
        assert!(told.iter().any(|x| x.contains("Telnet")), "{told:?}");
    }

    #[test]
    fn who_hands_out_addresses_is_asked_again_and_again() {
        let mut t = Test::new("servers");
        let offer = |n: u8, gateway: Ipv4Addr| Offer {
            server: ip(n),
            address: ip(77),
            gateway: Some(gateway),
            dns: vec![],
            lease: None,
        };
        t.fake.world().offers = vec![offer(1, ip(1))];
        let monitor = t.window.monitor(t.site).unwrap();
        t.window.save_monitor(t.site, &Monitor { dhcp: false, ..monitor.clone() }).unwrap();
        let before = t.fake.world().searches;
        t.minutes(70);
        assert_eq!(t.fake.world().searches, before, "it was turned off");
        t.window.save_monitor(t.site, &Monitor { dhcp_every: 60, ..monitor }).unwrap();
        t.fake.world().searches = 0;
        t.minutes(3);
        assert_eq!(t.fake.world().searches, 1);
        assert!(t.told().is_empty(), "only the gateway");
        t.fake.world().offers.push(offer(4, [192, 168, 0, 1].into()));
        t.minutes(60);
        assert_eq!(t.fake.world().searches, 2);
        let told = t.told();
        assert!(told.len() == 1 && told[0].contains("cấp địa chỉ"), "{told:?}");
        t.minutes(60);
        assert_eq!(t.fake.world().searches, 3);
        assert!(t.told().is_empty(), "it is told once");
        let open = |t: &Test| {
            let all = t.window.open_findings(t.site).unwrap();
            all.iter().filter(|f| f.finding.kind == findings::Kind::DhcpServer).count()
        };
        assert_eq!(open(&t), 1);
        // Nobody asks in another network.
        t.fake.world().gateway_mac = Some(mac(99));
        t.minutes(120);
        assert_eq!(t.fake.world().searches, 3);
        t.fake.world().gateway_mac = None;
        t.fake.world().offers.pop();
        t.minutes(63);
        assert!(t.fake.world().searches > 3);
        assert_eq!(open(&t), 0, "it is gone, and so is the finding");
    }

    #[test]
    fn the_internet_is_measured_once_a_week() {
        let mut t = Test::new("speed");
        t.fake.world().down = 290.0;
        t.window.save_plan(t.site, Some(300.0), None).unwrap();
        t.minutes(20);
        assert_eq!(t.fake.world().measured, 0, "nobody turned it on");
        // The clock says Monday, 12:20.
        let monitor = t.window.monitor(t.site).unwrap();
        let on = Monitor { speed: true, speed_day: 0, speed_at: 12 * 60 + 25, ..monitor };
        t.window.save_monitor(t.site, &on).unwrap();
        t.window.set_setting(&speed_since(t.site), &t.now.to_string()).unwrap();
        t.minutes(3);
        assert_eq!(t.fake.world().measured, 0, "not yet");
        t.minutes(60);
        assert_eq!(t.fake.world().measured, 1);
        assert!(t.told().is_empty());
        t.fake.world().down = 120.0;
        t.now += 7 * 86_400;
        t.minutes(3);
        assert_eq!(t.fake.world().measured, 2);
        let told = t.told();
        assert!(told.iter().any(|x| x.contains("Internet chậm")), "{told:?}");
        let speeds = t.window.speeds(t.site).unwrap();
        assert!(speeds.len() == 2 && speeds[0].by_service, "{speeds:?}");
    }

    #[test]
    fn the_site_is_judged_once_a_month() {
        let mut t = Test::new("score");
        let monitor = t.window.monitor(t.site).unwrap();
        let day = (local_seconds(t.now).div_euclid(86_400) + 5) * 86_400 - local_seconds(t.now);
        t.window.save_monitor(t.site, &Monitor { assess: true, dhcp: false, ..monitor }).unwrap();
        t.window.set_setting(&assess_since(t.site), &t.now.to_string()).unwrap();
        t.minutes(5);
        let count = |t: &Test| t.window.assessments(t.site, 99).unwrap().len();
        assert_eq!(count(&t), 0, "not yet");
        t.fake.world().searches = 0;
        // Any five weeks have one day of the month.
        t.now += day + 30 * 86_400;
        t.minutes(3);
        assert_eq!(count(&t), 1);
        assert!(t.window.assessments(t.site, 1).unwrap()[0].by_service);
        t.minutes(30);
        assert_eq!(count(&t), 1);
        let asked = |w: &World| (w.inspected, w.searches, w.measured);
        assert_eq!(asked(&t.fake.world()), (0, 0, 0), "nobody was asked");
    }

    #[test]
    fn a_quiet_night_ends_with_one_notice() {
        let mut t = Test::new("night");
        // Goes to 23:00.
        t.now += 11 * 3_600;
        t.minutes(1);
        t.down(&[ip(3), ip(4), ip(5)]);
        t.minutes(4);
        t.up(&[ip(3), ip(4), ip(5)]);
        t.down(&[OUTSIDE]);
        t.minutes(5);
        assert_eq!(t.outages(), 4);
        t.up(&[OUTSIDE]);
        t.minutes(1);
        assert!(t.told().is_empty());
        t.now += 7 * 3_600 + 3_000;
        t.minutes(2);
        let all = t.window.notices_to_show(t.now).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0].title, "Đêm qua có 2 việc");
        let body = &all[0].body;
        assert!(body.starts_with("Office. 3 thiết bị mất kết nối 4 phút, từ 23:02 đến"), "{body}");
        assert!(body.contains("Mất internet 5 phút"), "{body}");
        t.minutes(5);
        assert_eq!(t.window.notices_to_show(t.now).unwrap().len(), 1);
    }

    #[test]
    fn telegram_gets_every_message_once_and_no_address() {
        let mut t = Test::new("telegram");
        let all = [("telegram", "1"), ("telegram_to", "42"), ("telegram_token", "sealed")];
        for (key, value) in all {
            t.window.set_setting(key, value).unwrap();
        }
        t.fake.world().answer = Some(SendError::NotReached);
        t.down(&[ip(4)]);
        t.minutes(4);
        assert!(t.fake.world().sent.is_empty());
        t.fake.world().answer = None;
        t.minutes(3);
        assert_eq!(t.fake.world().sent.len(), 1);
        let text = t.fake.world().sent[0].clone();
        assert!(text.starts_with("pc-4 mất kết nối\nOffice. Không trả lời từ 12:0"), "{text}");
        t.window.set_setting("telegram_types", "1").unwrap();
        t.up(&[ip(4)]);
        t.minutes(2);
        let text = t.fake.world().sent[1].clone();
        assert!(!text.contains("pc-4") && text.contains("đã có lại"), "{text}");
        t.fake.world().answer = Some(SendError::Refused("Unauthorized".into()));
        t.down(&[ip(4)]);
        t.minutes(4);
        let log = std::fs::read_to_string(t.folder.join(super::super::log::FILE)).unwrap();
        assert_eq!(log.matches("Telegram từ chối").count(), 1);
        assert!(!log.contains("sesame") && !log.contains("pc-4"));
    }

    #[test]
    fn a_pause_and_silence_are_kept() {
        let mut t = Test::new("pause");
        t.window.pause(t.now + 600).unwrap();
        t.minutes(1);
        let asked = t.fake.world().asked;
        t.down(&[ip(3)]);
        t.minutes(8);
        assert_eq!(t.window.service().unwrap().state, State::Paused);
        assert_eq!((t.fake.world().asked, t.outages()), (asked, 0));
        t.window.silence(t.now + 3_600).unwrap();
        t.minutes(6);
        assert_eq!(t.window.service().unwrap().state, State::Running);
        assert_eq!((t.outages(), t.told().len()), (1, 0), "in the list, but not told");
    }

    #[test]
    fn a_restart_goes_on_with_open_outages() {
        let mut t = Test::new("restart");
        t.down(&[ip(3), ip(4)]);
        t.minutes(4);
        assert_eq!(t.told(), ["pc-3 và pc-4 mất kết nối"]);
        // The computer was off for an hour, and `.4` is not watched any more.
        t.service = None;
        t.now += 3_600;
        let keep: Vec<_> = t.window.watches(t.site).unwrap().into_iter()
            .filter_map(|w| if let Goal::Device(id) = w.goal { Some((id, w.hours)) } else { None })
            .collect();
        let gone = keep[2];
        let keep: Vec<_> = keep.into_iter().filter(|w| *w != gone).collect();
        t.window.set_watched(t.site, &keep).unwrap();
        t.start();
        t.minutes(3);
        assert!(t.told().is_empty() && t.outages() == 2);
        t.up(&[ip(3)]);
        t.minutes(1);
        assert_eq!(t.told(), ["pc-3 đã có lại"]);
        let open = t.window.outages(t.site, 0).unwrap();
        assert!(open.iter().all(|o| o.end.is_some()));
        t.service().end(0);
        assert_eq!(t.window.service().unwrap().state, State::Stopped);
    }

    #[test]
    fn a_schedule_keeps_to_the_site() {
        let range = |include: &str, exclude: &str| Range {
            include: include.into(),
            exclude: exclude.into(),
        };
        let site = Site {
            ranges: vec![range("10.0.0.0/29", ""), range("10.0.1.0/30", "10.0.0.2, 10.0.1.1"),
                range("8.8.8.0/30", "")],
            ..Site::default()
        };
        assert_eq!(targets(&site, "").len(), 6, "no public address, and all exclusions count");
        assert_eq!(targets(&site, "10.0.1.0/30"), [Ipv4Addr::new(10, 0, 1, 2)]);
        assert!(targets(&site, "10.0.2.0/24").is_empty(), "not a range of the site any more");
    }
}
