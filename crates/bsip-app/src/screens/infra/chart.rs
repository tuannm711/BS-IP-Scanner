//! The map in the window: it can be moved, made larger, and clicked.

use super::drawing::{self, draw, Canvas, Dash, Face, Item, Layout};
use super::{asks, speed_text, vlan_list, vlans, Chosen, Shade, View};
use crate::app::{App, Dialog, Then};
use crate::i18n::{date, tr};
use crate::icons::{self, Icon};
use crate::infra::Infra;
use crate::screens::about::kind_icon;
use crate::screens::{empty, split};
use crate::theme::{self, pal, Kind, Tone};
use crate::trf;
use bsip_core::infra::map::{How, Link, Node};
use bsip_core::infra::review::Issue;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Frame, Margin, Painter, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};

const SMALLEST: f32 = 0.35;
const LARGEST: f32 = 1.8;

/// Where the map is and how large.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    offset: Vec2,
    scale: f32,
}

impl Camera {
    /// All of the map, but never larger than usual.
    fn fit(room: Vec2, size: Vec2) -> Self {
        let scale = (room.x / size.x.max(1.0)).min(room.y / size.y.max(1.0));
        let scale = scale.clamp(SMALLEST, 1.0);
        let offset = vec2(((room.x - size.x * scale) / 2.0).max(0.0), 0.0);
        Self { offset, scale }
    }

    /// Changes the size and keeps what is at `at` there.
    fn zoom(&mut self, factor: f32, at: Vec2) {
        let scale = (self.scale * factor).clamp(SMALLEST, LARGEST);
        self.offset = at - (at - self.offset) * (scale / self.scale);
        self.scale = scale;
    }
}

struct Screen<'a> {
    painter: &'a Painter,
    origin: Pos2,
    scale: f32,
}

impl Screen<'_> {
    fn at(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.scale
    }
    fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.at(r.min), self.at(r.max))
    }
    fn font(&self, face: Face, size: f32) -> egui::FontId {
        // Half points, so that few sizes of letters are kept.
        let size = (size * self.scale * 2.0).round().max(2.0) / 2.0;
        match face {
            Face::Plain => theme::regular(size),
            Face::Semi => theme::semi(size),
            Face::Code => theme::mono(size),
        }
    }
}

impl Canvas for Screen<'_> {
    fn line(&mut self, points: &[Pos2], width: f32, color: Color32, dash: Dash) {
        let points: Vec<Pos2> = points.iter().map(|p| self.at(*p)).collect();
        let stroke = Stroke::new((width * self.scale).max(1.0), color);
        match dash.parts() {
            None => drop(self.painter.add(Shape::line(points, stroke))),
            Some((part, gap)) => {
                let (part, gap) = (part * self.scale, gap * self.scale);
                self.painter.extend(Shape::dashed_line(&points, stroke, part, gap));
            }
        }
    }

    fn area(&mut self, rect: Rect, round: f32, fill: Color32, e: (f32, Color32), dash: Dash) {
        let (rect, radius) = (self.rect(rect), round * self.scale);
        let stroke = Stroke::new(e.0, e.1);
        let corner = CornerRadius::same(radius.round() as u8);
        if dash == Dash::None {
            self.painter.rect(rect, corner, fill, stroke, StrokeKind::Inside);
        } else {
            self.painter.rect_filled(rect, corner, fill);
            let (part, gap) = dash.parts().unwrap_or((1.0, 0.0));
            let points = drawing::outline(rect, radius);
            self.painter.extend(Shape::dashed_line(&points, stroke, part, gap));
        }
    }

    fn dot(&mut self, at: Pos2, radius: f32, color: Color32) {
        self.painter.circle_filled(self.at(at), radius * self.scale, color);
    }

    fn text(&mut self, at: Pos2, room: f32, text: &str, face: Face, size: f32, color: Color32) {
        let font = self.font(face, size);
        theme::text(self.painter, self.at(at), room * self.scale + 1.0, text, font, color);
    }

    fn width(&self, text: &str, face: Face, size: f32) -> f32 {
        let font = self.font(face, size);
        let galley = self.painter.layout_no_wrap(text.into(), font, Color32::BLACK);
        galley.size().x / self.scale
    }

    fn icon(&mut self, icon: Icon, at: Pos2, size: f32, color: Color32) {
        theme::icon(self.painter, icon, self.at(at), size * self.scale, color);
    }
}

