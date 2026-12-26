//! The state of the window and what is around the screens: sidebar, top bar, messages.

use crate::book::Shared;
use crate::i18n::{self, now, tr};
use crate::model::{self, Identities, Row};
use crate::network::{presence, site_here, Connection};
use crate::screens::{
    assess, compare, devices, dialogs, infra, monitor, profiles, scan, security, setup, sites,
    start, tools, update,
};
use crate::settings::{Settings, Theme};
use crate::theme::{self, pal, Tile, Tone};
use crate::watching::{ServiceNow, Watching};
use crate::worker::{Asked, End, Live, Msg, Outside, SiteData, Worker};
use crate::{icons, titlebar, trf, DATA_FILE, NAME};
use bsip_core::assess::Check as Point;
use bsip_core::identify::Identity;
use bsip_core::scan::{Host, Phase, ScanOptions, StopFlag};
use bsip_core::security::judge::Issue;
use bsip_core::site::{Presence, Range, Site, Vlan};
use bsip_core::target::is_internal;
use bsip_core::store::{SiteNumbers, State, StoreError, Summary};
use eframe::egui::{
    self, pos2, vec2, Align2, CornerRadius, Frame, Margin, Rect, Sense, Stroke, Ui,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Scan,
    Devices,
    Infra,
    Security,
    Assess,
    Monitor,
    Changes,
    Tools,
    Profiles,
    Sites,
    Settings,
    /// Create a site. Shown first when there is none.
    Start,
}

/// A scan that runs now.
pub struct Running {
    pub site: i64,
    pub stop: StopFlag,
    pub started: Instant,
    pub phase: Phase,
    pub done: usize,
    pub total: usize,
    pub hosts: BTreeMap<Ipv4Addr, Host>,
}

/// How the last scan of the open site ended.
pub struct Ended {
    pub end: End,
    pub seconds: f32,
    pub time: i64,
    pub saved: Result<Summary, String>,
}

/// A scan that waits until we know which network this is.
#[derive(Clone)]
pub struct Wanted {
    pub site: i64,
    pub options: ScanOptions,
    /// Only ask these devices once more what they are.
    pub again: Vec<(i64, Host)>,
}

pub enum Dialog {
    WrongSite { wanted: Wanted, now: Connection, other: Option<i64> },
    /// The own list of ports.
    Ports { text: String },
    /// The scan has addresses on the internet.
    Public { wanted: Wanted, allowed: bool },
    /// A range or a VLAN of the site that is edited; without an index it is a new one.
    Range { index: Option<usize>, range: Range },
    Vlan { index: Option<usize>, number: String, vlan: Vlan },
    DeleteSite { site: i64, typed: String },
    Handle { what: Handled, title: String, note: String },
    /// Monitoring of a site.
    TurnOn { site: i64, allowed: bool },
    /// Of this site only, or everywhere, which takes out the service.
    TurnOff { only: Option<i64>, delete: bool },
    Watched(monitor::asks::Choice),
    /// Without an index it is a new one.
    Schedule { index: Option<usize>, form: monitor::asks::Plan },
    Telegram(monitor::asks::Bot),
    /// How the switches of the site are asked.
    Accesses,
    Access(Box<infra::asks::Form>),
    /// What the devices answered that were just asked.
    Answers,
    Record(infra::asks::Joint),
    ExportInfra(infra::export::Parts),
    /// What to check about the security, and whether it is allowed.
    Check(Box<security::asks::Wish>),
    /// How far the check is.
    Checking,
    AcceptRisk(security::asks::Risk),
    DangerNote { issue: Issue, text: String },
    /// What one port of a device said.
    Service { device: i64, port: u16 },
    /// The list of known weaknesses.
    FlawFile,
    ExportSecurity(security::export::Parts),
    /// The computer to measure the speed with.
    Partner(tools::asks::Other),
    /// This computer waits for another one.
    Waiting,
    /// May the speed of the internet be measured?
    /// An assessment that needs it goes on then.
    Internet { remember: bool, then: Option<Box<assess::asks::Wish>> },
    /// Does this server of addresses belong here?
    AllowServer { server: Ipv4Addr, note: String },
    /// The range that the server of the site hands out.
    AddressRange { text: String },
    /// How to let the answers of such servers in.
    Firewall,
    /// What to measure again before the site is judged.
    Assess(assess::asks::Wish),
    Assessing,
    /// How the points are counted.
    Points,
    LeaveOut { check: Point, reason: String },
    ExportAssessment(assess::export::Parts),
    /// A newer version of the app, however far it is.
    Update,
    /// This is the first start of a new version.
    Updated,
    /// Shall this exe be installed?
    Install { desktop: bool },
    /// This is the first start of the installed app.
    Installed,
    /// The app is to be removed while it scans.
    RemoveBusy { stopping: bool },
    Unsaved { then: Then },
    Closing { stopping: bool },
}

/// What the user has looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handled {
    Finding(i64),
    /// The outages of one incident.
    Outages(Vec<i64>),
}

/// What the user wants to do next. It waits while something is not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    Go(Screen),
    Site(i64),
    /// Choose another device on the Devices screen.
    Device(Option<i64>),
    /// Go to the Devices screen and choose this one.
    Show(i64),
    /// Go to the switches, to this part.
    Infra(infra::View),
    /// Go to the security, to this part.
    Shield(security::View),
    /// Go to the assessment, to this part.
    Rate(assess::View),
    /// Go to this tool.
    Tool(tools::Tab),
    /// Go to monitoring, to this part of it.
    Watch(monitor::View),
    /// Open a customer profile.
    Profile(profiles::Goal),
    /// Go to the tools and measure the way to this address.
    Ping(Ipv4Addr),
    /// Put the new version in place and start again.
    Update,
    /// Install the app and start that one, with a shortcut on the desktop or without.
    Install(bool),
    /// Close, and remove the app.
    Remove,
    Close,
}

pub struct Toast {
    text: String,
    tone: Tone,
    until: Instant,
}

