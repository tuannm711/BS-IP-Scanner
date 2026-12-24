//! The Scan screen: address map, table that fills while the scan runs, details.

use super::{line, name_of, split, vendor_of, vlan_text};
use crate::app::App;
use crate::i18n::{now, tr, when};
use crate::model::{self, Cell, Row};
use crate::settings::Ports;
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::{icons, trf};
use bsip_core::device::State;
use bsip_core::scan::Phase;
use bsip_core::site::Site;
use bsip_core::target::{is_internal, parse_ports, parse_targets, TargetError};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use std::collections::HashSet;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Unknown,
    Findings,
}

#[derive(Default)]
pub struct ScanUi {
    pub targets: String,
    pub filter: Filter,
    pub search: String,
    pub selected: Option<Ipv4Addr>,
}

pub fn explain(error: &TargetError) -> String {
    match error {
        TargetError::Empty => tr("Chưa có địa chỉ nào để quét.", "Nothing to scan.").into(),
        TargetError::Invalid(part) => trf!(
            "Không hiểu “{}”. Ví dụ đúng: 192.168.1.0/24 hoặc 10.0.0.5-90.",
            "“{}” is not understood. Try 192.168.1.0/24 or 10.0.0.5-90.",
            part
        ),
        TargetError::TooMany => tr(
            "Quá nhiều địa chỉ. Mỗi lần quét tối đa 65.536.",
            "Too many addresses. One scan covers up to 65,536.",
        )
        .into(),
    }
}

impl App {
    /// The addresses in the field. The text of the site stands for its ranges with exclusions.
    fn targets(&self) -> Result<Vec<Ipv4Addr>, TargetError> {
        match self.site() {
            Some(site) if self.scan_ui.targets == super::sites::range_text(site) => site.targets(),
            _ => parse_targets(&self.scan_ui.targets, ""),
        }
    }

    pub fn scan_clicked(&mut self) {
        let targets = match self.targets() {
            Ok(targets) => targets,
            Err(e) => return self.toast(explain(&e), Tone::Bad),
        };
        if let Some(ip) = targets.iter().find(|ip| !is_internal(**ip)) {
            let text = trf!(
                "{} là địa chỉ ngoài internet. Phần mềm chỉ quét mạng nội bộ.",
                "{} is on the internet. Only internal networks are scanned.",
                ip
            );
            return self.toast(text, Tone::Bad);
        }
        if self.settings.ports == Ports::Custom {
            if let Err(e) = parse_ports(&self.settings.custom_ports) {
                return self.toast(explain_ports(&e), Tone::Bad);
            }
        }
        let options = self.settings.scan_options(targets);
        self.request_scan(options);
    }

    pub fn scan_screen(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        self.scan_head(ui, head);
        let targets = self.targets().unwrap_or_default();
        let height = if self.is_scanning_here() { 163.0 } else { 135.0 };
        let map = line(&mut rest, height, 16.0);
        self.map(ui, map, &targets);
        let (left, right) = split(rest);
        self.scan_list(ui, left);
        self.details(ui, right);
    }

