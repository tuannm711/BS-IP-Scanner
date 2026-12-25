//! How fast the internet and the way to another computer really are.

use super::{card_head, known_line, servers};
use crate::app::{App, Dialog};
use crate::i18n::{decimal, now, share, tr, when};
use crate::icons::{self, Icon};
use crate::infra::Infra;
use crate::reading::Refusal;
use crate::screens::infra::{find, speed_text};
use crate::screens::security::file::progress_bar;
use crate::screens::{banner_box, line};
use crate::theme::{self, pal, Column, Kind, Tile, Tone};
use crate::trf;
use crate::worker::SpeedNews;
use bsip_core::infra::map::Node;
use bsip_core::scan::StopFlag;
use bsip_core::speed::{self, Partner, Progress, Stage, Trouble};
use bsip_core::store::{Line, Measured};
use eframe::egui::{pos2, vec2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Ui};
use std::net::Ipv4Addr;
use std::time::Duration;

/// A line with less than this share of the plan is slow.
const SLOW: f32 = 0.8;
/// So many ms more while the line is full are fine.
const BUSY: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Internet,
    /// With a computer that waits.
    With,
    /// This computer waits.
    Wait,
}

/// A measurement that runs now.
pub struct Measuring {
    pub site: i64,
    pub how: How,
    pub stop: StopFlag,
    pub progress: Option<Progress>,
    /// The address and the code for the other computer.
    pub waits: Option<(Ipv4Addr, String)>,
    pub partner: Option<Partner>,
}

impl Measuring {
    /// `Đang tải xuống, 208 Mbps`
    pub fn text(&self) -> String {
        let Some(p) = self.progress else {
            return match self.how {
                How::Wait => tr("Đang chờ máy kia", "Waiting for the other computer").into(),
                _ => tr("Đang nối", "Connecting").into(),
            };
        };
        let speed = mbps(p.mbps);
        match (p.stage, self.how) {
            (Stage::Delay, _) => tr("Đang đo độ trễ", "Measuring the delay").into(),
            (Stage::Down, How::Internet) => trf!("Đang tải xuống, {}", "Downloading, {}", speed),
            (Stage::Up, How::Internet) => trf!("Đang tải lên, {}", "Uploading, {}", speed),
            (Stage::Down, _) => trf!("Đang nhận về, {}", "Receiving, {}", speed),
            (Stage::Up, _) => trf!("Đang gửi đi, {}", "Sending, {}", speed),
        }
    }

    pub fn share(&self) -> f32 {
        self.progress.map_or(0.0, |p| p.done)
    }
}

/// Why a measurement gave nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failed {
    pub how: How,
    pub why: Result<Trouble, Refusal>,
}

impl Failed {
    /// None when the user stopped it.
    pub fn texts(&self) -> Option<(String, String)> {
        let trouble = match self.why {
            Ok(trouble) => trouble,
            Err(refusal) => {
                let title = tr("Chưa đo được", "Nothing was measured").to_string();
                return Some((title, servers::refusal_text(refusal).into()));
            }
        };
        let (title, text) = match (trouble, self.how) {
            (Trouble::Stopped, _) => return None,
            (Trouble::NoAnswer, How::Internet) => (
                tr("Không nối được tới máy chủ đo", "The server does not answer"),
                tr(
                    "Xem máy này có vào được internet không, và tường lửa có chặn \
                     speed.cloudflare.com không.",
                    "Look whether this computer reaches the internet, and whether a firewall \
                     refuses speed.cloudflare.com.",
                )
                .to_string(),
            ),
            (Trouble::NoAnswer, _) => (
                tr("Không nối được tới máy kia", "The other computer does not answer"),
                tr(
                    "Kiểm tra địa chỉ, và máy kia còn đang chờ hay không.",
                    "Check the address, and whether the other computer still waits.",
                )
                .into(),
            ),
            (Trouble::WrongCode, _) => (
                tr("Mã không đúng", "The code is wrong"),
                tr(
                    "Đọc lại 6 số trên máy kia. Sai 3 lần thì máy kia ngừng chờ.",
                    "Read the 6 digits again. After 3 wrong tries the other computer stops \
                     waiting.",
                )
                .into(),
            ),
            (Trouble::Refused(number), _) => (
                tr("Máy chủ đo từ chối", "The server refuses"),
                trf!(
                    "Có thể vừa đo nhiều lần. Hãy thử lại sau vài phút. Mã lỗi {}.",
                    "It may have been asked too often. Try again in some minutes. Error {}.",
                    number
                ),
            ),
            (Trouble::Busy, _) => (
                tr("Chưa chờ được", "This computer cannot wait"),
                tr(
                    "Một phần mềm khác đang dùng cổng 47908 trên máy này.",
                    "Another program uses port 47908 on this computer.",
                )
                .into(),
            ),
            (Trouble::Late, _) => (
                tr("Không có máy nào tới đo", "Nobody came"),
                tr(
                    "Mã đã hết hạn sau 5 phút. Nếu máy kia báo không nối được, hãy xem tường lửa \
                     Windows trên máy này.",
                    "The code was valid for 5 minutes. When the other computer cannot connect, \
                     look at the firewall of Windows on this one.",
                )
                .into(),
            ),
        };
        Some((title.into(), text))
    }
}

