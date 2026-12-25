//! The look of the Figma file: colours, fonts and controls. Screens use only what is here, so
//! that everything on one line has the same height.

use crate::icons::{self, Icon};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Painter,
    Pos2, Rect, Response, Sense, Shadow, Shape, Stroke, StrokeKind, Ui, WidgetInfo, WidgetType,
};
use bsip_core::device::State;
use bsip_core::identify::Confidence;
use std::sync::RwLock;

pub const CONTROL_H: f32 = 32.0;
const RADIUS: u8 = 6;
const FIELD_PAD: Margin = Margin::symmetric(10, 4);

#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub canvas: Color32,
    pub surface: Color32,
    pub subtle: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub border_soft: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent: Color32,
    pub accent_fill: Color32,
    pub accent_soft: Color32,
    pub accent_dark: Color32,
    pub nav: Color32,
    pub nav_active: Color32,
    pub nav_text: Color32,
    pub nav_card: Color32,
    pub cell_free: Color32,
    pub cell_approved: Color32,
    pub cell_unknown: Color32,
    pub cell_refused: Color32,
    pub cell_offline: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The colours on paper.
pub fn paper() -> Pal {
    LIGHT
}

const LIGHT: Pal = Pal {
    dark: false,
    canvas: hex(0xF4F6FF),
    surface: hex(0xFFFFFF),
    subtle: hex(0xF8F9FF),
    hover: hex(0xEEF0FF),
    border: hex(0xE3E6F5),
    border_soft: hex(0xEEF0FA),
    border_strong: hex(0xD2D7EE),
    text: hex(0x1A1C3B),
    text2: hex(0x575C7E),
    text3: hex(0x6B7094),
    accent: hex(0x5B47F5),
    accent_fill: hex(0x5B47F5),
    accent_soft: hex(0xEEEAFF),
    accent_dark: hex(0x3A28C9),
    nav: hex(0xFFFFFF),
    nav_active: hex(0xEEEAFF),
    nav_text: hex(0x3B3F61),
    nav_card: hex(0xF5F2FF),
    cell_free: hex(0xE6E9F6),
    cell_approved: hex(0x43C48A),
    cell_unknown: hex(0xF5A524),
    cell_refused: hex(0xE8365A),
    cell_offline: hex(0xB9C0DC),
};

const DARK: Pal = Pal {
    dark: true,
    canvas: hex(0x12131F),
    surface: hex(0x1B1C2B),
    subtle: hex(0x222336),
    hover: hex(0x2A2B42),
    border: hex(0x2F3149),
    border_soft: hex(0x26283C),
    border_strong: hex(0x3B3E5C),
    text: hex(0xECEDFA),
    text2: hex(0xB4B7D3),
    text3: hex(0x8B8FB0),
    accent: hex(0x8475F7),
    accent_fill: hex(0x6A58F6),
    accent_soft: hex(0x292657),
    accent_dark: hex(0xC3BBFC),
    nav: hex(0x171826),
    nav_active: hex(0x28245A),
    nav_text: hex(0xC9CBE4),
    nav_card: hex(0x222336),
    cell_free: hex(0x2A2B42),
    cell_approved: hex(0x2FA871),
    cell_unknown: hex(0xF5A524),
    cell_refused: hex(0xFF5C7A),
    cell_offline: hex(0x4A4E70),
};

static PAL: RwLock<Pal> = RwLock::new(LIGHT);

pub fn pal() -> Pal {
    PAL.read().map_or(LIGHT, |p| *p)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Good,
    Warning,
    Bad,
    Neutral,
}

impl Tone {
    /// Background and text.
    pub fn colors(self) -> (Color32, Color32) {
        self.colors_of(&pal())
    }

    /// The same for other colours than those of the window.
    pub fn colors_of(self, p: &Pal) -> (Color32, Color32) {
        match (self, p.dark) {
            (Tone::Good, false) => (hex(0xDCF7E9), hex(0x0B7A47)),
            (Tone::Good, true) => (hex(0x123A2A), hex(0x5FE0A0)),
            (Tone::Warning, false) => (hex(0xFFF0D4), hex(0x8F4E00)),
            (Tone::Warning, true) => (hex(0x3D2E10), hex(0xFFC266)),
            (Tone::Bad, false) => (hex(0xFFE3E7), hex(0xC0183A)),
            (Tone::Bad, true) => (hex(0x3F1622), hex(0xFF7A93)),
            (Tone::Neutral, false) => (hex(0xEFF1F8), hex(0x4B5072)),
            (Tone::Neutral, true) => (hex(0x2A2C40), hex(0xB4B7D3)),
        }
    }
}