pub struct App {
    pub worker: Worker,
    messages: Receiver<Msg>,
    pub folder: PathBuf,
    pub settings: Settings,
    saved_settings: Settings,
    pub sites: Vec<Site>,
    pub numbers: HashMap<i64, SiteNumbers>,
    pub data: SiteData,
    pub service: ServiceNow,
    /// Monitoring of the open site.
    pub watching: Watching,
    pub monitor_ui: monitor::MonitorUi,
    /// Windows is being asked to put the service in or to take it out.
    pub switching: bool,
    pub update: update::Update,
    pub setup: setup::Setup,
    /// None while the networks are being read.
    pub connections: Option<Vec<Connection>>,
    pub screen: Screen,
    pub running: Option<Running>,
    /// Chosen devices are being asked again.
    pub identifying: bool,
    /// The switches are asked, or were asked last.
    pub asking: Option<infra::Asking>,
    pub infra_ui: infra::InfraUi,
    /// A check of the security that runs now.
    pub guarding: Option<security::Running>,
    pub security_ui: security::SecurityUi,
    /// A search for servers of addresses that runs now.
    pub searching: Option<tools::servers::Searching>,
    /// A measurement of the speed that runs now.
    pub measuring: Option<tools::speed::Measuring>,
    /// An assessment that runs now.
    pub assessing: Option<assess::run::Assessing>,
    pub assess_ui: assess::AssessUi,
    /// The list of known weaknesses.
    pub file: security::file::File,
    /// What the last scan found out, until it is saved.
    found: BTreeMap<Ipv4Addr, Arc<Identity>>,
    pub ended: Option<Ended>,
    pub wanted: Option<Wanted>,
    pub close_now: bool,
    pub rows: Vec<Row>,
    rows_old: bool,
    pub dialog: Option<Dialog>,
    pub toast: Option<Toast>,
    pub scan_ui: scan::ScanUi,
    pub devices_ui: devices::DevicesUi,
    pub sites_ui: sites::SitesUi,
    pub start_ui: start::StartUi,
    pub compare_ui: compare::CompareUi,
    pub tools_ui: tools::ToolsUi,
    /// The customer profiles. Never hold it while calling something that also needs it.
    pub book: Shared,
    pub profiles_ui: profiles::ProfilesUi,
    /// The dialog for a file, with this window as its owner.
    pub files: rfd::FileDialog,
    pub exporting: bool,
    looks: Option<(bool, bool)>,
    #[cfg(debug_assertions)]
    pub shots: Option<crate::shot::Plan>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        folder: PathBuf,
        outside: Outside,
    ) -> Result<Self, String> {
        theme::install_fonts(&cc.egui_ctx);
        titlebar::round_corners(cc);
        let mut app = Self::open(&cc.egui_ctx, folder, outside)?;
        app.files = rfd::FileDialog::new().set_parent(cc);
        Ok(app)
    }

    /// The part that needs no window.
    pub fn open(
        ctx: &egui::Context,
        folder: PathBuf,
        outside: Outside,
    ) -> Result<Self, String> {
        let wake = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        let started = Worker::start(folder.join(DATA_FILE), outside, wake);
        let (worker, messages, opened) = started.map_err(|e| match e {
            StoreError::NewerFile => trf!(
                "Tệp này do phiên bản mới hơn của {} tạo ra. Hãy cập nhật phần mềm. Tệp chưa bị \
                 thay đổi.",
                "This file was written by a newer version of {}. Please update the app. The file \
                 was not changed.",
                NAME
            ),
            e => trf!(
                "Tệp có thể bị hỏng, hoặc phần mềm không có quyền ghi vào thư mục. Chi tiết: {}",
                "The file may be damaged, or the app may not write into the folder. Details: {}",
                e
            ),
        })?;
        worker.read_connections();
        let mut app = Self {
            worker,
            messages,
            folder,
            saved_settings: opened.settings.clone(),
            settings: opened.settings,
            sites: opened.sites,
            numbers: opened.numbers,
            data: SiteData::default(),
            service: ServiceNow::default(),
            watching: Watching::default(),
            monitor_ui: Default::default(),
            switching: false,
            update: Default::default(),
            setup: Default::default(),
            connections: None,
            screen: Screen::Scan,
            running: None,
            identifying: false,
            asking: None,
            infra_ui: Default::default(),
            guarding: None,
            security_ui: Default::default(),
            searching: None,
            measuring: None,
            assessing: None,
            assess_ui: Default::default(),
            file: Default::default(),
            found: BTreeMap::new(),
            ended: None,
            wanted: None,
            close_now: false,
            rows: vec![],
            rows_old: false,
            dialog: None,
            toast: None,
            scan_ui: Default::default(),
            devices_ui: Default::default(),
            sites_ui: Default::default(),
            start_ui: Default::default(),
            compare_ui: Default::default(),
            tools_ui: Default::default(),
            book: opened.book,
            profiles_ui: Default::default(),
            files: rfd::FileDialog::new(),
            exporting: false,
            looks: None,
            #[cfg(debug_assertions)]
            shots: crate::shot::Plan::from_env(),
        };
        let last = app.sites.iter().find(|s| s.id == app.settings.site).or(app.sites.first());
        match last.map(|s| s.id) {
            Some(id) => app.open_site(id),
            None => app.screen = Screen::Start,
        }
        app.begin_updates();
        Ok(app)
    }

    pub fn site(&self) -> Option<&Site> {
        self.sites.iter().find(|s| s.id == self.settings.site)
    }

    /// Shows another site everywhere.
    pub fn open_site(&mut self, id: i64) {
        self.settings.site = id;
        self.data = SiteData::default();
        self.watching = Watching::default();
        self.monitor_ui = Default::default();
        if self.running.is_none() {
            self.found.clear();
        }
        self.ended = None;
        self.scan_ui = Default::default();
        self.devices_ui = Default::default();
        self.sites_ui = Default::default();
        let on = self.compare_ui.on;
        self.compare_ui = Default::default();
        self.compare_ui.on = on;
        self.tools_ui = Default::default();
        self.infra_ui = Default::default();
        self.security_ui = Default::default();
        self.assess_ui = Default::default();
        self.asking = self.asking.take().filter(|a| a.ended.is_none());
        self.scan_ui.targets = self.site().map(sites::range_text).unwrap_or_default();
        self.rows_old = true;
        self.worker.load(id);
    }

    pub fn toast(&mut self, text: impl Into<String>, tone: Tone) {
        let until = Instant::now() + Duration::from_secs(6);
        self.toast = Some(Toast { text: text.into(), tone, until });
    }

    pub fn is_scanning_here(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.site == self.settings.site)
    }

    /// The background service scans at this moment.
    pub fn service_scans(&self) -> Option<usize> {
        let service = &self.service.service;
        let runs = crate::service::glance::state(service, now()) == State::Running;
        (runs && service.total > 0).then(|| service.done * 100 / service.total)
    }

    /// Scans these addresses of the open site, after the questions that they raise.
    pub fn scan(&mut self, targets: Vec<Ipv4Addr>) {
        let public = targets.iter().any(|ip| !is_internal(*ip));
        let options = self.settings.scan_options(targets);
        let wanted = Wanted { site: self.settings.site, options, again: vec![] };
        if public {
            self.dialog = Some(Dialog::Public { wanted, allowed: false });
        } else {
            self.request_scan(wanted);
        }
    }

    /// Asks which network this is, and scans when it is the right one.
    pub fn request_scan(&mut self, wanted: Wanted) {
        if self.identifying {
            let text = tr("Đang nhận diện lại, xin chờ một chút.", "Please wait a moment.");
            self.toast(text, Tone::Neutral);
            return;
        }
        if self.guarding.is_some() {
            let text = tr(
                "Đang kiểm tra bảo mật. Hãy quét khi kiểm tra xong.",
                "The security is being checked. Scan when it is done.",
            );
            self.toast(text, Tone::Neutral);
            return;
        }
        if self.running.is_none() && self.wanted.is_none() {
            self.wanted = Some(wanted);
            self.worker.read_connections();
        }
    }

    /// Asks devices that are online once more what they are.
    pub fn identify_again(&mut self, devices: &HashSet<i64>) {
        let chosen = self.rows.iter().filter(|r| r.device.is_some_and(|d| devices.contains(&d)));
        let again: Vec<_> = chosen.filter_map(|r| Some((r.device?, r.host.clone()?))).collect();
        if again.is_empty() {
            let text = tr("Các thiết bị đã chọn đang tắt.", "The chosen devices are offline.");
            self.toast(text, Tone::Neutral);
            return;
        }
        let options = self.settings.scan_options(vec![]);
        self.request_scan(Wanted { site: self.settings.site, options, again });
    }

    pub fn start_scan(&mut self, wanted: Wanted) {
        if !wanted.again.is_empty() {
            self.identifying = true;
            let count = wanted.again.len();
            let text = trf!("Đang nhận diện lại {} thiết bị", "Asking {} devices again", count);
            self.toast(text, Tone::Neutral);
            self.worker.identify(wanted.site, wanted.options, wanted.again);
            return;
        }
        self.found.clear();
        let total = wanted.options.targets.len();
        self.running = Some(Running {
            site: wanted.site,
            stop: self.worker.scan(wanted.site, wanted.options),
            started: Instant::now(),
            phase: Phase::Discovery,
            done: 0,
            total,
            hosts: BTreeMap::new(),
        });
        self.ended = None;
        self.rows_old = true;
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.messages.try_recv() {
            match msg {
                Msg::Sites(sites, numbers) => (self.sites, self.numbers) = (sites, numbers),
                Msg::SiteSaved(id) => self.site_saved(id),
                Msg::SiteDeleted(id) => self.site_deleted(id),
                Msg::Woken(Ok(())) => {
                    let text = tr(
                        "Đã gửi lệnh bật máy. Máy cần vài chục giây để khởi động.",
                        "The wake-up packet is sent. Starting takes a while.",
                    );
                    self.toast(text, Tone::Good);
                }
                Msg::Woken(Err(e)) => {
                    let text = trf!("Không gửi được lệnh bật máy: {}", "Not sent: {}", e);
                    self.toast(text, Tone::Bad);
                }
                Msg::Data(data) if data.site == self.settings.site => {
                    self.data = *data;
                    self.rows_old = true;
                }
                Msg::Data(_) => {}
                Msg::Compared { before, after, changes } => {
                    self.compare_ui.done = Some(((before, after), changes));
                }
                Msg::Measured(news) => self.measured(news),
                Msg::Book(news) => self.book_news(news),
                Msg::Exported(answer) => self.exported(answer),
                Msg::Connections(answer) => self.got_connections(answer),
                Msg::Live(live) => self.got_live(live),
                Msg::Identified { asked, answered } => {
                    self.identifying = false;
                    let text = trf!(
                        "Đã hỏi lại {} thiết bị, {} thiết bị trả lời",
                        "Asked {} devices again, {} answered",
                        asked,
                        answered
                    );
                    self.toast(text, if answered > 0 { Tone::Good } else { Tone::Neutral });
                }
                Msg::Ended { site, end, saved, seconds } => {
                    let running = self.running.take();
                    if saved.is_ok() || site != self.settings.site {
                        self.found.clear();
                    }
                    if site == self.settings.site {
                        // What could not be saved stays visible.
                        if let (Err(_), Some(r)) = (&saved, running) {
                            let devices = &self.data.devices;
                            self.data.picture = model::live_sightings(devices, &r.hosts, now());
                        }
                        self.ended = Some(Ended { end, seconds, time: now(), saved });
                    }
                    self.rows_old = true;
                }
                Msg::Reading(site, news) => self.reading_news(site, news),
                Msg::Service(service) => self.got_service(*service),
                Msg::Update(news) => self.update_news(news),
                Msg::Setup(news) => self.setup_news(news),
                Msg::Checking(site, news) => self.check_news(site, news),
                Msg::Searched(site, found) => self.servers_news(site, found),
                Msg::Speed(site, news) => self.speed_news(site, news),
                Msg::Assessed(site, before, score) => self.assessed(site, before, score),
                Msg::Flaws(news) => self.file_news(news),
                Msg::Watching(w) if w.site == self.settings.site => {
                    self.watching = *w;
                    self.monitor_ui.came();
                }
                Msg::Watching(_) => {}
                Msg::History(h) if h.site == self.settings.site => {
                    self.monitor_ui.history = Some(*h);
                }
                Msg::History(_) => {}
                Msg::HistorySize(bytes) => self.monitor_ui.size = Some(bytes),
                Msg::Switched { on, result, folder } => self.switched(on, result, folder),
                Msg::Asked(what, result) => self.windows_answered(what, result),
                Msg::Busy => {
                    self.running = None;
                    self.identifying = false;
                    self.end_check();
                    self.rows_old = true;
                    let text = tr(
                        "Dịch vụ nền đang quét. Hãy thử lại khi nó xong.",
                        "The background service is scanning. Try again when it is done.",
                    );
                    self.toast(text, Tone::Neutral);
                }
                Msg::Sealed(Some(token)) => self.settings.telegram_token = token,
                Msg::Sealed(None) => {
                    let text = tr(
                        "Windows không mã hoá được mã của bot, nên chưa lưu.",
                        "Windows could not encrypt the token, so it is not saved.",
                    );
                    self.toast(text, Tone::Bad);
                }
                Msg::Tested(answer) => {
                    if let Some(Dialog::Telegram(bot)) = &mut self.dialog {
                        bot.told(answer);
                    }
                }
                Msg::Go(wish) => self.wished(&wish),
                Msg::Failed(e) => {
                    self.start_ui.creating = false;
                    let text = trf!("Không lưu hoặc đọc được dữ liệu: {}", "Data error: {}", e);
                    self.toast(text, Tone::Bad);
                }
            }
        }
    }

    fn got_service(&mut self, service: ServiceNow) {
        self.service = service;
        let service = &self.service.service;
        let is_old = !service.version.is_empty() && service.version != env!("CARGO_PKG_VERSION");
        // The user has been told that Windows asks this after an update.
        if self.update.renew && !self.switching && !self.service.on.is_empty() && is_old {
            self.update.renew = false;
            self.switching = true;
            self.worker.ask_windows(Asked::Update);
        }
    }

    fn got_live(&mut self, live: Live) {
        let Some(running) = &mut self.running else { return };
        (running.phase, running.done, running.total) = (live.phase, live.done, live.total);
        if !live.identities.is_empty() {
            self.found.extend(live.identities);
            self.rows_old = true;
        }
        if !live.hosts.is_empty() {
            running.hosts.extend(live.hosts.into_iter().map(|h| (h.ip, h)));
            self.rows_old = true;
        }
    }

    fn got_connections(&mut self, answer: Result<Vec<Connection>, String>) {
        let all = answer.unwrap_or_default();
        if self.connections.is_none() {
            // At the start the app opens the site the computer is at.
            if let Some(id) = site_here(&self.sites, &all).map(|s| s.id) {
                if id != self.settings.site && self.wanted.is_none() {
                    self.open_site(id);
                }
            }
        }
        if let Some(wanted) = self.wanted.take() {
            let site = self.sites.iter().find(|s| s.id == wanted.site);
            if all.is_empty() {
                let text = tr("Máy này chưa kết nối mạng.", "This computer is not in a network.");
                self.toast(text, Tone::Bad);
            } else if site.map(|s| presence(s, &all)) == Some(Presence::Elsewhere) {
                let other = site_here(&self.sites, &all).map(|s| s.id);
                let now = all[0].clone();
                self.dialog = Some(Dialog::WrongSite { wanted, now, other });
            } else {
                self.start_scan(wanted);
            }
        }
        self.connections = Some(all);
        if self.screen == Screen::Start {
            self.start_ui.fill(self.connections.as_deref().unwrap_or_default());
        }
    }

    fn site_saved(&mut self, id: i64) {
        if std::mem::take(&mut self.start_ui.creating) {
            self.open_site(id);
            self.screen = Screen::Scan;
            if let Some(targets) = self.site().and_then(|s| s.targets().ok()) {
                self.scan(targets);
            }
        } else {
            if id == self.settings.site {
                self.scan_ui.targets = self.site().map(sites::range_text).unwrap_or_default();
                self.sites_ui.draft = None;
            }
            self.toast(tr("Đã lưu địa điểm.", "The site is saved."), Tone::Good);
        }
    }

    fn site_deleted(&mut self, id: i64) {
        self.toast(tr("Đã xoá địa điểm.", "The site is deleted."), Tone::Good);
        if id == self.settings.site {
            match self.sites.first().map(|s| s.id) {
                Some(next) => self.open_site(next),
                None => {
                    self.open_site(0);
                    self.go(Screen::Start);
                }
            }
        }
    }

    fn switched(&mut self, on: bool, result: Result<(), String>, folder: PathBuf) {
        self.folder = folder;
        self.switching = false;
        match result {
            Ok(()) if on => {
                self.toast(tr("Giám sát đã bật.", "Monitoring is on."), Tone::Good);
            }
            Ok(()) => self.toast(tr("Giám sát đã tắt.", "Monitoring is off."), Tone::Good),
            Err(e) => self.toast(e, Tone::Bad),
        }
    }

    fn windows_answered(&mut self, what: Asked, result: Result<(), String>) {
        self.switching = false;
        match (what, result) {
            (_, Err(e)) => self.toast(e, Tone::Bad),
            (Asked::Restart, _) => {
                self.toast(tr("Dịch vụ nền đã chạy lại.", "The service runs again."), Tone::Good);
            }
            (Asked::Update, _) => {
                self.toast(tr("Đã cập nhật dịch vụ nền.", "The service is updated."), Tone::Good);
            }
        }
    }

    /// The icon in the corner or a notice wants a screen, of the site that is watched.
    fn wished(&mut self, wish: &str) {
        let site = self.service.service.site;
        let known = self.sites.iter().any(|s| s.id == site);
        if known && site != self.settings.site && self.unsaved().is_none() {
            self.open_site(site);
        }
        self.attempt(match wish {
            "changes" => Then::Go(Screen::Changes),
            "setup" => Then::Watch(monitor::View::Setup),
            "profiles" => Then::Go(Screen::Profiles),
            _ => Then::Watch(monitor::View::Overview),
        });
    }

    /// What is changed but not saved: its name, and why it cannot be saved as it is.
    pub fn unsaved(&self) -> Option<(String, Option<&'static str>)> {
        if let Some(customer) = self.book.lock().open.as_ref().and_then(|o| o.unsaved()) {
            return Some((customer.name.clone(), profiles::wrong(customer)));
        }
        if let Some(draft) = self.monitor_ui.changed(&self.watching) {
            let name = tr("thiết lập giám sát", "the monitoring settings").to_string();
            return Some((name, draft.read().err()));
        }
        if let Some((id, form)) = &self.devices_ui.form {
            let device = self.data.devices.iter().find(|d| d.id == *id)?;
            let name = device.name().map_or(device.ip.to_string(), str::to_string);
            let changed = *form != devices::Form::of(&device.details);
            return changed.then(|| (name, form.read().err()));
        }
        let (draft, site) = (self.sites_ui.draft.as_ref()?, self.site()?);
        (*draft != sites::Draft::of(site)).then(|| (site.name.clone(), draft.read().err()))
    }

    pub fn save_edits(&mut self) {
        self.save_profile();
        self.save_setup();
        if let Some((id, Ok(details))) = self.devices_ui.form.take().map(|(i, f)| (i, f.read())) {
            self.worker.save_details(self.settings.site, id, details.clone());
            // The table shows the new name at once; the answer of the worker says the same.
            if let Some(d) = self.data.devices.iter_mut().find(|d| d.id == id) {
                d.details = details;
            }
            self.rows_old = true;
            self.toast(tr("Đã lưu thông tin thiết bị.", "The device is saved."), Tone::Good);
        }
        if let Some(Ok(site)) = self.sites_ui.draft.as_ref().map(|d| d.read()) {
            self.worker.save_site(site);
        }
    }

    pub fn discard_edits(&mut self) {
        self.devices_ui.form = None;
        self.sites_ui.draft = None;
        self.monitor_ui.draft = None;
        if let Some(open) = &mut self.book.lock().open {
            open.edit = None;
        }
    }

    /// The open site as it is being edited.
    pub fn edit_site(&mut self) -> Option<&mut Site> {
        if self.sites_ui.draft.is_none() {
            self.sites_ui.draft = self.site().map(sites::Draft::of);
        }
        self.sites_ui.draft.as_mut().map(|d| &mut d.site)
    }

    /// Does what the user wants, after asking about changes that are not saved.
    pub fn attempt(&mut self, then: Then) {
        if self.unsaved().is_some() {
            self.dialog = Some(Dialog::Unsaved { then });
        } else {
            self.follow(then);
        }
    }

    pub fn follow(&mut self, then: Then) {
        match then {
            Then::Go(screen) if screen == self.screen => {}
            Then::Go(screen) => self.go(screen),
            Then::Site(id) => {
                if id != self.settings.site {
                    self.open_site(id);
                }
                if self.screen == Screen::Start {
                    self.go(Screen::Sites);
                }
            }
            Then::Device(id) => {
                self.devices_ui.selected = id;
                self.devices_ui.form = None;
            }
            Then::Show(id) => {
                self.go(Screen::Devices);
                self.devices_ui.selected = Some(id);
                self.devices_ui.filter = Default::default();
                self.devices_ui.search.clear();
            }
            Then::Infra(view) => {
                self.go(Screen::Infra);
                self.show_infra(view);
            }
            Then::Shield(view) => {
                self.go(Screen::Security);
                self.show_security(view);
            }
            Then::Rate(view) => {
                self.go(Screen::Assess);
                self.show_assessment(view);
            }
            Then::Tool(tab) => {
                self.go(Screen::Tools);
                self.tools_ui.tab = tab;
            }
            Then::Watch(view) => {
                self.go(Screen::Monitor);
                self.monitor_ui.view = view;
            }
            Then::Profile(goal) => {
                self.go(Screen::Profiles);
                self.show_profile(goal);
            }
            Then::Ping(ip) => {
                self.go(Screen::Tools);
                self.tools_ui.tab = tools::Tab::Ping;
                self.add_ping(&ip.to_string());
            }
            Then::Update => self.install_update(),
            Then::Install(desktop) => self.install(desktop),
            Then::Remove => self.uninstall(),
            Then::Close if self.running.is_some() => {
                self.dialog = Some(Dialog::Closing { stopping: false });
            }
            Then::Close => self.close_now = true,
        }
    }

    fn refresh_rows(&mut self) {
        if !std::mem::take(&mut self.rows_old) {
            return;
        }
        let live = self.running.as_ref().filter(|r| r.site == self.settings.site);
        let shown = live.is_some() || self.running.is_none();
        let identities = Identities {
            by_device: self.data.identities.clone(),
            by_ip: if shown { self.found.clone() } else { BTreeMap::new() },
        };
        self.rows = match live {
            Some(r) => {
                let seen = model::live_sightings(&self.data.devices, &r.hosts, now());
                model::rows(&self.data.devices, &seen, &identities)
            }
            None => model::rows(&self.data.devices, &self.data.picture, &identities),
        };
    }

    fn sync_settings(&mut self, ctx: &egui::Context) {
        let dark = match self.settings.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => ctx.system_theme() == Some(egui::Theme::Dark),
        };
        let looks = (dark, self.settings.english);
        if self.looks != Some(looks) {
            self.looks = Some(looks);
            i18n::set_english(self.settings.english);
            theme::apply(ctx, dark);
        }
        // Not while a number is being typed or dragged.
        if self.settings != self.saved_settings && !ctx.input(|i| i.pointer.any_down()) {
            self.saved_settings = self.settings.clone();
            self.worker.save_settings(self.settings.clone());
        }
    }

    pub fn go(&mut self, screen: Screen) {
        self.discard_edits();
        // Without a site there is nothing to manage yet.
        let first = screen == Screen::Sites && self.sites.is_empty();
        let screen = if first { Screen::Start } else { screen };
        self.screen = screen;
        self.monitor_ui.view = monitor::View::Overview;
        if screen == Screen::Start {
            self.start_ui = Default::default();
            self.start_ui.fill(self.connections.as_deref().unwrap_or_default());
        }
    }

    /// Everything of one frame.
    pub fn frame(&mut self, ctx: &egui::Context) {
        self.poll();
        self.go_on_assessing();
        let had_dialog = self.dialog.is_some();
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_now {
            // Not again while it already waits for the scan to stop, and never between the two
            // files of an update.
            let waits = matches!(self.dialog, Some(Dialog::Closing { stopping: true }));
            if !waits && !self.update.is_installing() && !self.setup.is_installing() {
                self.attempt(Then::Close);
            }
            if !self.close_now {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        self.keep_updated();
        self.keep_file();
        self.sync_settings(ctx);
        self.refresh_rows();
        let had_question = self.keep_book(ctx);
        if self.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        self.sidebar(ctx);
        self.topbar(ctx);
        let margin = Margin { left: 24, right: 24, top: 18, bottom: 20 };
        let frame = Frame::new().fill(pal().canvas).inner_margin(margin);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| match self.screen {
            Screen::Scan => self.scan_screen(ui),
            Screen::Devices => self.devices_screen(ui),
            Screen::Infra => self.infra_screen(ui),
            Screen::Security => self.security_screen(ui),
            Screen::Assess => self.assess_screen(ui),
            Screen::Monitor => self.monitor_screen(ui),
            Screen::Changes => self.changes_screen(ui),
            Screen::Tools => self.tools_screen(ui),
            Screen::Profiles => self.profiles_screen(ui),
            Screen::Sites => self.sites_screen(ui),
            Screen::Settings => self.settings_screen(ui),
            Screen::Start => self.start_screen(ui),
        });
        // A dialog that has just been opened starts with the next frame, so that the key that
        // opened it does not answer it as well.
        if had_dialog {
            dialogs::show(self, ctx);
        } else if self.dialog.is_some() {
            ctx.request_repaint();
        } else if had_question {
            self.show_question(ctx);
        }
        if self.close_now {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.show_toast(ctx);
        self.show_notes(ctx);
        titlebar::controls(ctx, self.dialog.is_some() || had_question);
        titlebar::resize_edges(ctx);
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = pal();
        let frame = Frame::new().fill(p.nav).inner_margin(Margin { top: 16, ..Margin::same(12) });
        let panel = egui::SidePanel::left("sidebar").exact_width(232.0).resizable(false);
        panel.show_separator_line(false).frame(frame).show(ctx, |ui| {
            let edge = ui.max_rect().expand2(vec2(12.0, 16.0));
            ui.painter().vline(edge.right() - 0.5, edge.y_range(), Stroke::new(1.0_f32, p.border));
            let size = vec2(ui.available_width(), 44.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
            titlebar::drag_area(ctx, &response);
            let logo = Rect::from_min_size(rect.min + vec2(8.0, 4.0), vec2(36.0, 36.0));
            ui.painter().rect_filled(logo, CornerRadius::same(10), p.accent_fill);
            theme::icon(ui.painter(), icons::SCAN, logo.center(), 20.0, egui::Color32::WHITE);
            let at = logo.right_center() + vec2(10.0, -9.0);
            theme::text(ui.painter(), at, 150.0, NAME, theme::bold(15.0), p.text);
            let about = tr("Quét và nhận diện mạng", "Know your network");
            let at = at + vec2(0.0, 18.0);
            theme::text(ui.painter(), at, 150.0, about, theme::regular(12.0), p.text2);
            ui.add_space(10.0);

            ui.spacing_mut().item_spacing.y = 2.0;
            let open = self.data.open.len() + self.open_incidents().count();
            let group = |ui: &mut Ui, text: &str| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    theme::label(ui, text, theme::semi(11.0), p.text2);
                });
                ui.add_space(4.0);
            };
            group(ui, tr("LÀM VIỆC", "WORK"));
            use Screen as S;
            let work = [
                (S::Scan, icons::SCAN, Tile::Violet, tr("Quét mạng", "Scan"), 0),
                (S::Devices, icons::DEVICES, Tile::Blue, tr("Thiết bị", "Devices"), 0),
                (S::Infra, icons::NETWORK, Tile::Lime, tr("Hạ tầng", "Network"), 0),
                (S::Security, icons::SECURITY, Tile::Magenta, tr("Bảo mật", "Security"), 0),
                (S::Assess, icons::CHART, Tile::Cyan, tr("Đánh giá", "Assessment"), 0),
                (S::Monitor, icons::GAUGE, Tile::Orange, tr("Giám sát", "Monitoring"), 0),
                (S::Changes, icons::BELL, Tile::Yellow, tr("Thay đổi", "Changes"), open),
                (S::Tools, icons::PULSE, Tile::Teal, tr("Công cụ", "Tools"), 0),
            ];
            let manage = [
                (S::Profiles, icons::PROFILE, Tile::Green, tr("Hồ sơ", "Profiles"), 0),
                (S::Sites, icons::PLACE, Tile::Pink, tr("Địa điểm", "Sites"), 0),
                (S::Settings, icons::SETTINGS, Tile::Grey, tr("Cài đặt", "Settings"), 0),
            ];
            let mut target = None;
            let mut item = |ui: &mut Ui, (screen, icon, tile, label, count)| {
                let on = self.screen == screen || screen == S::Sites && self.screen == S::Start;
                // Without a site there is nothing to work with.
                let always = matches!(screen, S::Profiles | S::Sites | S::Settings);
                let usable = !self.sites.is_empty() || always;
                ui.add_enabled_ui(usable, |ui| {
                    if theme::nav_item(ui, icon, tile, label, on, count).clicked() {
                        target = Some(screen);
                    }
                });
            };
            work.into_iter().for_each(|i| item(ui, i));
            group(ui, tr("QUẢN LÝ", "MANAGE"));
            manage.into_iter().for_each(|i| item(ui, i));
            if let Some(screen) = target {
                // From the history of a device this goes back to the list.
                self.attempt(match screen {
                    S::Monitor => Then::Watch(monitor::View::Overview),
                    // From one switch back to the map.
                    S::Infra => Then::Infra(infra::View::Map),
                    S::Security => Then::Shield(security::View::Issues),
                    S::Assess => Then::Rate(assess::View::Overview),
                    screen => Then::Go(screen),
                });
            }

            let mut bottom =
                ui.max_rect().with_min_y(edge.bottom() - 124.0).with_max_y(edge.bottom());
            if let Some(texts) = self.update_card() {
                // In a small window there is room for one of the two cards.
                let is_roomy = bottom.top() - ui.cursor().top() > 140.0;
                let height = if is_roomy { 136.0 } else { -50.0 };
                let card = bottom.with_min_y(bottom.top() - height);
                if theme::at(ui, card, |ui| update::card(ui, &texts, is_roomy)) {
                    self.dialog = Some(Dialog::Update);
                }
                if !is_roomy {
                    bottom.min.y = edge.bottom() - 30.0;
                    theme::at(ui, bottom, version_line);
                    return;
                }
            }
            // The lines above matter more in a small window.
            if ui.cursor().top() > bottom.top() {
                bottom.min.y = edge.bottom() - 30.0;
                theme::at(ui, bottom, version_line);
                return;
            }
            theme::at(ui, bottom, |ui| {
                let card = Frame::new().fill(p.nav_card).corner_radius(CornerRadius::same(10));
                card.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let (line, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
                    let at = line.left_center();
                    let green = Tone::Good.colors().1;
                    theme::icon(ui.painter(), icons::SHIELD, at + vec2(7.0, 0.0), 15.0, green);
                    let head = tr("Chỉ đọc thông tin", "Only reads");
                    let at = at + vec2(22.0, 0.0);
                    theme::text(ui.painter(), at, 160.0, head, theme::semi(12.5), p.text);
                    let text = tr(
                        "Không đăng nhập và không thay đổi thiết bị nào.",
                        "Never logs in to a device and never changes one.",
                    );
                    theme::label(ui, text, theme::regular(12.0), p.text2);
                });
                ui.add_space(10.0);
                version_line(ui);
            });
        });
    }

    fn topbar(&mut self, ctx: &egui::Context) {
        let p = pal();
        let panel = egui::TopBottomPanel::top("topbar").exact_height(titlebar::HEIGHT);
        let frame = Frame::new().fill(p.surface);
        panel.show_separator_line(false).frame(frame).show(ctx, |ui| {
            let rect = ui.max_rect();
            let bar = ui.interact(rect, ui.id().with("bar"), Sense::click_and_drag());
            titlebar::drag_area(ctx, &bar);
            ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, p.border));
            let room = rect.width() - titlebar::BUTTONS_W - 48.0;
            let (name, about) = match self.site() {
                Some(site) => (site.name.clone(), sites::about(site)),
                None => (
                    tr("Chưa có địa điểm", "No site yet").into(),
                    tr("Tạo địa điểm đầu tiên để bắt đầu", "Create the first one to begin").into(),
                ),
            };
            let name_w = theme::width_of(ui, &name, theme::semi(14.0));
            let about_font = match self.site() {
                Some(_) => theme::mono(11.5),
                None => theme::regular(12.0),
            };
            let about_w = theme::width_of(ui, &about, about_font.clone());
            let width = (name_w + 24.0).max(about_w).min(room - 56.0);
            let min = rect.min + vec2(24.0, 12.0);
            let chooser = Rect::from_min_size(min, vec2(width + 60.0, 40.0));
            let response = ui.interact(chooser, ui.id().with("site"), Sense::click());
            let painter = ui.painter();
            if response.hovered() {
                painter.rect_filled(chooser, CornerRadius::same(10), p.hover);
            }
            let tile = Rect::from_min_size(chooser.min + vec2(2.0, 2.0), vec2(36.0, 36.0));
            theme::icon_tile(painter, tile, icons::PLACE, (p.accent_soft, p.accent));
            let at = tile.right_center() + vec2(12.0, -8.0);
            let painted = theme::text(painter, at, width - 20.0, &name, theme::semi(14.0), p.text);
            let arrow = pos2(painted.right() + 13.0, at.y + 1.0);
            theme::icon(painter, icons::DOWN, arrow, 14.0, p.text2);
            let at = at + vec2(0.0, 17.0);
            theme::text(painter, at, width, &about, about_font, p.text2);
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            self.site_menu(ui, &response);
        });
    }

    /// The list of sites below the name of the open one.
    fn site_menu(&mut self, ui: &mut Ui, chooser: &egui::Response) {
        use egui::popup::{popup_below_widget, PopupCloseBehavior};
        use theme::MenuItem;
        let id = ui.make_persistent_id("site-menu");
        if chooser.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let all = self.connections.as_deref().unwrap_or_default();
        let mut then = None;
        popup_below_widget(ui, id, chooser, PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_width(350.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for site in &self.sites {
                    let ranges = sites::range_text(site);
                    let mut item = MenuItem::new(icons::PLACE, &site.name, &ranges);
                    item.code = true;
                    item.on = site.id == self.settings.site;
                    if presence(site, all) == Presence::Here {
                        item.end = tr("Đang kết nối", "You are here");
                    }
                    if ui.add(item).clicked() {
                        then = Some(Then::Site(site.id));
                    }
                }
            });
            if !self.sites.is_empty() {
                theme::menu_line(ui);
            }
            let label = tr("Thêm địa điểm", "Add a site");
            if ui.add(MenuItem::new(icons::ADD, label, "")).clicked() {
                then = Some(Then::Go(Screen::Start));
            }
            let label = tr("Quản lý địa điểm", "Manage sites");
            if ui.add(MenuItem::new(icons::SETTINGS, label, "")).clicked() {
                then = Some(Then::Go(Screen::Sites));
            }
        });
        if let Some(then) = then {
            self.attempt(then);
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else { return };
        let left = toast.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(left);
        let (bg, fg) = toast.tone.colors();
        let area = egui::Area::new("toast".into()).order(egui::Order::Foreground);
        // Over the end of the list, where it covers no buttons.
        area.anchor(Align2::LEFT_BOTTOM, vec2(268.0, -32.0)).show(ctx, |ui| {
            let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
            let line = Stroke::new(1.0_f32, fg.gamma_multiply(0.35));
            frame.stroke(line).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.set_max_width(480.0);
                theme::label(ui, &toast.text, theme::semi(13.0), fg);
            });
        });
    }
}

