//! Questions that must be answered before the app goes on. One is open at a time.

use super::{assess, infra, security, setup, tools, update};
use super::monitor::asks;
use super::scan::{explain, explain_ports};
use crate::app::{App, Dialog, Handled, Screen, Then, Wanted};
use crate::i18n::tr;
use crate::network::Connection;
use crate::settings::Ports;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, titlebar, trf};
use bsip_core::mac::Mac;
use bsip_core::site::{Range, Vlan};
use bsip_core::target::{is_block, is_internal, parse_ports, parse_targets};
use eframe::egui::{
    self, vec2, Color32, CornerRadius, Frame, Key, Margin, Rect, Sense, Stroke, StrokeKind, Ui,
};
use std::net::Ipv4Addr;
use std::path::PathBuf;

/// A card in the middle, with everything behind it darkened. True when the user presses Escape
/// or clicks beside it.
pub(in crate::screens) fn modal(
    ctx: &egui::Context,
    id: &'static str,
    add: impl FnOnce(&mut Ui),
) -> bool {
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

pub(in crate::screens) fn head(
    ui: &mut Ui,
    icon: icons::Icon,
    colors: (Color32, Color32),
    title: &str,
) {
    ui.horizontal(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        theme::icon_tile(ui.painter(), tile, icon, colors);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        let at = rect.left_center() + vec2(6.0, 0.0);
        theme::text(ui.painter(), at, rect.width() - 6.0, title, theme::semi(16.0), pal().text);
    });
}

pub(in crate::screens) fn violet() -> (Color32, Color32) {
    (pal().accent_soft, pal().accent)
}

pub(in crate::screens) fn say(ui: &mut Ui, text: &str) {
    theme::label(ui, text, theme::regular(13.5), pal().text2);
}

/// A field with its name above. The first one of a dialog gets the keyboard.
pub(in crate::screens) fn field(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    code: bool,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        theme::field_label(ui, label);
        let input = if code { theme::code_input } else { theme::input };
        let response = ui.add(input(value, hint, width));
        if ui.memory(|m| m.focused().is_none()) {
            response.request_focus();
        }
    });
}

pub(in crate::screens) struct Action<'a> {
    kind: Kind,
    label: &'a str,
    icon: Option<icons::Icon>,
    /// Shares the room that the others leave.
    fill: bool,
    enabled: bool,
}

pub(in crate::screens) fn action(kind: Kind, label: &str, fill: bool) -> Action<'_> {
    Action { kind, label, icon: None, fill, enabled: true }
}

impl<'a> Action<'a> {
    fn button(&self) -> theme::Button<'a> {
        let button = theme::button(self.kind, self.label);
        match self.icon {
            Some(icon) => button.icon(icon),
            None => button,
        }
    }
    pub(in crate::screens) fn icon(self, icon: icons::Icon) -> Self {
        Self { icon: Some(icon), ..self }
    }
    pub(in crate::screens) fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }
}

/// The buttons at the bottom. Enter means the last one when that is the primary one.
pub(in crate::screens) fn actions(ui: &mut Ui, list: &[Action]) -> Option<usize> {
    let widths: Vec<_> = list.iter().map(|a| a.button().natural_width(ui)).collect();
    let fixed: f32 = list.iter().zip(&widths).filter(|(a, _)| !a.fill).map(|(_, w)| w).sum();
    let fills = list.iter().filter(|a| a.fill).count().max(1) as f32;
    let gaps = 8.0 * (list.len() as f32 - 1.0);
    let share = (ui.available_width() - fixed - gaps) / fills;
    let mut clicked = None;
    ui.horizontal(|ui| {
        for (i, a) in list.iter().enumerate() {
            let width = if a.fill { share } else { widths[i] };
            if ui.add_enabled(a.enabled, a.button().width(width)).clicked() {
                clicked = Some(i);
            }
        }
    });
    let last = list.last().filter(|a| a.enabled && a.kind == Kind::Primary);
    let enter = last.is_some() && ui.input(|i| i.key_pressed(Key::Enter));
    clicked.or(enter.then(|| list.len() - 1))
}