/// What is chosen when the user has chosen nothing: a line that needs a look, or the gateway.
fn first(infra: &Infra) -> Option<Chosen> {
    let flawed = infra.map.links.iter().find(|l| drawing::is_flawed(infra, l));
    let line = flawed.map(|l| Chosen::Line(l.upper.node, l.lower.node));
    line.or(infra.map.roots.first().map(|n| Chosen::Node(*n)))
}

impl App {
    pub(super) fn infra_map(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let end = self.infra_head(ui, &mut rest);
        let infra = self.data.infra.clone();
        let mut export = false;
        theme::at_right(ui, end, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let label = tr("Xuất", "Export");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting && !infra.is_empty(), button).clicked();
            let numbers = infra.view(bsip_core::infra::review::numbers);
            let mut items = vec![
                (Shade::State, tr("Tình trạng", "State").to_string()),
                (Shade::Speed, tr("Tốc độ đường nối", "Speed of the lines").to_string()),
            ];
            let one = |n: u16| (Shade::Vlan(n), format!("VLAN {}", infra.vlan_text(n)));
            items.extend(numbers.into_iter().map(one));
            let ui_state = &mut self.infra_ui;
            if let Some(shade) = theme::select(ui, "shade", 190.0, ui_state.shade, &items) {
                ui_state.shade = shade;
            }
            let p = pal();
            theme::label(ui, tr("Tô theo", "Colours"), theme::regular(13.0), p.text2);
        });
        if export {
            self.dialog = Some(Dialog::ExportInfra(Default::default()));
        }
        let (left, right) = split(rest);
        self.map_card(ui, left, &infra);
        self.map_panel(ui, right, &infra);
    }

    fn map_card(&mut self, ui: &mut Ui, rect: Rect, infra: &Infra) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let (body, foot) = card.split_top_bottom_at_y(card.bottom() - 40.0);
        ui.painter().hline(foot.x_range(), foot.top(), Stroke::new(1.0_f32, p.border_soft));
        self.map_legend(ui, foot);
        if infra.map.roots.is_empty() {
            let texts = (
                tr("Chưa có gì để vẽ", "Nothing to draw yet"),
                tr(
                    "Sơ đồ hiện ra khi đọc được một switch hoặc router.",
                    "The map appears when a switch or a router was read.",
                ),
            );
            empty(ui, body, None, texts, None);
            return;
        }
        let layout = drawing::layout(infra);
        let inside = body.shrink(16.0);
        // The buttons stand at the right end of the first line.
        let camera = self.infra_ui.camera;
        let mut now = camera.unwrap_or_else(|| Camera::fit(inside.size(), layout.size));
        let area = ui.interact(body, ui.id().with("map"), Sense::click_and_drag());
        let mut moved = false;
        if area.dragged() {
            now.offset += area.drag_delta();
            moved = area.drag_delta() != Vec2::ZERO;
        }
        if let Some(at) = area.hover_pos() {
            let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = if pinch != 1.0 { pinch } else { (wheel / 300.0).exp() };
            if factor != 1.0 {
                now.zoom(factor, at - inside.min);
                moved = true;
            }
        }
        let screen = Screen {
            painter: &ui.painter().with_clip_rect(body.intersect(ui.clip_rect())),
            origin: inside.min + now.offset,
            scale: now.scale,
        };
        let chosen = self.infra_ui.chosen.or_else(|| first(infra));
        let mut canvas = Screen { ..screen };
        draw(&mut canvas, infra, &layout, &p, (self.infra_ui.shade, chosen));
        if let Some(picked) = pick(ui, &canvas, body, infra, &layout) {
            self.infra_ui.chosen = Some(picked);
        }

        let tools = Rect::from_min_size(body.right_top() + vec2(-116.0, 14.0), vec2(102.0, 32.0));
        let round = CornerRadius::same(8);
        let line = Stroke::new(1.0_f32, p.border);
        ui.painter().rect(tools, round, p.surface, line, StrokeKind::Inside);
        let buttons = [
            (icons::MINUS, tr("Thu nhỏ", "Smaller")),
            (icons::ADD, tr("Phóng to", "Larger")),
            (icons::FIT, tr("Vừa khung", "Show all")),
        ];
        let mut fit = false;
        for (i, (icon, hint)) in buttons.into_iter().enumerate() {
            let at = tools.left_center() + vec2(19.0 + 32.0 * i as f32, 0.0);
            let id = ui.id().with(("map-tool", i));
            if theme::icon_button(ui, at, id, icon, hint).clicked() {
                match i {
                    2 => fit = true,
                    i => {
                        now.zoom([0.8, 1.25][i], inside.size() / 2.0);
                        moved = true;
                    }
                }
            }
        }
        if moved {
            self.infra_ui.camera = Some(now);
        }
        if fit {
            self.infra_ui.camera = None;
        }
    }

    fn map_legend(&self, ui: &Ui, foot: Rect) {
        let p = pal();
        let mut at = foot.left_center() + vec2(18.0, 0.0);
        let font = theme::regular(12.0);
        let note = tr("Số trên dây là số cổng ở hai đầu", "Numbers are the ports at both ends");
        for (mood, dash, text) in drawing::legend(self.infra_ui.shade) {
            let width = theme::width_of(ui, &text, font.clone());
            if at.x + width + 44.0 > foot.right() {
                return;
            }
            let color = drawing::legend_color(mood, &p);
            let mut canvas = Screen { painter: ui.painter(), origin: Pos2::ZERO, scale: 1.0 };
            canvas.line(&[at, at + vec2(22.0, 0.0)], 2.2, color, dash);
            theme::text(ui.painter(), at + vec2(29.0, 0.0), 200.0, &text, font.clone(), p.text2);
            at.x += 29.0 + width + 18.0;
        }
        let width = theme::width_of(ui, note, font.clone());
        let start = foot.right() - 18.0 - width;
        if start > at.x && self.infra_ui.shade != Shade::Speed {
            theme::text(ui.painter(), pos2(start, at.y), width + 1.0, note, font, p.text2);
        }
    }

    fn map_panel(&mut self, ui: &mut Ui, rect: Rect, infra: &Infra) {
        let chosen = self.infra_ui.chosen.filter(|c| exists(infra, *c)).or_else(|| first(infra));
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink(18.0);
        let mut goals: Vec<Goal> = vec![];
        let has_foot = matches!(chosen, Some(Chosen::Line(..) | Chosen::Node(_)));
        let foot = inner.with_min_y(inner.bottom() - theme::CONTROL_H);
        if has_foot {
            inner.max.y = foot.top() - 10.0;
        }
        theme::page(ui, inner, "map-panel", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            match chosen {
                Some(Chosen::Line(a, b)) => {
                    let mut links = infra.map.links.iter();
                    let link = links.find(|l| (l.upper.node, l.lower.node) == (a, b));
                    if let Some(link) = link {
                        line_panel(ui, infra, link, &mut goals);
                    }
                }
                Some(Chosen::Node(node)) => node_panel(ui, infra, node, &mut goals),
                Some(Chosen::Direct(node)) => direct_panel(ui, infra, node, &mut goals),
                None => {}
            }
        });
        let buttons = std::mem::take(&mut goals);
        let (footers, rows): (Vec<Goal>, Vec<Goal>) = buttons.into_iter().partition(|g| g.foot);
        let mut picked = rows.into_iter().map(|g| g.then).next();
        if has_foot && !footers.is_empty() {
            let width = (foot.width() - 8.0 * (footers.len() - 1) as f32) / footers.len() as f32;
            theme::at(ui, foot, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for (i, goal) in footers.into_iter().enumerate() {
                        let kind = if i == 0 { Kind::Secondary } else { Kind::Soft };
                        let button = theme::button(kind, &goal.label).icon(goal.icon);
                        if ui.add(button.width(width)).clicked() {
                            picked = Some(goal.then);
                        }
                    }
                });
            });
        }
        match picked {
            Some(Deed::Go(then)) => self.attempt(then),
            Some(Deed::Write(child)) => {
                self.dialog = Some(Dialog::Record(asks::Joint::new(child)));
            }
            Some(Deed::Forget(record)) => {
                self.worker.delete_record(self.settings.site, record);
            }
            None => {}
        }
    }
}

