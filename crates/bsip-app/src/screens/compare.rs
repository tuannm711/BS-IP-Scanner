//! The second part of the Changes screen: what is different between two scans.

use super::about::{kind_text, port_text, vendor_text};
use super::{empty, foot, line, menu};
use crate::app::App;
use crate::i18n::{date_time, tr};
use crate::model::Row;
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::{icons, trf};
use bsip_core::diff::{Change, What};
use bsip_core::export::Table;
use bsip_core::store::{ScanLine, Status};
use eframe::egui::{pos2, vec2, CornerRadius, Rect, Ui};
use std::net::Ipv4Addr;

const ROW_H: f32 = 44.0;

/// The earlier and the later scan.
pub type Pair = (i64, i64);

#[derive(Default)]
pub struct CompareUi {
    pub on: bool,
    /// What the user chose. Without it, the last two complete scans are compared.
    chosen: Option<Pair>,
    asked: Option<Pair>,
    pub done: Option<(Pair, Vec<Change>)>,
}

/// The scans to compare. `scans` has the newest first.
fn pair(scans: &[ScanLine], chosen: Option<Pair>) -> Option<Pair> {
    let is_there = |id: i64| scans.iter().any(|s| s.id == id);
    if let Some((before, after)) = chosen.filter(|(b, a)| is_there(*b) && is_there(*a)) {
        return Some((before, after));
    }
    let mut whole = scans.iter().filter(|s| s.status == Status::Complete);
    let after = whole.next()?.id;
    Some((whole.next()?.id, after))
}

/// Takes one more choice into account. The earlier scan stays the earlier one.
fn choose(scans: &[ScanLine], now: Option<Pair>, id: i64, is_before: bool) -> Option<Pair> {
    let place = |id: i64| scans.iter().position(|s| s.id == id);
    let at = place(id)?;
    let other = now.and_then(|(before, after)| place(if is_before { after } else { before }));
    if is_before {
        let after = other.filter(|o| *o < at).or(at.checked_sub(1))?;
        Some((id, scans[after].id))
    } else {
        let before = other.filter(|o| *o > at).unwrap_or(at + 1);
        Some((scans.get(before)?.id, id))
    }
}

fn scan_text(scan: &ScanLine) -> String {
    let time = date_time(scan.started);
    match scan.status {
        Status::Complete => trf!("{}, {} thiết bị đang bật", "{}, {} online", time, scan.online),
        _ => trf!("{}, {} thiết bị, dừng giữa chừng", "{}, {}, stopped", time, scan.online),
    }
}

/// One change in words.
struct Line {
    label: &'static str,
    tone: Tone,
    name: Option<String>,
    ip: Ipv4Addr,
    before: String,
    after: String,
}

fn label(what: &What) -> (&'static str, Tone) {
    match what {
        What::New => (tr("Thiết bị mới", "New device"), Tone::Warning),
        What::Missing => (tr("Không còn thấy", "Not seen"), Tone::Bad),
        What::Ip { .. } => (tr("Đổi IP", "New IP"), Tone::Neutral),
        What::Name { .. } => (tr("Đổi tên", "New name"), Tone::Neutral),
        What::Opened(_) => (tr("Cổng mới mở", "Port opened"), Tone::Neutral),
        What::Closed(_) => (tr("Cổng đã đóng", "Port closed"), Tone::Neutral),
    }
}

impl App {
    fn change_row(&self, change: &Change) -> Option<&Row> {
        change.device.and_then(|d| self.rows.iter().find(|r| r.device == Some(d)))
    }