    fn scan_head(&mut self, ui: &mut Ui, rect: Rect) {
        theme::at(ui, rect, |ui| theme::title(ui, tr("Quét mạng", "Scan")));
        let bad = self.targets().err();
        theme::at_right(ui, rect, |ui| {
            if self.is_scanning_here() {
                let stopping = self.running.as_ref().is_some_and(|r| r.stop.is_set());
                let label = match stopping {
                    true => tr("Đang dừng", "Stopping"),
                    false => tr("Dừng quét", "Stop"),
                };
                let button = theme::button(Kind::Danger, label).icon(icons::STOP);
                if ui.add_enabled(!stopping, button).clicked() {
                    if let Some(running) = &self.running {
                        running.stop.stop();
                    }
                }
            } else {
                let free = self.running.is_none() && self.wanted.is_none();
                let button = theme::button(Kind::Primary, tr("Quét", "Scan")).icon(icons::SCAN);
                let r = ui.add_enabled(free, button);
                if r.clicked() {
                    self.scan_clicked();
                }
                if self.running.is_some() {
                    r.on_disabled_hover_text(tr(
                        "Đang quét một địa điểm khác.",
                        "Another site is being scanned.",
                    ));
                }
            }
            let busy = self.is_scanning_here();
            ui.add_enabled_ui(!busy, |ui| {
                let common = trf!(
                    "Phổ biến · {} cổng",
                    "Common · {} ports",
                    bsip_core::target::COMMON_PORTS.len()
                );
                let mut items = vec![
                    (Ports::Common, common),
                    (Ports::None, tr("Không quét cổng", "No ports").into()),
                ];
                let s = &self.settings;
                if !s.custom_ports.is_empty() || s.ports == Ports::Custom {
                    items.push((Ports::Custom, tr("Cổng tự chọn", "My ports").into()));
                }
                theme::select(ui, "ports", 180.0, &mut self.settings.ports, &items);
                if bad.is_some() {
                    ui.visuals_mut().override_text_color = Some(Tone::Bad.colors().1);
                }
                let hint = "192.168.1.0/24";
                let r = ui.add(theme::code_input(&mut self.scan_ui.targets, hint, 210.0));
                if let Some(e) = &bad {
                    r.clone().on_hover_text(explain(e));
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.scan_clicked();
                }
            });
        });
    }

    fn map(&mut self, ui: &mut Ui, rect: Rect, targets: &[Ipv4Addr]) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink2(vec2(18.0, 14.0));
        let head = line(&mut inner, 20.0, 12.0);
        let title = tr("Bản đồ dải địa chỉ", "Address map");
        let painter = ui.painter().clone();
        theme::text(&painter, head.left_center(), 300.0, title, theme::semi(14.0), p.text);
        let legend = [
            (p.cell_free, tr("Trống", "Free")),
            (p.cell_offline, tr("Đã biết, đang tắt", "Known, offline")),
            (p.cell_refused, tr("Không được phép", "Not allowed")),
            (p.cell_unknown, tr("Chưa xác định", "Unknown")),
            (p.cell_approved, tr("Đã duyệt", "Approved")),
        ];
        let mut x = head.right();
        for (color, text) in legend {
            let galley = painter.layout_no_wrap(text.into(), theme::regular(12.0), p.text2);
            x -= galley.size().x;
            painter.galley(pos2(x, head.center().y - galley.size().y / 2.0), galley, p.text2);
            let square = Rect::from_center_size(pos2(x - 11.0, head.center().y), vec2(10.0, 10.0));
            painter.rect_filled(square, CornerRadius::same(3), color);
            x -= 32.0;
        }

        let body = line(&mut inner, 73.0, 12.0);
        let online = self.rows.iter().filter(|r| r.online).count();
        let unknown =
            self.rows.iter().filter(|r| r.online && r.state == State::Unknown).count();
        let numbers = [
            (online, tr("đang bật", "online"), p.text),
            (unknown, tr("chưa xác định", "unknown"), Tone::Warning.colors().1),
            (model::free_addresses(targets, &self.rows), tr("IP trống", "free"), p.text),
        ];
        let stats_w = if rect.width() < 1000.0 { 256.0 } else { 312.0 };
        // The numbers share the room that their labels leave.
        let label_w = |label: &str| theme::width_of(ui, label, theme::regular(12.5));
        let used: f32 = numbers.iter().map(|(_, label, _)| label_w(label)).sum();
        let gap = (stats_w - 16.0 - used) / 2.0;
        let mut next = body.right() - stats_w + 16.0;
        for (n, label, color) in numbers {
            let x = next;
            next += label_w(label) + gap;
            let at = pos2(x, body.center().y - 12.0);
            theme::text(&painter, at, 90.0, &n.to_string(), theme::bold(22.0), color);
            let at = pos2(x, body.center().y + 12.0);
            theme::text(&painter, at, 88.0, label, theme::regular(12.5), p.text2);
        }

        let grid = body.with_max_x(body.right() - stats_w - 12.0);
        self.grid(ui, grid, targets);

