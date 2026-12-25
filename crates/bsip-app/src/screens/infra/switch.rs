//! One switch: its front with all ports, and what is at each of them.

use super::{speed_text, vlan_list, vlans, View};
use crate::app::{App, Then};
use crate::i18n::{clock, grouped, tr, when};
use crate::icons;
use crate::infra::{Infra, Occupant};
use crate::screens::about::kind_icon;
use crate::screens::{line, no_match, title_line};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::trf;
use bsip_core::export::Table;
use bsip_core::infra::review::Look;
use bsip_core::infra::Port;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

/// Which ports the table shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Used,
    Flawed,
    Free,
    Off,
}

impl Filter {
    fn allows(self, look: Look, port: &Port) -> bool {
        match self {
            Filter::All => true,
            Filter::Used => port.up,
            Filter::Flawed => look == Look::Flawed,
            Filter::Free => look == Look::Free,
            Filter::Off => look == Look::Off,
        }
    }
}

/// Background, edge and text of a port.
fn colors(look: Look) -> (Color32, Color32, Color32) {
    let p = pal();
    let (warm, good) = (Tone::Warning.colors(), Tone::Good.colors());
    match look {
        Look::Network => (p.accent_soft, p.accent, p.accent_dark),
        Look::Used => (good.0, p.cell_approved, good.1),
        Look::Flawed => (warm.0, p.cell_unknown, warm.1),
        Look::Free => (p.surface, p.border_strong, p.text2),
        Look::Off => (p.border, p.border, p.text3),
    }
}

fn look_name(look: Look) -> &'static str {
    match look {
        Look::Network => tr("Nối thiết bị mạng", "Network device"),
        Look::Used => tr("Đang dùng", "In use"),
        Look::Flawed => tr("Cần xem", "Needs a look"),
        Look::Free => tr("Trống", "Free"),
        Look::Off => tr("Đã tắt", "Turned off"),
    }
}

/// `1, gắn thẻ 40`
pub fn port_vlans(port: &Port) -> String {
    let tagged = vlan_list(&port.tagged);
    match (port.native, tagged.as_str()) {
        (None, "") => "–".into(),
        (Some(n), "") => n.to_string(),
        (None, tagged) => trf!("gắn thẻ {}", "tagged {}", tagged),
        (Some(n), tagged) => trf!("{}, gắn thẻ {}", "{}, tagged {}", n, tagged),
    }
}

fn power_text(port: &Port) -> String {
    match (port.feeds, port.power) {
        (Some(true), Some(mw)) if mw > 0 => {
            format!("{} W", crate::i18n::decimal(mw as f32 / 1_000.0))
        }
        (Some(true), _) => tr("Đang cấp", "On").into(),
        _ => "–".into(),
    }
}

/// How the sockets stand: so many columns in each band, and the size of one.
fn grid(ports: usize, width: f32) -> (usize, Vec2) {
    // Few ports stand in one line, as they do on a router.
    let columns = if ports <= 10 { ports } else { ports.div_ceil(2) };
    let gaps = |n: usize| 5.0 * n as f32 + 10.0 * (n.saturating_sub(1) / 6) as f32;
    let fits = |n: usize| (width - gaps(n)) / n.max(1) as f32;
    let mut in_band = columns.max(1);
    while fits(in_band) < 26.0 && in_band > 6 {
        in_band = in_band.div_ceil(2).next_multiple_of(6);
    }
    let w = fits(in_band).min(42.0);
    (in_band, vec2(w, (w * 0.78).clamp(24.0, 32.0)))
}

impl App {
    pub(super) fn infra_switch(&mut self, ui: &mut Ui, id: i64, chosen: Option<u32>) {
        let infra = self.data.infra.clone();
        let Some(saved) = infra.saved(id) else { return };
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let model = super::gears::model_text(&infra, id);
        let ip = infra.ip(id).map(|ip| ip.to_string()).unwrap_or_default();
        let read = trf!("đọc lúc {}", "read at {}", clock_or_day(saved.time));
        let parts = [model, ip, read].into_iter().filter(|t| !t.is_empty());
        let about = parts.collect::<Vec<_>>().join(", ");
        let (mut back, mut show, mut export) = (false, false, false);
        title_line(ui, head, &infra.device_name(id), &about, |ui| {
            let label = tr("Xuất Excel", "Export to Excel");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting, button).clicked();
            let label = tr("Xem thiết bị", "Show the device");
            show = ui.add(theme::button(Kind::Secondary, label).icon(icons::DEVICES)).clicked();
            back = ui.add(theme::button(Kind::Soft, tr("Về danh sách", "Back"))).clicked();
        });
        if back {
            self.show_infra(View::Gears);
        }
        if show {
            self.attempt(Then::Show(id));
        }
        if export {
            self.export(port_table(&infra, id));
        }
        let mut picked = self.front(ui, &mut rest, &infra, id, chosen);