/// `212 Mbps`, `1,2 Mbps`
pub fn mbps(value: f32) -> String {
    format!("{} Mbps", number(value))
}

fn number(value: f32) -> String {
    if value >= 20.0 { format!("{value:.0}") } else { decimal(value) }
}

pub fn plan_share(m: &Measured, line: &Line) -> Option<f32> {
    line.plan_down.filter(|p| *p > 0.0).map(|plan| m.speed.down / plan)
}

/// What the internet is worth compared with what is paid for, and what to do.
pub fn internet_verdict(m: &Measured, line: &Line) -> (Tone, String) {
    let slow = plan_share(m, line).map(|s| s < SLOW);
    let extra = m.speed.busy.zip(m.speed.delay).map(|(busy, delay)| busy - delay);
    let text = match (slow, m.wireless) {
        (Some(true), true) => tr(
            "Chậm hơn gói cước, nhưng đo qua Wi-Fi. Hãy cắm dây rồi đo lại để biết chắc.",
            "Slower than the plan, but over Wi-Fi. Plug in a cable and measure again to be sure.",
        ),
        (Some(true), false) => tr(
            "Chậm hơn gói cước. Hãy đo lại lúc ít người dùng, rồi gửi kết quả cho nhà mạng nếu vẫn \
             chậm.",
            "Slower than the plan. Measure again when few people use it, and send the result to \
             the provider if it stays slow.",
        ),
        _ if extra.is_some_and(|e| e >= BUSY) => tr(
            "Độ trễ tăng nhiều khi đường truyền bận, nên gọi điện và họp trực tuyến dễ bị giật. \
             Hãy bật QoS trên router.",
            "The delay grows a lot while the line is busy, which disturbs calls. Turn on QoS at \
             the router.",
        ),
        (Some(false), _) => {
            return (
                Tone::Good,
                tr("Đúng với gói cước.", "As fast as the plan promises.").into(),
            )
        }
        (None, _) => {
            let text = tr(
                "Chưa biết gói cước nên chưa so được. Ghi gói cước trong hồ sơ khách hàng, mục \
                 Internet, rồi mở hồ sơ một lần.",
                "The plan is not known, so there is nothing to compare with. Write it into the \
                 customer profile under Internet, and open the profile once.",
            );
            return (Tone::Neutral, text.into());
        }
    };
    (Tone::Warning, text.into())
}

/// The switches between two devices, and the slowest line with its speed.
#[derive(Debug, Default, PartialEq)]
pub struct Path {
    pub names: Vec<String>,
    pub slowest: Option<(String, u32)>,
}

