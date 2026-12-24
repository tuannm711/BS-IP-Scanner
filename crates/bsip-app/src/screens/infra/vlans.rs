//! The VLANs: where each of them is, what is wrong with them, and one of them in detail.

use super::{speed_text, View};
use crate::app::{App, Dialog, Screen, Then};
use crate::i18n::{count, grouped, tr};
use crate::icons::{self, Icon};
use crate::infra::Infra;
use crate::screens::about::{kind_icon, kind_name};
use crate::screens::{empty, line, title_line};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::{trf, words};
use bsip_core::export::Table;
use bsip_core::infra::map::{Link, Node};
use bsip_core::infra::review::{self, At, Check, Flaw, Issue, OneVlan, Verdict};
use bsip_core::site::Vlan;
use eframe::egui::{
    pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui,
};

/// `cổng 23 của SW-TANG-1`
fn port_of(infra: &Infra, at: At) -> String {
    trf!("cổng {} của {}", "port {} of {}", infra.port_short(at), infra.device_name(at.0))
}

fn names(infra: &Infra, all: &[i64]) -> String {
    words::list(&all.iter().map(|id| infra.device_name(*id)).collect::<Vec<_>>())
}

fn numbers_text(all: &[u16]) -> String {
    let texts: Vec<String> = all.iter().map(u16::to_string).collect();
    texts.join(tr(" hoặc ", " or "))
}

/// Title and explanation.
pub fn issue_texts(infra: &Infra, issue: &Issue) -> (String, String) {
    match issue {
        Issue::Cut { vlan, has, lacks } => {
            let (a, b) = (infra.device_name(has.0), infra.device_name(lacks.0));
            let n = vlan;
            let title =
                trf!("VLAN {} bị đứt giữa {} và {}", "VLAN {} is cut between {} and {}", n, a, b);
            let text = trf!(
                "VLAN {} có ở {} nhưng không có ở {}, nên máy ở hai phía không thấy nhau trong \
                 VLAN này.",
                "VLAN {} is allowed at {}, and not at {}. Devices on both sides cannot reach each \
                 other in this VLAN.",
                infra.vlan_text(*vlan),
                port_of(infra, *has),
                port_of(infra, *lacks)
            );
            (title, text)
        }
        Issue::Native { a, b } => {
            let (x, y) = (infra.device_name(a.0 .0), infra.device_name(b.0 .0));
            let title = trf!(
                "VLAN gốc khác nhau giữa {} và {}",
                "Different native VLANs between {} and {}",
                x,
                y
            );
            let text = trf!(
                "Gói không gắn thẻ là VLAN {} ở {} nhưng là VLAN {} ở {}, nên hai VLAN bị trộn \
                 vào nhau.",
                "Packets without a tag are in VLAN {} at {} and in VLAN {} at {}. This mixes \
                 both VLANs.",
                a.1,
                port_of(infra, a.0),
                b.1,
                port_of(infra, b.0)
            );
            (title, text)
        }
        Issue::WrongVlan { device, at, is, should } => {
            let name = infra.device_name(*device);
            let title = trf!("{} ở sai VLAN", "{} is in the wrong VLAN", name);
            let text = trf!(
                "Đang ở VLAN {} qua {}, trong khi phải ở VLAN {}.",
                "It is in VLAN {} at {} and belongs to VLAN {}.",
                infra.vlan_text(*is),
                port_of(infra, *at),
                numbers_text(should)
            );
            (title, text)
        }
        Issue::Undeclared { vlan, gears, ports } => {
            let title =
                trf!("VLAN {} chưa được khai báo", "VLAN {} is not declared", vlan);
            let text = trf!(
                "Có trên {}, {}. Khai báo nếu bạn dùng nó, hoặc xoá trên switch nếu không.",
                "It is on {}, at {}. Declare it when it is used, or remove it there.",
                names(infra, gears),
                port_count(*ports)
            );
            (title, text)
        }
        Issue::Kin { device, kind, is, others } => {
            let name = infra.device_name(*device);
            let title = trf!("{} nên sang VLAN {}", "{} should move to VLAN {}", name, others);
            let text = trf!(
                "{}: hầu hết ở VLAN {}, riêng thiết bị này ở VLAN {}.",
                "{}: nearly all are in VLAN {}, only this one is in VLAN {}.",
                kind_name(*kind),
                others,
                is
            );
            (title, text)
        }
        Issue::Managed { gears, vlan } => {
            let title = trf!(
                "Switch được quản lý ngay trong VLAN {}",
                "Switches are managed from VLAN {}",
                vlan
            );
            let text = trf!(
                "{} nằm cùng VLAN với máy tính, nên máy nào cũng mở được trang quản lý. Nên có \
                 một VLAN riêng để quản lý.",
                "{}: in the same VLAN as the computers, so each of them can open the page for \
                 managing it. A VLAN of its own is better.",
                names(infra, gears)
            );
            (title, text)
        }
        Issue::Nowhere { vlan } => {
            let text = infra.vlan_text(*vlan);
            let title =
                trf!("VLAN {} không có trên switch nào", "VLAN {} is on no switch", text);
            let text = tr(
                "Địa điểm có khai báo, nhưng không cổng nào mang VLAN này.",
                "The site declares it, but no port carries it.",
            );
            (title, text.into())
        }
    }
}