/// What a click in the panel does.
enum Deed {
    Go(Then),
    /// Write down where this is connected.
    Write(Option<Node>),
    Forget(i64),
}

struct Goal {
    icon: Icon,
    label: String,
    then: Deed,
    /// A button at the bottom; otherwise it was clicked already.
    foot: bool,
}

fn button(icon: Icon, label: impl Into<String>, then: Deed) -> Goal {
    Goal { icon, label: label.into(), then, foot: true }
}

fn done(then: Deed) -> Goal {
    Goal { icon: icons::CHECK, label: String::new(), then, foot: false }
}

fn exists(infra: &Infra, chosen: Chosen) -> bool {
    match chosen {
        Chosen::Node(node) => infra.map.nodes().contains(&node),
        Chosen::Direct(node) => infra.map.on(node).next().is_some(),
        Chosen::Line(a, b) => {
            infra.map.links.iter().any(|l| (l.upper.node, l.lower.node) == (a, b))
        }
    }
}

/// The box or the line that is clicked.
fn pick(ui: &Ui, on: &Screen, body: Rect, infra: &Infra, layout: &Layout) -> Option<Chosen> {
    let mut picked = None;
    let hand = egui::CursorIcon::PointingHand;
    for line in &layout.lines {
        let Some(link) = line.link.and_then(|i| infra.map.links.get(i)) else { continue };
        // Its last part and the text on it; the rest is shared with other lines.
        let rect = line.hot();
        let rect = on.rect(rect).intersect(body);
        let ends = (link.upper.node, link.lower.node);
        let r = ui.interact(rect, ui.id().with(("line", ends)), Sense::click());
        r.widget_info(|| {
            let text = format!("{} – {}", infra.name(ends.0), infra.name(ends.1));
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text)
        });
        if r.on_hover_cursor(hand).clicked() {
            picked = Some(Chosen::Line(ends.0, ends.1));
        }
    }
    for (item, rect) in &layout.boxes {
        let chosen = match item {
            Item::Internet => continue,
            Item::Node(node) => Chosen::Node(*node),
            Item::Direct(node) => Chosen::Direct(*node),
        };
        let rect = on.rect(*rect).intersect(body);
        let r = ui.interact(rect, ui.id().with(("box", item)), Sense::click());
        let name = match item {
            Item::Direct(node) => format!("{}: {}", tr("Cắm vào", "At"), infra.name(*node)),
            _ => item.name(infra),
        };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
        if r.on_hover_cursor(hand).on_hover_text(name).clicked() {
            picked = Some(chosen);
        }
    }
    picked
}