/// The way between two devices, as far as the switches tell it.
pub fn path(infra: &Infra, a: Ipv4Addr, b: Ipv4Addr) -> Option<Path> {
    let id = |ip| infra.known.iter().find(|k| k.ip == ip).map(|k| k.id);
    let nodes = |device| -> Vec<Node> {
        find::way(infra, device).into_iter().map(|stop| stop.node).collect()
    };
    let (from, to) = (id(a)?, id(b)?);
    let (up, down) = (nodes(from), nodes(to));
    let shared = up.iter().zip(&down).take_while(|(a, b)| a == b).count();
    if from == to || shared == 0 {
        return None;
    }
    let mut all: Vec<Node> = up[shared - 1..].iter().rev().copied().collect();
    all.extend(&down[shared..]);
    let speed_between = |a: Node, b: Node| -> Option<u32> {
        let ends = |l: &&bsip_core::infra::map::Link| {
            let pair = (l.upper.node, l.lower.node);
            pair == (a, b) || pair == (b, a)
        };
        let port = |node: Node, port: Option<u32>| match node {
            Node::Device(gear) => infra.port((gear, port?)).filter(|p| p.up).map(|p| p.speed),
            _ => None,
        };
        let speeds: Vec<u32> = match infra.map.links.iter().find(ends) {
            Some(l) => [&l.upper, &l.lower].iter().filter_map(|e| port(e.node, e.port)).collect(),
            // A device that hangs directly on a switch.
            None => [(a, b), (b, a)]
                .iter()
                .filter_map(|(device, gear)| {
                    let Node::Device(device) = device else { return None };
                    let place = infra.map.places.get(device).filter(|p| p.at == *gear)?;
                    let (seen, number) = place.seen?;
                    port(Node::Device(seen), Some(number))
                })
                .collect(),
        };
        speeds.into_iter().filter(|s| *s > 0).min()
    };
    let is_end = |node: &Node| *node == Node::Device(from) || *node == Node::Device(to);
    let slow = all.windows(2).filter_map(|w| Some((speed_between(w[0], w[1])?, w[0], w[1])));
    let slowest = slow.min_by_key(|(speed, ..)| *speed).map(|(speed, a, b)| {
        let name = match (is_end(&a), is_end(&b)) {
            (true, _) => trf!("Dây của {}", "The cable of {}", infra.name(a)),
            (_, true) => trf!("Dây của {}", "The cable of {}", infra.name(b)),
            _ => trf!("Giữa {} và {}", "Between {} and {}", infra.name(a), infra.name(b)),
        };
        (name, speed)
    });
    let names = all.iter().filter(|n| !is_end(n)).map(|n| infra.name(*n)).collect();
    Some(Path { names, slowest })
}

/// What the way to another computer is worth.
pub fn pair_verdict(m: &Measured, path: Option<&Path>) -> (Tone, String) {
    let slower = m.speed.down.min(m.speed.up);
    let slowest = path.and_then(|p| p.slowest.as_ref());
    match speed::step(slower) {
        _ if slower >= 800.0 => {
            (Tone::Good, tr("Đủ nhanh cho đường 1 Gbps.", "Fast enough for 1 Gbps.").into())
        }
        Some(step) => {
            let step = speed_text(step as u32);
            let text = match slowest.filter(|(_, speed)| *speed < 1_000) {
                Some((name, _)) => trf!(
                    "Đúng bằng mức của đường {}. {}: thay dây hoặc cổng để lên 1 Gbps.",
                    "Exactly what a line with {} gives. {}: another cable or port gives 1 Gbps.",
                    step,
                    name
                ),
                None => trf!(
                    "Đúng bằng mức của đường {}. Có một dây, cổng hoặc switch cũ trên đường đi.",
                    "Exactly what a line with {} gives. There is an old cable, port or switch.",
                    step
                ),
            };
            (Tone::Warning, text)
        }
        None => (
            Tone::Warning,
            tr(
                "Chậm hơn mức của dây mạng. Nếu một trong hai máy dùng Wi-Fi thì đó là lý do.",
                "Slower than a cable. When one of both uses Wi-Fi, that is the reason.",
            )
            .into(),
        ),
    }
}

/// The badge of a measurement in the list.
fn badge(m: &Measured, line: &Line) -> (String, Tone) {
    if m.partner.is_some() {
        let slower = m.speed.down.min(m.speed.up);
        return match speed::step(slower) {
            _ if slower >= 800.0 => (tr("Đủ 1 Gbps", "Full 1 Gbps").into(), Tone::Good),
            Some(step) => {
                (trf!("Mức {}", "Like {}", speed_text(step as u32)), Tone::Warning)
            }
            None => (tr("Bị nghẽn", "Slow").into(), Tone::Warning),
        };
    }
    match plan_share(m, line) {
        None => (tr("Chưa có gói để so", "No plan").into(), Tone::Neutral),
        Some(part) => {
            let tone = if part >= SLOW { Tone::Good } else { Tone::Warning };
            let part = format!("{:.0}%", part * 100.0);
            (trf!("{} gói cước", "{} of the plan", part), tone)
        }
    }
}