/// Tiles of the sidebar: background and icon.
#[derive(Clone, Copy)]
pub enum Tile {
    Violet,
    Blue,
    Yellow,
    Pink,
    Grey,
    Teal,
    Green,
    Orange,
    Lime,
    Magenta,
    Cyan,
}

impl Tile {
    pub fn colors(self) -> (Color32, Color32) {
        let (light, dark) = match self {
            Tile::Violet => ((0xEEEAFF, 0x5B47F5), (0x262254, 0x8475F7)),
            Tile::Blue => ((0xE1EDFF, 0x2563EB), (0x1A2951, 0x5C8AF0)),
            Tile::Yellow => ((0xFFF2D6, 0xD98A00), (0x42311E, 0xE2A740)),
            Tile::Pink => ((0xFFE6EA, 0xE11D48), (0x43192D, 0xE85676)),
            Tile::Grey => ((0xEEF0F6, 0x5B6283), (0x26283A, 0x8489A2)),
            Tile::Teal => ((0xDDF7F1, 0x0F9488), (0x13343B, 0x3FB5AA)),
            Tile::Green => ((0xDFF6E6, 0x15803D), (0x17362B, 0x4DBB74)),
            Tile::Orange => ((0xFFEBDD, 0xEA6A0C), (0x43291C, 0xF08A3C)),
            Tile::Lime => ((0xEBF7CE, 0x5F8A0B), (0x2F3A17, 0x9BC53D)),
            Tile::Magenta => ((0xFBE6F8, 0xA8259A), (0x3D1B39, 0xF19BE6)),
            Tile::Cyan => ((0xDFF3FE, 0x0277B5), (0x12324A, 0x5CB8EA)),
        };
        let (bg, fg) = if pal().dark { dark } else { light };
        (hex(bg), hex(fg))
    }
}

/// The colours of the lines in a chart. Their names are in the table below it.
pub fn line_color(place: usize) -> Color32 {
    const LIGHT: [u32; 6] = [0x5B47F5, 0xEA6A0C, 0x0F9488, 0xBE185D, 0x0369A1, 0x5F8A0B];
    const DARK: [u32; 6] = [0x8475F7, 0xF08A3C, 0x3FB5AA, 0xE85FA0, 0x4BA3DB, 0x9BC53D];
    hex(if pal().dark { DARK } else { LIGHT }[place % 6])
}

// Fonts. They come from Windows, so nothing is downloaded or bundled.

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install_fonts(ctx: &egui::Context) {
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    let folder = std::path::PathBuf::from(windows).join("Fonts");
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let sets = [
        ("regular", FontFamily::Proportional, ["segoeui.ttf", "segoeui.ttf"]),
        ("semi", FontFamily::Name("semi".into()), ["seguisb.ttf", "segoeuib.ttf"]),
        ("bold", FontFamily::Name("bold".into()), ["segoeuib.ttf", "seguisb.ttf"]),
        ("mono", FontFamily::Monospace, ["CascadiaMono.ttf", "consola.ttf"]),
    ];
    for (name, family, files) in sets {
        let mut list = fallback.clone();
        if let Some(bytes) = files.iter().find_map(|f| std::fs::read(folder.join(f)).ok()) {
            // Segoe UI sits a little low in its line and the monospace letters a little high.
            let y_offset_factor = if name == "mono" { 0.12 } else { -0.06 };
            let tweak = egui::FontTweak { y_offset_factor, ..Default::default() };
            let data = egui::FontData::from_owned(bytes).tweak(tweak);
            fonts.font_data.insert(name.into(), data.into());
            list.insert(0, name.into());
        }
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = if dark { DARK } else { LIGHT };
    if let Ok(mut current) = PAL.write() {
        *current = p;
    }
    let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| {
        use egui::TextStyle as T;
        s.text_styles.insert(T::Small, regular(12.0));
        s.text_styles.insert(T::Body, regular(14.0));
        s.text_styles.insert(T::Button, regular(14.0));
        s.text_styles.insert(T::Heading, bold(24.0));
        s.text_styles.insert(T::Monospace, mono(13.0));
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size = vec2(36.0, CONTROL_H);
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = true;
        s.spacing.menu_margin = Margin::same(8);
        // Long lists limit their own height; the usual 400 would cut them.
        s.spacing.default_area_size.y = 1000.0;
        s.interaction.selectable_labels = false;

        let v = &mut s.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.canvas;
        v.window_fill = p.surface;
        v.extreme_bg_color = p.surface;
        v.faint_bg_color = p.subtle;
        v.override_text_color = Some(p.text);
        v.selection.bg_fill = p.accent_soft;
        v.selection.stroke = Stroke::new(1.0_f32, p.accent);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(12);
        v.window_stroke = Stroke::new(1.0_f32, p.border);
        let shadow = |y, blur, alpha| Shadow {
            offset: [0, y],
            blur,
            spread: 0,
            color: Color32::from_black_alpha(alpha),
        };
        v.window_shadow = shadow(12, 36, if dark { 120 } else { 40 });
        v.popup_shadow = shadow(6, 18, if dark { 100 } else { 28 });
        v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent);
        let w = &mut v.widgets;
        let looks = [
            (&mut w.noninteractive, p.surface, p.border, p.text),
            (&mut w.inactive, p.surface, p.border_strong, p.text),
            (&mut w.hovered, p.hover, p.accent, p.text),
            (&mut w.active, p.accent_soft, p.accent, p.accent_dark),
        ];
        for (look, fill, line, text) in looks {
            look.bg_fill = fill;
            look.weak_bg_fill = fill;
            look.bg_stroke = Stroke::new(1.0_f32, line);
            look.fg_stroke = Stroke::new(1.0_f32, text);
            look.corner_radius = CornerRadius::same(RADIUS);
            look.expansion = 0.0;
        }
        w.open = w.hovered;
    });
}

