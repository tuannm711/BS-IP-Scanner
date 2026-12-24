//! The state of the window and what is around the screens: sidebar, top bar, messages.

use crate::i18n::{self, now, tr};
use crate::model::{self, Row};
use crate::network::{presence, site_here, Connection, Network};
use crate::screens::{devices, dialogs, scan, sites, start};
use crate::settings::{Settings, Theme};
use crate::theme::{self, pal, Tile, Tone};
use crate::worker::{End, Live, Msg, SiteData, Worker};
use crate::{icons, titlebar, trf, NAME};
use bsip_core::scan::{Host, Phase, ScanOptions, StopFlag};
use bsip_core::site::{Presence, Site};
use bsip_core::store::{SiteNumbers, StoreError};
use eframe::egui::{
    self, pos2, vec2, Align2, CornerRadius, Frame, Margin, Rect, Sense, Stroke, Ui,
};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Scan,
    Devices,
    Changes,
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

/// A scan that waits until we know which network this is.
pub struct Wanted {
    pub site: i64,
    pub options: ScanOptions,
}

pub enum Dialog {
    WrongSite { wanted: Wanted, now: Connection, other: Option<i64> },
}

struct Toast {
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
    /// None while the networks are being read.
    pub connections: Option<Vec<Connection>>,
    pub screen: Screen,
    pub running: Option<Running>,
    pub wanted: Option<Wanted>,
    pub rows: Vec<Row>,
    rows_old: bool,
    pub dialog: Option<Dialog>,
    toast: Option<Toast>,
    pub scan_ui: scan::ScanUi,
    pub devices_ui: devices::DevicesUi,
    pub sites_ui: sites::SitesUi,
    pub start_ui: start::StartUi,
    looks: Option<(bool, bool)>,
    #[cfg(debug_assertions)]
    pub shots: Option<crate::shot::Plan>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        folder: PathBuf,
        network: Arc<dyn Network>,
    ) -> Result<Self, String> {
        theme::install_fonts(&cc.egui_ctx);
        titlebar::round_corners(cc);
        Self::open(&cc.egui_ctx, folder, network)
    }

    /// The part that needs no window.
    pub fn open(
        ctx: &egui::Context,
        folder: PathBuf,
        network: Arc<dyn Network>,
    ) -> Result<Self, String> {
        let path = folder.join("bs-ip-scanner.db");
        let wake = {
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        };
        let started = Worker::start(path.clone(), network, wake);
        let (worker, messages, opened) = started.map_err(|e| match e {
            StoreError::NewerFile => trf!(
                "Tệp dữ liệu do phiên bản mới hơn tạo ra. Hãy cập nhật phần mềm.\n\n{}",
                "The data was written by a newer version. Please update the app.\n\n{}",
                path.display()
            ),
            e => trf!(
                "Không mở được tệp dữ liệu.\n\n{}\n{}",
                "The data file cannot be opened.\n\n{}\n{}",
                path.display(),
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
            connections: None,
            screen: Screen::Scan,
            running: None,
            wanted: None,
            rows: vec![],
            rows_old: false,
            dialog: None,
            toast: None,
            scan_ui: Default::default(),
            devices_ui: Default::default(),
            sites_ui: Default::default(),
            start_ui: Default::default(),
            looks: None,
            #[cfg(debug_assertions)]
            shots: crate::shot::Plan::from_env(),
        };
        let last = app.sites.iter().find(|s| s.id == app.settings.site).or(app.sites.first());
        match last.map(|s| s.id) {
            Some(id) => app.open_site(id),
            None => app.screen = Screen::Start,
        }
        Ok(app)
    }

    pub fn site(&self) -> Option<&Site> {
        self.sites.iter().find(|s| s.id == self.settings.site)
    }

    /// Shows another site everywhere.
    pub fn open_site(&mut self, id: i64) {
        self.settings.site = id;
        self.data = SiteData::default();
        self.scan_ui = Default::default();
        self.devices_ui = Default::default();
        self.sites_ui = Default::default();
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

    /// Asks which network this is, and scans when it is the right one.
    pub fn request_scan(&mut self, options: ScanOptions) {
        if self.running.is_none() && self.wanted.is_none() {
            self.wanted = Some(Wanted { site: self.settings.site, options });
            self.worker.read_connections();
        }
    }

    pub fn start_scan(&mut self, wanted: Wanted) {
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
        self.rows_old = true;
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.messages.try_recv() {
            match msg {
                Msg::Sites(sites, numbers) => (self.sites, self.numbers) = (sites, numbers),
                Msg::SiteSaved(id) => self.site_saved(id),
                Msg::Data(data) if data.site == self.settings.site => {
                    self.data = *data;
                    self.rows_old = true;
                }
                Msg::Data(_) => {}
                Msg::Connections(answer) => self.got_connections(answer),
                Msg::Live(live) => self.got_live(live),
                Msg::Ended { site, end, summary, seconds } => {
                    // Without a summary nothing was saved, so what the scan found stays visible.
                    if summary.is_some() || end == End::NetworkLost {
                        self.running = None;
                    } else if let Some(running) = self.running.take() {
                        self.data.picture =
                            model::live_sightings(&self.data.devices, &running.hosts, now());
                    }
                    self.rows_old = true;
                    if let (End::Complete, Some(s)) = (end, summary) {
                        let place = self.sites.iter().find(|s| s.id == site);
                        let text = trf!(
                            "Quét xong {} sau {} giây: {} thiết bị đang bật, {} chưa từng thấy.",
                            "Scanned {} in {} s: {} devices online, {} never seen before.",
                            place.map_or("", |s| &s.name),
                            seconds.round(),
                            s.online,
                            s.new_devices
                        );
                        self.toast(text, Tone::Good);
                    } else if end == End::NetworkLost {
                        let text = tr(
                            "Mất kết nối mạng, đã dừng quét. Phần mềm giữ lại những gì đã thấy.",
                            "The network is gone, so the scan stopped. What it found is kept.",
                        );
                        self.toast(text, Tone::Warning);
                    }
                }
                Msg::Failed(e) => {
                    let text = trf!("Không lưu hoặc đọc được dữ liệu: {}", "Data error: {}", e);
                    self.toast(text, Tone::Bad);
                }
            }
        }
    }

    fn got_live(&mut self, live: Live) {
        let Some(running) = &mut self.running else { return };
        (running.phase, running.done, running.total) = (live.phase, live.done, live.total);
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
        if self.screen == Screen::Start {
            self.open_site(id);
            self.screen = Screen::Scan;
            if let Some(targets) = self.site().and_then(|s| s.targets().ok()) {
                let options = self.settings.scan_options(targets);
                self.request_scan(options);
            }
        } else {
            if id == self.settings.site {
                self.scan_ui.targets = self.site().map(sites::range_text).unwrap_or_default();
            }
            self.sites_ui.draft = None;
            self.toast(tr("Đã lưu địa điểm.", "The site is saved."), Tone::Good);
        }
    }

    fn refresh_rows(&mut self) {
        if !std::mem::take(&mut self.rows_old) {
            return;
        }
        let live = self.running.as_ref().filter(|r| r.site == self.settings.site);
        self.rows = match live {
            Some(r) => {
                let seen = model::live_sightings(&self.data.devices, &r.hosts, now());
                model::rows(&self.data.devices, &seen)
            }
            None => model::rows(&self.data.devices, &self.data.picture),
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
        self.screen = screen;
        if screen == Screen::Start {
            self.start_ui = Default::default();
            self.start_ui.fill(self.connections.as_deref().unwrap_or_default());
        }
    }

    /// Everything of one frame.
    pub fn frame(&mut self, ctx: &egui::Context) {
        self.poll();
        self.sync_settings(ctx);
        self.refresh_rows();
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
            Screen::Changes => self.changes_screen(ui),
            Screen::Sites => self.sites_screen(ui),
            Screen::Settings => self.settings_screen(ui),
            Screen::Start => self.start_screen(ui),
        });
        dialogs::show(self, ctx);
        self.show_toast(ctx);
        titlebar::controls(ctx, self.dialog.is_some());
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
            let open = self.data.open.len();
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
                (S::Changes, icons::BELL, Tile::Yellow, tr("Thay đổi", "Changes"), open),
            ];
            let manage = [
                (S::Sites, icons::PLACE, Tile::Pink, tr("Địa điểm", "Sites"), 0),
                (S::Settings, icons::SETTINGS, Tile::Grey, tr("Cài đặt", "Settings"), 0),
            ];
            let mut target = None;
            let mut item = |ui: &mut Ui, (screen, icon, tile, label, count)| {
                let on = self.screen == screen || screen == S::Sites && self.screen == S::Start;
                // Without a site there is nothing to work with.
                let usable = !self.sites.is_empty() || matches!(screen, S::Sites | S::Settings);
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
                let first = screen == S::Sites && self.sites.is_empty();
                self.go(if first { S::Start } else { screen });
            }

            let bottom = ui.max_rect().with_min_y(edge.bottom() - 124.0).with_max_y(edge.bottom());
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
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let version = env!("CARGO_PKG_VERSION");
                    let text = trf!("Phiên bản {}", "Version {}", version);
                    theme::label(ui, &text, theme::regular(12.0), p.text3);
                });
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
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.go(if self.sites.is_empty() { Screen::Start } else { Screen::Sites });
            }
        });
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
    use crate::demo::Demo;
    use bsip_core::device::{Details, Device, State};
    use bsip_core::site::Range;
    use bsip_core::store::Store;
    use bsip_core::target::parse_targets;

    const SCREENS: [Screen; 6] = [
        Screen::Scan,
        Screen::Devices,
        Screen::Changes,
        Screen::Sites,
        Screen::Settings,
        Screen::Start,
    ];

    struct Test {
        ctx: egui::Context,
        folder: PathBuf,
        app: Option<App>,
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
            let network = Arc::new(Demo { elsewhere, quick: true });
            let app = App::open(&ctx, folder.clone(), network).unwrap();
            Self { ctx, folder, app: Some(app) }
        }

        fn app(&mut self) -> &mut App {
            self.app.as_mut().unwrap()
        }

        /// Paints one frame in the smallest window and returns every text in it.
        fn frame(&mut self) -> Vec<String> {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 680.0));
            let raw = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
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
        assert_eq!(t.app().rows.iter().filter(|r| r.online).count(), 93);
        t.app().scan_ui.selected = Some([192, 168, 1, 77].into());
        t.app().devices_ui.selected = t.app().rows[0].device;
        let vietnamese = |c: char| c.is_alphabetic() && !c.is_ascii();
        for screen in SCREENS {
            t.app().go(screen);
            t.frame();
            let texts = t.frame();
            assert!(texts.len() > 15, "{screen:?} is empty");
            for text in texts.iter().filter(|x| *x != "Tiếng Việt") {
                assert!(!text.contains(vietnamese), "{screen:?} says {text}");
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
        for (targets, answer) in [("8.8.8.8", "internet"), ("abc", "abc"), ("", "Nothing")] {
            t.app().scan_ui.targets = targets.into();
            t.app().scan_clicked();
            assert!(t.app().toast.take().unwrap().text.contains(answer), "{targets}");
        }
        t.app().scan_ui.targets = "192.168.1.0/24".into();
        t.app().settings.ports = crate::settings::Ports::Custom;
        t.app().settings.custom_ports = "80, web".into();
        t.app().scan_clicked();
        assert!(t.app().toast.take().unwrap().text.contains("web"));
        assert!(t.app().wanted.is_none() && t.app().running.is_none());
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
}