pub(in crate::screens) fn problem(ui: &mut Ui, text: &str) {
    super::scan::hint_box(ui, Tone::Bad, Some(icons::ERROR), text);
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut dialog) = app.dialog.take() else { return };
    let keep = match &mut dialog {
        Dialog::WrongSite { wanted, now, other } => wrong_site(app, ctx, wanted, now, *other),
        Dialog::Ports { text } => ports(app, ctx, text),
        Dialog::Public { wanted, allowed } => public(app, ctx, wanted, allowed),
        Dialog::Range { index, range } => edit_range(app, ctx, *index, range),
        Dialog::Vlan { index, number, vlan } => edit_vlan(app, ctx, *index, number, vlan),
        Dialog::DeleteSite { site, typed } => delete_site(app, ctx, *site, typed),
        Dialog::Handle { what, title, note } => handle(app, ctx, what, title, note),
        Dialog::TurnOn { site, allowed } => asks::turn_on(app, ctx, site, allowed),
        Dialog::TurnOff { only, delete } => asks::turn_off(app, ctx, only, delete),
        Dialog::Watched(choice) => asks::watched(app, ctx, choice),
        Dialog::Schedule { index, form } => asks::schedule(app, ctx, *index, form),
        Dialog::Telegram(bot) => asks::telegram(app, ctx, bot),
        Dialog::Accesses => infra::asks::accesses(app, ctx),
        Dialog::Access(form) => infra::asks::access(app, ctx, form),
        Dialog::Answers => infra::asks::answers(app, ctx),
        Dialog::Record(joint) => infra::asks::record(app, ctx, joint),
        Dialog::ExportInfra(parts) => infra::export::ask(app, ctx, parts),
        Dialog::Check(wish) => security::asks::check(app, ctx, wish),
        Dialog::Checking => security::asks::checking(app, ctx),
        Dialog::AcceptRisk(risk) => security::asks::accept(app, ctx, risk),
        Dialog::DangerNote { issue, text } => security::asks::note(app, ctx, *issue, text),
        Dialog::Service { device, port } => security::asks::service(app, ctx, *device, *port),
        Dialog::FlawFile => security::file::show(app, ctx),
        Dialog::ExportSecurity(parts) => security::export::ask(app, ctx, parts),
        Dialog::Partner(other) => tools::asks::partner(app, ctx, other),
        Dialog::Waiting => tools::asks::waiting(app, ctx),
        Dialog::Internet { remember, then } => {
            tools::asks::internet(app, ctx, remember, then.as_deref())
        }
        Dialog::AllowServer { server, note } => {
            tools::asks::allow_server(app, ctx, *server, note)
        }
        Dialog::AddressRange { text } => tools::asks::address_range(app, ctx, text),
        Dialog::Firewall => tools::asks::firewall(app, ctx),
        Dialog::Assess(wish) => assess::asks::begin(app, ctx, wish),
        Dialog::Assessing => assess::asks::running(app, ctx),
        Dialog::Points => assess::asks::points(ctx),
        Dialog::LeaveOut { check, reason } => {
            assess::asks::leave_out(app, ctx, *check, reason)
        }
        Dialog::ExportAssessment(parts) => assess::export::ask(app, ctx, parts),
        Dialog::Update => update::show(app, ctx),
        Dialog::Updated => update::done(app, ctx),
        Dialog::Install { desktop } => setup::ask(app, ctx, desktop),
        Dialog::Installed => setup::installed(app, ctx),
        Dialog::RemoveBusy { stopping } => setup::busy(app, ctx, stopping),
        Dialog::Unsaved { then } => unsaved(app, ctx, *then),
        Dialog::Closing { stopping } => closing(app, ctx, stopping),
    };
    // An answer may have opened the next question.
    if keep && app.dialog.is_none() {
        app.dialog = Some(dialog);
    }
}