pub fn flaw_texts(infra: &Infra, at: At, flaw: &Flaw) -> (String, String) {
    match flaw {
        Flaw::Slow { fastest } => {
            let speed = infra.port(at).map_or(0, |p| p.speed);
            let title = trf!("Chỉ nối được {}", "Only {}", speed_text(speed));
            let text = trf!(
                "Chỉ nối được {}, dù cổng này hỗ trợ {}. Thường do dây hoặc đầu bấm.",
                "It runs at {}, while the port can do {}. Usually the cable or its plug.",
                speed_text(speed),
                speed_text(*fastest)
            );
            (title, text)
        }
        Flaw::Errors(count) => (
            tr("Nhiều gói hỏng", "Many damaged packets").into(),
            trf!(
                "{} gói hỏng trong 24 giờ. Thường do dây, đầu bấm hoặc nhiễu.",
                "{} damaged packets in 24 hours. Usually the cable, its plug or interference.",
                grouped(*count)
            ),
        ),
        Flaw::Vlan(issue) => issue_texts(infra, issue),
    }
}

/// How a VLAN is on one switch.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cell {
    None,
    /// So many ports with devices.
    Direct(usize),
    /// Ports that nothing uses now.
    Free(usize),
    /// Only on the lines between switches.
    Through,
    /// A line lacks it here.
    Missing,
    /// This device has an address in its range.
    Gateway,
}

fn cell(infra: &Infra, vlan: u16, gear: i64) -> Cell {
    let Some(reading) = infra.reading(gear) else { return Cell::None };
    let is_cut = |i: &Issue| {
        matches!(i, Issue::Cut { vlan: v, lacks, .. } if *v == vlan && lacks.0 == gear)
    };
    let straight = reading.ports.iter().filter(|p| {
        p.native == Some(vlan) && infra.map.link_at(gear, p.index).is_none()
    });
    let (up, down): (Vec<_>, Vec<_>) = straight.partition(|p| p.up);
    let site = infra.site.vlans.iter().find(|v| v.number == vlan);
    let range = site.and_then(|v| bsip_core::target::bounds(v.subnet.trim()).ok());
    let routes = !reading.is_switch() || infra.ip(gear) == infra.site.gateway_ip;
    let has_address = range.is_some_and(|(first, last)| {
        reading.addresses.iter().any(|(ip, _)| (first..=last).contains(&u32::from(*ip)))
    });
    match () {
        () if routes && has_address => Cell::Gateway,
        () if infra.issues.iter().any(is_cut) => Cell::Missing,
        () if !up.is_empty() => Cell::Direct(up.len()),
        () if !down.is_empty() => Cell::Free(down.len()),
        () if reading.ports.iter().any(|p| p.carries(vlan)) => Cell::Through,
        () => Cell::None,
    }
}

fn cell_text(cell: &Cell) -> (String, Color32) {
    let p = pal();
    match cell {
        Cell::None => ("–".into(), p.text3),
        Cell::Direct(n) => (port_count(*n), p.text),
        Cell::Free(n) => (trf!("{} cổng trống", "{} free", n), p.text2),
        Cell::Through => (tr("Đi qua", "Passes").into(), p.text2),
        Cell::Missing => (tr("Thiếu", "Missing").into(), Tone::Warning.colors().1),
        Cell::Gateway => ("Gateway".into(), p.accent_dark),
    }
}

/// The devices that get a column: those that tell their VLANs.
fn columns_of(infra: &Infra) -> Vec<i64> {
    let mut all: Vec<_> = infra.saved.iter().filter(|s| s.reading.knows_vlans()).collect();
    all.sort_by_key(|s| infra.ip(s.device));
    all.into_iter().map(|s| s.device).collect()
}

fn result_text(infra: &Infra, vlan: u16) -> (String, Tone) {
    let here = infra.issues.iter().filter(|i| i.concerns(vlan));
    let (hints, bad): (Vec<_>, Vec<_>) = here.partition(|i| i.is_hint());
    match (bad.len(), hints.len()) {
        (0, 0) => (tr("Ổn", "Good").into(), Tone::Good),
        (0, n) => (hint_count(n), Tone::Neutral),
        (n, _) => (trf!("{} cần xem", "{} to look at", n), Tone::Warning),
    }
}

fn hint_count(n: usize) -> String {
    count(n, "gợi ý", "hint", "hints")
}

fn port_count(n: usize) -> String {
    count(n, "cổng", "port", "ports")
}

fn count_text(issues: &[Issue]) -> String {
    let hints = issues.iter().filter(|i| i.is_hint()).count();
    match (issues.len() - hints, hints) {
        (0, 0) => tr("Không có gì cần xem", "Nothing to look at").into(),
        (n, 0) => trf!("{} cần xem", "{} to look at", n),
        (0, n) => hint_count(n),
        (n, m) => trf!("{} cần xem, {}", "{} to look at, {}", n, hint_count(m)),
    }
}