fn version_line(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let text = trf!("Phiên bản {}", "Version {}", env!("CARGO_PKG_VERSION"));
        theme::label(ui, &text, theme::regular(12.0), pal().text3);
    });
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        pal().canvas.to_normalized_gamma_f32()
    }

    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, _: &egui::Context, raw: &mut egui::RawInput) {
        self.shot_input(raw);
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frame(ctx);
        #[cfg(debug_assertions)]
        self.drive_shots(ctx);
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use crate::book::Ask;
    use crate::demo::Demo;
    use bsip_core::device::{Details, Device, State};
    use crate::service::switch::tests::Fake;
    use crate::setup::made_up::Pretend;
    use bsip_core::monitor::Goal;
    use bsip_core::site::Range;
    use bsip_core::store::Store;
    use bsip_core::target::parse_targets;

    const SCREENS: [Screen; 12] = [
        Screen::Scan,
        Screen::Devices,
        Screen::Infra,
        Screen::Security,
        Screen::Assess,
        Screen::Monitor,
        Screen::Changes,
        Screen::Tools,
        Screen::Profiles,
        Screen::Sites,
        Screen::Settings,
        Screen::Start,
    ];

    struct Test {
        ctx: egui::Context,
        folder: PathBuf,
        app: Option<App>,
    }

    /// A network and a Windows of its own; nothing leaves the test.
    fn outside(folder: &std::path::Path, elsewhere: bool) -> Outside {
        let shelf = crate::update::made_up::Shelf::new(folder);
        crate::demo_guard::stock(&shelf, folder, false);
        Outside {
            network: Arc::new(Demo { elsewhere, quick: true }),
            control: Arc::new(Fake::new(folder.join("shared"))),
            post: Arc::new(crate::demo::Nowhere),
            shop: Arc::new(shelf),
            place: Arc::new(Pretend::with(folder, env!("CARGO_PKG_VERSION")).installed_runs()),
            own: folder.into(),
        }
    }

    impl Test {
        fn new(name: &str, elsewhere: bool) -> Self {
            let folder = format!("bsip-window-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            let mut store = Store::open(&folder.join("bs-ip-scanner.db")).unwrap();
            let range = Range { include: "192.168.1.0/24".into(), exclude: String::new() };
            let site = Site {
                name: "Office".into(),
                gateway_ip: Some([192, 168, 1, 1].into()),
                gateway_mac: "00:1D:AA:4F:12:08".parse().ok(),
                ranges: vec![range],
                ..Site::default()
            };
            store.save_site(&site).unwrap();
            store.set_setting("english", "1").unwrap();
            drop(store);
            let ctx = egui::Context::default();
            theme::install_fonts(&ctx);
            let app = App::open(&ctx, folder.clone(), outside(&folder, elsewhere)).unwrap();
            Self { ctx, folder, app: Some(app) }
        }

        fn app(&mut self) -> &mut App {
            self.app.as_mut().unwrap()
        }

        /// Paints one frame in the smallest window and returns every text in it.
        fn frame(&mut self) -> Vec<String> {
            self.frame_with(vec![])
        }

        fn frame_with(&mut self, events: Vec<egui::Event>) -> Vec<String> {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 680.0));
            let raw = egui::RawInput { screen_rect: Some(rect), events, ..Default::default() };
            let app = self.app.as_mut().unwrap();
            let output = self.ctx.run(raw, |ctx| app.frame(ctx));
            let texts = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            });
            texts.collect()
        }

        fn wait(&mut self, done: impl Fn(&App) -> bool) {
            let start = Instant::now();
            while !done(self.app()) {
                assert!(start.elapsed().as_secs() < 30, "it takes too long");
                self.frame();
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            self.app = None;
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_scan_from_the_button_to_an_english_result() {
        let mut t = Test::new("scan", false);
        t.wait(|a| a.connections.is_some());
        t.app().scan_clicked();
        t.wait(|a| !a.data.open.is_empty() && a.running.is_none());
        assert_eq!(t.app().rows.iter().filter(|r| r.online).count(), 96);
        t.app().scan_ui.selected = Some([192, 168, 1, 77].into());
        t.app().devices_ui.selected = t.app().rows[0].device;
        for screen in SCREENS {
            t.app().go(screen);
            t.frame();
            let texts = t.frame();
            assert!(texts.len() > 15, "{screen:?} is empty");
            for text in texts {
                assert!(!vietnamese(&text), "{screen:?} says {text}");
            }
        }
    }

    #[test]
    fn a_scan_at_the_wrong_place_asks_first() {
        let mut t = Test::new("wrong", true);
        t.app().scan_clicked();
        t.wait(|a| a.dialog.is_some());
        assert!(t.app().running.is_none());
        t.frame();
        let texts = t.frame();
        assert!(texts.iter().any(|x| x.contains("does not look like Office")), "{texts:?}");
        assert!(texts.iter().any(|x| x == "D4:CA:6D:80:3E:55"));
    }

    #[test]
    fn what_cannot_be_scanned_is_refused() {
        let mut t = Test::new("refuse", false);
        t.wait(|a| a.connections.is_some());
        for (targets, answer) in [("abc", "abc"), ("", "Nothing")] {
            t.app().scan_ui.targets = targets.into();
            t.app().scan_clicked();
            assert!(t.app().toast.take().unwrap().text.contains(answer), "{targets}");
        }
        t.app().scan_ui.targets = "192.168.1.0/24, 8.8.8.8".into();
        t.app().scan_clicked();
        t.frame();
        let texts = t.frame().join(" ");
        assert!(texts.contains("1 addresses are public, starting with 8.8.8.8"), "{texts}");
        t.app().dialog = None;
        t.app().scan_ui.targets = "192.168.1.0/24".into();
        t.app().settings.ports = crate::settings::Ports::Custom;
        t.app().settings.custom_ports = "80, web".into();
        t.app().scan_clicked();
        assert!(matches!(t.app().dialog, Some(Dialog::Ports { .. })));
        assert!(t.app().wanted.is_none() && t.app().running.is_none());
    }

    fn vietnamese(text: &str) -> bool {
        text != "Tiếng Việt" && text.contains(|c: char| c.is_alphabetic() && !c.is_ascii())
    }

    #[test]
    fn every_question_can_be_read_and_left() {
        let mut t = Test::new("dialogs", false);
        t.wait(|a| a.connections.is_some() && a.data.site != 0);
        let site = t.app().settings.site;
        let options = t.app().settings.scan_options(vec![[8, 8, 8, 8].into()]);
        t.app().edit_site().unwrap().vlans.push(Vlan { number: 20, ..Vlan::default() });
        let (text, title, typed) = (String::new(), String::new(), String::new());
        let all = [
            Dialog::Ports { text },
            Dialog::Public { wanted: Wanted { site, options, again: vec![] }, allowed: false },
            Dialog::Range { index: Some(0), range: Range::default() },
            Dialog::Vlan { index: None, number: "20".into(), vlan: Vlan::default() },
            Dialog::DeleteSite { site, typed },
            Dialog::Handle { what: Handled::Finding(1), title, note: String::new() },
            Dialog::Unsaved { then: Then::Close },
        ];
        for dialog in all {
            t.app().dialog = Some(dialog);
            t.frame();
            let with = t.frame();
            assert!(with.iter().all(|x| !vietnamese(x)), "{with:?}");
            assert!(t.app().dialog.is_some());
            let event = |pressed| egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            t.frame_with(vec![event(true), event(false)]);
            assert!(t.app().dialog.is_none(), "Escape leaves it: {with:?}");
            assert!(t.frame().len() < with.len());
        }
        assert_eq!(t.app().sites.len(), 1, "nothing was done");
        assert!(!t.app().close_now);
    }

    #[test]
    fn changes_that_are_not_saved_stop_the_user() {
        let mut t = Test::new("edits", false);
        t.wait(|a| a.data.site != 0);
        t.app().go(Screen::Sites);
        t.app().edit_site().unwrap().notes = "Second floor".into();
        t.app().attempt(Then::Go(Screen::Scan));
        assert_eq!(t.app().screen, Screen::Sites);
        assert!(matches!(t.app().dialog, Some(Dialog::Unsaved { .. })));
        // The answer "Save".
        t.app().dialog = None;
        t.app().save_edits();
        t.app().discard_edits();
        t.app().follow(Then::Go(Screen::Scan));
        t.wait(|a| a.sites[0].notes == "Second floor");
        assert_eq!(t.app().screen, Screen::Scan);
        assert!(t.app().unsaved().is_none());
        // Looking at a site without changing it is no change.
        t.app().edit_site();
        t.app().attempt(Then::Close);
        assert!(t.app().close_now);
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_explained_and_kept() {
        let mut t = Test::new("broken", false);
        t.app = None;
        let file = t.folder.join(DATA_FILE);
        std::fs::write(&file, "this is no database, but it may be valuable").unwrap();
        let outside = outside(&t.folder, false);
        let text = App::open(&t.ctx, t.folder.clone(), outside).err().unwrap();
        let mut broken = dialogs::Broken::new(text, t.folder.clone());
        let mut output = Default::default();
        for _ in 0..3 {
            output = t.ctx.run(egui::RawInput::default(), |ctx| broken.frame(ctx));
        }
        let shown = format!("{:?}", output.shapes);
        assert!(shown.contains(DATA_FILE), "the path is shown");
        assert_eq!(std::fs::read(&file).unwrap().len(), 43);
    }

    #[test]
    fn closing_waits_for_the_scan_to_stop() {
        let mut t = Test::new("closing", false);
        t.wait(|a| a.connections.is_some());
        t.app().scan_clicked();
        t.wait(|a| a.running.is_some());
        t.app().follow(Then::Close);
        assert!(!t.app().close_now);
        t.app().dialog = Some(Dialog::Closing { stopping: true });
        t.app().running.as_ref().unwrap().stop.stop();
        t.wait(|a| a.close_now);
        assert!(t.app().running.is_none(), "it closes only after the scan was saved");
    }

    #[test]
    fn devices_are_named_and_can_be_asked_again() {
        let mut t = Test::new("identify", false);
        t.wait(|a| a.connections.is_some());
        t.app().scan_clicked();
        t.wait(|a| a.running.is_some());
        t.wait(|a| a.running.is_none() && a.ended.is_some() && !a.rows.is_empty());
        let has = |t: &mut Test, text: &str| t.frame().iter().any(|x| x.contains(text));
        t.app().scan_ui.choose([192, 168, 1, 88].into());
        for text in ["TP-Link", "TL-WA1201", "Access point", "Likely"] {
            assert!(has(&mut t, text), "{text}");
        }
        let devices: HashSet<i64> = t.app().rows.iter().take(3).filter_map(|r| r.device).collect();
        t.app().identify_again(&devices);
        // The first frame asks which network this is.
        t.wait(|a| a.identifying);
        t.app().scan_clicked();
        t.wait(|a| a.wanted.is_none() && !a.identifying);
        assert!(t.app().running.is_none(), "not both at the same time");
        assert!(has(&mut t, "Asked 3 devices again, 3 answered"));
        // Devices that are off cannot be asked.
        t.app().identify_again(&HashSet::new());
        assert!(t.app().wanted.is_none());
        assert!(has(&mut t, "The chosen devices are offline."));
    }

    const MASTER: &str = "a sentence for tests";
    const HIDDEN: &str = "sample-password-1";

    /// An office with one open profile. All its texts are English.
    fn with_profile(name: &str) -> Test {
        use bsip_core::profile::{Account, Contact, Customer, Internet, Item, Profile, Wifi};
        let mut t = Test::new(name, false);
        t.wait(|a| a.connections.is_some() && a.data.site != 0);
        t.app().go(Screen::Profiles);
        t.app().worker.ask(Ask::Create(MASTER.into()));
        t.wait(|a| a.book.lock().open.as_ref().is_some_and(|o| o.ui.ask.is_some()));
        assert!(t.frame().iter().any(|x| x == "Keep the recovery key"));
        t.app().book.lock().open.as_mut().unwrap().ui.ask = None;

        let mut one = Profile::new(t.app().sites[0].key, "Office");
        let password = || HIDDEN.into();
        let account = Account { id: 5, user: "admin".into(), password: password(), pinned: true,
            ..Account::default() };
        one.items = vec![Item { id: 4, name: "Router".into(), address: "192.168.1.1".into(),
            linked: true, accounts: vec![account], ..Item::default() }];
        one.network.wifi =
            vec![Wifi { id: 3, name: "Guests".into(), password: password(), ..Wifi::default() }];
        one.lines = vec![Internet { id: 2, provider: "Provider".into(), password: password(),
            ..Internet::default() }];
        let mut customer = Customer::new("Sample Ltd");
        customer.contacts = vec![Contact { id: 1, name: "Pat".into(), ..Contact::default() }];
        customer.profiles = vec![one];
        let vault = t.app().book.lock().open.as_ref().unwrap().vault.clone();
        t.app().worker.ask(Ask::Save(vault, Box::new(customer), Default::default()));
        t.wait(|a| !a.book.lock().open.as_ref().unwrap().customers.is_empty());
        let site = t.app().settings.site;
        t.app().show_profile(profiles::Goal::Site(site));
        t.frame();
        t
    }

    fn with_open<T>(t: &mut Test, use_it: impl FnOnce(&mut crate::book::Open) -> T) -> T {
        use_it(t.app().book.lock().open.as_mut().expect("the profiles are open"))
    }

    #[test]
    fn profiles_are_english_and_hide_passwords() {
        use profiles::Tab;
        let mut t = with_profile("profile");
        let tabs =
            [Tab::Overview, Tab::Internet, Tab::Items, Tab::Network, Tab::Files, Tab::History];
        for editing in [false, true] {
            with_open(&mut t, |o| o.edit = editing.then(|| o.customers[0].clone()));
            for tab in tabs {
                with_open(&mut t, |o| o.ui.tab = tab);
                t.frame();
                let texts = t.frame();
                assert!(texts.iter().any(|x| x == "Sample Ltd"), "{tab:?}: {texts:?}");
                for text in &texts {
                    assert!(!vietnamese(text), "{tab:?} says {text}");
                    assert!(!text.contains(HIDDEN), "{tab:?} shows a password");
                }
            }
        }
        assert!(t.app().unsaved().is_none(), "looking changes nothing");
    }

    #[test]
    fn questions_about_profiles_can_be_read_and_left() {
        use profiles::asks::{self, Question};
        let mut t = with_profile("questions");
        let (customer, profile) = with_open(&mut t, |o| o.ui.chosen.unwrap());
        let sites = t.app().sites.clone();
        let parts = crate::sheet::Parts::default();
        let all = [
            Question::Password,
            Question::NewKey,
            asks::new_customer(&sites, &[], None),
            asks::new_item(None),
            Question::Delete { customer, profile },
            Question::DeleteFile { profile, file: 1, name: "a.txt".into() },
            Question::Sheet { parts, allowed: false },
            asks::backup(),
        ];
        let count = all.len();
        for (i, question) in all.into_iter().enumerate() {
            with_open(&mut t, |o| o.ui.ask(question));
            t.frame();
            let with = t.frame();
            assert!(with.iter().all(|x| !vietnamese(x)), "{with:?}");
            assert!(with_open(&mut t, |o| o.ui.ask.is_some()), "{i} of {count}");
            let event = |pressed| egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            t.frame_with(vec![event(true), event(false)]);
            assert!(with_open(&mut t, |o| o.ui.ask.is_none()), "Escape leaves it: {with:?}");
        }
        assert_eq!(with_open(&mut t, |o| o.customers.len()), 1, "nothing was done");
        // The sheet with passwords is shown only after the master password.
        with_open(&mut t, |o| o.ui.ask(Question::Sheet { parts, allowed: false }));
        assert!(!t.frame().iter().any(|x| x.contains(HIDDEN)));
        t.app().worker.ask(Ask::Check(MASTER.into()));
        t.wait(|a| {
            let book = a.book.lock();
            let ask = book.open.as_ref().and_then(|o| o.ui.ask.as_ref());
            matches!(ask, Some(Question::Preview { .. }))
        });
        t.frame();
        let texts = t.frame();
        assert!(texts.iter().any(|x| x.contains(HIDDEN)), "{texts:?}");
    }

    #[test]
    fn locking_hides_the_customers_and_keeps_the_edit() {
        use profiles::asks::Question;
        let mut t = with_profile("lock");
        with_open(&mut t, |o| {
            let mut edit = o.customers[0].clone();
            edit.address = "1 Sample Street".into();
            o.edit = Some(edit);
        });
        t.app().attempt(Then::Go(Screen::Scan));
        assert!(matches!(t.app().dialog, Some(Dialog::Unsaved { .. })));
        t.app().dialog = None;
        let ctx = t.ctx.clone();
        t.app().perform(&ctx, vec![profiles::Act::Lock]);
        for screen in SCREENS {
            t.app().go(screen);
            t.frame();
            let texts = t.frame();
            for text in ["Sample", "Pat", "Guests", HIDDEN] {
                assert!(!texts.iter().any(|x| x.contains(text)), "{screen:?}: {text}");
            }
        }
        t.app().go(Screen::Profiles);
        t.app().worker.ask(Ask::Unlock(MASTER.into()));
        t.wait(|a| a.book.lock().open.as_ref().is_some_and(|o| o.ui.ask.is_some()));
        let draft = with_open(&mut t, |o| match o.ui.ask.take() {
            Some(Question::Draft(draft)) => draft,
            _ => panic!("the edit is offered again"),
        });
        let profile = draft.profiles[0].id;
        let goal = profiles::Goal::Profile { customer: draft.id, profile };
        t.app().perform(&ctx, vec![profiles::Act::Resume(draft, goal)]);
        assert!(t.app().unsaved().is_some());
        t.app().save_edits();
        t.wait(|a| a.book.lock().open.as_ref().is_some_and(|o| o.edit.is_none()));
        assert_eq!(with_open(&mut t, |o| o.customers[0].address.clone()), "1 Sample Street");
    }

    /// The made-up office with its three scans.
    fn office(name: &str) -> Test {
        let mut t = Test::new(name, false);
        t.app = None;
        std::fs::remove_dir_all(&t.folder).unwrap();
        std::fs::create_dir_all(&t.folder).unwrap();
        crate::demo::fill(&t.folder.join(DATA_FILE)).unwrap();
        let outside = outside(&t.folder, false);
        let mut app = App::open(&t.ctx, t.folder.clone(), outside).unwrap();
        app.settings.english = true;
        t.app = Some(app);
        t.wait(|a| a.connections.is_some() && a.data.scans.len() == 3 && !a.rows.is_empty());
        t
    }

    #[test]
    fn a_type_the_user_chose_wins_and_stays() {
        use bsip_core::identify::Kind;
        let mut t = office("chosen");
        let esp = Ipv4Addr::from([192, 168, 1, 96]);
        let row = |a: &App| a.rows.iter().find(|r| r.ip == esp).cloned().unwrap();
        let (id, found) = (row(t.app()).device.unwrap(), row(t.app()).kind());
        assert!(found.is_some() && found != Some(Kind::Camera));
        t.app().go(Screen::Devices);
        t.app().devices_ui.selected = Some(id);
        assert!(t.frame().iter().any(|x| x == "Let the app find out"));
        let form = devices::Form { kind: Some(Kind::Camera), ..Default::default() };
        t.app().devices_ui.form = Some((id, form));
        t.frame();
        assert!(t.app().unsaved().is_some(), "a choice alone is a change");
        t.app().save_edits();
        t.wait(|a| row(a).kind() == Some(Kind::Camera));

        // Another scan comes to its own conclusion and leaves the choice alone.
        let scans = t.app().data.scans.len();
        t.app().scan_clicked();
        t.wait(|a| a.data.scans.len() > scans && a.running.is_none());
        let now = row(t.app());
        assert_eq!((now.kind(), now.identity.kind.as_ref().map(|k| k.value)),
            (Some(Kind::Camera), found));
        t.app().scan_ui.choose(esp);
        t.app().go(Screen::Scan);
        t.frame();
        let texts = t.frame();
        for text in ["Camera", "Your choice"] {
            assert!(texts.iter().any(|x| x == text), "{text} in {texts:?}");
        }
        let note = crate::screens::about::chosen_text(&now).unwrap();
        assert!(note.contains("Smart home"), "{note}");
        let table = t.app().device_table("Devices", &[&now]);
        assert_eq!(table.rows[0][4..6], ["Camera", "Chosen by the user"]);
        assert!(now.matches("camera"));

        let site = t.app().settings.site;
        t.app().worker.save_details(site, id, Details::default());
        t.wait(|a| row(a).kind() == found);
    }

    #[test]
    fn two_scans_are_compared_on_the_screen() {
        let mut t = office("compare");
        t.app().go(Screen::Changes);
        t.app().compare_ui.on = true;
        t.wait(|a| a.compare_ui.done.is_some());
        t.frame();
        let texts = t.frame();
        let count = |text: &str| texts.iter().filter(|x| *x == text).count();
        assert_eq!((count("New device"), count("Not seen"), count("New IP")), (3, 4, 1));
        for text in ["Access point, TP-Link", "3389, Remote Desktop", "192.168.1.47"] {
            assert_eq!(count(text), 1, "{text} in {texts:?}");
        }
        // A site without scans has nothing to compare.
        let empty = t.app().sites.iter().find(|s| s.name.contains("Kho")).unwrap().id;
        t.app().open_site(empty);
        t.wait(|a| a.data.site == empty);
        assert!(t.frame().iter().any(|x| x == "Two scans are needed"));
    }

    #[test]
    fn tables_hold_what_the_lists_show() {
        let mut t = office("tables");
        let app = t.app();
        let rows: Vec<&Row> = app.rows.iter().filter(|r| r.online).collect();
        i18n::set_english(true);
        let table = app.device_table("Scan", &rows);
        assert_eq!(table.rows.len(), 96);
        assert!(table.rows.iter().all(|r| r.len() == table.head.len()));
        let camera = table.rows.iter().find(|r| r[0] == "192.168.1.34").unwrap();
        for text in ["CAM-CONG", "Camera", "DS-2CD2143G2-I", "44:19:B6:0A:7C:31", "Tổ bảo vệ"] {
            assert!(camera.iter().any(|cell| cell == text), "{text} in {camera:?}");
        }
    }

    #[test]
    fn connections_are_measured() {
        let mut t = office("tools");
        t.app().attempt(Then::Ping([192, 168, 1, 1].into()));
        assert_eq!(t.app().screen, Screen::Tools);
        for text in ["8.8.8.8", " 8.8.8.8 ", "", "192.168.1.24"] {
            t.app().add_ping(text);
        }
        assert_eq!(t.app().tools_ui.targets.len(), 3, "nothing twice");
        t.app().start_trace("8.8.8.8");
        t.wait(|a| a.tools_ui.targets.iter().all(|p| !p.samples.is_empty()));
        t.wait(|a| a.tools_ui.is_traced());
        t.frame();
        let texts = t.frame();
        let texts_are = [
            "GW-VIGOR", "dns.google", "100.64.0.1", "This hop does not answer ICMP",
            "Reached after 6 hops.", "100%", "LAPTOP-GIAMDOC does not answer ping.",
        ];
        for text in texts_are {
            assert!(texts.iter().any(|x| x == text), "{text} in {texts:?}");
        }
        assert!(t.app().toast.is_none(), "a trace to the same address is no second ping");
        // An address of many devices is refused and leaves the list.
        t.app().add_ping("224.0.0.1");
        t.wait(|a| a.toast.is_some());
        assert_eq!(t.app().tools_ui.targets.len(), 3);
        for n in 1..9 {
            t.app().add_ping(&format!("10.9.9.{n}"));
        }
        assert_eq!(t.app().tools_ui.targets.len(), 6, "as many as there are colours");
        let site = t.app().sites[0].id;
        t.app().open_site(site);
        assert!(t.app().tools_ui.targets.is_empty(), "sites stay apart");
    }

    #[test]
    fn after_the_last_site_is_deleted_a_new_one_can_be_made() {
        let mut t = Test::new("last", false);
        t.wait(|a| a.connections.is_some() && a.data.site != 0);
        let site = t.app().settings.site;
        t.app().worker.delete_site(site);
        t.wait(|a| a.sites.is_empty() && a.screen == Screen::Start);
        t.app().go(Screen::Sites);
        assert_eq!(t.app().screen, Screen::Start);
        t.frame();
    }

    #[test]
    fn the_map_follows_the_chosen_device() {
        let mut t = Test::new("ranges", false);
        t.wait(|a| a.connections.is_some());
        t.app().scan_ui.targets = "192.168.1.0/24, 10.10.0.0/22".into();
        t.frame();
        let shown = |t: &mut Test| {
            let texts = t.frame();
            texts.into_iter().find(|x| x.ends_with(" online")).unwrap_or_default()
        };
        assert!(shown(&mut t).starts_with("10.10.0.0/24"));
        t.app().scan_ui.choose([192, 168, 1, 7].into());
        assert!(shown(&mut t).starts_with("192.168.1.0/24"));
    }

    #[test]
    fn thousands_of_devices_stay_quick() {
        let mut t = Test::new("many", false);
        t.wait(|a| a.connections.is_some());
        let ips = parse_targets("10.0.0.0/19", "").unwrap();
        let device = |(i, ip): (usize, &Ipv4Addr)| Device {
            id: i as i64 + 1,
            mac: None,
            ip: *ip,
            network_name: Some(format!("PC-{i}")),
            state: State::Unknown,
            details: Details::default(),
            first_seen: 0,
            last_seen: 0,
            identified: None,
        };
        t.app().data.devices = ips.iter().take(5_000).enumerate().map(device).collect();
        t.app().rows_old = true;
        for screen in [Screen::Scan, Screen::Devices] {
            t.app().go(screen);
            t.app().scan_ui.search = "pc-49".into();
            t.app().devices_ui.search = "pc-49".into();
            t.frame();
            let start = Instant::now();
            (0..10).for_each(|_| drop(t.frame()));
            let each = start.elapsed() / 10;
            println!("{screen:?}: {each:?} per frame");
            // Without optimisation; the program people get is many times faster.
            assert!(each < Duration::from_millis(150), "{screen:?} takes {each:?}");
        }
    }

    /// The filled office, which is watched for a week.
    fn watched(name: &str) -> Test {
        filled(name, |file| crate::demo::fill_monitoring(file, false).unwrap())
    }

    fn filled(name: &str, more: fn(&std::path::Path)) -> Test {
        let mut t = Test::new(name, false);
        t.app = None;
        std::fs::remove_dir_all(&t.folder).unwrap();
        std::fs::create_dir_all(&t.folder).unwrap();
        let file = t.folder.join(DATA_FILE);
        crate::demo::fill(&file).unwrap();
        more(&file);
        let outside = outside(&t.folder, false);
        outside.control.start().unwrap();
        let mut app = App::open(&t.ctx, t.folder.clone(), outside).unwrap();
        app.settings.english = true;
        t.app = Some(app);
        t.wait(|a| a.watching.site != 0 && a.connections.is_some() && a.data.site != 0);
        t
    }

    /// The office with its switches, which were read.
    fn wired(name: &str) -> Test {
        filled(name, |file| crate::demo_gear::fill(file).unwrap())
    }

    /// What the user or a device typed may be Vietnamese; the texts around it may not.
    fn check_english(app: &App, texts: &[String]) {
        let infra = &app.data.infra;
        let mut own: Vec<String> = app.sites.iter().map(|s| s.name.clone()).collect();
        let vlans = app.sites.iter().flat_map(|s| &s.vlans);
        own.extend(vlans.flat_map(|v| [v.name.clone(), v.purpose.clone()]));
        own.extend(infra.accesses.iter().map(|a| a.name.clone()));
        own.extend(infra.saved.iter().map(|s| s.reading.about.place.clone()));
        own.retain(|name| !name.is_empty());
        own.sort_by_key(|name| std::cmp::Reverse(name.len()));
        for text in texts {
            let mut rest = text.clone();
            own.iter().for_each(|name| rest = rest.replace(name.as_str(), ""));
            let rest = rest.replace(['“', '”', '…', '–'], "");
            assert!(!vietnamese(&rest), "{text}");
        }
    }

    fn key(key: egui::Key) -> Vec<egui::Event> {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        vec![event(true), event(false)]
    }

    /// The office after two checks, with the list of weaknesses that it loaded itself.
    fn guarded(name: &str) -> Test {
        let mut t = filled(name, |file| {
            crate::demo_gear::fill(file).unwrap();
            crate::demo_guard::fill(file).unwrap();
        });
        t.wait(|a| a.file.is_missing() && a.data.shield.is_checked());
        assert!(t.app().data.shield.judged.weaknesses.is_empty());
        t.app().open_file_dialog();
        t.wait(|a| !a.file.is_missing() || a.file.can_load());
        t.frame();
        t.frame_with(key(egui::Key::Enter));
        t.wait(|a| a.file.day() == Some("2026-12-25"));
        t.wait(|a| !a.data.shield.judged.weaknesses.is_empty());
        t.app().dialog = None;
        t
    }

    #[test]
    fn every_view_of_the_security_is_filled_and_english() {
        use security::View;
        let mut t = guarded("security");
        let views = [
            (View::Issues, vec!["Critical", "Telnet is open", "VNC without a password"]),
            (View::Services, vec!["GW-VIGOR", "DraySSH 2.0", "Old TLS"]),
            (View::Certificates, vec!["IN-KETOAN", "Has ended", "RSA 1024"]),
            (View::Flaws, vec!["CVE-2021-36260", "Hikvision 190120", "Being attacked"]),
        ];
        for (view, wanted) in views {
            t.app().attempt(Then::Shield(view));
            t.frame();
            let texts = t.frame();
            for want in wanted {
                assert!(texts.iter().any(|x| x.contains(want)), "{want} in {texts:?}");
            }
            check_english(t.app(), &texts);
        }
        for issue in Issue::ALL {
            t.app().attempt(Then::Shield(View::Issue(issue)));
            t.frame();
            let texts = t.frame();
            assert!(texts.iter().any(|x| x == "Why it matters"), "{issue:?} {texts:?}");
            // The note of the user stays as it was typed.
            let typed = |x: &String| x.starts_with("Hẹn khách") || x.contains("ngoài giờ");
            let texts: Vec<_> = texts.into_iter().filter(|x| !typed(x)).collect();
            check_english(t.app(), &texts);
        }
        let camera = t.app().rows.iter().find(|r| r.ip.octets()[3] == 34).unwrap().device.unwrap();
        t.app().attempt(Then::Show(camera));
        t.frame();
        let texts = t.frame();
        check_english(t.app(), &texts);
        assert!(texts.iter().any(|x| x.contains("used in attacks")), "{texts:?}");
    }

    #[test]
    fn the_questions_about_the_security_can_be_read_and_left() {
        use security::asks::{Risk, Wish};
        let mut t = guarded("safe-asks");
        let told = t.app().data.shield.told.clone();
        let nas = told.iter().find(|s| s.service.system == "Ubuntu").unwrap();
        let all = [
            Dialog::Check(Box::default()),
            Dialog::Check(Box::new(Wish::of(vec![nas.device]))),
            Dialog::AcceptRisk(Risk::new(Issue::Telnet, "Telnet is open".into())),
            Dialog::DangerNote { issue: Issue::Telnet, text: String::new() },
            Dialog::Service { device: nas.device, port: nas.service.port },
            Dialog::FlawFile,
            Dialog::ExportSecurity(Default::default()),
        ];
        for dialog in all {
            t.app().dialog = Some(dialog);
            t.frame();
            let with = t.frame();
            check_english(t.app(), &with);
            t.frame_with(key(egui::Key::Escape));
            assert!(t.app().dialog.is_none(), "Escape leaves it: {with:?}");
        }
        // Nothing begins before the user says that it is allowed.
        t.app().dialog = Some(Dialog::Check(Box::default()));
        t.frame();
        t.frame_with(key(egui::Key::Enter));
        assert!(t.app().guarding.is_none());
        let allowed = Wish { allowed: true, ..Wish::of(vec![nas.device]) };
        t.app().dialog = Some(Dialog::Check(Box::new(allowed)));
        t.frame();
        t.frame_with(key(egui::Key::Enter));
        assert!(t.app().guarding.is_some());
        // Only one of the two may run.
        t.app().scan_clicked();
        assert!(t.app().running.is_none() && t.app().wanted.is_none());
        let texts = t.frame();
        check_english(t.app(), &texts);
        t.wait(|a| a.guarding.is_none());
        t.wait(|a| a.data.shield.told.len() >= told.len());
    }

    #[test]
    fn the_report_can_hide_who_is_who() {
        let mut t = guarded("report");
        let (infra, shield) = (t.app().data.infra.clone(), t.app().data.shield.clone());
        for names in [true, false] {
            let all = security::export::everything(&infra, &shield, names);
            assert!(all.contains("Telnet is open") && all.contains("CVE-2021-36260"));
            assert!(all.contains("OpenSSH 8.9p1") && !all.contains("Hẹn khách"), "no notes");
            for private in ["CAM-CONG", "192.168.1.", "SW-TANG-1", "nas.congty.local"] {
                assert_eq!(all.contains(private), names, "{private}");
            }
        }
    }

    #[test]
    #[ignore = "needs the PDF printer of Windows"]
    fn the_report_can_be_opened() {
        let mut t = guarded("paper");
        let (infra, shield) = (t.app().data.infra.clone(), t.app().data.shield.clone());
        crate::i18n::set_english(false);
        let _ = std::fs::remove_file(std::env::temp_dir().join("bsip-security.pdf"));
        security::export::write_both(&t.ctx, &infra, &shield, &std::env::temp_dir());
    }

    /// The office with everything that was measured and three assessments.
    fn rated(name: &str) -> Test {
        let mut t = filled(name, |file| {
            crate::demo::fill_monitoring(file, false).unwrap();
            crate::demo_gear::fill(file).unwrap();
            crate::demo_guard::fill(file).unwrap();
            crate::demo_rate::fill(file).unwrap();
        });
        t.wait(|a| a.data.rating.assessments.len() == 3);
        t
    }

    #[test]
    fn every_view_of_the_assessment_is_filled_and_english() {
        use assess::View;
        let mut t = rated("assessment");
        let views = [
            (View::Overview, vec!["of 100", "Do this first", "Turn off DHCP on TL-WA1201"]),
            (View::Tasks, vec!["Plan it", "Why", "How", "Does not apply here"]),
            (View::Checks, vec!["No Telnet and no FTP", "Failed", "0 / 3"]),
            (View::History, vec!["The score over time", "Now fine: Devices have names"]),
        ];
        for (view, wanted) in views {
            t.app().attempt(Then::Rate(view));
            t.frame();
            let texts = t.frame();
            for want in wanted {
                assert!(texts.iter().any(|x| x.contains(want)), "{want} in {texts:?}");
            }
            check_english(t.app(), &texts);
        }
        for tab in [tools::Tab::Way, tools::Tab::Servers, tools::Tab::Speed] {
            t.app().tools_ui.way = Some(crate::demo_rate::way());
            t.app().attempt(Then::Tool(tab));
            t.frame();
            let texts = t.frame();
            assert!(texts.len() > 30, "{texts:?}");
            check_english(t.app(), &texts);
        }
        // Everything that is to do leads somewhere, and is explained.
        let rating = t.app().data.rating.clone();
        for task in bsip_core::assess::tasks(&rating.last().unwrap().outcomes) {
            t.app().attempt(Then::Rate(View::Tasks));
            t.app().assess_ui.task = Some(task.check);
            t.frame();
            let texts = t.frame();
            check_english(t.app(), &texts);
        }
    }

    #[test]
    fn the_questions_about_the_assessment_can_be_read_and_left() {
        use bsip_core::assess::Check;
        let mut t = rated("rate-asks");
        let server = [192, 168, 1, 88].into();
        let all = [
            Dialog::Assess(Default::default()),
            Dialog::Points,
            Dialog::LeaveOut { check: Check::Watched, reason: String::new() },
            Dialog::ExportAssessment(Default::default()),
            Dialog::Partner(Default::default()),
            Dialog::Internet { remember: true, then: None },
            Dialog::AllowServer { server, note: String::new() },
            Dialog::AddressRange { text: "192.168.1.100-192.168.1.140".into() },
            Dialog::Firewall,
        ];
        for dialog in all {
            t.app().dialog = Some(dialog);
            t.frame();
            let with = t.frame();
            check_english(t.app(), &with);
            t.frame_with(key(egui::Key::Escape));
            assert!(t.app().dialog.is_none(), "Escape leaves it: {with:?}");
        }
        assert!(t.app().measuring.is_none() && t.app().assessing.is_none(), "nothing began");
        // Who does not want the internet measured goes back to the question.
        let wish = assess::asks::Wish { speed: true, allowed: true, ..Default::default() };
        t.app().dialog = Some(Dialog::Internet { remember: true, then: Some(Box::new(wish)) });
        t.frame();
        t.frame_with(key(egui::Key::Escape));
        assert!(matches!(&t.app().dialog, Some(Dialog::Assess(w)) if !w.speed && w.allowed));
        assert!(!t.app().data.rating.agreed);
        // The code for the other computer, until the question is closed.
        t.app().dialog = None;
        t.app().wait_for_partner();
        t.wait(|a| a.measuring.as_ref().is_some_and(|m| m.waits.is_some()));
        t.frame();
        let texts = t.frame();
        assert!(texts.iter().any(|x| x == "482 913"), "{texts:?}");
        t.frame_with(key(egui::Key::Escape));
        t.wait(|a| a.measuring.is_none());
        assert!(t.app().dialog.is_none());
    }

    #[test]
    fn an_assessment_measures_what_is_wished_and_counts() {
        let mut t = rated("assessing");
        t.app().attempt(Then::Rate(assess::View::Overview));
        let speeds = t.app().data.rating.speeds.len();
        let scans = t.app().data.scans.len();
        let searched = t.app().data.rating.line.searched;
        let wish = assess::asks::Wish {
            scan: true,
            security: true,
            servers: true,
            speed: true,
            allowed: true,
        };
        t.app().begin_assessing(&wish);
        t.frame();
        let texts = t.frame();
        check_english(t.app(), &texts);
        t.wait(|a| a.assessing.is_none());
        t.wait(|a| a.data.rating.assessments.len() == 4 && a.data.rating.speeds.len() > speeds);
        assert!(t.app().data.scans.len() > scans);
        assert!(t.app().data.rating.line.searched > searched);
        assert!(t.app().dialog.is_none() && t.app().screen == Screen::Assess);

        // Stopped: nothing is saved, and nothing goes on.
        t.app().begin_assessing(&wish);
        t.frame();
        t.app().stop_assessing();
        t.wait(|a| a.running.is_none() && !a.identifying);
        assert!(t.app().assessing.is_none() && t.app().guarding.is_none());
        assert_eq!(t.app().data.rating.assessments.len(), 4);
    }

    #[test]
    fn a_check_that_does_not_apply_is_not_counted_until_it_is_taken_back() {
        use bsip_core::assess::{Check, Mark};
        let mut t = rated("left-out");
        let (site, before) = (t.app().data.site, t.app().data.rating.last().unwrap().score);
        t.app().worker.leave_out(site, Check::OneServer, Some("Guests".into()));
        t.wait(|a| !a.data.rating.left_out.is_empty());
        let mark = |t: &mut Test| {
            t.app().data.rating.last().unwrap().outcome(Check::OneServer).unwrap().mark.clone()
        };
        assert_eq!(mark(&mut t), Mark::LeftOut);
        assert!(t.app().data.rating.last().unwrap().score > before);
        t.app().worker.leave_out(site, Check::OneServer, None);
        t.wait(|a| a.data.rating.left_out.is_empty());
        t.app().worker.assess(site);
        t.wait(|a| a.data.rating.assessments.len() == 4);
        assert_eq!(mark(&mut t), Mark::Points(0));
    }

    #[test]
    fn the_report_of_the_assessment_has_no_addresses_unless_wanted() {
        let mut t = rated("rate-report");
        t.frame();
        let without = assess::export::everything(t.app(), false);
        assert!(without.contains("Turn off Telnet") && without.contains("Company, "));
        assert!(!without.contains("192.168."), "{without}");
        assert!(!without.contains("00:1D:AA"));
        assert!(!vietnamese(&without.replace("Văn phòng chính", "")));
        let with = assess::export::everything(t.app(), true);
        assert!(with.contains("192.168.0.1"));
    }

    #[test]
    #[ignore = "needs the PDF printer of Windows"]
    fn the_report_of_the_assessment_can_be_opened() {
        let mut t = rated("rate-paper");
        crate::i18n::set_english(false);
        let _ = std::fs::remove_file(std::env::temp_dir().join("bsip-assessment.pdf"));
        let ctx = t.ctx.clone();
        assess::export::write_both(&ctx, t.app(), &std::env::temp_dir());
    }

    /// The office with 5,000 devices more, all of them new.
    fn crowded(name: &str) -> Test {
        filled(name, |file| {
            let mut store = Store::open(file).unwrap();
            let sites = store.sites().unwrap();
            let site = sites.iter().find(|s| s.name == "Văn phòng chính").unwrap().id;
            let host = |n: u32| bsip_core::scan::Host {
                ip: std::net::Ipv4Addr::from(0x0a01_0000 + n),
                mac: format!("00:1D:AA:{:02X}:{:02X}:{:02X}", n >> 16, n >> 8 & 255, n & 255)
                    .parse()
                    .ok(),
                arp: true,
                ping: None,
                tcp: None,
                open_ports: vec![80, 443],
                names: Default::default(),
            };
            let hosts: Vec<_> = (1..=5_000).map(host).collect();
            let targets: Vec<_> = hosts.iter().map(|h| h.ip).collect();
            let time = crate::i18n::now() - 60;
            let scan = store.begin_scan(site, &targets, &[80, 443], time).unwrap();
            store.save_hosts(scan, &hosts).unwrap();
            store.finish_scan(scan, bsip_core::store::Status::Complete, time + 30).unwrap();
        })
    }

    #[test]
    fn only_the_rows_in_sight_are_drawn() {
        let mut t = crowded("crowded");
        assert!(t.app().rows.len() > 5_000 && t.app().data.devices.len() > 5_000);
        for screen in SCREENS {
            t.app().attempt(Then::Go(screen));
            t.frame();
            let texts = t.frame();
            assert!(texts.len() < 1_500, "{screen:?} has {} texts", texts.len());
        }
    }

    #[test]
    #[ignore = "a measurement, only true with --release"]
    fn five_thousand_devices_are_quick() {
        let mut t = crowded("quick");
        t.frame();
        eprintln!("{} rows, {} devices", t.app().rows.len(), t.app().data.devices.len());
        for screen in SCREENS {
            t.app().attempt(Then::Go(screen));
            let begin = Instant::now();
            t.frame();
            let first = begin.elapsed();
            let at = egui::pos2(700.0, 450.0);
            let mut worst = Duration::ZERO;
            for _ in 0..60 {
                let wheel = egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0.0, -900.0),
                    modifiers: Default::default(),
                };
                let begin = Instant::now();
                t.frame_with(vec![egui::Event::PointerMoved(at), wheel]);
                worst = worst.max(begin.elapsed());
            }
            let texts = t.frame().len();
            eprintln!("{screen:?}: first {first:?}, scrolling {worst:?}, {texts} texts");
        }
    }

    #[test]
    fn every_view_of_the_network_is_filled_and_english() {
        use infra::View;
        let mut t = wired("wired");
        let infra = t.app().data.infra.clone();
        let id = |n: u8| infra.known.iter().find(|k| k.ip.octets() == [192, 168, 1, n]).unwrap().id;
        let views = [
            (View::Map, vec!["SW-TANG-2", "23 – 24", "Unknown switch"]),
            (View::Gears, vec!["Cisco CBS350-24P", "DEMO2350A001", "2.0.12"]),
            (View::Switch(id(2), None), vec!["PC-KETOAN-02", "100 Mbps"]),
            (View::Switch(id(2), Some(12)), vec!["1,284"]),
            (View::Switch(id(4), Some(4)), vec!["PC-KHO-02"]),
            (View::Vlans, vec!["VLAN 99 is not declared", "PC-KHO-02 is in the wrong VLAN"]),
            (View::Vlan(20), vec!["192.168.20.0/24", "Missing at port 24", "MAY-QUET-01"]),
            (View::Vlan(30), vec!["CAM-SANH"]),
        ];
        for (view, wanted) in views {
            t.app().attempt(Then::Infra(view));
            t.frame();
            let texts = t.frame();
            for want in wanted {
                assert!(texts.iter().any(|x| x.contains(want)), "{want} in {texts:?}");
            }
            check_english(t.app(), &texts);
        }
        for shade in [infra::Shade::Speed, infra::Shade::Vlan(20)] {
            t.app().infra_ui.shade = shade;
            t.app().attempt(Then::Infra(View::Map));
            t.frame();
            let texts = t.frame();
            check_english(t.app(), &texts);
        }
        t.app().go(Screen::Tools);
        t.app().tools_ui.tab = tools::Tab::Place;
        t.app().tools_ui.search.ask("192.168.1.142");
        t.frame();
        let texts = t.frame();
        assert!(texts.iter().any(|x| x == "PC-KHO-02 is at port 4 of SW-KHO"), "{texts:?}");
        check_english(t.app(), &texts);
        t.app().attempt(Then::Show(id(22)));
        t.frame();
        let texts = t.frame();
        assert!(texts.iter().any(|x| x == "Where it is connected"), "{texts:?}");
    }

    #[test]
    fn a_new_version_is_offered_fetched_and_put_in_place() {
        use crate::screens::update::Stage;
        let mut t = Test::new("update", false);
        t.wait(|a| a.data.site != 0);
        assert!(t.app().update_card().is_none());
        t.app().check_update(true);
        t.wait(|a| a.dialog.is_some());
        let click = |t: &mut Test, label: &str| {
            t.frame();
            let texts = t.frame();
            let notes = ["SNMP", "mạng tự vẽ", "1.000 dòng"];
            let wrong = |x: &&String| vietnamese(x) && !notes.iter().any(|n| x.contains(n));
            assert!(!texts.iter().any(|x| wrong(&x)), "{texts:?}");
            assert!(texts.iter().any(|x| x == label), "{label} in {texts:?}");
            let event = |pressed| egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            t.frame_with(vec![event(true), event(false)]);
        };
        click(&mut t, "Load and update");
        t.wait(|a| matches!(a.update.stage, Stage::Ready));
        assert_eq!(t.app().update_card().unwrap().0, "Version 9.2.0 is ready");
        // What is not saved stops it.
        t.app().edit_site().unwrap().notes = "Second floor".into();
        click(&mut t, "Update now");
        assert!(matches!(t.app().dialog, Some(Dialog::Unsaved { then: Then::Update })));
        t.app().discard_edits();
        t.app().dialog = None;
        t.app().attempt(Then::Update);
        assert!(t.app().update.is_installing());
        t.wait(|a| a.close_now);
        assert_eq!(std::fs::read(t.folder.join("app/BSIPScanner.exe")).unwrap(), b"a new exe");
        assert_eq!(t.app().settings.update_notes.lines().count(), 3);
        t.frame();

        // The new version says so once.
        t.app().settings.version = "0.0.9".into();
        t.app().begin_updates();
        click(&mut t, "Close");
        assert!(t.app().dialog.is_none());
        t.app().begin_updates();
        assert!(t.app().dialog.is_none());
    }

    /// The words on the screen, without any that are not English.
    fn english(t: &mut Test) -> Vec<String> {
        t.frame();
        let texts = t.frame();
        assert!(texts.iter().all(|x| !vietnamese(x)), "{texts:?}");
        texts
    }

    #[test]
    fn a_new_app_offers_once_to_install_itself() {
        use crate::setup::{self, HERE, UNINSTALL};
        let mut t = Test::new("setup", false);
        let open = |t: &mut Test, place: &Arc<Pretend>| {
            t.app = None;
            let mut outside = outside(&t.folder, false);
            outside.place = place.clone();
            t.app = Some(App::open(&t.ctx, t.folder.clone(), outside).unwrap());
            t.wait(|a| a.setup.state.is_some());
        };
        let has = |texts: &[String], text: &str| texts.iter().any(|x| x == text);
        // `Test::new` was the first start, so this one is made to be the first again.
        let place = Arc::new(Pretend::new(&t.folder.join("windows")));
        t.app().settings.version.clear();
        t.frame();
        open(&mut t, &place);
        assert!(has(&english(&mut t), "Install BS IP Scanner?"));
        t.app().dialog = None;
        open(&mut t, &place);
        assert!(t.app().dialog.is_none(), "it asks only once");
        t.app().go(Screen::Settings);
        assert!(has(&english(&mut t), "Runs without being installed"));

        // What is not saved stops it.
        t.app().ask_to_install();
        t.app().edit_site().unwrap().notes = "Second floor".into();
        t.app().attempt(Then::Install(true));
        assert!(matches!(t.app().dialog, Some(Dialog::Unsaved { then: Then::Install(true) })));
        t.app().discard_edits();
        *place.refuse.lock().unwrap() = "entry";
        t.app().attempt(Then::Install(true));
        t.wait(|a| !a.setup.is_installing());
        assert!(has(&english(&mut t), "It could not be installed"));
        assert!(setup::next().is_none() && !t.app().close_now);
        *place.refuse.lock().unwrap() = "";
        t.app().attempt(Then::Install(true));
        t.wait(|a| a.close_now);
        let (exe, argument) = setup::next().unwrap();
        assert_eq!(argument, Some(HERE));
        t.frame();

        *place.running.lock().unwrap() = exe.clone();
        open(&mut t, &place);
        let texts = english(&mut t);
        assert!(has(&texts, "The app is installed"), "{texts:?}");
        assert!(has(&texts, "The shortcut BS IP Scanner on the desktop"));
        t.app().dialog = None;
        t.app().go(Screen::Settings);
        assert!(has(&english(&mut t), "Shortcut on the desktop"));
        t.app().dialog = Some(Dialog::RemoveBusy { stopping: false });
        t.frame();
        assert!(t.app().dialog.is_none(), "nothing runs");
        t.app().attempt(Then::Remove);
        assert!(t.app().close_now);
        assert_eq!(setup::next(), Some((exe, Some(UNINSTALL))));
    }

    #[test]
    fn a_scan_is_stopped_before_the_app_goes() {
        let mut t = Test::new("busy", false);
        t.wait(|a| a.connections.is_some() && a.setup.state.is_some());
        t.app().scan_clicked();
        t.wait(|a| a.running.is_some());
        t.app().dialog = Some(Dialog::RemoveBusy { stopping: false });
        let texts = english(&mut t);
        if t.app().running.is_some() {
            assert!(texts.iter().any(|x| x.contains("stops the scan at Office")), "{texts:?}");
            t.app().running.as_ref().unwrap().stop.stop();
        }
        t.app().dialog = Some(Dialog::RemoveBusy { stopping: true });
        t.wait(|a| a.close_now);
        assert!(crate::setup::next().is_some());
    }

    #[test]
    fn a_version_can_be_skipped_or_wait_for_the_next_start() {
        use crate::screens::update::Stage;
        use crate::update::Fault;
        let mut t = Test::new("later", false);
        t.wait(|a| a.data.site != 0);
        t.app().check_update(false);
        t.wait(|a| a.update_card().is_some());
        assert!(t.app().dialog.is_none(), "nobody asked");
        t.app().settings.update_skip = "9.2.0".into();
        assert!(t.app().update_card().is_none());
        for fault in [
            Fault::NoAnswer,
            Fault::Untrusted,
            Fault::ReadOnly,
            Fault::DoesNotStart("why.txt".into()),
            Fault::Other("full".into()),
        ] {
            t.app().update_news(crate::update::News::Installed(Err(fault)));
            t.app().go(Screen::Settings);
            t.frame();
            let texts = t.frame();
            assert!(texts.iter().all(|x| !vietnamese(x)), "{texts:?}");
            t.app().dialog = None;
        }
        let version = crate::update::Version::read("9.2.0").unwrap();
        let folder = t.folder.clone();
        t.app().worker.fetch_update(folder, version);
        t.wait(|a| matches!(a.update.stage, Stage::Ready));
        t.app().dialog = None;
        t.app().settings.update_later = true;
        t.app().begin_updates();
        t.wait(|a| a.close_now);
        assert!(!t.app().settings.update_later);
    }

    #[test]
    fn the_questions_about_switches_can_be_read_and_left() {
        use infra::asks::{Form, Joint};
        let mut t = wired("snmp");
        let form = |t: &mut Test, version| {
            let mut form = Form::new(t.app());
            form.version = version;
            Dialog::Access(Box::new(form))
        };
        let all = [
            Dialog::Accesses,
            form(&mut t, 2),
            form(&mut t, 3),
            Dialog::Record(Joint::new(None)),
            Dialog::ExportInfra(Default::default()),
        ];
        for dialog in all {
            t.app().dialog = Some(dialog);
            t.frame();
            let with = t.frame();
            check_english(t.app(), &with);
            let event = |pressed| egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            t.frame_with(vec![event(true), event(false)]);
            assert!(t.app().dialog.is_none(), "Escape leaves it: {with:?}");
        }
        // Nobody answers in the network of the tests, and the answers say so.
        t.app().ask_switches(None);
        t.app().dialog = Some(Dialog::Answers);
        t.wait(|a| !a.is_asking());
        t.frame();
        let texts = t.frame();
        check_english(t.app(), &texts);
        assert!(texts.iter().any(|x| x.starts_with("No answer.")), "{texts:?}");
        assert_eq!(t.app().data.infra.saved.len(), 4, "what was read before stays");
    }

    #[test]
    fn monitoring_is_shown_and_its_settings_are_saved() {
        use monitor::View;
        let mut t = watched("monitor");
        let site = t.app().settings.site;
        t.app().go(Screen::Monitor);
        t.frame();
        let texts = t.frame();
        for text in ["Running", "11 of 12", "NAS-BACKUP", "Lost 12 min", "Slow"] {
            assert!(texts.iter().any(|x| x.contains(text)), "{text}: {texts:?}");
        }
        let nas = t.app().data.devices.iter().find(|d| d.name() == Some("NAS-BACKUP"));
        let nas = nas.map(|d| Goal::Device(d.id)).unwrap();
        t.app().attempt(Then::Watch(View::History(nas)));
        t.wait(|a| a.monitor_ui.history.is_some());
        t.frame();
        let texts = t.frame();
        for text in ["4 times", "41 min", "Lost now", "Show device"] {
            assert!(texts.iter().any(|x| x.contains(text)), "{text}: {texts:?}");
        }
        for days in [1, 30, 90] {
            t.app().monitor_ui.days = days;
            t.wait(|a| a.monitor_ui.history.as_ref().is_some_and(|h| h.days == days));
            t.frame();
        }

        t.app().attempt(Then::Watch(View::Setup));
        t.frame();
        assert!(t.app().unsaved().is_none(), "looking is no change");
        t.app().edit_setup().monitor.every = 45;
        t.app().attempt(Then::Go(Screen::Scan));
        assert!(matches!(t.app().dialog, Some(Dialog::Unsaved { .. })));
        t.app().dialog = None;
        t.app().save_edits();
        assert!(t.app().unsaved().is_none(), "it is on its way");
        t.wait(|a| a.watching.monitor.every == 45 && a.monitor_ui.draft.is_none());
        assert!(t.app().is_watched(), "it stays on");

        // What was open of one site is not shown with another.
        let other = t.app().sites.iter().map(|s| s.id).find(|id| *id != site).unwrap();
        t.app().open_site(other);
        assert!(t.app().watching.watches.is_empty() && t.app().monitor_ui.history.is_none());
        t.app().go(Screen::Monitor);
        t.frame();
        assert!(t.frame().iter().any(|x| x == "Not turned on for this site"));
    }

    #[test]
    fn incidents_are_handled_among_the_changes() {
        let mut t = watched("incidents");
        t.app().go(Screen::Changes);
        let open = t.app().open_incidents().count();
        assert!(open >= 3);
        t.frame();
        let texts = t.frame();
        let nas = |t: &str| t.contains("NAS-BACKUP");
        assert!(texts.iter().any(|x| nas(x)), "{texts:?}");
        assert!(texts.iter().any(|x| x.contains("Show history")));
        let first = t.app().open_incidents().next().unwrap().ids();
        t.app().worker.handle_outages(first, "The plug".into());
        t.wait(|a| a.open_incidents().count() == open - 1);
        assert!(t.app().watching.incidents.iter().any(|i| i.outages[0].note == "The plug"));
    }

    #[test]
    fn the_questions_of_monitoring_can_be_read_and_left() {
        use monitor::asks::{Bot, Choice, Plan};
        let mut t = watched("asks");
        let site = t.app().settings.site;
        let chosen = t.app().watching.devices();
        let bot = Bot::of(&t.app().settings);
        let all = [
            Dialog::TurnOn { site, allowed: false },
            Dialog::TurnOff { only: None, delete: false },
            Dialog::TurnOff { only: Some(site), delete: false },
            Dialog::Watched(Choice::of(&chosen)),
            Dialog::Watched(Choice::default()),
            Dialog::Schedule { index: None, form: Plan::default() },
            Dialog::Schedule { index: Some(1), form: Plan::default() },
            Dialog::Telegram(bot),
        ];
        // Names of the made-up office are Vietnamese; the texts around them are not.
        let own: Vec<String> = t.app().sites.iter().map(|s| s.name.clone()).collect();
        for dialog in all {
            t.app().dialog = Some(dialog);
            t.frame();
            let with = t.frame();
            let words = with.iter().filter(|x| !own.iter().any(|name| x.contains(name)));
            let wrong = |x: &&String| vietnamese(x) && !x.contains(['“', '…']);
            let wrong: Vec<_> = words.filter(wrong).collect();
            assert!(wrong.is_empty(), "{wrong:?}");
            let event = |pressed| egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            t.frame_with(vec![event(true), event(false)]);
            assert!(t.app().dialog.is_none(), "Escape leaves it: {with:?}");
        }
        assert!(t.app().unsaved().is_none() && t.app().is_watched(), "nothing was done");
    }

    #[test]
    fn wishes_from_outside_open_the_right_screen() {
        let mut t = watched("wishes");
        let site = t.app().settings.site;
        let other = t.app().sites.iter().map(|s| s.id).find(|id| *id != site).unwrap();
        t.app().open_site(other);
        t.app().wished("changes");
        assert_eq!((t.app().settings.site, t.app().screen), (site, Screen::Changes));
        t.app().wished("setup");
        assert_eq!(t.app().screen, Screen::Monitor);
        assert_eq!(t.app().monitor_ui.view, monitor::View::Setup);
        // What is not saved is not thrown away for a click in a notice.
        t.app().edit_setup().monitor.every = 45;
        t.app().wished("changes");
        assert!(matches!(t.app().dialog, Some(Dialog::Unsaved { .. })));
    }
}