/// Three large numbers beside each other.
fn numbers(ui: &mut Ui, all: [(&str, Option<f32>, &str, Color32); 3]) {
    let p = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
    let width = rect.width() / 3.0;
    for (i, (name, value, unit, color)) in all.into_iter().enumerate() {
        let left = rect.left() + i as f32 * width;
        let at = pos2(left, rect.top() + 9.0);
        theme::text(ui.painter(), at, width - 8.0, name, theme::regular(12.5), p.text2);
        let at = pos2(left, rect.top() + 38.0);
        let text = value.map_or("–".into(), number);
        let done = theme::text(ui.painter(), at, width - 8.0, &text, theme::bold(25.0), color);
        let at = pos2(done.right() + 5.0, at.y + 4.0);
        let room = left + width - 8.0 - at.x;
        theme::text(ui.painter(), at, room, unit, theme::regular(12.5), p.text2);
    }
}

fn verdict_box(ui: &mut Ui, tone: Tone, text: &str) {
    let (bg, fg) = tone.colors();
    let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (at, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            theme::icon(ui.painter(), icons::IDEA, at.center(), 16.0, fg);
            ui.vertical(|ui| theme::label(ui, text, theme::regular(13.0), fg));
        });
    });
}

impl App {
    /// Measures the internet, after the user has agreed once.
    pub fn ask_internet(&mut self) {
        match self.data.rating.agreed {
            true => self.measure_internet(),
            false => self.dialog = Some(Dialog::Internet { remember: true, then: None }),
        }
    }

    pub fn measure_internet(&mut self) {
        self.begin_speed(How::Internet, |app, site| app.worker.measure_internet(site));
    }

    pub fn measure_with(&mut self, ip: Ipv4Addr, code: String) {
        self.begin_speed(How::With, |app, site| app.worker.measure_with(site, ip, code));
    }

    pub fn wait_for_partner(&mut self) {
        self.begin_speed(How::Wait, |app, site| app.worker.wait_for_partner(site));
        self.dialog = Some(Dialog::Waiting);
    }

    fn begin_speed(
        &mut self,
        how: How,
        begin: impl FnOnce(&App, bsip_core::site::Site) -> StopFlag,
    ) {
        if self.measuring.is_some() {
            return;
        }
        let Some(site) = self.site().cloned() else { return };
        self.tools_ui.trouble = None;
        let id = site.id;
        let stop = begin(self, site);
        let (progress, waits, partner) = Default::default();
        self.measuring = Some(Measuring { site: id, how, stop, progress, waits, partner });
    }

    pub fn stop_speed(&mut self) {
        if let Some(m) = self.measuring.take() {
            m.stop.stop();
        }
    }

    pub fn speed_news(&mut self, site: i64, news: SpeedNews) {
        // One that was stopped still tells its end.
        let Some(m) = self.measuring.as_mut().filter(|m| m.site == site) else { return };
        let how = m.how;
        let why = match news {
            SpeedNews::Told(progress) => {
                m.progress = Some(progress);
                return;
            }
            SpeedNews::Waits(own, code) => {
                m.waits = Some((own, code));
                return;
            }
            SpeedNews::Came(partner) => {
                m.partner = Some(partner);
                return;
            }
            SpeedNews::Ended(Ok(speed)) => {
                self.end_speed();
                let (down, up) = (mbps(speed.down), mbps(speed.up));
                let text = match how {
                    How::Internet => trf!(
                        "Đã đo internet: tải xuống {}, tải lên {}.",
                        "Internet: {} down, {} up.",
                        down,
                        up
                    ),
                    _ => trf!(
                        "Đã đo với máy khác: nhận về {}, gửi đi {}.",
                        "Measured: {} received, {} sent.",
                        down,
                        up
                    ),
                };
                return self.toast(text, Tone::Good);
            }
            SpeedNews::Ended(Err(trouble)) => Ok(trouble),
            SpeedNews::Refused(refusal) => Err(refusal),
        };
        self.end_speed();
        if site == self.settings.site {
            self.tools_ui.trouble = Some(Failed { how, why });
        }
    }