/// What the button of an issue does.
enum Step {
    Go(Then),
    Declare(u16),
}

fn step(issue: &Issue) -> (&'static str, Icon, Step) {
    let port = |at: At| {
        let then = Then::Infra(View::Switch(at.0, Some(at.1)));
        (tr("Xem cổng", "Show the port"), icons::SOCKET, Step::Go(then))
    };
    match issue {
        Issue::Cut { has, .. } | Issue::Native { a: (has, _), .. } => {
            let then = Then::Infra(View::Line(*has));
            (tr("Xem trên sơ đồ", "Show in the map"), icons::NETWORK, Step::Go(then))
        }
        Issue::WrongVlan { at, .. } => port(*at),
        Issue::Undeclared { vlan, .. } => {
            (tr("Khai báo", "Declare it"), icons::ADD, Step::Declare(*vlan))
        }
        Issue::Kin { device, .. } => {
            let then = Then::Show(*device);
            (tr("Xem thiết bị", "Show the device"), icons::DEVICES, Step::Go(then))
        }
        Issue::Managed { gears, .. } => {
            let then = Then::Show(gears.first().copied().unwrap_or_default());
            (tr("Xem thiết bị", "Show the device"), icons::DEVICES, Step::Go(then))
        }
        Issue::Nowhere { vlan } => {
            let then = Then::Infra(View::Vlan(*vlan));
            (tr("Xem VLAN", "Show the VLAN"), icons::VLAN, Step::Go(then))
        }
    }
}

impl App {
    /// Opens the site with a new VLAN. Nothing is saved until the user saves the site.
    fn declare(&mut self, number: Option<u16>) {
        self.attempt(Then::Go(Screen::Sites));
        if self.dialog.is_none() {
            let vlan = Vlan {
                name: number.map(|n| self.data.infra.vlan_name(n)).unwrap_or_default(),
                ..Vlan::default()
            };
            let number = number.map(|n| n.to_string()).unwrap_or_default();
            self.dialog = Some(Dialog::Vlan { index: None, number, vlan });
        }
    }

    pub(super) fn infra_vlans(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let end = self.infra_head(ui, &mut rest);
        let infra = self.data.infra.clone();
        let (mut export, mut declare) = (false, false);
        theme::at_right(ui, end, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let label = tr("Xuất Excel", "Export to Excel");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting, button).clicked();
            let label = tr("Khai báo VLAN", "Declare a VLAN");
            declare = ui.add(theme::button(Kind::Secondary, label).icon(icons::ADD)).clicked();
        });
        if export {
            self.export(review_table(&infra));
        }
        if declare {
            self.declare(None);
        }
        let numbers = infra.view(review::numbers);
        if numbers.is_empty() {
            let card = theme::card_at(ui.painter(), rest);
            let texts = (
                tr("Chưa có VLAN nào", "No VLANs yet"),
                tr(
                    "Khai báo VLAN của địa điểm, hoặc đọc một switch có VLAN.",
                    "Declare the VLANs of the site, or read a switch that has some.",
                ),
            );
            empty(ui, card, None, texts, None);
            return;
        }
        let rows_h = theme::HEAD_H + 44.0 * numbers.len() as f32 + theme::TABLE_FOOT + 1.0;
        let most = (rest.height() - 14.0) * 0.52;
        let above = line(&mut rest, (62.0 + rows_h).min(most), 14.0);
        if let Some(vlan) = vlan_grid(ui, above, &infra, &numbers) {
            self.show_infra(View::Vlan(vlan));
        }
        match issue_card(ui, rest, &infra) {
            Some(Step::Go(then)) => self.attempt(then),
            Some(Step::Declare(vlan)) => self.declare(Some(vlan)),
            None => {}
        }
    }

    pub(super) fn infra_vlan(&mut self, ui: &mut Ui, number: u16) {
        let p = pal();
        let infra = self.data.infra.clone();
        let one = infra.view(|v| review::one(v, &infra.issues, number));
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let declared = infra.site.vlans.iter().find(|v| v.number == number);
        let about = match declared {
            Some(v) => v.purpose.clone(),
            None => tr("Chưa được khai báo", "Not declared").into(),
        };
        let (mut back, mut declare, mut export) = (false, false, false);
        let title = format!("VLAN {}", infra.vlan_text(number));
        title_line(ui, head, &title, &about, |ui| {
            let label = tr("Xuất Excel", "Export to Excel");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting, button).clicked();
            if declared.is_none() {
                let label = tr("Khai báo VLAN", "Declare it");
                declare = ui.add(theme::button(Kind::Primary, label).icon(icons::ADD)).clicked();
            }
            back = ui.add(theme::button(Kind::Soft, tr("Về danh sách", "Back"))).clicked();
        });
        if back {
            self.show_infra(View::Vlans);
        }
        if declare {
            self.declare(Some(number));
        }
        if export {
            self.export(vlan_table(&infra, &one));
        }

        // The tiles.
        let bad = infra.issues.iter().filter(|i| !i.is_hint() && i.concerns(number)).count();
        let straight = columns_of(&infra).into_iter().map(|g| match cell(&infra, number, g) {
            Cell::Direct(n) => n,
            _ => 0,
        });
        let subnet = declared.map(|v| v.subnet.trim()).filter(|s| !s.is_empty()).unwrap_or("–");
        let tiles = [
            (tr("Dải địa chỉ", "Range"), subnet.to_string(), p.text),
            (tr("Thiết bị", "Devices"), one.devices.len().to_string(), p.text),
            (tr("Cổng cắm thẳng", "Ports"), straight.sum::<usize>().to_string(), p.text),
            (
                tr("Cần xem", "To look at"),
                bad.to_string(),
                if bad > 0 { Tone::Warning.colors().1 } else { p.text },
            ),
        ];
        let row = line(&mut rest, 70.0, 14.0);
        let width = (row.width() - 14.0 * 3.0) / 4.0;
        for (i, (name, value, color)) in tiles.into_iter().enumerate() {
            let min = row.min + vec2(i as f32 * (width + 14.0), 0.0);
            let tile = Rect::from_min_size(min, vec2(width, row.height()));
            theme::card_at(ui.painter(), tile);
            let at = tile.left_top() + vec2(17.0, 22.0);
            theme::text(ui.painter(), at, width - 30.0, name, theme::regular(12.5), p.text2);
            let font = theme::semi(if value.contains('/') { 16.0 } else { 19.0 });
            theme::text(ui.painter(), at + vec2(0.0, 24.0), width - 30.0, &value, font, color);
        }
        way_card(ui, line(&mut rest, 132.0, 14.0), &infra, number);

        let (left, right) = crate::screens::split(rest);
        let mut goal = vlan_devices(ui, left, &infra, &one);
        check_card(ui, right, &infra, &one, &mut goal);
        if let Some(device) = goal {
            self.attempt(Then::Show(device));
        }
    }
}