    fn change_line(&self, change: &Change) -> Line {
        let row = self.change_row(change);
        let ips = |all: &[Ipv4Addr]| {
            all.iter().map(Ipv4Addr::to_string).collect::<Vec<_>>().join(", ")
        };
        let closed = || tr("Đóng", "Closed").to_string();
        let online = || tr("Đang bật", "Online").to_string();
        let (before, after) = match &change.what {
            What::New => {
                let what = row.map(|row| {
                    let vendor = vendor_text(row, self.site());
                    match row.identity.kind {
                        Some(_) => format!("{}, {vendor}", kind_text(&row.identity)),
                        None => vendor,
                    }
                });
                (tr("Chưa thấy", "Not seen").into(), what.unwrap_or_else(online))
            }
            What::Missing => (online(), tr("Không trả lời", "No answer").into()),
            What::Ip { before, after } => (ips(before), ips(after)),
            What::Name { before, after } => (before.clone(), after.clone()),
            What::Opened(port) => (closed(), port_text(*port)),
            What::Closed(port) => (port_text(*port), closed()),
        };
        let (label, tone) = label(&change.what);
        let name = row.and_then(|r| r.name.clone()).or(change.name.clone());
        Line { label, tone, name, ip: change.ip, before, after }
    }

    fn change_table(&self, changes: &[Change]) -> Table {
        let head = [
            tr("Thay đổi", "Change"),
            tr("Thiết bị", "Device"),
            tr("Địa chỉ IP", "IP address"),
            tr("Trước", "Before"),
            tr("Sau", "After"),
        ];
        let line = |change: &Change| {
            let l = self.change_line(change);
            let name = l.name.unwrap_or_default();
            vec![l.label.into(), name, l.ip.to_string(), l.before, l.after]
        };
        Table {
            name: tr("So sánh hai lần quét", "Comparison").into(),
            head: head.map(String::from).to_vec(),
            rows: changes.iter().map(line).collect(),
        }
    }

    pub fn compare(&mut self, ui: &mut Ui, mut rest: Rect) {
        let p = pal();
        if self.data.scans.len() < 2 {
            if self.data.site == self.settings.site {
                let rect = line(&mut rest, 172.0, 0.0);
                theme::card_at(ui.painter(), rect);
                let icon = (icons::SCAN, (p.accent_soft, p.accent));
                let title = tr("Cần hai lần quét để so sánh", "Two scans are needed");
                let text = tr(
                    "Sau lần quét thứ hai, thiết bị mới, thiết bị không còn thấy và cổng thay \
                     đổi hiện ở đây.",
                    "After the second scan, new and missing devices and changed ports appear \
                     here.",
                );
                empty(ui, rect, Some(icon), (title, text), None);
            }
            return;
        }
        let pair = pair(&self.data.scans, self.compare_ui.chosen);
        if self.compare_ui.asked != pair {
            self.compare_ui.asked = pair;
            if let Some((before, after)) = pair {
                self.worker.compare(before, after);
            }
        }
        // While the answer is on its way, the old one stays only when it is about these scans.
        let done = self.compare_ui.done.take().filter(|(of, _)| Some(*of) == pair);
        let changes = done.as_ref().map_or(&[][..], |(_, changes)| changes);
        let top = line(&mut rest, 152.0, 16.0);
        if self.compare_head(ui, top, pair, changes, done.is_some()) {
            let table = self.change_table(changes);
            self.export(table);
        }
        self.change_list(ui, rest, pair, changes, done.is_some());
        self.compare_ui.done = done;
    }

