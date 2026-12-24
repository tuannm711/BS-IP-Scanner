//! Questions that must be answered before the app goes on.

use crate::app::{App, Dialog, Screen};
use crate::i18n::tr;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::mac::Mac;
use eframe::egui::{
    self, vec2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui,
};
use std::net::Ipv4Addr;

enum Answer {
    Cancel,
    ScanAnyway,
    OtherSite(i64),
    NewSite,
}

/// A card in the middle, with everything behind it darkened. Escape closes it.
fn modal(ctx: &egui::Context, id: &'static str, add: impl FnOnce(&mut Ui)) -> bool {
    let p = pal();
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(28));
    let shade = Color32::from_rgba_unmultiplied(0x1A, 0x1C, 0x3B, 0x73);
    let modal = egui::Modal::new(id.into()).frame(frame).backdrop_color(shade);
    let response = modal.show(ctx, |ui| {
        ui.set_width(504.0);
        ui.spacing_mut().item_spacing.y = 16.0;
        add(ui);
    });
    response.should_close()
}

fn head(ui: &mut Ui, icon: icons::Icon, tone: Tone, title: &str) {
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        theme::icon_tile(ui.painter(), tile, icon, tone.colors());
        ui.add_space(6.0);
        theme::h2(ui, title);
    });
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(Dialog::WrongSite { wanted, now, other }) = &app.dialog else { return };
    let p = pal();
    let site = app.sites.iter().find(|s| s.id == wanted.site);
    let other = other.and_then(|id| app.sites.iter().find(|s| s.id == id));
    let mut answer = None;
    let closed = modal(ctx, "wrong-site", |ui| {
        let name = site.map_or("", |s| &s.name);
        let title = trf!("Đây có vẻ không phải {}", "This does not look like {}", name);
        head(ui, icons::WARNING, Tone::Warning, &title);
        let text = tr(
            "Gateway của mạng này khác với gateway đã lưu. Nếu vẫn quét, thiết bị của hai nơi sẽ \
             lẫn vào nhau.",
            "The gateway of this network is not the one that was saved. If you scan anyway, the \
             devices of two places will mix.",
        );
        theme::label(ui, text, theme::regular(13.5), p.text2);
        let size = vec2(ui.available_width(), 80.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let edge = Stroke::new(1.0_f32, p.border);
        ui.painter().rect_stroke(rect, CornerRadius::same(10), edge, StrokeKind::Inside);
        ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, p.border_soft));
        let row = |y: f32, label: &str, ip: Option<Ipv4Addr>, mac: Option<Mac>, color| {
            let at = Rect::from_min_size(rect.min + vec2(14.0, y), vec2(10.0, 40.0));
            let at = at.left_center();
            let ip = ip.map(|ip| ip.to_string()).unwrap_or_default();
            let mac = mac.map(|m| m.to_string()).unwrap_or_default();
            theme::text(ui.painter(), at, 90.0, label, theme::regular(13.0), p.text2);
            let at = at + vec2(102.0, 0.0);
            theme::text(ui.painter(), at, 130.0, &ip, theme::mono(12.5), p.text);
            let at = at + vec2(142.0, 0.0);
            theme::text(ui.painter(), at, 200.0, &mac, theme::mono(12.5), color);
        };
        let (ip, mac) = (site.and_then(|s| s.gateway_ip), site.and_then(|s| s.gateway_mac));
        row(0.0, tr("Đã lưu", "Saved"), ip, mac, p.text);
        let changed = Tone::Warning.colors().1;
        row(40.0, tr("Hiện tại", "Now"), now.adapter.gateway, now.gateway_mac, changed);
        let text = match other {
            Some(s) => {
                trf!("Gateway hiện tại trùng với {}.", "The gateway is the one of {}.", s.name)
            }
            None => tr(
                "Gateway hiện tại chưa có trong địa điểm nào.",
                "No site has this gateway yet.",
            )
            .into(),
        };
        theme::label(ui, &text, theme::semi(13.5), p.text);
        ui.horizontal(|ui| {
            if ui.add(theme::button(Kind::Secondary, tr("Huỷ", "Cancel"))).clicked() {
                answer = Some(Answer::Cancel);
            }
            let anyway = tr("Vẫn quét ở đây", "Scan anyway");
            if ui.add(theme::button(Kind::Secondary, anyway)).clicked() {
                answer = Some(Answer::ScanAnyway);
            }
            let (label, icon, then) = match other {
                Some(s) => (
                    trf!("Chuyển sang {}", "Go to {}", s.name),
                    icons::PLACE,
                    Answer::OtherSite(s.id),
                ),
                None => (
                    tr("Tạo địa điểm mới", "Create a new site").into(),
                    icons::ADD,
                    Answer::NewSite,
                ),
            };
            let button = theme::button(Kind::Primary, &label).icon(icon);
            if ui.add(button.width(ui.available_width())).clicked() {
                answer = Some(then);
            }
        });
    });
    if closed && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    let Some(answer) = answer else { return };
    let Some(Dialog::WrongSite { wanted, .. }) = app.dialog.take() else { return };
    match answer {
        Answer::Cancel => {}
        Answer::ScanAnyway => app.start_scan(wanted),
        Answer::OtherSite(id) => {
            app.open_site(id);
            app.go(Screen::Scan);
        }
        Answer::NewSite => app.go(Screen::Start),
    }
}