/// Title of a card and what it is about.
fn card_head(ui: &Ui, inner: &mut Rect, title: &str, about: &str) {
    let p = pal();
    let head = line(inner, 44.0, 0.0);
    let at = head.left_center() + vec2(17.0, 0.0);
    let room = head.width() - 34.0;
    let painted = theme::text(ui.painter(), at, room, title, theme::semi(14.5), p.text);
    let at = pos2(painted.right() + 10.0, at.y);
    let room = head.right() - 17.0 - at.x;
    if room > 60.0 {
        theme::text(ui.painter(), at, room, about, theme::regular(12.5), p.text2);
    }
}

fn vlan_grid(ui: &mut Ui, rect: Rect, infra: &Infra, numbers: &[u16]) -> Option<u16> {
    let p = pal();
    let mut inner = theme::card_at(ui.painter(), rect);
    let title = tr("VLAN trên từng thiết bị mạng", "The VLANs on every network device");
    let about = tr(
        "Số cổng cắm thẳng vào VLAN đó. “Đi qua” là chỉ có trên dây nối giữa các switch.",
        "Ports that belong to it. “Passes” means only on the lines between switches.",
    );
    card_head(ui, &mut inner, title, about);
    inner.max.y -= theme::TABLE_FOOT;
    let mut gears = columns_of(infra);
    // More do not fit; the file has all of them.
    let fits = ((rect.width() - 340.0) / 112.0).max(1.0) as usize;
    gears.truncate(fits);
    let titles: Vec<String> = gears.iter().map(|g| infra.device_name(*g)).collect();
    let mut columns = vec![
        Column { title: "VLAN", min: 110.0, share: 1.0 },
        Column { title: tr("Thiết bị", "Devices"), min: 62.0, share: 0.0 },
    ];
    columns.extend(titles.iter().map(|title| Column { title, min: 92.0, share: 0.5 }));
    columns.push(Column { title: tr("Kết quả", "Result"), min: 100.0, share: 0.0 });
    let paint = |row: &mut theme::RowUi, i: usize| {
        let vlan = numbers[i];
        let (at, width) = row.cell(0);
        let number = vlan.to_string();
        let painter = row.ui.painter();
        let done = theme::text(painter, at, width, &number, theme::semi(13.5), p.text);
        let name = infra.vlan_name(vlan);
        let at = pos2(done.right() + 8.0, at.y);
        let declared = infra.site.vlans.iter().any(|v| v.number == vlan);
        let name = match (name.as_str(), declared) {
            ("", false) => tr("Chưa khai báo", "Not declared"),
            (name, _) => name,
        };
        let room = width - done.width() - 8.0;
        theme::text(painter, at, room, name, theme::regular(13.0), p.text2);
        let count = infra.view(|v| {
            v.known.iter().filter(|k| v.vlan_of(k).is_some_and(|(n, _)| n == vlan)).count()
        });
        row.text(1, &count.to_string(), theme::regular(13.0), p.text);
        for (g, gear) in gears.iter().enumerate() {
            let (text, color) = cell_text(&cell(infra, vlan, *gear));
            row.text(2 + g, &text, theme::regular(13.0), color);
        }
        let (text, tone) = result_text(infra, vlan);
        row.badge(2 + gears.len(), &text, tone);
    };
    let table = ("vlans", &columns[..], numbers.len(), 44.0);
    let clicked =
        theme::table(ui, inner, table, |i| numbers[i], |_| false, paint, |_, _| {});
    clicked.map(|i| numbers[i])
}