fn wrong_site(
    app: &mut App,
    ctx: &egui::Context,
    wanted: &Wanted,
    now: &Connection,
    other: Option<i64>,
) -> bool {
    let p = pal();
    let site = app.sites.iter().find(|s| s.id == wanted.site);
    let other = other.and_then(|id| app.sites.iter().find(|s| s.id == id));
    let mut answer = None;
    let closed = modal(ctx, "wrong-site", |ui| {
        let name = site.map_or("", |s| &s.name);
        let title = trf!("Đây có vẻ không phải {}", "This does not look like {}", name);
        head(ui, icons::WARNING, Tone::Warning.colors(), &title);
        say(
            ui,
            tr(
                "Gateway của mạng này khác với gateway đã lưu. Nếu vẫn quét, thiết bị của hai \
                 nơi sẽ lẫn vào nhau.",
                "The gateway of this network is not the one that was saved. If you scan anyway, \
                 the devices of two places will mix.",
            ),
        );
        let size = vec2(ui.available_width(), 80.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let edge = Stroke::new(1.0_f32, p.border);
        ui.painter().rect_stroke(rect, CornerRadius::same(10), edge, StrokeKind::Inside);
        let line = Stroke::new(1.0_f32, p.border_soft);
        ui.painter().hline(rect.x_range(), rect.center().y, line);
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
        let (label, icon) = match other {
            Some(s) => (trf!("Chuyển sang {}", "Go to {}", s.name), icons::PLACE),
            None => (tr("Tạo địa điểm mới", "Create a new site").to_string(), icons::ADD),
        };
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), false),
                action(Kind::Secondary, tr("Vẫn quét ở đây", "Scan anyway"), false),
                action(Kind::Primary, &label, true).icon(icon),
            ],
        );
    });
    let other = other.map(|s| s.id);
    match (answer, other) {
        (Some(1), _) => app.start_scan(wanted.clone()),
        (Some(2), Some(id)) => {
            app.open_site(id);
            app.go(Screen::Scan);
        }
        (Some(2), None) => app.go(Screen::Start),
        _ => {}
    }
    answer.is_none() && !closed
}

fn ports(app: &mut App, ctx: &egui::Context, text: &mut String) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "ports", |ui| {
        head(ui, icons::PULSE, violet(), tr("Cổng cần kiểm tra", "Ports to check"));
        let width = ui.available_width();
        field(ui, tr("Danh sách cổng", "Ports"), text, "22, 80, 443, 8000-8100", width, true);
        let list = parse_ports(text);
        match &list {
            Ok(list) => say(
                ui,
                &trf!(
                    "{} cổng. Dùng dấu phẩy để ngăn cách, dấu gạch ngang cho một dải.",
                    "{} ports. Use commas between them and a hyphen for a range.",
                    list.len()
                ),
            ),
            Err(e) => problem(ui, &explain_ports(e)),
        }
        let ready = list.is_ok_and(|l| !l.is_empty());
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), false),
                action(Kind::Secondary, tr("Về nhóm phổ biến", "Use common ports"), false),
                action(Kind::Primary, tr("Dùng các cổng này", "Use these"), true).enabled(ready),
            ],
        );
    });
    match answer {
        Some(1) => app.settings.ports = Ports::Common,
        Some(2) => {
            app.settings.custom_ports = text.trim().into();
            app.settings.ports = Ports::Custom;
        }
        _ => {}
    }
    answer.is_none() && !closed
}

fn public(app: &mut App, ctx: &egui::Context, wanted: &Wanted, allowed: &mut bool) -> bool {
    let mut outside = wanted.options.targets.iter().filter(|ip| !is_internal(**ip));
    let first = outside.next().copied().unwrap_or(Ipv4Addr::UNSPECIFIED);
    let count = outside.count() + 1;
    let mut answer = None;
    let closed = modal(ctx, "public", |ui| {
        let title = tr("Dải này nằm ngoài mạng nội bộ", "These addresses are on the internet");
        head(ui, icons::WARNING, Tone::Warning.colors(), title);
        say(
            ui,
            &trf!(
                "Có {} địa chỉ công cộng, bắt đầu từ {}. Quét mạng của người khác khi chưa được \
                 phép có thể vi phạm pháp luật.",
                "{} addresses are public, starting with {}. Scanning a network of others without \
                 permission may be against the law.",
                count,
                first
            ),
        );
        let text = tr("Tôi được phép quét những địa chỉ này", "I am allowed to scan them");
        theme::check(ui, allowed, text);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Vẫn quét", "Scan"), true)
                    .icon(icons::SCAN)
                    .enabled(*allowed),
            ],
        );
    });
    if answer == Some(1) {
        app.request_scan(wanted.clone());
    }
    answer.is_none() && !closed
}