    fn end_speed(&mut self) {
        self.measuring = None;
        if matches!(self.dialog, Some(Dialog::Waiting)) {
            self.dialog = None;
        }
    }

    pub(super) fn speed_page(&mut self, ui: &mut Ui, mut rest: Rect) {
        if self.measuring.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let texts = self.tools_ui.trouble.and_then(|t| Some((t, t.texts()?)));
        if let Some((failed, (title, text))) = texts.filter(|_| self.measuring.is_none()) {
            let button = theme::button(Kind::Secondary, tr("Thử lại", "Try again"));
            let look = (icons::UNPLUG, Tone::Bad.colors());
            if banner_box(ui, &mut rest, look, (&title, &text), Some(button)) {
                self.tools_ui.trouble = None;
                match failed.how {
                    How::Internet => self.ask_internet(),
                    How::With => self.dialog = Some(Dialog::Partner(Default::default())),
                    How::Wait => self.wait_for_partner(),
                }
            }
        }
        let rating = self.data.rating.clone();
        let infra = self.data.infra.clone();
        theme::page(ui, rest, "speed", |ui| {
            let size = vec2(ui.available_width(), 318.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let half = (rect.width() - 16.0) / 2.0;
            let left = Rect::from_min_size(rect.min, vec2(half, rect.height()));
            self.internet_card(ui, left, rating.internet(), &rating.line);
            let right = rect.with_min_x(rect.right() - half);
            self.pair_card(ui, right, rating.pair(), &infra);
            ui.add_space(16.0);
            let rows = rating.speeds.len().clamp(2, 12) as f32;
            let height = 46.0 + theme::HEAD_H + rows * theme::ROW_H + theme::TABLE_FOOT + 3.0;
            let height = height.max(rest.bottom() - ui.cursor().top());
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            self.speed_table(ui, rect, &rating.speeds, &rating.line);
        });
    }

    /// The head of a card with its button. Returns the room below, and whether it was clicked.
    fn speed_head(
        &self,
        ui: &mut Ui,
        rect: Rect,
        (icon, tile): (Icon, Tile),
        (title, about): (&str, &str),
        button: Option<theme::Button>,
    ) -> (Rect, bool) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let mut inner = card.shrink2(vec2(20.0, 16.0));
        let head = line(&mut inner, 38.0, 12.0);
        let square = Rect::from_min_size(head.min + vec2(0.0, 1.0), vec2(36.0, 36.0));
        theme::icon_tile(ui.painter(), square, icon, tile.colors());
        let mut end = head.right();
        let mut clicked = false;
        if let Some(button) = button {
            theme::at_right(ui, head, |ui| {
                clicked = ui.add(button).clicked();
                end = ui.min_rect().left();
            });
        }
        let at = square.right_center() + vec2(12.0, -9.0);
        let room = end - at.x - 10.0;
        theme::text(ui.painter(), at, room, title, theme::semi(14.5), p.text);
        let at = at + vec2(0.0, 18.0);
        theme::text(ui.painter(), at, room, about, theme::regular(12.5), p.text2);
        (inner, clicked)
    }