fn issue_card(ui: &mut Ui, rect: Rect, infra: &Infra) -> Option<Step> {
    const ROW: f32 = 62.0;
    let p = pal();
    let mut inner = theme::card_at(ui.painter(), rect);
    let title = tr("Kết quả rà soát", "What the review found");
    let note = tr(
        "Phần mềm chỉ báo. Việc sửa trên switch do bạn làm.",
        "The app only reports. Changing the switches is up to you.",
    );
    card_head(ui, &mut inner, title, &format!("{}. {note}", count_text(&infra.issues)));
    if infra.issues.is_empty() {
        let known = infra.saved.iter().any(|s| s.reading.knows_vlans());
        let texts = match known {
            true => (
                tr("Các VLAN khớp với nhau", "The VLANs fit together"),
                tr("Lần đọc này không thấy gì cần xem.", "Nothing needs a look."),
            ),
            false => (
                tr("Chưa có gì để rà soát", "Nothing to review yet"),
                tr(
                    "Cần đọc được một switch cho biết VLAN của từng cổng.",
                    "A switch that tells the VLANs of its ports has to be read first.",
                ),
            ),
        };
        empty(ui, inner, None, texts, None);
        return None;
    }
    let mut issues: Vec<&Issue> = infra.issues.iter().collect();
    issues.sort_by_key(|i| i.is_hint());
    let mut picked = None;
    inner.max.y -= theme::TABLE_FOOT;
    theme::page(ui, inner, "issues", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for issue in issues {
            let size = vec2(ui.available_width(), ROW);
            let (row, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().hline(row.x_range(), row.top(), Stroke::new(1.0_f32, p.border_soft));
            let (title, text) = issue_texts(infra, issue);
            let (label, tone, icon) = match issue.is_hint() {
                true => (tr("Gợi ý", "Hint"), Tone::Neutral, icons::VLAN),
                false => (tr("Cần xem", "Look at it"), Tone::Warning, icons::WARNING),
            };
            let (bg, fg) = tone.colors();
            let middle = row.left_center() + vec2(33.0, 0.0);
            let tile = Rect::from_center_size(middle, vec2(32.0, 32.0));
            theme::icon_tile(ui.painter(), tile, icon, (bg, fg));
            let (name, icon, then) = step(issue);
            let button = theme::button(Kind::Soft, name).icon(icon);
            let width = button.natural_width(ui);
            let place = row.with_max_x(row.right() - 17.0);
            if theme::at_right(ui, place.shrink2(vec2(0.0, 15.0)), |ui| ui.add(button).clicked()) {
                picked = Some(then);
            }
            let badge_w = theme::width_of(ui, label, theme::semi(12.0)).ceil() + 32.0;
            let badge_x = place.right() - width - 14.0 - badge_w;
            let at = pos2(badge_x, row.center().y);
            theme::badge_at(ui.painter(), at, badge_w, label, tone);
            let at = row.left_center() + vec2(61.0, 0.0);
            let room = badge_x - at.x - 14.0;
            let up = at - vec2(0.0, 10.0);
            theme::text(ui.painter(), up, room, &title, theme::semi(13.5), p.text);
            let font = theme::regular(12.5);
            let down = at + vec2(0.0, 10.0);
            let painted = theme::text(ui.painter(), down, room, &text, font, p.text2);
            if painted.width() > room - 14.0 {
                let words = Rect::from_min_size(row.min, vec2(badge_x - row.left(), ROW));
                let id = ui.id().with(("issue", &title));
                ui.interact(words, id, Sense::hover()).on_hover_text(&text);
            }
        }
    });
    picked
}

/// A step on the way of a VLAN through the site.
struct Stop {
    name: String,
    below: String,
    is_bad: bool,
    /// The one before it is where it comes from.
    follows: bool,
}

/// Devices in the order of their addresses.
fn place_of(infra: &Infra, node: Node) -> Option<std::net::Ipv4Addr> {
    if let Node::Device(id) = node { infra.ip(id) } else { None }
}