pub(super) fn title(
    ui: &mut Ui,
    icon: Icon,
    colors: (Color32, Color32),
    name: &str,
    about: &str,
) {
    let p = pal();
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
    let tile = Rect::from_min_size(head.min, vec2(44.0, 44.0));
    theme::icon_tile(ui.painter(), tile, icon, colors);
    let at = tile.right_center() + vec2(12.0, -10.0);
    theme::text(ui.painter(), at, width - 58.0, name, theme::semi(15.0), p.text);
    let at = at + vec2(0.0, 20.0);
    theme::text(ui.painter(), at, width - 58.0, about, theme::regular(12.5), p.text2);
}

/// A box with a name and facts below it.
pub(super) fn block(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    let frame = Frame::new().fill(pal().subtle).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let size = vec2(ui.available_width(), 26.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = rect.left_center();
        theme::text(ui.painter(), at, size.x, name, theme::semi(13.0), pal().text);
        add(ui);
    });
}

pub(super) fn warn(ui: &mut Ui, title: &str, text: &str) {
    let (bg, fg) = Tone::Warning.colors();
    let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        theme::label(ui, title, theme::semi(13.0), fg);
        theme::label(ui, text, theme::regular(12.5), fg);
    });
}

fn words(ui: &mut Ui, title: &str, text: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        theme::label(ui, title, theme::semi(12.5), pal().text2);
        theme::label(ui, text, theme::regular(12.5), pal().text2);
    });
}