// Painting

pub fn icon(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let scale = size / 16.0;
    let origin = center - vec2(size, size) / 2.0;
    let stroke = Stroke::new(1.33 * scale, color);
    for line in icon {
        let at = |p: &[f32; 2]| origin + vec2(p[0], p[1]) * scale;
        let is_dot = line.len() == 2 && (line[0][0] - line[1][0]).abs() < 0.1;
        if is_dot && line[0][1] == line[1][1] {
            painter.circle_filled(at(&line[0]), 0.85 * scale, color);
        } else {
            painter.add(Shape::line(line.iter().map(at).collect(), stroke));
        }
    }
}

/// One line of text, cut with "…" when it is wider than `width`. Returns where it was painted.
pub fn text(
    painter: &Painter,
    left_center: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = painter.layout_job(job);
    let rect = Align2::LEFT_CENTER.anchor_size(left_center, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

pub fn width_of(ui: &Ui, text: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font, Color32::BLACK).size().x
}

pub fn label(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(color)))
}

pub fn title(ui: &mut Ui, text: &str) {
    label(ui, text, bold(25.0), pal().text);
}

pub fn h2(ui: &mut Ui, text: &str) {
    label(ui, text, semi(16.0), pal().text);
}

pub fn note(ui: &mut Ui, text: &str) {
    // Columns stretch their lines; words must keep their distance.
    ui.vertical(|ui| label(ui, text, regular(13.0), pal().text2));
}

/// The label above a field.
pub fn field_label(ui: &mut Ui, text: &str) {
    label(ui, text, semi(12.0), pal().text2);
}

pub fn card() -> Frame {
    let p = pal();
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(18, 16))
}

/// Paints a card and returns the area inside its border.
pub fn card_at(painter: &Painter, rect: Rect) -> Rect {
    let p = pal();
    let line = Stroke::new(1.0_f32, p.border);
    painter.rect(rect, CornerRadius::same(14), p.surface, line, StrokeKind::Inside);
    rect.shrink(1.0)
}

/// Puts contents into a part of the window, from the top down.
pub fn at<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = egui::Layout::top_down(egui::Align::Min);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.expand(1.0).intersect(ui.clip_rect()));
    add(&mut child)
}

/// The scrolled part of a screen. The scroll bar is in the margin, so it never covers a card.
pub fn page(ui: &mut Ui, rect: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    at(ui, rect.with_max_x(rect.right() + 16.0), |ui| {
        let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink(false);
        area.show(ui, |ui| {
            ui.set_max_width(rect.width());
            add(ui);
        });
    });
}

/// The same from the right to the left, for buttons at the end of a line.
pub fn at_right<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout)))
}

pub fn icon_tile(painter: &Painter, rect: Rect, ic: Icon, (bg, fg): (Color32, Color32)) {
    painter.rect_filled(rect, CornerRadius::same((rect.width() * 0.28) as u8), bg);
    icon(painter, ic, rect.center(), (rect.width() * 0.5).round(), fg);
}

// Controls

/// A small icon that can be clicked, such as "copy" at the end of a value.
pub fn icon_button(ui: &mut Ui, center: Pos2, id: egui::Id, ic: Icon, hint: &str) -> Response {
    let rect = Rect::from_center_size(center, vec2(24.0, 24.0));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, hint));
    let hot = response.hovered() || response.has_focus();
    if hot {
        ui.painter().rect_filled(rect, CornerRadius::same(RADIUS), pal().hover);
    }
    icon(ui.painter(), ic, center, 16.0, if hot { pal().accent } else { pal().text2 });
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Soft,
    Danger,
}