        let ports = &saved.reading.ports;
        let tabs = line(&mut rest, theme::CONTROL_H, 14.0);
        let names = [
            (Filter::All, tr("Tất cả", "All")),
            (Filter::Used, look_name(Look::Used)),
            (Filter::Flawed, look_name(Look::Flawed)),
            (Filter::Free, look_name(Look::Free)),
            (Filter::Off, look_name(Look::Off)),
        ];
        theme::at(ui, tabs, |ui| {
            ui.horizontal(|ui| {
                for (filter, name) in names {
                    let is_in = |p: &&Port| filter.allows(infra.look((id, p.index)), p);
                    let count = ports.iter().filter(is_in).count();
                    let on = self.infra_ui.ports == filter;
                    if theme::chip(ui, name, Some(count), on).clicked() {
                        self.infra_ui.ports = filter;
                    }
                }
            });
        });
        theme::at_right(ui, tabs, |ui| {
            let hint = tr("Tìm cổng, tên, IP, MAC", "Port, name, IP, MAC");
            ui.add(theme::input(&mut self.infra_ui.search, hint, 210.0));
        });
        let search = self.infra_ui.search.trim().to_lowercase();
        let rows: Vec<(&Port, Option<Occupant>)> = ports
            .iter()
            .filter(|p| self.infra_ui.ports.allows(infra.look((id, p.index)), p))
            .map(|p| (p, infra.occupant((id, p.index))))
            .filter(|(p, who)| search.is_empty() || matches(&infra, id, p, who, &search))
            .collect();
        let mut card = theme::card_at(ui.painter(), rest);
        if rows.is_empty() {
            if no_match(ui, card, &self.infra_ui.search) {
                (self.infra_ui.search, self.infra_ui.ports) = Default::default();
            }
            return;
        }
        card.max.y -= theme::TABLE_FOOT;
        picked = picked.or(self.port_list(ui, card, &infra, (id, chosen), &rows));
        if let Some(port) = picked {
            self.infra_ui.view = View::Switch(id, Some(port));
        }
    }

    fn port_list(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        infra: &Infra,
        (id, chosen): (i64, Option<u32>),
        rows: &[(&Port, Option<Occupant>)],
    ) -> Option<u32> {
        let p = pal();
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Cổng", "Port"), 74.0, 0.1),
            column(tr("Tên trên switch", "Name at the switch"), 104.0, 0.5),
            column(tr("Đang cắm", "Connected"), 150.0, 1.2),
            column(tr("Tốc độ", "Speed"), 78.0, 0.1),
            column("VLAN", 108.0, 0.4),
            column("PoE", 52.0, 0.0),
            column(tr("Gói hỏng 24 giờ", "Damaged, 24 h"), 112.0, 0.0),
        ];
        let regular = || theme::regular(13.0);
        let paint = |row: &mut theme::RowUi, i: usize| {
            let (port, who) = &rows[i];
            let at_port = (id, port.index);
            let look = infra.look(at_port);
            let (at, width) = row.cell(0);
            let painter = row.ui.painter();
            painter.circle_filled(at + vec2(4.0, 0.0), 4.0, colors(look).1);
            let name = infra.port_name(at_port);
            theme::text(painter, at + vec2(15.0, 0.0), width - 15.0, &name, theme::semi(13.0),
                p.text);
            match port.text.as_str() {
                "" => row.text(1, tr("Chưa đặt", "None"), regular(), p.text3),
                text => row.text(1, text, regular(), p.text),
            }
            let (at, width) = row.cell(2);
            let painter = row.ui.painter();
            match who {
                Some(who) => {
                    let icon = kind_icon(who.kind);
                    theme::icon(painter, icon, at + vec2(8.0, 0.0), 16.0, p.text2);
                    let at = at + vec2(26.0, 0.0);
                    let shift = if who.below.is_empty() { 0.0 } else { 8.5 };
                    let (up, font) = (at - vec2(0.0, shift), theme::semi(13.0));
                    theme::text(painter, up, width - 26.0, &who.name, font, p.text);
                    let (down, font) = (at + vec2(0.0, shift), theme::regular(12.0));
                    theme::text(painter, down, width - 26.0, &who.below, font, p.text2);
                }
                None => {
                    let text = match (port.up, look) {
                        (true, _) => tr("Có tín hiệu, chưa rõ máy nào", "Something unknown"),
                        (false, Look::Off) => look_name(Look::Off),
                        (false, _) => look_name(Look::Free),
                    };
                    theme::text(painter, at, width, text, regular(), p.text2);
                }
            }
            let flaws = infra.flaws(at_port);
            use bsip_core::infra::review::Flaw;
            let warm = Tone::Warning.colors().1;
            let mark = |is_bad: bool, plain| if is_bad { warm } else { plain };
            let slow = flaws.iter().any(|f| matches!(f, Flaw::Slow { .. }));
            let speed = if port.up { speed_text(port.speed) } else { "–".into() };
            row.text(3, &speed, regular(), mark(slow, p.text));
            let wrong = flaws.iter().any(|f| matches!(f, Flaw::Vlan(_)));
            row.text(4, &port_vlans(port), regular(), mark(wrong, p.text));
            row.text(5, &power_text(port), regular(), p.text);
            let count = infra.errors.get(&at_port).copied().unwrap_or(0);
            let many = flaws.iter().any(|f| matches!(f, Flaw::Errors(_)));
            let text = match count {
                0 => tr("Không", "None").to_string(),
                n => grouped(n),
            };
            row.text(6, &text, regular(), mark(many, if count > 0 { p.text } else { p.text2 }));
        };
        let table = ("ports", &columns[..], rows.len(), 44.0);
        let is_on = |i: usize| Some(rows[i].0.index) == chosen;
        let mut goal = None;
        let clicked = theme::table(ui, rect, table, |i| (id, rows[i].0.index), is_on, paint,
            |ui, i| {
                let device = rows[i].1.as_ref().and_then(|w| w.device);
                let label = tr("Xem thiết bị đang cắm", "Show what is connected");
                let item = theme::MenuItem::new(icons::DEVICES, label, "");
                if ui.add_enabled(device.is_some(), item).clicked() {
                    goal = device;
                    ui.close_menu();
                }
            });
        if let Some(device) = goal {
            self.attempt(Then::Show(device));
        }
        clicked.map(|i| rows[i].0.index)
    }

    /// The front of the switch. Returns the port that is clicked.
    fn front(
        &mut self,
        ui: &mut Ui,
        rest: &mut Rect,
        infra: &Infra,
        id: i64,
        chosen: Option<u32>,
    ) -> Option<u32> {
        let p = pal();
        let ports = &infra.reading(id)?.ports;
        // The text of the chosen port stands at the right when there is room.
        let aside = if rest.width() > 900.0 { 270.0 } else { 0.0 };
        let (in_band, size) = grid(ports.len(), rest.width() - 34.0 - aside);
        let lines = if ports.len() <= 10 { 1 } else { 2 };
        let bands = ports.len().div_ceil(in_band * lines).max(1);
        let band = lines as f32 * (size.y + 5.0) + 9.0;
        let below = if aside == 0.0 { 40.0 } else { 0.0 };
        let height = 58.0 + bands as f32 * band + 8.0 + below;
        let height = if aside > 0.0 { height.max(118.0) } else { height };
        let card = line(rest, height, 14.0);
        theme::card_at(ui.painter(), card);
        let inner = card.shrink2(vec2(17.0, 0.0));
        let at = pos2(inner.left(), card.top() + 26.0);
        let title = tr("Mặt trước", "Front");
        let painted = theme::text(ui.painter(), at, 200.0, title, theme::semi(14.5), p.text);
        let (used, all) = infra.port_count(id).unwrap_or_default();
        let count = trf!("{} trên {} cổng đang dùng", "{} of {} ports in use", used, all);
        let at = pos2(painted.right() + 10.0, at.y);
        let counted = theme::text(ui.painter(), at, 240.0, &count, theme::regular(12.5), p.text2);
        self.front_legend(ui, pos2(inner.right(), at.y), counted.right() + 16.0);

        let mut picked = None;
        let top = card.top() + 52.0;
        for (i, port) in ports.iter().enumerate() {
            let (column, row) = (i / lines, i % lines);
            let (band_no, column) = (column / in_band, column % in_band);
            let x = inner.left() + column as f32 * (size.x + 5.0) + (column / 6) as f32 * 10.0;
            let y = top + band_no as f32 * band + row as f32 * (size.y + 5.0);
            let rect = Rect::from_min_size(pos2(x, y), size);
            let at_port = (id, port.index);
            let look = infra.look(at_port);
            let who = infra.occupant(at_port).map(|w| w.name);
            let name = infra.port_name(at_port);
            let told = who.as_deref().unwrap_or(look_name(look));
            let hint = trf!("Cổng {}: {}", "Port {}: {}", name, told);
            let r = ui.interact(rect, ui.id().with(("socket", port.index)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &hint));
            let (bg, edge, fg) = colors(look);
            let on = chosen == Some(port.index);
            let stroke = match on || r.hovered() {
                true => Stroke::new(2.0_f32, p.accent),
                false => Stroke::new(1.0_f32, edge),
            };
            let round = CornerRadius::same(5);
            ui.painter().rect(rect, round, bg, stroke, StrokeKind::Inside);
            let short = infra.port_short(at_port);
            let font = theme::mono(if size.x < 32.0 || short.len() > 4 { 10.0 } else { 11.5 });
            let width = theme::width_of(ui, &short, font.clone()).min(rect.width() - 4.0);
            let at = pos2(rect.center().x - width / 2.0, rect.center().y);
            theme::text(ui.painter(), at, width + 1.0, &short, font, fg);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                picked = Some(port.index);
            }
        }
        let place = match aside > 0.0 {
            true => Rect::from_min_max(pos2(inner.right() - aside + 16.0, top), inner.max),
            false => inner.with_min_y(card.bottom() - below - 4.0),
        };
        self.chosen_port(ui, place, infra, (id, chosen));
        picked
    }

    /// What is to say about the chosen port, or about the first one that needs a look.
    fn chosen_port(
        &self,
        ui: &mut Ui,
        rect: Rect,
        infra: &Infra,
        (id, chosen): (i64, Option<u32>),
    ) {
        let p = pal();
        let flawed = || {
            let mut all = infra.looks.iter().filter(|(at, _)| at.0 == id);
            all.find(|(_, (look, _))| *look == Look::Flawed).map(|(at, _)| at.1)
        };
        let Some(port) = chosen.or_else(flawed) else { return };
        let at = (id, port);
        let Some(facts) = infra.port(at) else { return };
        let who = infra.occupant(at).map(|w| w.name);
        let title = match who {
            Some(who) => trf!("Cổng {}, {}", "Port {}, {}", infra.port_short(at), who),
            None => trf!("Cổng {}", "Port {}", infra.port_short(at)),
        };
        let look = infra.look(at);
        let text = match infra.flaws(at).first() {
            Some(flaw) => vlans::flaw_texts(infra, at, flaw).1,
            None if facts.up => format!("{}, VLAN {}", speed_text(facts.speed), port_vlans(facts)),
            None => look_name(look).to_string(),
        };
        let warm = look == Look::Flawed;
        let color = if warm { Tone::Warning.colors().1 } else { p.text2 };
        theme::at(ui, rect, |ui| {
            ui.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
            ui.spacing_mut().item_spacing.y = 2.0;
            theme::label(ui, &title, theme::semi(13.0), p.text);
            theme::label(ui, &text, theme::regular(12.5), color).on_hover_text(&text);
        });
    }

    fn front_legend(&self, ui: &Ui, right: egui::Pos2, left: f32) {
        let all = [Look::Off, Look::Free, Look::Flawed, Look::Used, Look::Network];
        let mut x = right.x;
        for look in all {
            let (name, font) = (look_name(look), theme::regular(12.0));
            let width = theme::width_of(ui, name, font.clone());
            if x - width - 18.0 < left {
                return;
            }
            let at = pos2(x - width, right.y);
            theme::text(ui.painter(), at, width + 1.0, name, font, pal().text2);
            let square = Rect::from_center_size(at - vec2(10.0, 0.0), vec2(10.0, 10.0));
            let (bg, edge, _) = colors(look);
            let (round, edge) = (CornerRadius::same(3), Stroke::new(1.0_f32, edge));
            ui.painter().rect(square, round, bg, edge, StrokeKind::Inside);
            x = at.x - 32.0;
        }
    }
}