fn line_panel(ui: &mut Ui, infra: &Infra, link: &Link, goals: &mut Vec<Goal>) {
    let names = [&link.upper, &link.lower].map(|e| infra.name(e.node));
    let ports = [&link.upper, &link.lower].map(|e| match (e.node, e.port) {
        (Node::Device(gear), Some(port)) => Some((gear, port)),
        _ => None,
    });
    let is_down = ports.iter().flatten().any(|at| infra.port(*at).is_some_and(|p| !p.up));
    let speed = drawing::speed_of(infra, link).map(speed_text);
    let about = match (link.how, is_down) {
        (How::Hand, _) => tr("Kết nối bạn ghi", "Written down by you").to_string(),
        (_, true) => tr("Không có tín hiệu", "No signal").into(),
        (_, false) => match speed {
            Some(speed) => trf!("{}, đang nối", "{}, connected", speed),
            None => tr("Đang nối", "Connected").into(),
        },
    };
    let flawed = drawing::is_flawed(infra, link);
    let look = match (is_down, flawed) {
        (true, _) => Tone::Bad.colors(),
        (_, true) => Tone::Warning.colors(),
        _ => (pal().accent_soft, pal().accent),
    };
    title(ui, icons::LINK, look, &names.join(" – "), &about);

    let mut cut = None;
    let mut said: Vec<String> = vec![];
    for at in ports.into_iter().flatten() {
        for flaw in infra.flaws(at) {
            let (title, text) = vlans::flaw_texts(infra, at, flaw);
            if let bsip_core::infra::review::Flaw::Vlan(Issue::Cut { vlan, .. }) = flaw {
                cut = cut.or(Some(*vlan));
            }
            // An issue of a line is one of both its ends.
            if !said.contains(&title) {
                warn(ui, &title, &text);
                said.push(title);
            }
        }
    }
    for (name, (end, at)) in names.iter().zip([&link.upper, &link.lower].into_iter().zip(ports)) {
        let port = at.and_then(|at| Some((at, infra.port(at)?)));
        block(ui, name, |ui| {
            let unknown = tr("Chưa biết", "Unknown");
            let label = match port {
                Some((at, p)) if !p.text.is_empty() => trf!(
                    "{}, tên “{}”",
                    "{}, named “{}”",
                    infra.port_short(at),
                    p.text
                ),
                Some((at, _)) => infra.port_short(at),
                None if end.label.is_empty() => unknown.into(),
                None => end.label.clone(),
            };
            theme::fact(ui, tr("Cổng", "Port"), &label, false);
            if let Some((_, p)) = port.filter(|(_, p)| p.native.is_some() || !p.tagged.is_empty()) {
                let none = tr("Không có", "None");
                let tagged = vlan_list(&p.tagged);
                let tagged = if tagged.is_empty() { none } else { &tagged };
                theme::fact(ui, tr("VLAN gắn thẻ", "Tagged VLANs"), tagged, false);
                let native = p.native.map(|n| n.to_string());
                let native = native.as_deref().unwrap_or(none);
                theme::fact(ui, tr("VLAN gốc", "Native VLAN"), native, false);
            }
        });
    }
    let why = match (link.how, link.introduced, link.in_tables) {
        (How::Hand, ..) => tr(
            "Bạn đã ghi kết nối này. Switch chưa cho biết điều gì khác.",
            "You wrote this down. No switch says anything else.",
        ),
        (_, true, true) => tr(
            "Thiết bị tự báo tên qua LLDP, và bảng MAC của switch cũng thấy đúng cổng này.",
            "They introduced themselves over LLDP, and the address tables show the same port.",
        ),
        (_, true, false) => tr(
            "Thiết bị tự báo tên cho nhau qua LLDP ở cổng này.",
            "They introduced themselves to each other over LLDP at this port.",
        ),
        (How::Told, false, _) => tr(
            "Bảng MAC của switch thấy thiết bị kia ở đúng cổng này.",
            "The address table of the switch shows the other one at this port.",
        ),
        (How::Inferred, false, _) => tr(
            "Phần mềm suy ra: nhiều máy cùng ở sau một cổng, nên ở đó phải có một switch.",
            "Concluded: several devices are behind one port, so a switch must be there.",
        ),
    };
    words(ui, tr("Vì sao biết", "How this is known"), why);
    if let Some(at) = ports.into_iter().flatten().find(|at| infra.port(*at).is_some()) {
        let then = Then::Infra(View::Switch(at.0, Some(at.1)));
        goals.push(button(icons::SOCKET, tr("Xem cổng", "Show the port"), Deed::Go(then)));
    }
    if let Some(vlan) = cut {
        let label = trf!("Xem VLAN {}", "Show VLAN {}", vlan);
        goals.push(button(icons::VLAN, label, Deed::Go(Then::Infra(View::Vlan(vlan)))));
    }
    let record = infra.records.iter().find(|r| r.child == link.lower.node);
    if let Some(record) = record.filter(|_| link.how == How::Hand) {
        let label = tr("Xoá ghi chép", "Delete the note");
        goals.push(button(icons::TRASH, label, Deed::Forget(record.id)));
    }
}