        if let Some(running) = self.running.as_ref().filter(|r| r.site == self.settings.site) {
            let (done, total) = (running.done, running.total.max(1));
            let seconds = running.started.elapsed().as_secs();
            let text = match running.phase {
                _ if running.stop.is_set() => {
                    tr("Đang dừng, chờ các máy trả lời nốt", "Stopping").to_string()
                }
                Phase::Discovery => {
                    trf!("Đang tìm thiết bị, {} trên {}", "Finding devices, {} of {}", done, total)
                }
                Phase::Ports => {
                    trf!("Đang kiểm tra cổng, {} trên {}", "Checking ports, {} of {}", done, total)
                }
                Phase::Names => {
                    trf!("Đang hỏi tên, {} trên {}", "Asking for names, {} of {}", done, total)
                }
            };
            let at = inner.left_top() + vec2(0.0, 8.0);
            let painted = theme::text(&painter, at, 320.0, &text, theme::regular(12.5), p.text2);
            let time = trf!("{} giây", "{} s", seconds);
            let time_w = theme::width_of(ui, &time, theme::mono(12.0));
            let at = pos2(inner.right() - time_w, at.y);
            theme::text(&painter, at, time_w + 2.0, &time, theme::mono(12.0), p.text2);
            let bar = Rect::from_min_max(
                pos2(painted.left().max(inner.left()) + 260.0, at.y - 3.0),
                pos2(at.x - 16.0, at.y + 3.0),
            );
            painter.rect_filled(bar, CornerRadius::same(3), p.cell_free);
            // Finding devices takes about as long as everything after it.
            let share = done as f32 / total as f32;
            let share = match running.phase {
                Phase::Discovery => share * 0.5,
                Phase::Ports => 0.5 + share * 0.3,
                Phase::Names => 0.8 + share * 0.2,
            };
            let filled = bar.with_max_x(bar.left() + bar.width() * share);
            painter.rect_filled(filled, CornerRadius::same(3), p.accent_fill);
        }
    }

    /// 256 addresses in four lines of 64.
    fn grid(&mut self, ui: &mut Ui, rect: Rect, targets: &[Ipv4Addr]) {
        const LABEL: f32 = 38.0;
        let p = pal();
        let center = self.scan_ui.selected.or(targets.first().copied());
        let Some(center) = center else { return };
        let cells = model::block(center, targets, &self.rows);
        let gap = if rect.width() < 640.0 { 2.0 } else { 3.0 };
        let step = ((rect.width() - LABEL + gap) / 64.0).min(13.0);
        let size = vec2(step - gap, 16.0);
        let place = |i: usize| {
            let (row, column) = ((i / 64) as f32, (i % 64) as f32);
            rect.min + vec2(LABEL + column * step, row * 19.0)
        };
        for row in 0..4 {
            let at = pos2(rect.left(), rect.top() + row as f32 * 19.0 + 8.0);
            let label = format!(".{}", row * 64);
            theme::text(ui.painter(), at, LABEL, &label, theme::mono(11.0), p.text3);
        }
        let area = Rect::from_min_size(rect.min, vec2(LABEL + 64.0 * step, 76.0));
        let response = ui.interact(area, ui.id().with("map"), Sense::click());
        let under = response.hover_pos().and_then(|at| {
            let (x, y) = (at.x - rect.left() - LABEL, at.y - rect.top());
            let inside = x >= 0.0 && y >= 0.0 && x < 64.0 * step && y < 76.0;
            inside.then_some((y / 19.0) as usize * 64 + (x / step) as usize)
        });
        let base = u32::from(center) & 0xFFFF_FF00;
        let painter = ui.painter();
        for (i, (cell, row)) in cells.iter().enumerate() {
            let color = match cell {
                Cell::Outside => p.border_soft,
                Cell::Free => p.cell_free,
                Cell::Offline => p.cell_offline,
                Cell::Online(State::Approved) => p.cell_approved,
                Cell::Online(State::Unknown) => p.cell_unknown,
                Cell::Online(State::NotAllowed) => p.cell_refused,
            };
            let square = Rect::from_min_size(place(i), size);
            painter.rect_filled(square, CornerRadius::same(3), color);
            let chosen = self.scan_ui.selected.map(u32::from) == Some(base + i as u32);
            if chosen && row.is_some() || under == Some(i) {
                let line = Stroke::new(if chosen { 2.0 } else { 1.0_f32 }, p.text);
                painter.rect_stroke(square, CornerRadius::same(3), line, StrokeKind::Outside);
            }
        }
        if let Some((i, (cell, row))) = under.and_then(|i| Some((i, *cells.get(i)?))) {
            let ip = Ipv4Addr::from(base + i as u32);
            let text = match (cell, row.map(|r| &self.rows[r])) {
                (_, Some(row)) => format!("{ip}\n{}", name_of(row).0),
                (Cell::Outside, _) => {
                    format!("{ip}\n{}", tr("Không nằm trong dải quét", "Not in the scan"))
                }
                _ => format!("{ip}\n{}", tr("Trống", "Free")),
            };
            if response.on_hover_text_at_pointer(text).clicked() && row.is_some() {
                self.scan_ui.selected = Some(ip);
            }
        }
    }

    fn scan_list(&mut self, ui: &mut Ui, mut rect: Rect) {
        let p = pal();
        let with_findings: HashSet<i64> =
            self.data.open.iter().map(|f| f.finding.device).collect();
        let has_finding = |r: &Row| r.device.is_some_and(|d| with_findings.contains(&d));
        let filter = |r: &Row, f| match f {
            Filter::All => r.online,
            Filter::Unknown => r.online && r.state == State::Unknown,
            Filter::Findings => has_finding(r),
        };
        let count = |f| self.rows.iter().filter(|r| filter(r, f)).count();
        let chips = [
            (Filter::All, tr("Tất cả", "All"), count(Filter::All)),
            (Filter::Unknown, tr("Chưa xác định", "Unknown"), count(Filter::Unknown)),
            (Filter::Findings, tr("Có cảnh báo", "Findings"), count(Filter::Findings)),
        ];
        let tools = line(&mut rect, theme::CONTROL_H, 12.0);
        let mut chosen = self.scan_ui.filter;
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tools), |ui| {
            ui.horizontal(|ui| {
                for (f, label, n) in chips {
                    if theme::chip(ui, label, Some(n), chosen == f).clicked() {
                        chosen = f;
                    }
                }
                let hint = tr("Tìm IP, tên, MAC, hãng", "Find IP, name, MAC, maker");
                let width = ui.available_width();
                ui.add(theme::input(&mut self.scan_ui.search, hint, width));
            });
        });
        self.scan_ui.filter = chosen;
        let shown: Vec<&Row> = self
            .rows
            .iter()
            .filter(|r| filter(r, chosen) && r.matches(&self.scan_ui.search))
            .collect();

        let mut inner = theme::card_at(ui.painter(), rect);
        inner.max.y -= theme::TABLE_FOOT;
        let site = self.site();
        let wide = rect.width() > 620.0;
        let column = |title, min, share| Column { title, min, share };
        let mut columns = vec![
            column(tr("Địa chỉ IP", "Address"), 112.0, 0.1),
            column(tr("Tên", "Name"), 110.0, 1.2),
        ];
        if wide {
            columns.push(column(tr("Loại", "Type"), 92.0, 0.4));
        }
        columns.push(column(tr("Hãng, model", "Maker, model"), 100.0, 1.0));
        columns.push(column(tr("Trạng thái", "State"), 138.0, 0.0));
        let last = columns.len() - 1;
        let selected = self.scan_ui.selected;
        let is_selected = |i: usize| Some(shown[i].ip) == selected;
        let clicked =
            theme::table(ui, inner, "scan", &columns, shown.len(), is_selected, |ui, i| {
                let row = shown[i];
                ui.text(0, &row.ip.to_string(), theme::mono(12.5), p.text);
                let (name, color) = name_of(row);
                ui.text(1, name, theme::semi(13.0), color);
                if wide {
                    ui.icon_text(2, icons::UNKNOWN, tr("Chưa rõ", "Not known"), p.text2);
                }
                ui.text(last - 1, &vendor_of(row, site), theme::regular(13.0), p.text2);
                let (label, tone) = theme::state_badge(row.state);
                ui.badge(last, label, tone);
            });
        if shown.is_empty() && !self.is_scanning_here() {
            let text = match self.data.picture.is_empty() {
                true => tr("Bấm Quét để tìm thiết bị.", "Press Scan to find devices."),
                false => tr("Không có thiết bị nào khớp.", "No device matches."),
            };
            let (at, font) = (inner.center(), theme::regular(14.0));
            ui.painter().text(at, Align2::CENTER_CENTER, text, font, p.text2);
        }
        if let Some(i) = clicked {
            self.scan_ui.selected = Some(shown[i].ip);
        }
    }

    fn details(&mut self, ui: &mut Ui, rect: Rect) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink(18.0);
        let selected = self.scan_ui.selected;
        let Some(row) = self.rows.iter().find(|r| Some(r.ip) == selected).cloned() else {
            let text = tr("Chọn một thiết bị để xem chi tiết.", "Choose a device to see more.");
            let font = theme::regular(13.0);
            let galley = ui.painter().layout(text.into(), font, p.text2, inner.width() - 20.0);
            ui.painter().galley(inner.center() - galley.size() / 2.0, galley, p.text2);
            return;
        };
        let buttons = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 72.0), inner.max);
        inner.max.y = buttons.top() - 10.0;
        let site = self.site().cloned();
        theme::at(ui, inner, |ui| {
            let area = egui::ScrollArea::vertical().id_salt("details").auto_shrink(false);
            area.show(ui, |ui| facts(ui, &row, site.as_ref()));
        });

        let half = (buttons.width() - 8.0) / 2.0;
        let mut target = None;
        theme::at(ui, buttons, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let web = [443, 80, 8443, 8080].into_iter().find(|n| row.ports().contains(n));
            let open = theme::button(Kind::Soft, tr("Mở trang web", "Open web page"));
            let open = open.icon(icons::OPEN).width(buttons.width());
            let r = ui.add_enabled(web.is_some(), open);
            if r.clicked() {
                open_web(row.ip, web.unwrap_or(80));
            }
            r.on_disabled_hover_text(tr("Thiết bị không mở cổng web.", "No web port is open."));
            ui.add_enabled_ui(row.device.is_some(), |ui| {
                ui.horizontal(|ui| {
                    let (refuse, approve) = match row.state {
                        State::NotAllowed => (tr("Bỏ cấm", "Allow again"), tr("Duyệt", "Approve")),
                        State::Approved => {
                            (tr("Không cho phép", "Refuse"), tr("Bỏ duyệt", "Withdraw"))
                        }
                        State::Unknown => {
                            (tr("Không cho phép", "Refuse"), tr("Duyệt", "Approve"))
                        }
                    };
                    let kind = match row.state {
                        State::NotAllowed => Kind::Secondary,
                        _ => Kind::Danger,
                    };
                    let button = theme::button(kind, refuse).icon(icons::BLOCK).width(half);
                    if ui.add(button).clicked() {
                        target = Some(match row.state {
                            State::NotAllowed => State::Unknown,
                            _ => State::NotAllowed,
                        });
                    }
                    let button = match row.state {
                        State::Approved => theme::button(Kind::Secondary, approve),
                        _ => theme::button(Kind::Primary, approve).icon(icons::CHECK),
                    };
                    if ui.add(button.width(half)).clicked() {
                        target = Some(match row.state {
                            State::Approved => State::Unknown,
                            _ => State::Approved,
                        });
                    }
                });
            })
            .response
            .on_disabled_hover_text(tr(
                "Thiết bị mới, duyệt được khi quét xong.",
                "A new device. You can decide when the scan has ended.",
            ));
        });
        if let (Some(state), Some(device)) = (target, row.device) {
            self.worker.set_state(self.settings.site, vec![device], state);
        }
    }
}