/// A button as in Figma, with an optional icon. The label is cut when there is no room.
pub struct Button<'a> {
    kind: Kind,
    label: &'a str,
    icon: Option<Icon>,
    width: Option<f32>,
}

pub fn button(kind: Kind, label: &str) -> Button<'_> {
    Button { kind, label, icon: None, width: None }
}

impl Button<'_> {
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The room for the icon and the gap behind it.
    fn icon_width(&self) -> f32 {
        match (self.icon.is_some(), self.label.is_empty()) {
            (false, _) => 0.0,
            (true, false) => 22.0,
            (true, true) => 14.0,
        }
    }

    /// The width with everything readable.
    pub fn natural_width(&self, ui: &Ui) -> f32 {
        let icon_w = self.icon_width();
        width_of(ui, self.label, semi(13.5)).ceil() + icon_w + 24.0
    }
}

impl egui::Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = pal();
        let icon_w = self.icon_width();
        let natural = self.natural_width(ui);
        let size = vec2(self.width.unwrap_or(natural), CONTROL_H);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, self.label));
        let hot = response.hovered() || response.has_focus();
        let (danger, danger_text) = Tone::Bad.colors();
        let (fill, line, color) = match self.kind {
            Kind::Primary => (p.accent_fill, p.accent_fill, Color32::WHITE),
            Kind::Secondary => (p.surface, p.border_strong, p.text),
            Kind::Soft => (p.hover, p.hover, p.text),
            Kind::Danger => (danger, danger, danger_text),
        };
        let fill = match (hot, self.kind) {
            (false, _) => fill,
            (true, Kind::Secondary) => p.hover,
            (true, Kind::Primary) => fill.lerp_to_gamma(Color32::BLACK, 0.12),
            (true, _) => fill.lerp_to_gamma(color, 0.08),
        };
        // Egui itself makes disabled controls pale.
        let painter = ui.painter();
        let round = CornerRadius::same(RADIUS);
        let line = if hot && self.kind == Kind::Secondary { p.accent } else { line };
        painter.rect(rect, round, fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
        let room = rect.width() - 16.0 - icon_w;
        let text_w = (natural - icon_w - 24.0).min(room);
        let mut x = rect.center().x - (text_w + icon_w) / 2.0;
        if let Some(ic) = self.icon {
            icon(painter, ic, pos2(x + 7.0, rect.center().y), 15.0, color);
            x += icon_w;
        }
        let at = pos2(x, rect.center().y);
        text(painter, at, text_w + 1.0, self.label, semi(13.5), color);
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

pub fn input<'a>(value: &'a mut String, hint: &str, width: f32) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(value)
        .hint_text(egui::RichText::new(hint).color(pal().text3))
        .margin(FIELD_PAD)
        .min_size(vec2(0.0, CONTROL_H))
        .vertical_align(egui::Align::Center)
        .desired_width(width - FIELD_PAD.sum().x)
}

/// A field for addresses and numbers.
pub fn code_input<'a>(value: &'a mut String, hint: &str, width: f32) -> egui::TextEdit<'a> {
    input(value, hint, width).font(egui::TextStyle::Monospace)
}

/// The room around the text in a field for a password: an eye stands at the right.
pub const SECRET_PAD: Margin = Margin { right: 34, ..FIELD_PAD };

/// A field for a password, with room for an eye at its right end.
pub fn secret_input<'a>(value: &'a mut String, width: f32, hide: bool) -> egui::TextEdit<'a> {
    let font = if hide { egui::TextStyle::Body } else { egui::TextStyle::Monospace };
    let field = input(value, "", width).margin(SECRET_PAD).password(hide).font(font);
    field.desired_width(width - SECRET_PAD.sum().x)
}

/// A number the user types. It changes only when the text is a number in the range.
pub fn number(
    ui: &mut Ui,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    width: f32,
) -> bool {
    let drag = egui::DragValue::new(value).range(range).update_while_editing(false);
    ui.style_mut().override_font_id = Some(mono(13.0));
    let changed = ui.add_sized(vec2(width, CONTROL_H), drag).changed();
    ui.style_mut().override_font_id = None;
    changed
}

/// Two or more views of one screen, at the right end of `rect`.
pub fn views<T: PartialEq + Copy>(ui: &mut Ui, rect: Rect, value: &mut T, items: &[(T, &str)]) {
    let p = pal();
    let font = semi(13.5);
    let widths: Vec<f32> =
        items.iter().map(|(_, label)| width_of(ui, label, font.clone()).ceil() + 24.0).collect();
    let size = vec2(widths.iter().sum::<f32>() + 6.0, 34.0);
    let all = Align2::RIGHT_CENTER.anchor_size(rect.right_center(), size);
    ui.painter().rect_filled(all, CornerRadius::same(8), p.hover);
    let mut x = all.left() + 3.0;
    for ((item, label), width) in items.iter().zip(widths) {
        let part = Rect::from_min_size(pos2(x, all.top() + 3.0), vec2(width, 28.0));
        x += width;
        let on = *value == *item;
        let response = ui.interact(part, ui.id().with(("view", *label)), Sense::click());
        response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, *label));
        let color = if on || response.hovered() { p.accent_dark } else { p.text2 };
        if on {
            ui.painter().rect_filled(part, CornerRadius::same(6), p.surface);
        }
        let at = part.left_center() + vec2(12.0, 0.0);
        text(ui.painter(), at, width, label, font.clone(), color);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *value = *item;
        }
    }
}