fn node_panel(ui: &mut Ui, infra: &Infra, node: Node, goals: &mut Vec<Goal>) {
    let violet = (pal().accent_soft, pal().accent);
    match node {
        Node::Device(id) => {
            let known = infra.known(id);
            let ip = known.map(|k| k.ip.to_string()).unwrap_or_default();
            let icon = kind_icon(known.and_then(|k| k.kind));
            title(ui, icon, violet, &infra.device_name(id), &ip);
            let mut said = 0;
            for ((gear, port), (_, flaws)) in infra.looks.iter().filter(|(at, _)| at.0 == id) {
                for flaw in flaws.iter().take(3 - said.min(3)) {
                    let (title, text) = vlans::flaw_texts(infra, (*gear, *port), flaw);
                    warn(ui, &title, &text);
                    said += 1;
                }
            }
            super::gears::facts(ui, infra, id);
            if infra.reading(id).is_some() {
                let then = Then::Infra(View::Switch(id, None));
                let label = tr("Xem các cổng", "Show its ports");
                goals.push(button(icons::SOCKET, label, Deed::Go(then)));
            }
            let label = tr("Xem thiết bị", "Show the device");
            goals.push(button(icons::DEVICES, label, Deed::Go(Then::Show(id))));
        }
        Node::Hidden { gear, port } => {
            let at = (gear, port);
            let name = tr("Switch chưa rõ", "Unknown switch");
            let where_ = trf!(
                "Sau cổng {} của {}",
                "Behind port {} of {}",
                infra.port_short(at),
                infra.device_name(gear)
            );
            title(ui, icons::UNKNOWN, Tone::Warning.colors(), name, &where_);
            let text = tr(
                "Nhiều máy cùng ở sau một cổng mà không switch nào tự giới thiệu. Thường là một \
                 switch nhỏ không quản lý được. Hãy tới xem, vì ai cũng có thể cắm thêm máy vào \
                 đó.",
                "Several devices are behind one port, and no switch introduced itself. Usually a \
                 small unmanaged one. Have a look at it: anybody can connect something there.",
            );
            theme::label(ui, text, theme::regular(12.5), pal().text2);
            let hidden = infra.map.hidden.iter().find(|h| (h.gear, h.port) == at);
            if let Some(n) = hidden.map(|h| h.strangers).filter(|n| *n > 0) {
                let text = trf!(
                    "{} địa chỉ MAC trong đó chưa có trong danh sách thiết bị. Quét lại để biết.",
                    "{} MAC addresses there are of no known device. Scan again to find them.",
                    n
                );
                theme::label(ui, &text, theme::regular(12.5), Tone::Warning.colors().1);
            }
            devices(ui, infra, node, goals);
            let then = Then::Infra(View::Switch(gear, Some(port)));
            goals.push(button(icons::SOCKET, tr("Xem cổng", "Show the port"), Deed::Go(then)));
        }
        Node::Box(_) => {
            let about = tr("Switch không có IP, bạn ghi", "A switch without IP, written by you");
            title(ui, icons::SWITCH, violet, &infra.name(node), about);
            devices(ui, infra, node, goals);
            let label = tr("Ghi thêm kết nối", "Add a connection");
            goals.push(button(icons::EDIT, label, Deed::Write(None)));
            if let Some(record) = infra.records.iter().find(|r| r.child == node) {
                let label = tr("Xoá", "Delete");
                goals.push(button(icons::TRASH, label, Deed::Forget(record.id)));
            }
        }
    }
}