/// The way from the gateway to every switch that has the VLAN or should have it.
fn way(infra: &Infra, vlan: u16) -> Vec<Stop> {
    let mut all: Vec<i64> = columns_of(infra);
    all.retain(|g| cell(infra, vlan, *g) != Cell::None);
    let above = |g: i64| {
        let link = infra.map.links.iter().find(|l| l.lower.node == Node::Device(g))?;
        if let Node::Device(id) = link.upper.node { Some(id) } else { None }
    };
    // Every one behind the one above it, and where it is cut comes last.
    let is_cut = |g: i64| cell(infra, vlan, g) == Cell::Missing;
    let path = |g: i64| {
        let way = infra.map.down_to(Node::Device(g));
        let mut path: Vec<_> = way.iter().map(|l| place_of(infra, l.upper.node)).collect();
        path.push(place_of(infra, Node::Device(g)));
        (is_cut(g), path)
    };
    all.sort_by_cached_key(|g| path(*g));
    let order = all.clone();
    let stop = |(i, g): (usize, i64)| {
        let before = i.checked_sub(1).map(|i| order[i]);
        let parent = above(g);
        let follows = before.is_some() && before == parent;
        let what = cell(infra, vlan, g);
        let is_here = |l: &&Link| l.lower.node == Node::Device(g);
        let link = infra.map.links.iter().find(is_here);
        let missing = infra.issues.iter().find_map(|i| match i {
            Issue::Cut { vlan: v, lacks, .. } if *v == vlan && lacks.0 == g => Some(*lacks),
            _ => None,
        });
        let below = match (missing, link.and_then(|l| l.lower.port)) {
            (Some(at), _) => trf!("Thiếu ở cổng {}", "Missing at port {}", infra.port_short(at)),
            (None, Some(_)) if !follows && before.is_some() => {
                let parent = parent.map(|p| infra.device_name(p)).unwrap_or_default();
                trf!("{}, nối từ {}", "{}, from {}", cell_text(&what).0, parent)
            }
            (None, Some(port)) if what != Cell::Gateway => {
                let port = infra.port_short((g, port));
                trf!("{}, vào cổng {}", "{}, enters at {}", cell_text(&what).0, port)
            }
            _ => cell_text(&what).0,
        };
        Stop { name: infra.device_name(g), below, is_bad: missing.is_some(), follows }
    };
    all.into_iter().enumerate().map(stop).collect()
}

fn way_card(ui: &mut Ui, rect: Rect, infra: &Infra, vlan: u16) {
    let p = pal();
    let mut inner = theme::card_at(ui.painter(), rect);
    let title = trf!("Đường đi của VLAN {}", "The way of VLAN {}", vlan);
    let about = tr("Từ gateway tới từng switch", "From the gateway to every switch");
    card_head(ui, &mut inner, &title, about);
    let stops = way(infra, vlan);
    if stops.is_empty() {
        let text = tr("Không switch nào mang VLAN này.", "No switch carries this VLAN.");
        let at = inner.left_top() + vec2(17.0, 30.0);
        theme::text(ui.painter(), at, inner.width() - 34.0, text, theme::regular(13.0), p.text2);
        return;
    }
    let inner = inner.shrink2(vec2(17.0, 0.0));
    let arrow = 34.0;
    let fits = ((inner.width() + arrow) / (150.0 + arrow)).max(1.0) as usize;
    let more = stops.len().saturating_sub(fits);
    let shown = stops.len().min(fits);
    let width = (inner.width() - arrow * (shown as f32 - 1.0)) / shown as f32;
    let width = width.min(230.0);
    for (i, stop) in stops.iter().take(shown).enumerate() {
        let min = pos2(inner.left() + i as f32 * (width + arrow), inner.top() + 8.0);
        let rect = Rect::from_min_size(min, vec2(width, 58.0));
        let warm = Tone::Warning.colors();
        let (bg, edge, fg) = match stop.is_bad {
            true => (warm.0, p.cell_unknown, warm.1),
            false => (p.subtle, p.border, p.text2),
        };
        let edge = Stroke::new(1.0_f32, edge);
        ui.painter().rect(rect, CornerRadius::same(10), bg, edge, StrokeKind::Inside);
        let at = rect.left_center() + vec2(13.0, 0.0);
        let room = width - 26.0;
        let up = at - vec2(0.0, 10.0);
        theme::text(ui.painter(), up, room, &stop.name, theme::semi(13.5), p.text);
        let last = i + 1 == shown && more > 0;
        let more = trf!("và {} thiết bị nữa", "and {} more", more);
        let below = if last { &more } else { &stop.below };
        let down = at + vec2(0.0, 10.0);
        theme::text(ui.painter(), down, room, below, theme::regular(12.5), fg);
        if stop.follows {
            let color = if stop.is_bad { p.cell_unknown } else { p.text3 };
            let (from, to) = (rect.left_center() - vec2(arrow - 6.0, 0.0), rect.left_center());
            let to = to - vec2(7.0, 0.0);
            let stroke = Stroke::new(1.6_f32, color);
            ui.painter().line_segment([from, to], stroke);
            for y in [-4.0, 4.0] {
                ui.painter().line_segment([to, to + vec2(-4.5, y)], stroke);
            }
        }
    }
}