/// Buttons of which one is chosen.
pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let before = *value;
    for (item, label) in items {
        if chip(ui, label, None, *value == *item).clicked() {
            *value = *item;
        }
    }
    *value != before
}

/// A filter or one of several choices, with an optional number.
pub fn chip(ui: &mut Ui, label: &str, count: Option<usize>, on: bool) -> Response {
    let p = pal();
    let count = count.map(|n| n.to_string()).unwrap_or_default();
    let label_w = width_of(ui, label, semi(13.0)).ceil();
    let count_w = if count.is_empty() { 0.0 } else { width_of(ui, &count, mono(12.0)) + 6.0 };
    let size = vec2(label_w + count_w + 20.0, CONTROL_H);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, enabled, on, label));
    let (fill, line, color) = match on {
        true => (p.accent_soft, p.accent, p.accent_dark),
        false if response.hovered() => (p.hover, p.accent, p.text2),
        false => (p.surface, p.border, p.text2),
    };
    let painter = ui.painter();
    let round = CornerRadius::same(RADIUS);
    painter.rect(rect, round, fill, Stroke::new(1.0_f32, line), StrokeKind::Inside);
    let at = pos2(rect.left() + 10.0, rect.center().y);
    text(painter, at, label_w + 1.0, label, semi(13.0), color);
    if !count.is_empty() {
        let at = at + vec2(label_w + 6.0, 0.0);
        text(painter, at, count_w, &count, mono(12.0), if on { color } else { p.text3 });
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A coloured dot and text. State is never shown by colour alone.
pub fn badge_at(painter: &Painter, left_center: Pos2, room: f32, label: &str, tone: Tone) -> f32 {
    let (bg, fg) = tone.colors();
    let galley = painter.layout_no_wrap(label.to_owned(), semi(12.0), fg);
    let width = (galley.size().x + 26.0).min(room);
    let rect = Rect::from_min_size(left_center - vec2(0.0, 10.0), vec2(width, 20.0));
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    painter.circle_filled(left_center + vec2(10.0, 0.0), 2.5, fg);
    text(painter, left_center + vec2(17.0, 0.0), width - 22.0, label, semi(12.0), fg);
    width
}

pub fn badge(ui: &mut Ui, label: &str, tone: Tone) {
    let width = width_of(ui, label, semi(12.0)) + 26.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, label));
    badge_at(ui.painter(), rect.left_center(), width, label, tone);
}

pub fn state_badge(state: State) -> (&'static str, Tone) {
    use crate::i18n::tr;
    match state {
        State::Approved => (tr("Đã duyệt", "Approved"), Tone::Good),
        State::Unknown => (tr("Chưa xác định", "Unknown"), Tone::Warning),
        State::NotAllowed => (tr("Không được phép", "Not allowed"), Tone::Bad),
    }
}

pub fn check_at(ui: &mut Ui, rect: Rect, id: egui::Id, value: &mut bool) -> Response {
    let p = pal();
    let mut response = ui.interact(rect, id, Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let on = *value;
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, ""));
    let square = Rect::from_center_size(rect.center(), vec2(16.0, 16.0));
    let line = if on || response.hovered() { p.accent } else { p.border_strong };
    let fill = if on { p.accent_fill } else { p.surface };
    let (round, line) = (CornerRadius::same(4), Stroke::new(1.0_f32, line));
    ui.painter().rect(square, round, fill, line, StrokeKind::Inside);
    if on {
        icon(ui.painter(), icons::CHECK, square.center(), 13.0, Color32::WHITE);
    }
    response
}

/// A box to tick with its text; both can be clicked.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str) {
    let size = vec2(width_of(ui, label, regular(13.5)) + 26.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let square = Rect::from_min_size(rect.min, vec2(16.0, 24.0));
    check_at(ui, square, response.id.with("tick"), value);
    if ui.interact(rect.with_min_x(square.right()), response.id, Sense::click()).clicked() {
        *value = !*value;
    }
    let at = rect.left_center() + vec2(26.0, 0.0);
    text(ui.painter(), at, size.x, label, regular(13.5), pal().text);
}