fn direct_panel(ui: &mut Ui, infra: &Infra, node: Node, goals: &mut Vec<Goal>) {
    let about = trf!("Cắm thẳng vào {}", "Connected directly to {}", infra.name(node));
    let count = infra.map.on(node).count();
    let name = trf!("{} thiết bị", "{} devices", count);
    title(ui, icons::DEVICES, (pal().accent_soft, pal().accent), &name, &about);
    devices(ui, infra, node, goals);
}

/// The devices at a point, in the order of their ports.
fn devices(ui: &mut Ui, infra: &Infra, node: Node, goals: &mut Vec<Goal>) {
    let p = pal();
    let mut all: Vec<_> = infra.map.on(node).collect();
    all.sort_by_key(|(id, place)| (place.seen, infra.ip(*id)));
    ui.spacing_mut().item_spacing.y = 0.0;
    for (id, place) in all {
        let size = vec2(ui.available_width(), 42.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let name = infra.device_name(id);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name)
        });
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(8), p.hover);
        }
        let known = infra.known(id);
        let icon = kind_icon(known.and_then(|k| k.kind));
        theme::icon(painter, icon, rect.left_center() + vec2(12.0, 0.0), 16.0, p.text2);
        let right = match place.seen {
            Some(at) if !matches!(node, Node::Hidden { .. }) => {
                trf!("cổng {}", "port {}", infra.port_short(at))
            }
            _ if place.how == How::Hand && !place.label.is_empty() => {
                trf!("cổng {}", "port {}", place.label)
            }
            _ => String::new(),
        };
        let width = theme::width_of(ui, &right, theme::regular(12.0));
        let at = rect.left_center() + vec2(30.0, 0.0);
        let room = rect.width() - 46.0 - width;
        let painter = ui.painter();
        let ip = known.map(|k| k.ip.to_string()).unwrap_or_default();
        theme::text(painter, at - vec2(0.0, 9.0), room, &name, theme::semi(13.0), p.text);
        theme::text(painter, at + vec2(0.0, 9.0), room, &ip, theme::mono(11.5), p.text2);
        let at = rect.right_center() - vec2(width + 6.0, 0.0);
        theme::text(painter, at, width + 1.0, &right, theme::regular(12.0), p.text2);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            goals.push(done(Deed::Go(Then::Show(id))));
        }
    }
}

/// Where a device is connected, for the details of the Devices screen.
pub enum Wish {
    Port((i64, u32)),
    Write,
    Forget(i64),
}