fn edit_range(
    app: &mut App,
    ctx: &egui::Context,
    index: Option<usize>,
    range: &mut Range,
) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "range", |ui| {
        head(ui, icons::SCAN, violet(), tr("Dải địa chỉ cần quét", "Range to scan"));
        let width = ui.available_width();
        let hint = "192.168.20.0/24";
        field(ui, tr("Dải", "Range"), &mut range.include, hint, width, true);
        let label = tr("Bỏ qua (không bắt buộc)", "Skip (optional)");
        field(ui, label, &mut range.exclude, "192.168.20.200-210", width, true);
        let targets = parse_targets(&range.include, &range.exclude);
        match &targets {
            Ok(t) => say(
                ui,
                &trf!("Sẽ quét {} địa chỉ.", "{} addresses will be scanned.", t.len()),
            ),
            Err(_) if range.include.trim().is_empty() => {
                say(ui, tr("Ví dụ: 10.0.0.0/22 hoặc 10.0.0.5-90.", "Such as 10.0.0.5-90."));
            }
            Err(e) => problem(ui, &explain(e)),
        }
        let mut list = vec![
            action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
            action(Kind::Primary, tr("Xong", "Done"), true).enabled(targets.is_ok()),
        ];
        if index.is_some() {
            list.insert(0, action(Kind::Danger, tr("Xoá dải", "Remove"), false));
        }
        // Without the first button the numbers of the others are one lower.
        answer = actions(ui, &list).map(|i| i + 3 - list.len());
    });
    if let Some(ranges) = app.edit_site().map(|s| &mut s.ranges) {
        match (answer, index) {
            (Some(0), Some(i)) if i < ranges.len() => drop(ranges.remove(i)),
            (Some(2), Some(i)) if i < ranges.len() => ranges[i] = range.clone(),
            (Some(2), None) => ranges.push(range.clone()),
            _ => {}
        }
    }
    answer.is_none() && !closed
}

fn edit_vlan(
    app: &mut App,
    ctx: &egui::Context,
    index: Option<usize>,
    number: &mut String,
    vlan: &mut Vlan,
) -> bool {
    let mut answer = None;
    let others: Vec<u16> = app.edit_site().map_or(vec![], |s| {
        let others = s.vlans.iter().enumerate().filter(|(i, _)| Some(*i) != index);
        others.map(|(_, v)| v.number).collect()
    });
    let mut read = None;
    let closed = modal(ctx, "vlan", |ui| {
        head(ui, icons::SWITCH, violet(), "VLAN");
        let half = (ui.available_width() - 12.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            field(ui, tr("Số VLAN", "Number"), number, "20", half, true);
            field(ui, tr("Tên", "Name"), &mut vlan.name, "", half, false);
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let hint = "192.168.20.0/24";
            field(ui, tr("Dải", "Range"), &mut vlan.subnet, hint, half, true);
            field(ui, tr("Dùng cho", "Used for"), &mut vlan.purpose, "", half, false);
        });
        let parsed = number.trim().parse::<u16>().ok().filter(|n| (1..=4094).contains(n));
        let subnet = vlan.subnet.trim();
        let wrong = match parsed {
            None if number.trim().is_empty() => None,
            None => Some(tr("VLAN là số từ 1 đến 4094.", "A VLAN is 1 to 4094.").to_string()),
            Some(n) if others.contains(&n) => Some(trf!(
                "Đã có VLAN số {} ở địa điểm này.",
                "This site already has VLAN {}.",
                n
            )),
            _ if !subnet.is_empty() && !is_block(subnet) => Some(trf!(
                "Không hiểu dải “{}”. Ví dụ đúng: 192.168.20.0/24.",
                "“{}” is not understood. Try 192.168.20.0/24.",
                subnet
            )),
            _ => None,
        };
        if let Some(text) = &wrong {
            problem(ui, text);
        }
        read = parsed.filter(|_| wrong.is_none());
        let mut list = vec![
            action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
            action(Kind::Primary, tr("Xong", "Done"), true).enabled(read.is_some()),
        ];
        if index.is_some() {
            list.insert(0, action(Kind::Danger, tr("Xoá VLAN", "Remove"), false));
        }
        answer = actions(ui, &list).map(|i| i + 3 - list.len());
    });
    if let Some(vlans) = app.edit_site().map(|s| &mut s.vlans) {
        let done = read.map(|number| Vlan {
            number,
            name: vlan.name.trim().into(),
            subnet: vlan.subnet.trim().into(),
            purpose: vlan.purpose.trim().into(),
        });
        match (answer, index, done) {
            (Some(0), Some(i), _) if i < vlans.len() => drop(vlans.remove(i)),
            (Some(2), Some(i), Some(v)) if i < vlans.len() => vlans[i] = v,
            (Some(2), None, Some(v)) => vlans.push(v),
            _ => {}
        }
        if answer.is_some() {
            vlans.sort_by_key(|v| v.number);
        }
    }
    answer.is_none() && !closed
}