    /// The choice of the scans and the numbers. True when the user wants a file.
    fn compare_head(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        pair: Option<Pair>,
        changes: &[Change],
        is_ready: bool,
    ) -> bool {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink2(vec2(18.0, 0.0)).with_min_y(rect.top() + 15.0);
        let labels = line(&mut inner, 18.0, 6.0);
        let fields = line(&mut inner, theme::CONTROL_H, 16.0);
        let button = theme::button(Kind::Secondary, tr("Xuất Excel", "Export"));
        let button = button.icon(icons::DOWNLOAD);
        let arrow = 40.0;
        let width = (fields.width() - button.natural_width(ui) - 12.0 - arrow) / 2.0;
        let scans = &self.data.scans;
        let mut picked = None;
        let sides = [
            (tr("Lần trước", "Earlier scan"), "before", pair.map(|p| p.0), &scans[1..]),
            (tr("Lần sau", "Later scan"), "after", pair.map(|p| p.1), &scans[..scans.len() - 1]),
        ];
        for (i, (title, id, now, scans)) in sides.into_iter().enumerate() {
            let x = fields.left() + i as f32 * (width + arrow);
            let at = pos2(x, labels.center().y);
            theme::text(ui.painter(), at, width, title, theme::semi(12.0), p.text2);
            let mut items: Vec<_> = scans.iter().map(|s| (s.id, scan_text(s))).collect();
            if now.is_none() {
                items.insert(0, (0, tr("Chọn một lần quét", "Choose a scan").into()));
            }
            let place = Rect::from_min_size(pos2(x, fields.top()), vec2(width, fields.height()));
            let choice =
                theme::at(ui, place, |ui| theme::select(ui, id, width, now.unwrap_or(0), &items));
            picked = picked.or(choice.map(|scan| (scan, i == 0)));
        }
        let at = pos2(fields.left() + width + arrow / 2.0, fields.center().y);
        theme::icon(ui.painter(), icons::ARROW, at, 16.0, p.text2);
        if let Some((scan, is_before)) = picked {
            if let Some(chosen) = choose(&self.data.scans, pair, scan, is_before) {
                self.compare_ui.chosen = Some(chosen);
            }
        }
        let free = is_ready && !changes.is_empty() && !self.exporting;
        let export =
            theme::at_right(ui, fields, |ui| ui.add_enabled(free, button).clicked());

        let count = |is: fn(&What) -> bool| changes.iter().filter(|c| is(&c.what)).count();
        let numbers = [
            (count(|w| *w == What::New), tr("thiết bị mới", "new"), Tone::Warning.colors().1),
            (
                count(|w| *w == What::Missing),
                tr("không còn thấy", "not seen"),
                Tone::Bad.colors().1,
            ),
            (count(|w| matches!(w, What::Ip { .. })), tr("đổi IP", "new IP"), p.text),
            (count(|w| matches!(w, What::Name { .. })), tr("đổi tên", "new name"), p.text),
            (count(|w| matches!(w, What::Opened(_))), tr("cổng mới mở", "ports opened"), p.text),
            (count(|w| matches!(w, What::Closed(_))), tr("cổng đã đóng", "ports closed"), p.text),
        ];
        let tile_w = (inner.width() - 5.0 * 12.0) / 6.0;
        for (i, (n, name, color)) in numbers.into_iter().enumerate() {
            let min = inner.min + vec2(i as f32 * (tile_w + 12.0), 0.0);
            let tile = Rect::from_min_size(min, vec2(tile_w, 48.0));
            ui.painter().rect_filled(tile, CornerRadius::same(10), p.subtle);
            let color = if n == 0 { p.text3 } else { color };
            let number = if is_ready { n.to_string() } else { "–".into() };
            let at = tile.left_center() + vec2(if tile_w < 150.0 { 10.0 } else { 14.0 }, 0.0);
            let painted = theme::text(ui.painter(), at, 90.0, &number, theme::bold(22.0), color);
            let at = pos2(painted.right() + 8.0, at.y);
            let room = tile.right() - at.x - 4.0;
            theme::text(ui.painter(), at, room, name, theme::regular(13.0), p.text2);
        }
        export
    }