pub fn toggle(ui: &mut Ui, value: &mut bool) -> Response {
    let p = pal();
    let (rect, mut response) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let on = *value;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, ""));
    let t = ui.ctx().animate_bool_responsive(response.id, on);
    let fill = p.border_strong.lerp_to_gamma(p.accent_fill, t);
    ui.painter().rect_filled(rect, CornerRadius::same(11), fill);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A list that opens. Returns what the user picks, also when it is the value it has.
pub fn select<T: PartialEq + Copy>(
    ui: &mut Ui,
    id: &str,
    width: f32,
    value: T,
    items: &[(T, String)],
) -> Option<T> {
    let mut picked = None;
    let shown = items.iter().find(|(v, _)| *v == value).map_or("", |(_, label)| label.as_str());
    select_box(id, width, shown).show_ui(ui, |ui| {
        for (item, label) in items {
            if ui.selectable_label(value == *item, label).clicked() {
                picked = Some(*item);
            }
        }
    });
    picked
}

fn select_box(id: &str, width: f32, shown: &str) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id).width(width).selected_text(shown).icon(
        |ui, rect, look, _, _| {
            icon(ui.painter(), icons::DOWN, rect.center(), 14.0, look.fg_stroke.color);
        },
    )
}

/// A long list that opens, with lines like those of a menu. It uses the room below, or above when
/// that is too small, and scrolls when both are.
pub fn select_menu(ui: &mut Ui, id: &str, width: f32, shown: &str, add: impl FnOnce(&mut Ui)) {
    menu_box(ui, select_box(id, width, shown), width, add);
}

/// The same, but it stays open after a click inside, for a search field and several choices.
pub fn stay_menu(ui: &mut Ui, id: &str, width: f32, shown: &str, add: impl FnOnce(&mut Ui)) {
    let stay = egui::PopupCloseBehavior::CloseOnClickOutside;
    menu_box(ui, select_box(id, width, shown).close_behavior(stay), width, add);
}