fn facts(ui: &mut Ui, row: &Row, site: Option<&Site>) {
    let p = pal();
    let now = now();
    let (label, tone) = theme::state_badge(row.state);
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
    let tile = Rect::from_min_size(head.min, vec2(44.0, 44.0));
    theme::icon_tile(ui.painter(), tile, icons::UNKNOWN, tone.colors());
    let at = tile.right_center() + vec2(12.0, -10.0);
    theme::text(ui.painter(), at, width - 58.0, name_of(row).0, theme::semi(16.0), p.text);
    let at = at + vec2(0.0, 21.0);
    theme::text(ui.painter(), at, width - 58.0, &row.ip.to_string(), theme::mono(12.5), p.text2);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.set_height(20.0);
        theme::badge(ui, label, tone);
        let text = match row.online {
            true => tr("Đang bật", "Online").to_string(),
            false => trf!("Thấy lần cuối {}", "Last seen {}", when(row.last_seen, now)),
        };
        theme::label(ui, &text, theme::regular(12.5), p.text2);
    });
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    theme::fact(ui, tr("Hãng", "Maker"), &vendor_of(row, site), false);
    if let Some(mac) = row.mac {
        theme::fact(ui, "MAC", &mac.to_string(), true);
    }
    if let Some(vlan) = vlan_text(site, row) {
        theme::fact(ui, "VLAN", &vlan, false);
    }
    if let Some(host) = &row.host {
        let ports: Vec<_> = host.open_ports.iter().map(u16::to_string).collect();
        let ports = match ports.is_empty() {
            true => tr("Không thấy", "None found").to_string(),
            false => ports.join(", "),
        };
        theme::fact(ui, tr("Cổng mở", "Open ports"), &ports, true);
        let mut answers = vec![];
        if host.arp {
            answers.push("ARP".to_string());
        }
        if let Some(ping) = host.ping {
            answers.push(format!("ping {} ms", ping.rtt_ms));
        }
        if let Some(port) = host.tcp {
            answers.push(format!("TCP {port}"));
        }
        theme::fact(ui, tr("Trả lời", "Answers to"), &answers.join(", "), false);
        let names = [
            ("DNS", &host.names.dns),
            ("NetBIOS", &host.names.netbios),
            ("mDNS", &host.names.mdns),
        ];
        for (source, name) in names {
            if let Some(name) = name {
                theme::fact(ui, &trf!("Tên {}", "{} name", source), name, false);
            }
        }
    }
    theme::fact(ui, tr("Thấy lần đầu", "First seen"), &when(row.first_seen, now), false);

    let is_gateway = site.is_some_and(|s| s.gateway_ip == Some(row.ip));
    let hint = match row.mac {
        None => Some((
            Tone::Neutral,
            tr(
                "Không đọc được MAC vì máy ở dải mạng khác. Phần mềm nhận ra máy này theo IP, \
                 nên có thể nhầm nếu IP được cấp cho máy khác.",
                "The MAC address cannot be read from another subnet. This device is known only \
                 by its IP address, which may be given to another one.",
            ),
        )),
        Some(mac) if mac.is_randomised() && !is_gateway => Some((
            Tone::Neutral,
            tr(
                "Máy dùng MAC ngẫu nhiên, thường là điện thoại hoặc laptop. Máy có thể hiện lại \
                 như thiết bị mới.",
                "The MAC address is random, as phones and laptops use. The device may appear as \
                 a new one again.",
            ),
        )),
        _ if row.state == State::NotAllowed && row.online => Some((
            Tone::Bad,
            tr(
                "Thiết bị không được phép đang bật. Phần mềm chỉ báo, không chặn thiết bị.",
                "This device is not allowed and it is online. The app reports it but does not \
                 block it.",
            ),
        )),
        _ => None,
    };
    if let Some((tone, text)) = hint {
        ui.add_space(10.0);
        hint_box(ui, tone, text);
    }
}

pub fn hint_box(ui: &mut Ui, tone: Tone, text: &str) {
    let (bg, fg) = tone.colors();
    let color: Color32 = if tone == Tone::Neutral { pal().text2 } else { fg };
    let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        theme::label(ui, text, theme::regular(12.5), color);
    });
}

/// Opens the page of a device in the browser. Only an address and a port that the scan itself
/// found go to Windows, never a name from the network.
fn open_web(ip: Ipv4Addr, port: u16) {
    let secure = matches!(port, 443 | 8443);
    let scheme = if secure { "https" } else { "http" };
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &format!("{scheme}://{ip}:{port}/")])
        .spawn();
}

pub fn explain_ports(error: &TargetError) -> String {
    match error {
        TargetError::Empty => tr("Chưa nhập cổng nào.", "No port is entered.").into(),
        TargetError::Invalid(part) => trf!(
            "Không hiểu “{}”. Ví dụ đúng: 22, 80, 8000-8100.",
            "“{}” is not understood. Try 22, 80, 8000-8100.",
            part
        ),
        other => explain(other),
    }
}