    fn change_list(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        pair: Option<Pair>,
        changes: &[Change],
        is_ready: bool,
    ) {
        let p = pal();
        let inner = theme::card_at(ui.painter(), rect);
        let is_whole = |id: Option<i64>| {
            let scan = self.data.scans.iter().find(|s| Some(s.id) == id);
            scan.is_none_or(|s| s.status == Status::Complete)
        };
        let note = match (is_whole(pair.map(|p| p.0)), is_whole(pair.map(|p| p.1))) {
            (true, true) => tr(
                "Chỉ so sánh những địa chỉ và cổng mà cả hai lần quét đều kiểm tra.",
                "Only addresses and ports that both scans checked are compared.",
            ),
            (false, true) => tr(
                "Lần trước dừng giữa chừng, nên không biết được thiết bị nào là mới.",
                "The earlier scan was stopped, so nobody knows which devices are new.",
            ),
            (true, false) => tr(
                "Lần sau dừng giữa chừng, nên không biết được thiết bị nào không còn.",
                "The later scan was stopped, so nobody knows which devices are gone.",
            ),
            (false, false) => tr(
                "Cả hai lần quét dừng giữa chừng, nên không biết thiết bị nào mới hay không còn.",
                "Both scans were stopped, so nobody knows which devices are new or gone.",
            ),
        };
        let body = foot(ui, inner, note, Tone::Neutral);
        if changes.is_empty() {
            let texts = match (pair, is_ready) {
                (None, _) => (
                    tr("Chưa có hai lần quét đầy đủ", "There are no two complete scans"),
                    tr(
                        "Hãy chọn hai lần quét ở trên, hoặc quét lại cho tới khi xong.",
                        "Choose two scans above, or scan again until the end.",
                    ),
                ),
                (_, true) => (
                    tr("Không có gì thay đổi", "Nothing changed"),
                    tr(
                        "Hai lần quét này thấy cùng thiết bị, địa chỉ, tên và cổng.",
                        "Both scans saw the same devices, addresses, names and ports.",
                    ),
                ),
                _ => return,
            };
            empty(ui, body, None, texts, None);
            return;
        }
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Thay đổi", "Change"), 136.0, 0.04),
            column(tr("Thiết bị", "Device"), 110.0, 0.3),
            column(tr("Địa chỉ IP", "Address"), 112.0, 0.05),
            column(tr("Trước", "Before"), 90.0, 0.4),
            column("", 14.0, 0.0),
            column(tr("Sau", "After"), 120.0, 0.6),
        ];
        let tested = self.settings.port_list();
        let mut action = None;
        let show_menu = |ui: &mut Ui, i: usize| {
            let row = self.change_row(&changes[i]);
            let Some(row) = row else { return ui.close_menu() };
            if let Some(what) = menu::show(ui, row, &tested) {
                action = Some((what, row.clone()));
            }
        };
        let paint = |ui: &mut theme::RowUi, i: usize| {
            let l = self.change_line(&changes[i]);
            ui.badge(0, l.label, l.tone);
            let no_name = tr("Chưa có tên", "No name");
            let (name, color) = l.name.as_deref().map_or((no_name, p.text2), |n| (n, p.text));
            ui.text(1, name, theme::semi(13.0), color);
            ui.text(2, &l.ip.to_string(), theme::mono(12.5), p.text);
            ui.text(3, &l.before, theme::regular(13.0), p.text2);
            let at = ui.cell(4).0 + vec2(7.0, 0.0);
            theme::icon(ui.ui.painter(), icons::ARROW, at, 14.0, p.text2);
            ui.text(5, &l.after, theme::semi(13.0), p.text);
        };
        let list = ("changes", &columns[..], changes.len(), ROW_H);
        theme::table(ui, body, list, |i| i, |_| false, paint, show_menu);
        if let Some((what, row)) = action {
            self.device_action(ui, what, &row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_two_complete_scans_are_compared() {
        let scan = |id, status| ScanLine { id, started: id, status, online: 1 };
        let scans = [
            scan(5, Status::Stopped),
            scan(4, Status::Complete),
            scan(3, Status::Interrupted),
            scan(2, Status::Complete),
            scan(1, Status::Complete),
        ];
        assert_eq!(pair(&scans, None), Some((2, 4)));
        assert_eq!(pair(&scans, Some((3, 5))), Some((3, 5)));
        assert_eq!(pair(&scans, Some((3, 99))), Some((2, 4)), "one of them was deleted");
        assert_eq!(pair(&scans[..3], None), None);

        assert_eq!(choose(&scans, Some((2, 4)), 1, true), Some((1, 4)));
        assert_eq!(choose(&scans, Some((2, 4)), 4, true), Some((4, 5)));
        assert_eq!(choose(&scans, Some((2, 4)), 5, false), Some((2, 5)));
        assert_eq!(choose(&scans, Some((2, 4)), 2, false), Some((1, 2)));
        assert_eq!(choose(&scans, None, 3, true), Some((3, 4)));
        assert_eq!(choose(&scans, Some((2, 4)), 0, true), None);
    }
}