fn delete_site(app: &mut App, ctx: &egui::Context, id: i64, typed: &mut String) -> bool {
    let Some(site) = app.sites.iter().find(|s| s.id == id) else { return false };
    let n = app.numbers.get(&id).copied().unwrap_or_default();
    let mut answer = None;
    let closed = modal(ctx, "delete-site", |ui| {
        let title = trf!("Xoá {}?", "Delete {}?", site.name);
        head(ui, icons::WARNING, Tone::Bad.colors(), &title);
        say(
            ui,
            &trf!(
                "{} thiết bị, {} lần quét và mọi ghi chú của địa điểm này sẽ mất hẳn, không khôi \
                 phục được.",
                "{} devices, {} scans and all notes of this site will be gone for good.",
                n.devices,
                n.scans
            ),
        );
        let label = tr("Gõ lại tên địa điểm để xác nhận", "Type the name of the site to confirm");
        let width = ui.available_width();
        field(ui, label, typed, "", width, false);
        let same = typed.trim() == site.name.trim();
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Danger, tr("Xoá hẳn", "Delete"), true).enabled(same),
            ],
        );
    });
    if answer == Some(1) {
        app.worker.delete_site(id);
    }
    answer.is_none() && !closed
}

fn handle(
    app: &mut App,
    ctx: &egui::Context,
    what: &Handled,
    title: &str,
    note: &mut String,
) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "handle", |ui| {
        let head_text = tr("Đã xử lý cảnh báo này", "This finding is handled");
        head(ui, icons::CHECK, Tone::Good.colors(), head_text);
        say(ui, title);
        let label = tr("Ghi chú (không bắt buộc)", "Note (optional)");
        let width = ui.available_width();
        field(ui, label, note, "", width, false);
        let again = match what {
            Handled::Finding(_) => tr(
                "Nếu lần quét sau vẫn gặp, cảnh báo sẽ hiện lại.",
                "If the next scan sees it again, it comes back.",
            ),
            Handled::Outages(_) => tr(
                "Nếu lại mất kết nối, đó là một cảnh báo mới.",
                "If it is lost again, that is a new one.",
            ),
        };
        say(ui, again);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Đã xử lý", "Handled"), true).icon(icons::CHECK),
            ],
        );
    });
    if answer == Some(1) {
        let (site, note) = (app.settings.site, note.trim().to_string());
        match what {
            Handled::Finding(id) => app.worker.handle_finding(site, *id, note),
            Handled::Outages(ids) => app.worker.handle_outages(ids.clone(), note),
        }
    }
    answer.is_none() && !closed
}