    /// How far a measurement is, with a button that stops it.
    fn speed_runs(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(m) = &self.measuring else { return };
        let (text, part) = (m.text(), m.share());
        let mut stop = false;
        theme::at(ui, rect, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            theme::label(ui, &text, theme::semi(14.0), pal().text);
            progress_bar(ui, part);
            let about = tr(
                "Đường truyền đang đầy, nên mạng chậm hơn trong lúc này.",
                "The line is full now, so everything else is slower.",
            );
            theme::note(ui, about);
            let button = theme::button(Kind::Secondary, tr("Dừng", "Stop")).icon(icons::STOP);
            stop = ui.add(button).clicked();
        });
        if stop {
            self.stop_speed();
        }
    }

    fn internet_card(&mut self, ui: &mut Ui, rect: Rect, last: Option<&Measured>, line: &Line) {
        let p = pal();
        let runs = self.measuring.as_ref().is_some_and(|m| m.how == How::Internet);
        let free = self.measuring.is_none();
        let about = match last {
            Some(m) => {
                let way = match m.wireless {
                    true => tr("qua Wi-Fi", "over Wi-Fi"),
                    false => tr("qua dây", "over a cable"),
                };
                trf!("Đo {}, {}", "Measured {}, {}", servers::asked(m.time), way)
            }
            None => tr("Chưa đo lần nào ở địa điểm này", "Never measured at this site").into(),
        };
        let label = if last.is_some() { tr("Đo lại", "Again") } else { tr("Đo", "Measure") };
        let kind = if last.is_some() { Kind::Secondary } else { Kind::Primary };
        let button = theme::button(kind, label).icon(icons::SPEED);
        let look = (icons::GLOBE, Tile::Cyan);
        let title = tr("Internet", "Internet");
        let (body, clicked) =
            self.speed_head(ui, rect, look, (title, &about), free.then_some(button));
        if clicked {
            self.ask_internet();
        }
        if runs {
            return self.speed_runs(ui, body);
        }
        theme::at(ui, body, |ui| {
            let Some(m) = last else {
                let text = tr(
                    "Đo tốc độ tải xuống, tải lên và độ trễ, rồi so với gói cước. Phần mềm tải số \
                     ngẫu nhiên từ một máy chủ của Cloudflare và hỏi bạn trước lần đo đầu.",
                    "Measures download, upload and delay, and compares them with the plan. The \
                     app loads random numbers from a server of Cloudflare, and asks you before \
                     the first time.",
                );
                return theme::note(ui, text);
            };
            ui.spacing_mut().item_spacing.y = 0.0;
            let color = |value: f32, plan: Option<f32>| match plan {
                Some(plan) if value < plan * SLOW => Tone::Warning.colors().1,
                Some(_) => Tone::Good.colors().1,
                None => p.text,
            };
            let (down, up) = (m.speed.down, m.speed.up);
            numbers(
                ui,
                [
                    (tr("Tải xuống", "Down"), Some(down), "Mbps", color(down, line.plan_down)),
                    (tr("Tải lên", "Up"), Some(up), "Mbps", color(up, line.plan_up)),
                    (tr("Độ trễ", "Delay"), m.speed.delay, "ms", p.text),
                ],
            );
            ui.add_space(6.0);
            let plan = match (line.plan_down, line.plan_up) {
                (Some(down), Some(up)) if up != down => trf!(
                    "{} xuống, {} lên, theo hồ sơ",
                    "{} down, {} up, from the profile",
                    mbps(down),
                    mbps(up)
                ),
                (Some(down), _) => {
                    trf!("{}, theo hồ sơ", "{}, from the profile", mbps(down))
                }
                _ => tr("Chưa biết", "Not known").into(),
            };
            known_line(ui, tr("Gói cước", "Plan"), &plan);
            if let Some(part) = plan_share(m, line) {
                let part = format!("{:.0}%", part * 100.0);
                let text =
                    trf!("{} gói cước khi tải xuống", "{} of the plan when downloading", part);
                known_line(ui, tr("Đạt", "Reaches"), &text);
            }
            if let Some((busy, delay)) = m.speed.busy.zip(m.speed.delay) {
                let ms = decimal(busy).trim_end_matches(",0").to_string();
                let text = match busy - delay < BUSY {
                    true => trf!("Độ trễ lên {} ms, vẫn tốt", "The delay is {} ms, fine", ms),
                    false => trf!("Độ trễ lên {} ms, quá cao", "The delay is {} ms, too much", ms),
                };
                known_line(ui, tr("Khi đường truyền bận", "While it is busy"), &text);
            } else if let Some(loss) = m.speed.loss {
                known_line(ui, tr("Mất gói", "Loss"), &share(f64::from(loss)));
            }
            ui.add_space(8.0);
            let (tone, text) = internet_verdict(m, line);
            verdict_box(ui, tone, &text);
        });
    }

    fn pair_card(&mut self, ui: &mut Ui, rect: Rect, last: Option<&Measured>, infra: &Infra) {
        let p = pal();
        let runs = self.measuring.as_ref().is_some_and(|m| m.how != How::Internet);
        let title = tr("Giữa hai máy trong mạng", "Between two computers here");
        let partner = last.and_then(|m| m.partner.as_ref());
        let name = |partner: &Partner| match partner.name.trim() {
            "" => servers::name_of(infra, partner.ip),
            name => name.to_string(),
        };
        let about = match last.zip(partner) {
            Some((m, partner)) => {
                let time = servers::asked(m.time);
                trf!("Đo {} với {}", "Measured {} with {}", time, name(partner))
            }
            None => tr("Chưa đo lần nào ở địa điểm này", "Never measured at this site").into(),
        };
        let look = (icons::SWAP, Tile::Lime);
        let (body, _) = self.speed_head(ui, rect, look, (title, &about), None);
        if runs {
            return self.speed_runs(ui, body);
        }
        let own = self.own_ip();
        theme::at(ui, body, |ui| {
            let Some((m, partner)) = last.zip(partner) else {
                let text = tr(
                    "Mở BS IP Scanner trên hai máy, một máy chờ và một máy đo. Cho biết dây và \
                     switch giữa hai nơi có đạt 1 Gbps hay không, ví dụ giữa hai tầng.",
                    "Open BS IP Scanner on two computers. One waits and the other measures. It \
                     tells whether the cables and switches between them reach 1 Gbps, such as \
                     between two floors.",
                );
                return theme::note(ui, text);
            };
            ui.spacing_mut().item_spacing.y = 0.0;
            let color = |value: f32| match value >= 800.0 {
                true => Tone::Good.colors().1,
                false => Tone::Warning.colors().1,
            };
            let (down, up) = (m.speed.down, m.speed.up);
            numbers(
                ui,
                [
                    (tr("Nhận về", "Received"), Some(down), "Mbps", color(down)),
                    (tr("Gửi đi", "Sent"), Some(up), "Mbps", color(up)),
                    (tr("Độ trễ", "Delay"), m.speed.delay, "ms", p.text),
                ],
            );
            ui.add_space(6.0);
            let who = format!("{}, {}", name(partner), partner.ip);
            known_line(ui, tr("Máy kia", "The other one"), &who);
            let way = own.and_then(|own| path(infra, own, partner.ip));
            let names = way.as_ref().map(|w| w.names.join(", ")).filter(|n| !n.is_empty());
            let unknown = || tr("Chưa biết", "Not known").to_string();
            known_line(ui, tr("Đường đi", "The way"), &names.unwrap_or_else(unknown));
            let slowest = way.as_ref().and_then(|w| w.slowest.as_ref());
            let slowest = slowest.map(|(name, speed)| format!("{name}, {}", speed_text(*speed)));
            let label = tr("Chỗ chậm nhất", "Slowest part");
            known_line(ui, label, &slowest.unwrap_or_else(unknown));
            ui.add_space(8.0);
            let (tone, text) = pair_verdict(m, way.as_ref());
            verdict_box(ui, tone, &text);
        });
    }

    /// The address of this computer at the open site.
    fn own_ip(&self) -> Option<Ipv4Addr> {
        let site = self.site()?;
        let here = |c: &&crate::network::Connection| {
            site.presence(c.gateway_mac) == bsip_core::site::Presence::Here
        };
        self.connections.as_ref()?.iter().find(here).map(|c| c.adapter.ip)
    }

    fn speed_table(&mut self, ui: &mut Ui, rect: Rect, all: &[Measured], line: &Line) {
        let p = pal();
        let inner = theme::card_at(ui.painter(), rect);
        let title = tr("Các lần đo trước", "Earlier measurements");
        let (head, body) = card_head(ui, inner, title, tr("Giữ 1 năm", "Kept for a year"));
        let (mut wait, mut with) = (false, false);
        let free = self.measuring.is_none();
        theme::at_right(ui, head, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let label = tr("Đo với máy khác", "Measure with another");
            let button = theme::button(Kind::Soft, label).icon(icons::SWAP);
            with = ui.add_enabled(free, button).clicked();
            let label = tr("Chờ máy khác đo", "Wait for another");
            let button = theme::button(Kind::Soft, label).icon(icons::CLOCK);
            wait = ui.add_enabled(free, button).clicked();
        });
        if wait {
            self.wait_for_partner();
        }
        if with {
            self.dialog = Some(Dialog::Partner(Default::default()));
        }
        if all.is_empty() {
            let at = body.left_top() + vec2(18.0, 28.0);
            let text = tr("Chưa có lần đo nào.", "Nothing was measured yet.");
            let room = body.width() - 36.0;
            theme::text(ui.painter(), at, room, text, theme::regular(13.0), p.text2);
            return;
        }
        let col = |title, min, share| Column { title, min, share };
        let columns = [
            col(tr("Loại", "Kind"), 150.0, 1.2),
            col(tr("Thời điểm", "Time"), 120.0, 0.6),
            col(tr("Xuống / nhận", "Down"), 92.0, 0.3),
            col(tr("Lên / gửi", "Up"), 86.0, 0.3),
            col(tr("Độ trễ", "Delay"), 62.0, 0.2),
            col(tr("Kết quả", "Result"), 134.0, 0.3),
        ];
        let now = now();
        let _ = theme::table(
            ui,
            body.with_max_y(body.bottom() - theme::TABLE_FOOT),
            ("speeds", &columns, all.len(), theme::ROW_H),
            |i| all[i].id,
            |_| false,
            |row, i| {
                let m = &all[i];
                let kind = match &m.partner {
                    None if m.wireless => tr("Internet, qua Wi-Fi", "Internet, Wi-Fi").into(),
                    None => tr("Internet", "Internet").to_string(),
                    Some(partner) if partner.name.is_empty() => {
                        trf!("Với {}", "With {}", partner.ip)
                    }
                    Some(partner) => trf!("Với {}", "With {}", partner.name),
                };
                row.text(0, &kind, theme::semi(13.0), p.text);
                row.text(1, &when(m.time, now), theme::regular(13.0), p.text2);
                row.text(2, &mbps(m.speed.down), theme::mono(12.5), p.text);
                row.text(3, &mbps(m.speed.up), theme::mono(12.5), p.text);
                let delay = m.speed.delay.map_or("–".into(), |d| format!("{} ms", decimal(d)));
                row.text(4, &delay, theme::mono(12.5), p.text);
                let (label, tone) = badge(m, line);
                row.badge(5, &label, tone);
            },
            |_, _| {},
        );
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use bsip_core::speed::Speed;

    fn measured(down: f32, partner: bool, wireless: bool) -> Measured {
        let speed = Speed { down, up: down, delay: Some(20.0), busy: Some(50.0), loss: None };
        let partner =
            partner.then(|| Partner { ip: [192, 168, 1, 142].into(), name: "PC-KHO-02".into() });
        Measured { id: 1, time: 0, partner, speed, wireless, by_service: false }
    }

    #[test]
    fn the_internet_is_compared_with_the_plan() {
        let line = Line { plan_down: Some(300.0), ..Line::default() };
        assert_eq!(internet_verdict(&measured(212.0, false, false), &line).0, Tone::Warning);
        let (_, text) = internet_verdict(&measured(212.0, false, true), &line);
        assert!(text.contains("Wi-Fi"), "{text}");
        assert_eq!(internet_verdict(&measured(290.0, false, false), &line).0, Tone::Good);
        let none = Line::default();
        assert_eq!(internet_verdict(&measured(290.0, false, false), &none).0, Tone::Neutral);
        assert_eq!(badge(&measured(212.0, false, false), &line).0, "71% gói cước");
        assert_eq!(badge(&measured(94.0, true, false), &line).0, "Mức 100 Mbps");
        assert_eq!(badge(&measured(941.0, true, false), &line).0, "Đủ 1 Gbps");
    }

    #[test]
    fn the_slowest_line_on_the_way_is_named() {
        let infra = crate::screens::infra::drawing::tests::sample("path");
        let way = path(&infra, [192, 168, 1, 21].into(), [192, 168, 1, 142].into()).unwrap();
        assert!(way.names.contains(&"SW-KHO".to_string()), "{way:?}");
        let (name, speed) = way.slowest.clone().unwrap();
        assert!(speed <= 1_000 && !name.is_empty());
        let (tone, _) = pair_verdict(&measured(94.0, true, false), Some(&way));
        assert_eq!(tone, Tone::Warning);
        assert!(path(&infra, [192, 168, 1, 21].into(), [192, 168, 1, 21].into()).is_none());
    }
}