/// The devices in the VLAN, and those that belong into it. Returns the one that is clicked.
fn vlan_devices(ui: &mut Ui, rect: Rect, infra: &Infra, one: &OneVlan) -> Option<i64> {
    let p = pal();
    let mut inner = theme::card_at(ui.painter(), rect);
    let title = tr("Thiết bị trong VLAN này", "Devices in this VLAN");
    card_head(ui, &mut inner, title, &one.devices.len().to_string());
    inner.max.y -= theme::TABLE_FOOT;
    let missing = missing(one);
    let mut rows: Vec<(i64, bool)> = one.devices.iter().map(|id| (*id, true)).collect();
    rows.sort_by_key(|(id, _)| infra.ip(*id));
    let extra = missing.iter().filter(|id| !one.devices.contains(id));
    // What is missing matters more than what is right.
    let mut all: Vec<(i64, bool)> = extra.map(|id| (*id, false)).collect();
    all.append(&mut rows);
    if all.is_empty() {
        let texts = (
            tr("Chưa thấy thiết bị nào", "No devices"),
            tr("Không máy nào ở VLAN này.", "Nothing is in this VLAN."),
        );
        empty(ui, inner, None, texts, None);
        return None;
    }
    let column = |title, min, share| Column { title, min, share };
    let columns = [
        column(tr("Thiết bị", "Device"), 140.0, 1.0),
        column(tr("Cắm vào", "Connected to"), 120.0, 0.8),
        column(tr("Tốc độ", "Speed"), 72.0, 0.0),
        column(tr("Trạng thái", "State"), 118.0, 0.0),
    ];
    let paint = |row: &mut theme::RowUi, i: usize| {
        let (id, is_here) = all[i];
        let known = infra.known(id);
        let (at, width) = row.cell(0);
        let painter = row.ui.painter();
        let icon = kind_icon(known.and_then(|k| k.kind));
        theme::icon(painter, icon, at + vec2(8.0, 0.0), 16.0, p.text2);
        let (at, room) = (at + vec2(26.0, 0.0), width - 26.0);
        let name = infra.device_name(id);
        let ip = known.map(|k| k.ip.to_string()).unwrap_or_default();
        theme::text(painter, at - vec2(0.0, 8.5), room, &name, theme::semi(13.0), p.text);
        theme::text(painter, at + vec2(0.0, 8.5), room, &ip, theme::mono(11.5), p.text2);
        let place = infra.map.places.get(&id);
        let port = place.and_then(|x| x.seen);
        let text = match (port, place) {
            (Some(at), _) => {
                let (gear, port) = (infra.device_name(at.0), infra.port_short(at));
                trf!("{}, cổng {}", "{}, port {}", gear, port)
            }
            (None, Some(place)) => infra.name(place.at),
            (None, None) => tr("Theo dải IP", "By its address").into(),
        };
        row.text(1, &text, theme::regular(13.0), if port.is_some() { p.text } else { p.text2 });
        let speed = port.and_then(|at| infra.port(at)).filter(|x| x.up && x.speed > 0);
        let speed = speed.map_or("–".into(), |x| speed_text(x.speed));
        row.text(2, &speed, theme::regular(13.0), p.text);
        // A scan may leave this range out, but the switch sees the device.
        let live = place.is_some_and(|x| x.live && x.seen.is_some());
        let (label, tone) = match (is_here, live || known.is_some_and(|k| k.online)) {
            (false, _) => {
                let now = place.and_then(|x| x.vlan).unwrap_or_default();
                (trf!("Ở VLAN {}", "In VLAN {}", now), Tone::Warning)
            }
            (true, true) => (tr("Đang bật", "Online").into(), Tone::Good),
            (true, false) => (tr("Đang tắt", "Offline").into(), Tone::Neutral),
        };
        row.badge(3, &label, tone);
    };
    let table = ("vlan-devices", &columns[..], all.len(), 44.0);
    let clicked = theme::table(ui, inner, table, |i| all[i].0, |_| false, paint, |_, _| {});
    clicked.map(|i| all[i].0)
}

fn missing(one: &OneVlan) -> &[i64] {
    let all = one.checks.iter().find_map(|(check, _)| match check {
        Check::Missing(all) => Some(&all[..]),
        _ => None,
    });
    all.unwrap_or_default()
}

/// The question, answered in words.
fn check_text(infra: &Infra, check: &Check, verdict: Verdict) -> String {
    let unclear = verdict == Verdict::Unclear;
    let pick = |good: &str, bad: &str, unknown: &str| {
        let text = match verdict {
            Verdict::Good => good,
            Verdict::Bad => bad,
            Verdict::Unclear => unknown,
        };
        text.to_string()
    };
    let count = |all: &[i64], good: &str, bad: String, unknown: &str| match () {
        () if unclear => unknown.to_string(),
        () if all.is_empty() => good.to_string(),
        () => format!("{bad}: {}", names(infra, all)),
    };
    let not_read = tr("Chưa biết: chưa đọc switch nào", "Unknown: no switch was read");
    match check {
        Check::Declared => pick(
            tr("Khai báo khớp với switch", "Declared, and the switches have it"),
            tr("Khai báo không khớp với switch", "Declared and real VLANs differ"),
            not_read,
        ),
        Check::Joined => pick(
            tr("Đường đi liền mạch", "All lines carry it"),
            tr("Đường đi bị đứt", "A line lacks it"),
            tr("Chưa biết đường đi", "The way is unknown"),
        ),
        Check::Addresses(all) => count(
            all,
            tr("Địa chỉ đúng dải", "All addresses are in its range"),
            trf!("{} máy có địa chỉ ngoài dải", "{} outside its range", all.len()),
            tr("Chưa biết: chưa khai báo dải", "Unknown: no range is declared"),
        ),
        Check::Gateway => pick(
            tr("Gateway trả lời", "The gateway answers"),
            tr("Gateway không trả lời", "The gateway is silent"),
            tr("Chưa biết gateway của VLAN này", "Its gateway is unknown"),
        ),
        Check::Missing(all) => count(
            all,
            tr("Không thiếu máy nào", "Nothing is missing"),
            trf!("{} máy phải ở đây nhưng nằm chỗ khác", "{} belong here", all.len()),
            not_read,
        ),
        Check::Guests(all) => count(
            all,
            tr("Không có máy của VLAN khác", "Nothing of another VLAN"),
            trf!("{} máy của VLAN khác", "{} of another VLAN", all.len()),
            not_read,
        ),
        Check::Strangers(all) => count(
            all,
            tr("Không có thiết bị lạ", "No unknown devices"),
            trf!("{} thiết bị chưa duyệt", "{} not approved", all.len()),
            not_read,
        ),
    }
}