fn menu_box(ui: &mut Ui, list: egui::ComboBox, width: f32, add: impl FnOnce(&mut Ui)) {
    let top = ui.next_widget_position().y;
    let screen = ui.ctx().screen_rect();
    // The list has an edge of 9 points on each side. egui opens it upwards unless one more line
    // fits below; the buttons of the window, in the title bar, are painted above every list.
    let below = screen.bottom() - top - 2.0 * CONTROL_H - 42.0;
    let above = top - screen.top() - crate::titlebar::HEIGHT - 26.0;
    let room = if below < 300.0 { above } else { below };
    // The last line that can be seen is cut in half, which tells that more lines follow. The
    // first entry and the line below it take 55.
    let lines = ((room.max(200.0) - 55.0) / 36.0 - 0.5).floor() + 0.5;
    let room = 55.0 + lines * 36.0;
    list.height(room).show_ui(ui, |ui| {
        ui.set_width(width - 18.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// A line of a menu, with an optional second line below its name.
pub struct MenuItem<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub below: &'a str,
    /// The second line is an address.
    pub code: bool,
    pub on: bool,
    /// Text at the right end.
    pub end: &'a str,
}

impl<'a> MenuItem<'a> {
    pub fn new(icon: Icon, label: &'a str, below: &'a str) -> Self {
        Self { icon, label, below, code: false, on: false, end: "" }
    }
}

impl egui::Widget for MenuItem<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = pal();
        let height = if self.below.is_empty() { 36.0 } else { 46.0 };
        let size = vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, self.label));
        let fill = match self.on {
            true => p.accent_soft,
            false if response.hovered() && enabled => p.hover,
            false => Color32::TRANSPARENT,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(8), fill);
        let color = if self.on { p.accent } else { p.text2 };
        icon(painter, self.icon, rect.left_center() + vec2(18.0, 0.0), 16.0, color);
        let end_w = match self.end {
            "" => 0.0,
            end => {
                let w = width_of(ui, end, semi(12.0));
                let at = rect.right_center() - vec2(w + 10.0, 0.0);
                text(painter, at, w + 1.0, end, semi(12.0), Tone::Good.colors().1);
                w + 12.0
            }
        };
        let room = rect.width() - 46.0 - end_w;
        let at = rect.left_center() + vec2(36.0, 0.0);
        if self.below.is_empty() {
            text(painter, at, room, self.label, semi(13.0), p.text);
        } else {
            let font = if self.code { mono(11.5) } else { regular(12.0) };
            text(painter, at - vec2(0.0, 9.0), room, self.label, semi(13.0), p.text);
            text(painter, at + vec2(0.0, 9.0), room, self.below, font, p.text2);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

pub fn menu_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    let line = Stroke::new(1.0_f32, pal().border_soft);
    ui.painter().hline(rect.x_range(), rect.center().y, line);
}

pub fn nav_item(
    ui: &mut Ui,
    ic: Icon,
    tile: Tile,
    label: &str,
    on: bool,
    count: usize,
) -> Response {
    let p = pal();
    let size = vec2(ui.available_width(), 42.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, label));
    let painter = ui.painter();
    let fill = match on {
        true => p.nav_active,
        false if response.hovered() => p.hover,
        false => Color32::TRANSPARENT,
    };
    painter.rect_filled(rect, CornerRadius::same(10), fill);
    let left = rect.left_center();
    let tile_rect = Rect::from_center_size(left + vec2(21.0, 0.0), vec2(28.0, 28.0));
    icon_tile(painter, tile_rect, ic, tile.colors());
    let color = if on { p.accent_dark } else { p.nav_text };
    text(painter, left + vec2(45.0, 0.0), size.x - 90.0, label, semi(13.5), color);
    if count > 0 {
        let (bg, fg) = Tone::Warning.colors();
        let galley = painter.layout_no_wrap(count.to_string(), semi(12.0), fg);
        let size = vec2((galley.size().x + 12.0).max(22.0), 20.0);
        let pill = Rect::from_center_size(rect.right_center() - vec2(22.0, 0.0), size);
        painter.rect_filled(pill, CornerRadius::same(10), bg);
        painter.galley(pill.center() - galley.size() / 2.0, galley, fg);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// Tables

/// The width of a column: at least this, plus a share of what is left.
#[derive(Clone, Copy)]
pub struct Column<'a> {
    pub title: &'a str,
    pub min: f32,
    pub share: f32,
}

pub const ROW_H: f32 = 40.0;
pub const HEAD_H: f32 = 36.0;
pub const TABLE_FOOT: f32 = 8.0;
const CELL_GAP: f32 = 12.0;

/// The place of a box to tick in the head of a table whose first column has such boxes.
pub fn head_tick(rect: Rect) -> Rect {
    Rect::from_center_size(rect.min + vec2(23.0, HEAD_H / 2.0), vec2(26.0, 28.0))
}

/// Left edge and width of every column.
fn cells(left: f32, width: f32, columns: &[Column]) -> Vec<(f32, f32)> {
    let gaps = CELL_GAP * columns.len().saturating_sub(1) as f32;
    let min: f32 = columns.iter().map(|c| c.min).sum();
    let shares: f32 = columns.iter().map(|c| c.share).sum::<f32>().max(0.01);
    let rest = (width - 28.0 - gaps - min).max(0.0);
    let mut x = left + 14.0;
    let place = |c: &Column| {
        let w = c.min + rest * c.share / shares;
        let cell = (x, w);
        x += w + CELL_GAP;
        cell
    };
    columns.iter().map(place).collect()
}

/// One row while it is painted.
pub struct RowUi<'a> {
    pub ui: &'a mut Ui,
    pub rect: Rect,
    cells: &'a [(f32, f32)],
}

impl RowUi<'_> {
    /// The left middle and the width of a cell.
    pub fn cell(&self, column: usize) -> (Pos2, f32) {
        let (x, w) = self.cells[column];
        (pos2(x, self.rect.center().y), w)
    }

    pub fn text(&self, column: usize, value: &str, font: FontId, color: Color32) {
        let (at, w) = self.cell(column);
        text(self.ui.painter(), at, w, value, font, color);
    }

    /// A type with its icon, and at the right how sure it is.
    pub fn kind(&self, column: usize, ic: Icon, value: &str, basis: Option<Basis>) {
        let (at, w) = self.cell(column);
        let painter = self.ui.painter();
        let p = pal();
        icon(painter, ic, at + vec2(8.0, 0.0), 16.0, p.text2);
        let color = if basis.is_some() { p.text } else { p.text2 };
        let room = w - if basis.is_some() { 24.0 + BARS_W + 6.0 } else { 24.0 };
        text(painter, at + vec2(24.0, 0.0), room, value, regular(13.0), color);
        if let Some(basis) = basis {
            mark(painter, at + vec2(w - BARS_W, 0.0), basis);
        }
    }

    pub fn badge(&self, column: usize, label: &str, tone: Tone) {
        let (at, w) = self.cell(column);
        badge_at(self.ui.painter(), at, w, label, tone);
    }
}