fn unsaved(app: &mut App, ctx: &egui::Context, then: Then) -> bool {
    let Some((name, wrong)) = app.unsaved() else {
        app.follow(then);
        return false;
    };
    let mut answer = None;
    let closed = modal(ctx, "unsaved", |ui| {
        let title = trf!("Lưu thay đổi của {}?", "Save the changes of {}?", name);
        head(ui, icons::EDIT, Tone::Warning.colors(), &title);
        say(ui, tr("Bạn vừa sửa thông tin nhưng chưa lưu.", "What you changed is not saved yet."));
        if let Some(text) = wrong {
            problem(ui, text);
        }
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Ở lại", "Stay"), false),
                action(Kind::Secondary, tr("Bỏ thay đổi", "Discard"), true),
                action(Kind::Primary, tr("Lưu", "Save"), true).enabled(wrong.is_none()),
            ],
        );
    });
    if answer == Some(2) {
        app.save_edits();
    }
    if matches!(answer, Some(1 | 2)) {
        app.discard_edits();
        app.follow(then);
    }
    answer.is_none() && !closed
}

fn closing(app: &mut App, ctx: &egui::Context, stopping: &mut bool) -> bool {
    let Some(running) = &app.running else {
        // The scan has ended and is saved. When it ended by itself the user decides again.
        app.close_now = *stopping;
        return false;
    };
    let mut answer = None;
    let closed = modal(ctx, "closing", |ui| {
        let title = tr("Đang quét dở, vẫn đóng?", "A scan is running. Close?");
        head(ui, icons::SCAN, Tone::Warning.colors(), title);
        let text = match *stopping {
            true => tr(
                "Đang dừng, chờ các máy trả lời nốt. Tối đa 4 giây.",
                "Stopping, waiting for the last answers. Up to 4 seconds.",
            ),
            false => tr(
                "Phần mềm sẽ dừng quét và giữ lại những thiết bị đã tìm thấy.",
                "The scan will stop, and the devices it found are kept.",
            ),
        };
        say(ui, text);
        let free = !*stopping;
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Quét tiếp", "Go on scanning"), true).enabled(free),
                action(Kind::Primary, tr("Dừng và đóng", "Stop and close"), true).enabled(free),
            ],
        );
    });
    if answer == Some(1) {
        running.stop.stop();
        *stopping = true;
    }
    *stopping || answer.is_none() && !closed
}

/// Shown instead of the app when the data file cannot be opened. The file stays as it is.
pub struct Broken {
    text: String,
    folder: PathBuf,
    ready: bool,
}

impl Broken {
    pub fn new(text: String, folder: PathBuf) -> Self {
        Self { text, folder, ready: false }
    }

    pub fn frame(&mut self, ctx: &egui::Context) {
        if !std::mem::replace(&mut self.ready, true) {
            theme::apply(ctx, false);
        }
        let frame = Frame::new().fill(pal().canvas);
        egui::CentralPanel::default().frame(frame).show(ctx, |_| {});
        let mut answer = None;
        modal(ctx, "broken", |ui| {
            let title = tr("Không mở được tệp dữ liệu", "The data file cannot be opened");
            head(ui, icons::ERROR, Tone::Bad.colors(), title);
            say(ui, &self.text);
            let frame = Frame::new().fill(pal().subtle).corner_radius(CornerRadius::same(10));
            frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let path = crate::open::shown(&self.folder.join(crate::DATA_FILE));
                theme::label(ui, &path, theme::mono(12.0), pal().text2);
            });
            answer = actions(
                ui,
                &[
                    action(Kind::Secondary, tr("Mở thư mục", "Open folder"), true)
                        .icon(icons::OPEN),
                    action(Kind::Primary, tr("Đóng phần mềm", "Close"), true),
                ],
            );
        });
        match answer {
            Some(0) => crate::open::folder(&self.folder),
            Some(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
        titlebar::controls(ctx, true);
        titlebar::resize_edges(ctx);
    }
}

impl eframe::App for Broken {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        pal().canvas.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frame(ctx);
    }
}