fn check_card(ui: &mut Ui, rect: Rect, infra: &Infra, one: &OneVlan, goal: &mut Option<i64>) {
    let p = pal();
    let mut inner = theme::card_at(ui.painter(), rect);
    let title = trf!("Đã kiểm tra {} điều", "{} things were checked", one.checks.len());
    card_head(ui, &mut inner, &title, "");
    let inner = inner.shrink2(vec2(17.0, 0.0));
    theme::page(ui, inner.with_max_y(inner.bottom() - 10.0), "checks", |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        for (check, verdict) in &one.checks {
            let (icon, color) = match verdict {
                Verdict::Good => (icons::CHECK, Tone::Good.colors().1),
                Verdict::Bad => (icons::WARNING, Tone::Warning.colors().1),
                Verdict::Unclear => (icons::MINUS, p.text3),
            };
            let text = check_text(infra, check, *verdict);
            let row = ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                theme::icon(ui.painter(), icon, at.center(), 15.0, color);
                let color = if *verdict == Verdict::Unclear { p.text2 } else { p.text };
                ui.vertical(|ui| {
                    theme::label(ui, &text, theme::regular(13.0), color);
                });
            });
            let first = match check {
                Check::Addresses(a) | Check::Missing(a) => a.first(),
                Check::Guests(a) | Check::Strangers(a) => a.first(),
                _ => None,
            };
            if let Some(device) = first {
                let id = ui.id().with(("check", &text));
                let r = ui.interact(row.response.rect, id, Sense::click());
                let hand = eframe::egui::CursorIcon::PointingHand;
                if r.on_hover_cursor(hand).clicked() {
                    *goal = Some(*device);
                }
            }
        }
    });
}

/// Every VLAN with its place on all switches, and what the review says.
pub fn review_table(infra: &Infra) -> Table {
    let gears = columns_of(infra);
    let mut head = vec![
        "VLAN".to_string(),
        tr("Tên", "Name").into(),
        tr("Dải", "Range").into(),
        tr("Dùng cho", "Used for").into(),
    ];
    head.extend(gears.iter().map(|g| infra.device_name(*g)));
    head.push(tr("Kết quả rà soát", "What the review found").into());
    let line = |n: u16| {
        let declared = infra.site.vlans.iter().find(|v| v.number == n);
        let mut row = vec![
            n.to_string(),
            infra.vlan_name(n),
            declared.map(|v| v.subnet.clone()).unwrap_or_default(),
            declared.map(|v| v.purpose.clone()).unwrap_or_default(),
        ];
        row.extend(gears.iter().map(|g| cell_text(&cell(infra, n, *g)).0));
        let found = infra.issues.iter().filter(|i| i.concerns(n));
        let found: Vec<_> = found.map(|i| issue_texts(infra, i).0).collect();
        row.push(found.join("; "));
        row
    };
    let numbers = infra.view(review::numbers);
    Table { name: "VLAN".into(), head, rows: numbers.into_iter().map(line).collect() }
}

fn vlan_table(infra: &Infra, one: &OneVlan) -> Table {
    let head = [
        tr("Thiết bị", "Device"),
        tr("Địa chỉ IP", "IP address"),
        tr("Cắm vào", "Connected to"),
        tr("Cổng", "Port"),
        tr("Tốc độ", "Speed"),
        tr("Ghi chú", "Notes"),
    ];
    let line = |id: &i64| {
        let seen = infra.map.places.get(id).and_then(|p| p.seen);
        let speed = seen.and_then(|at| infra.port(at)).filter(|p| p.up);
        let is_missing = missing(one).contains(id);
        let note = if is_missing { tr("Đang ở VLAN khác", "Is in another VLAN") } else { "" };
        vec![
            infra.device_name(*id),
            infra.ip(*id).map(|ip| ip.to_string()).unwrap_or_default(),
            seen.map(|at| infra.device_name(at.0)).unwrap_or_default(),
            seen.map(|at| infra.port_name(at)).unwrap_or_default(),
            speed.map(|p| speed_text(p.speed)).unwrap_or_default(),
            note.to_string(),
        ]
    };
    let extra = missing(one).iter().filter(|id| !one.devices.contains(id));
    Table {
        name: format!("VLAN {}", one.number),
        head: head.map(String::from).to_vec(),
        rows: one.devices.iter().chain(extra).map(line).collect(),
    }
}