/// `16:02` today, or the day as well.
fn clock_or_day(time: i64) -> String {
    let now = crate::i18n::now();
    match crate::i18n::date(time) == crate::i18n::date(now) {
        true => clock(time),
        false => when(time, now),
    }
}

fn matches(infra: &Infra, id: i64, port: &Port, who: &Option<Occupant>, search: &str) -> bool {
    let at = (id, port.index);
    let has = |text: &str| text.to_lowercase().contains(search);
    let mac = search.replace(['-', '.'], ":");
    has(&infra.port_name(at))
        || has(&port.text)
        || who.as_ref().is_some_and(|w| has(&w.name) || has(&w.below))
        || infra.at_port(at).iter().any(|k| {
            let is_mac = |m: bsip_core::mac::Mac| m.to_string().to_lowercase().contains(&mac);
            has(&k.name) || k.ip.to_string().contains(search) || k.mac.is_some_and(is_mac)
        })
}

pub fn port_table(infra: &Infra, id: i64) -> Table {
    let head = [
        tr("Cổng", "Port"),
        tr("Tên trên switch", "Name at the switch"),
        tr("Tình trạng", "State"),
        tr("Đang cắm", "Connected"),
        tr("Địa chỉ", "Address"),
        tr("Tốc độ", "Speed"),
        tr("VLAN gốc", "Native VLAN"),
        tr("VLAN gắn thẻ", "Tagged VLANs"),
        "PoE",
        tr("Gói hỏng 24 giờ", "Damaged packets, 24 hours"),
        tr("Cần xem", "Needs a look"),
    ];
    let line = |port: &Port| {
        let at = (id, port.index);
        let who = infra.occupant(at);
        let why = infra.flaws(at).iter().map(|f| vlans::flaw_texts(infra, at, f).0);
        vec![
            infra.port_name(at),
            port.text.clone(),
            look_name(infra.look(at)).to_string(),
            who.as_ref().map(|w| w.name.clone()).unwrap_or_default(),
            who.map(|w| w.below).unwrap_or_default(),
            if port.up { speed_text(port.speed) } else { String::new() },
            port.native.map(|n| n.to_string()).unwrap_or_default(),
            vlan_list(&port.tagged),
            power_text(port).replace('–', ""),
            infra.errors.get(&at).copied().unwrap_or(0).to_string(),
            why.collect::<Vec<_>>().join("; "),
        ]
    };
    let ports = infra.reading(id).map(|r| &r.ports[..]).unwrap_or_default();
    Table {
        name: trf!("Cổng của {}", "Ports of {}", infra.device_name(id)),
        head: head.map(String::from).to_vec(),
        rows: ports.iter().map(line).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sockets_shrink_and_then_take_a_second_band() {
        assert_eq!(grid(8, 700.0).0, 8);
        let (columns, size) = grid(28, 700.0);
        assert_eq!((columns, size.x > 40.0), (14, true));
        let (columns, size) = grid(52, 700.0);
        assert!(columns < 26 && size.x >= 26.0, "{columns} {size:?}");
        assert_eq!(grid(0, 700.0).0, 1);
    }

    #[test]
    fn the_vlans_of_a_port_in_words() {
        let port = |native, tagged: &[u16]| {
            Port { native, tagged: tagged.into(), ..Port::default() }
        };
        assert_eq!(port_vlans(&port(Some(1), &[40])), "1, gắn thẻ 40");
        assert_eq!(port_vlans(&port(None, &[20, 30])), "gắn thẻ 20, 30");
        assert_eq!(port_vlans(&port(Some(1), &[])), "1");
        assert_eq!(port_vlans(&port(None, &[])), "–");
    }
}