pub fn place_card(ui: &mut Ui, infra: &Infra, device: i64) -> Option<Wish> {
    if infra.is_empty() {
        return None;
    }
    let p = pal();
    let mut wish = None;
    let place = infra.map.places.get(&device);
    let link = infra.map.links.iter().find(|l| l.lower.node == Node::Device(device));
    let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let (head, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        let at = head.left_center();
        let name = tr("Nơi cắm", "Where it is connected");
        theme::text(ui.painter(), at, width, name, theme::semi(12.5), p.text);
        let how = place.map(|x| x.how).or(link.map(|l| l.how));
        let source = match how {
            Some(How::Told) => tr("Switch cho biết", "A switch says it"),
            Some(How::Inferred) => tr("Phần mềm suy ra", "Concluded"),
            Some(How::Hand) => tr("Bạn ghi", "Written by you"),
            None => "",
        };
        let x = head.right() - theme::width_of(ui, source, theme::regular(12.0));
        theme::text(ui.painter(), pos2(x, at.y), 160.0, source, theme::regular(12.0), p.text2);
        let point = link.map(|l| l.upper.node).or(place.map(|x| x.at));
        let seen = place.and_then(|x| x.seen);
        // A network device is joined by a line, whose upper end is the port.
        let seen = seen.or_else(|| match link.map(|l| (l.upper.node, l.upper.port)) {
            Some((Node::Device(gear), Some(port))) => Some((gear, port)),
            _ => None,
        });
        let Some(point) = point else {
            let text = tr(
                "Switch chưa thấy thiết bị này. Có thể nó đang tắt hoặc ở sau thiết bị chưa đọc.",
                "No switch sees this device. It may be off, or behind one that was not read.",
            );
            theme::label(ui, text, theme::regular(12.5), p.text2);
            ui.add_space(8.0);
            let label = tr("Ghi bằng tay", "Write it down");
            let button = theme::button(Kind::Soft, label).icon(icons::EDIT).width(width);
            if ui.add(button).clicked() {
                wish = Some(Wish::Write);
            }
            return;
        };
        theme::fact(ui, "Switch", &infra.name(point), false);
        let port = seen.and_then(|at| Some((at, infra.port(at)?)));
        if let Some((at, port)) = port {
            let name = match port.text.as_str() {
                "" => trf!("{}, chưa đặt tên", "{}, without a name", infra.port_short(at)),
                text => trf!("{}, tên “{}”", "{}, named “{}”", infra.port_short(at), text),
            };
            let label = match Node::Device(at.0) == point {
                true => name,
                false => {
                    let gear = infra.device_name(at.0);
                    trf!("{} của {}", "{} of {}", infra.port_short(at), gear)
                }
            };
            theme::fact(ui, tr("Cổng", "Port"), &label, false);
        } else if let Some(label) = place.map(|x| x.label.as_str()).filter(|l| !l.is_empty()) {
            theme::fact(ui, tr("Cổng", "Port"), label, false);
        }
        if let Some(vlan) = place.and_then(|x| x.vlan) {
            theme::fact(ui, "VLAN", &infra.vlan_text(vlan), false);
        }
        if let Some((_, port)) = port.filter(|(_, p)| p.up && p.speed > 0) {
            theme::fact(ui, tr("Tốc độ", "Speed"), &speed_text(port.speed), false);
        }
        if let Some(seat) = infra.seats.iter().find(|s| s.device == device) {
            theme::fact(ui, tr("Thấy ở đây từ", "Here since"), &date(seat.since), false);
            if place.is_some_and(|x| !x.live) {
                let last = crate::i18n::when(seat.last, crate::i18n::now());
                theme::fact(ui, tr("Thấy lần cuối", "Last seen here"), &last, false);
            }
        }
        for flaw in seen.map_or(&[][..], |at| infra.flaws(at)) {
            ui.add_space(6.0);
            let (title, text) = vlans::flaw_texts(infra, seen.unwrap_or_default(), flaw);
            warn(ui, &title, &text);
        }
        let record = infra.records.iter().find(|r| r.child == Node::Device(device));
        let other = record.and_then(|r| {
            infra.map.contradicted.iter().find(|(id, _)| *id == r.id).map(|(_, at)| *at)
        });
        if let Some(at) = other {
            ui.add_space(6.0);
            let title = tr("Khác với điều bạn ghi", "Not what you wrote down");
            let text = trf!(
                "Switch thấy thiết bị ở cổng {} của {}.",
                "The switch sees it at port {} of {}.",
                infra.port_short(at),
                infra.device_name(at.0)
            );
            warn(ui, title, &text);
        }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        if let Some((at, _)) = port {
            let label = tr("Xem trên switch", "Show it at the switch");
            let button = theme::button(Kind::Soft, label).icon(icons::SOCKET).width(width);
            if ui.add(button).clicked() {
                wish = Some(Wish::Port(at));
            }
        }
        if let Some(record) = record {
            let label = tr("Xoá điều bạn ghi", "Delete your note");
            let button = theme::button(Kind::Soft, label).icon(icons::TRASH).width(width);
            if ui.add(button).clicked() {
                wish = Some(Wish::Forget(record.id));
            }
        }
    });
    wish
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_fits_and_grows_around_the_pointer() {
        let small = Camera::fit(vec2(800.0, 600.0), vec2(400.0, 300.0));
        assert_eq!(small, Camera { offset: vec2(200.0, 0.0), scale: 1.0 });
        let mut large = Camera::fit(vec2(800.0, 600.0), vec2(1_600.0, 300.0));
        assert_eq!(large, Camera { offset: vec2(0.0, 0.0), scale: 0.5 });
        // The point of the map below the pointer stays there.
        let at = vec2(100.0, 40.0);
        let before = (at - large.offset) / large.scale;
        large.zoom(1.5, at);
        assert_eq!((at - large.offset) / large.scale, before);
        large.zoom(100.0, at);
        assert_eq!(large.scale, LARGEST);
    }
}