/// A table that fills `rect` and paints only the rows that can be seen. Returns the clicked row.
/// Leave [`TABLE_FOOT`] free below it, so that the rows do not cover the round corners of the card.
pub fn table<K: std::hash::Hash>(
    ui: &mut Ui,
    rect: Rect,
    (id, columns, rows, row_h): (&str, &[Column], usize, f32),
    // What a row stands for. Its menu stays with it when rows are added above.
    key: impl Fn(usize) -> K,
    selected: impl Fn(usize) -> bool,
    mut paint: impl FnMut(&mut RowUi, usize),
    mut menu: impl FnMut(&mut Ui, usize),
) -> Option<usize> {
    let p = pal();
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let round = CornerRadius { nw: 13, ne: 13, sw: 0, se: 0 };
    ui.painter().rect_filled(head, round, p.subtle);
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, p.border));
    let cells = cells(rect.left(), rect.width(), columns);
    for (column, (x, w)) in columns.iter().zip(&cells) {
        let at = pos2(*x, head.center().y);
        text(ui.painter(), at, *w, &column.title.to_uppercase(), semi(11.0), p.text3);
    }
    let body = Rect::from_min_max(head.left_bottom() + vec2(0.0, 1.0), rect.max);
    let mut clicked = None;
    at(ui, body, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]);
        area.show_rows(ui, row_h, rows, |ui, range| {
            for i in range {
                let size = vec2(ui.available_width(), row_h);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let response = ui.interact(rect, egui::Id::new((id, key(i))), Sense::click());
                let fill = match selected(i) {
                    true => p.accent_soft,
                    false if response.hovered() => p.subtle,
                    false => p.surface,
                };
                ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
                let line = Stroke::new(1.0_f32, p.border_soft);
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, line);
                paint(&mut RowUi { ui, rect, cells: &cells }, i);
                if response.clicked() {
                    clicked = Some(i);
                }
                response.context_menu(|ui| {
                    ui.set_width(270.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    menu(ui, i);
                });
            }
        });
    });
    clicked
}

/// A line of the details: what it is on the left, the value on the right.
pub fn fact(ui: &mut Ui, name: &str, value: &str, is_code: bool) {
    fact_with(ui, name, value, is_code, 0.0);
}

/// A fact with free room at the right of its value. Returns where that room starts.
pub fn fact_with(ui: &mut Ui, name: &str, value: &str, is_code: bool, free: f32) -> Pos2 {
    let p = pal();
    let size = vec2(ui.available_width(), 26.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let left = rect.left_center();
    text(ui.painter(), left, 104.0, name, regular(13.0), p.text2);
    let font = if is_code { mono(12.5) } else { semi(13.0) };
    let room = size.x - 116.0 - free;
    let painted = text(ui.painter(), left + vec2(116.0, 0.0), room, value, font, p.text);
    if painted.width() > room - 14.0 {
        response.on_hover_text(value);
    }
    pos2(painted.right() + 12.0, left.y)
}

const BARS_W: f32 = 13.0;

/// Three bars that show how sure something is.
fn bars(painter: &Painter, left_center: Pos2, sure: Confidence) {
    let full = 1 + sure as usize;
    let bottom = left_center.y + 5.5;
    for (i, height) in [5.0, 8.0, 11.0].into_iter().enumerate() {
        let x = left_center.x + 5.0 * i as f32;
        let bar = Rect::from_min_max(pos2(x, bottom - height), pos2(x + 3.0, bottom));
        let color = if i < full { pal().accent } else { pal().border_strong };
        painter.rect_filled(bar, CornerRadius::same(1), color);
    }
}

/// Where a type comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    Found(Confidence),
    /// The user chose it.
    Chosen,
}

/// The bars, or a pencil for what the user chose.
fn mark(painter: &Painter, left_center: Pos2, basis: Basis) {
    match basis {
        Basis::Found(sure) => bars(painter, left_center, sure),
        Basis::Chosen => {
            let at = left_center + vec2(BARS_W / 2.0, 0.0);
            icon(painter, icons::EDIT, at, BARS_W, pal().text2);
        }
    }
}

/// The mark with its meaning in words.
pub fn sureness(ui: &Ui, left_center: Pos2, basis: Basis, words: &str) {
    mark(ui.painter(), left_center, basis);
    let at = left_center + vec2(BARS_W + 6.0, 0.0);
    text(ui.painter(), at, 100.0, words, regular(12.0), pal().text2);
}

/// The room that [`sureness`] needs.
pub fn sureness_width(ui: &Ui, words: &str) -> f32 {
    BARS_W + 6.0 + width_of(ui, words, regular(12.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fill_the_table_and_never_shrink_below_their_minimum() {
        let col = |min, share| Column { title: "", min, share };
        let all = [col(100.0, 0.0), col(100.0, 1.0), col(100.0, 3.0)];
        let wide = cells(0.0, 752.0, &all);
        assert_eq!(wide, [(14.0, 100.0), (126.0, 200.0), (338.0, 400.0)]);
        let narrow = cells(0.0, 200.0, &all);
        assert!(narrow.iter().all(|(_, w)| *w == 100.0));
    }
}
