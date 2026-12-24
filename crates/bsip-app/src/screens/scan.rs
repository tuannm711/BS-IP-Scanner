//! The Scan screen: address map, table that fills while the scan runs, details.

use super::about::{self, basis_name, kind_icon, maker_and_model, vendor_text};
use super::{banner_box, empty, line, menu, name_of, no_match, split, vlan_text};
use crate::app::{App, Dialog, Screen, Then};
use crate::i18n::{clock, now, tr, when};
use crate::model::{self, Cell, Row};
use crate::settings::Ports;
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::network::presence;
use crate::worker::End;
use crate::{icons, open, trf};
use bsip_core::device::State;
use bsip_core::identify::Kind as IdKind;
use bsip_core::scan::Phase;
use bsip_core::site::{Presence, Range, Site};
use bsip_core::target::{parse_ports, parse_targets, TargetError};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::rc::Rc;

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
    /// The first address of the block on the map, once the user has chosen one.
    block: Option<Ipv4Addr>,
    /// The addresses that the field and the ranges of the site stand for.
    read: Option<(String, Vec<Range>, Targets)>,
}

type Targets = Result<Rc<Vec<Ipv4Addr>>, TargetError>;

impl ScanUi {
    /// Chooses a device. The map goes to its range.
    pub fn choose(&mut self, ip: Ipv4Addr) {
        self.selected = Some(ip);
        self.block = Some(model::base(ip));
    }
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

/// The line below the map.
struct Status {
    left: String,
    right: String,
    /// How much of the scan is done.
    share: Option<f32>,
}

impl App {
    /// The addresses in the field. The text of the site stands for its ranges with exclusions.
    /// They are worked out only when something changes: there may be 65,536 of them.
    fn targets(&mut self) -> Targets {
        let ranges = self.site().map(|s| s.ranges.clone()).unwrap_or_default();
        let text = &self.scan_ui.targets;
        if let Some((old, of, read)) = &self.scan_ui.read {
            if old == text && *of == ranges {
                return read.clone();
            }
        }
        let read = match self.site() {
            Some(site) if *text == super::sites::range_text(site) => site.targets(),
            _ => parse_targets(text, ""),
        };
        let read = read.map(Rc::new);
        self.scan_ui.read = Some((text.clone(), ranges, read.clone()));
        read
    }

    pub fn scan_clicked(&mut self) {
        let targets = match self.targets() {
            Ok(targets) => targets,
            Err(e) => return self.toast(explain(&e), Tone::Bad),
        };
        let own = parse_ports(&self.settings.custom_ports);
        if self.settings.ports == Ports::Custom && !own.is_ok_and(|list| !list.is_empty()) {
            let text = self.settings.custom_ports.clone();
            self.dialog = Some(Dialog::Ports { text });
            return;
        }
        self.scan(targets.to_vec());
    }

    pub fn scan_screen(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        self.scan_head(ui, head);
        self.banner(ui, &mut rest);
        let targets = self.targets().unwrap_or_default();
        let blocks = model::blocks(&targets);
        let status = self.status(blocks.len() > 1);
        let mut height = if blocks.len() > 1 { 147.0 } else { 135.0 };
        if status.is_some() {
            height += 28.0;
        }
        let map = line(&mut rest, height, 16.0);
        self.map(ui, map, &targets, &blocks, status);
        let (left, right) = split(rest);
        self.scan_list(ui, left);
        self.details(ui, right);
    }

    /// One message above the map, the most important one.
    fn banner(&mut self, ui: &mut Ui, rest: &mut Rect) {
        if let Some(done) = self.service_scans().filter(|_| !self.is_scanning_here()) {
            let title = trf!(
                "Dịch vụ đang quét theo lịch, {}%",
                "The service scans by schedule, {}%",
                done
            );
            let text = tr(
                "Nút Quét tạm chờ để hai lượt quét không chạy cùng lúc.",
                "The Scan button waits, so that two scans do not run at once.",
            );
            let look = (icons::SCAN, (pal().accent_soft, pal().accent_dark));
            let button = theme::button(Kind::Secondary, tr("Xem", "Show"));
            if banner_box(ui, rest, look, (&title, text), Some(button)) {
                self.go(Screen::Monitor);
            }
            return;
        }
        let Some(site) = self.site() else { return };
        let warning = Tone::Warning.colors();
        let again = Some(tr("Quét lại", "Scan again"));
        let scans = self.numbers.get(&site.id).map_or(0, |n| n.scans);
        let devices = &self.data.devices;
        let all_new = !devices.is_empty() && devices.iter().all(|d| d.state == State::Unknown);
        let ended = self.ended.as_ref().filter(|_| !self.is_scanning_here());
        let (colors, icon, title, text, button) = match ended.map(|e| (&e.saved, e.end)) {
            Some((Err(e), _)) => {
                let why = match e.contains("disk is full") {
                    true => tr("Ổ đĩa đầy.", "The disk is full.").to_string(),
                    false => trf!("Chi tiết: {}.", "Details: {}.", e),
                };
                let text = trf!(
                    "{} Kết quả vẫn còn trên màn hình, hãy xuất ra Excel trước khi đóng.",
                    "{} The result is still on the screen. Export it before you close the app.",
                    why
                );
                let title = tr("Không lưu được kết quả", "The result could not be saved");
                (Tone::Bad.colors(), icons::ERROR, title, text, None)
            }
            Some((Ok(s), End::NetworkLost)) => (
                warning,
                icons::WARNING,
                tr("Mất kết nối mạng, đã dừng quét", "The network is gone, the scan stopped"),
                trf!("Giữ lại {} thiết bị đã tìm thấy.", "{} devices were kept.", s.online),
                again,
            ),
            Some((Ok(_), End::Stopped)) => (
                Tone::Neutral.colors(),
                icons::STOP,
                tr("Bạn đã dừng lần quét này", "You stopped this scan"),
                tr(
                    "Những máy chưa quét tới không bị coi là đang tắt.",
                    "What was not reached is not taken for offline.",
                )
                .into(),
                again,
            ),
            Some((Ok(_), End::Complete)) if scans == 1 && all_new => (
                (pal().accent_soft, pal().accent_dark),
                icons::CHECK,
                tr("Lần quét đầu tiên đã xong", "The first scan is done"),
                trf!(
                    "{} thiết bị đều đang là “chưa xác định”. Xem một lượt rồi duyệt những máy \
                     bạn biết.",
                    "All {} devices are “unknown”. Look through them and approve those you know.",
                    devices.len()
                ),
                Some(tr("Xem và duyệt", "Look and approve")),
            ),
            _ => {
                let all = self.connections.as_deref().unwrap_or_default();
                let used = ended.is_some() || self.is_scanning_here();
                if !used || all.is_empty() || presence(site, all) != Presence::Unclear {
                    return;
                }
                let why = if site.gateway_mac.is_none() {
                    tr("Địa điểm này chưa lưu MAC của gateway.", "This site has no gateway MAC.")
                } else if all.iter().any(|c| c.gateway_mac.is_some()) {
                    tr("Nhiều mạng dùng chung MAC gateway này.", "Many networks have this MAC.")
                } else {
                    tr("Không đọc được MAC của gateway.", "The gateway MAC cannot be read.")
                };
                let name = &site.name;
                let sure = trf!("Hãy chắc chắn bạn đang ở {}.", "Make sure that this is {}.", name);
                let title = tr("Chưa kiểm tra được đây là địa điểm nào", "The site is not certain");
                (warning, icons::WARNING, title, format!("{why} {sure}"), None)
            }
        };
        let button_at_end = button.map(|label| theme::button(Kind::Secondary, label));
        let clicked = banner_box(ui, rest, (icon, colors), (title, &text), button_at_end);
        if clicked && button == again {
            self.scan_clicked();
        } else if clicked {
            self.go(Screen::Devices);
            self.devices_ui.filter = super::devices::Filter::Unknown;
        }
    }

    /// The line below the map: how far the scan is, how it ended or what the map shows.
    fn status(&self, many: bool) -> Option<Status> {
        if let Some(running) = self.running.as_ref().filter(|r| r.site == self.settings.site) {
            let (done, total) = (running.done, running.total.max(1));
            // Finding devices takes about as long as everything after it.
            let share = done as f32 / total as f32;
            let (left, share) = match running.phase {
                _ if running.stop.is_set() => {
                    let left = tr(
                        "Đang dừng, chờ các máy trả lời nốt",
                        "Stopping, waiting for the last answers",
                    );
                    let right = tr("Tối đa 4 giây", "Up to 4 seconds").into();
                    return Some(Status { left: left.into(), right, share: None });
                }
                Phase::Discovery => (
                    trf!("Đang tìm thiết bị, {} trên {}", "Finding devices, {} of {}", done, total),
                    share * 0.45,
                ),
                Phase::Ports => (
                    trf!("Đang kiểm tra cổng, {} trên {}", "Checking ports, {} of {}", done, total),
                    0.45 + share * 0.25,
                ),
                Phase::Names => (
                    trf!("Đang hỏi tên, {} trên {}", "Asking for names, {} of {}", done, total),
                    0.7 + share * 0.1,
                ),
                Phase::Identify => (
                    trf!(
                        "Đang nhận diện thiết bị, {} trên {}",
                        "Identifying devices, {} of {}",
                        done,
                        total
                    ),
                    0.8 + share * 0.2,
                ),
            };
            let right = trf!("{} giây", "{} s", running.started.elapsed().as_secs());
            return Some(Status { left, right, share: Some(share) });
        }
        if let Some(e) = self.ended.as_ref().filter(|e| e.end == End::Complete) {
            let left = trf!(
                "Quét xong lúc {}, mất {} giây",
                "Scanned at {} in {} s",
                clock(e.time),
                e.seconds.round().max(1.0)
            );
            let right = e.saved.as_ref().map(|s| {
                trf!(
                    "{} đang bật, {} mới, {} cảnh báo",
                    "{} online, {} new, {} findings",
                    s.online,
                    s.new_devices,
                    self.data.open.len()
                )
            });
            return Some(Status { left, right: right.unwrap_or_default(), share: None });
        }
        many.then(|| {
            let left = tr(
                "Mỗi lần xem một dải 254 địa chỉ. Chọn một thiết bị thì bản đồ tự chuyển tới dải \
                 của nó.",
                "The map shows 254 addresses. Choose a device and it goes to the range of it.",
            );
            Status { left: left.into(), right: String::new(), share: None }
        })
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
                let by_service = self.service_scans().is_some();
                // While Windows puts the service in or out, the data moves.
                let free = self.running.is_none()
                    && self.wanted.is_none()
                    && !by_service
                    && !self.switching;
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
                let own = match self.settings.ports {
                    Ports::Custom => {
                        let count = self.settings.port_list().len();
                        trf!("Tự chọn · {} cổng", "My own · {} ports", count)
                    }
                    _ => tr("Tự chọn cổng", "My own ports").into(),
                };
                let items = [
                    (Ports::Common, common),
                    (Ports::None, tr("Không quét cổng", "No ports").into()),
                    (Ports::Custom, own),
                ];
                match theme::select(ui, "ports", 180.0, self.settings.ports, &items) {
                    Some(Ports::Custom) => {
                        let text = self.settings.custom_ports.clone();
                        self.dialog = Some(Dialog::Ports { text });
                    }
                    Some(ports) => self.settings.ports = ports,
                    None => {}
                }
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

    fn map(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        targets: &[Ipv4Addr],
        blocks: &[Ipv4Addr],
        status: Option<Status>,
    ) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink2(vec2(18.0, 14.0));
        // The chosen block as long as it is still scanned or holds the chosen device.
        let own = self.scan_ui.selected.map(model::base);
        let block = self.scan_ui.block.filter(|b| blocks.contains(b) || own == Some(*b));
        let block = block.or(own).or(blocks.first().copied());
        let many = blocks.len() > 1;
        let head = line(&mut inner, if many { 32.0 } else { 20.0 }, 12.0);
        let title = tr("Bản đồ dải địa chỉ", "Address map");
        let painter = ui.painter().clone();
        let mut start = head.left_center();
        // In a small window the list of ranges takes the place of the title.
        let wide = rect.width() > 1000.0;
        if wide || !many {
            let font = theme::semi(14.0);
            start.x = theme::text(&painter, start, 300.0, title, font, p.text).right() + 14.0;
        }
        if let (true, Some(block)) = (many, block) {
            self.block_chooser(ui, head.with_min_x(start.x), blocks, block, wide);
        }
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
        let width = |(n, label, _): &(usize, &str, Color32)| {
            let number = theme::width_of(ui, &n.to_string(), theme::bold(22.0));
            theme::width_of(ui, label, theme::regular(12.5)).max(number)
        };
        let widths = numbers.each_ref().map(width);
        let used: f32 = widths.iter().sum();
        let gap = (stats_w - 16.0 - used) / 2.0;
        let mut next = body.right() - stats_w + 16.0;
        for ((n, label, color), width) in numbers.into_iter().zip(widths) {
            let x = next;
            next += width + gap;
            let at = pos2(x, body.center().y - 12.0);
            theme::text(&painter, at, 90.0, &n.to_string(), theme::bold(22.0), color);
            let at = pos2(x, body.center().y + 12.0);
            theme::text(&painter, at, 88.0, label, theme::regular(12.5), p.text2);
        }

        let grid = body.with_max_x(body.right() - stats_w - 12.0);
        if let Some(block) = block {
            self.grid(ui, grid, targets, block);
        }

        let Some(status) = status else { return };
        let at = inner.left_top() + vec2(0.0, 8.0);
        let right_w = theme::width_of(ui, &status.right, theme::mono(12.0));
        let room = inner.width() - right_w - 16.0;
        let left = status.left.as_str();
        let painted = theme::text(&painter, at, room, left, theme::regular(12.5), p.text2);
        let at = pos2(inner.right() - right_w, at.y);
        let font = if status.share.is_some() { theme::mono(12.0) } else { theme::regular(12.5) };
        let right_w = theme::width_of(ui, &status.right, font.clone());
        let right = pos2(inner.right() - right_w, at.y);
        theme::text(&painter, right, right_w + 2.0, &status.right, font, p.text2);
        if let Some(share) = status.share {
            let bar = Rect::from_min_max(
                pos2(painted.left().max(inner.left()) + 260.0, at.y - 3.0),
                pos2(at.x - 16.0, at.y + 3.0),
            );
            painter.rect_filled(bar, CornerRadius::same(3), p.cell_free);
            let filled = bar.with_max_x(bar.left() + bar.width() * share);
            painter.rect_filled(filled, CornerRadius::same(3), p.accent_fill);
        }
    }

    /// 256 addresses in four lines of 64.
    fn grid(&mut self, ui: &mut Ui, rect: Rect, targets: &[Ipv4Addr], block: Ipv4Addr) {
        const LABEL: f32 = 38.0;
        let p = pal();
        let cells = model::block(block, targets, &self.rows);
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
        let base = u32::from(block);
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
                self.scan_ui.choose(ip);
            }
        }
    }

    /// The list of ranges, for a site with more than one.
    fn block_chooser(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        blocks: &[Ipv4Addr],
        shown: Ipv4Addr,
        with_place: bool,
    ) {
        let mut online: HashMap<Ipv4Addr, usize> = HashMap::new();
        for row in self.rows.iter().filter(|r| r.online) {
            *online.entry(model::base(row.ip)).or_default() += 1;
        }
        let label = |b: &Ipv4Addr| {
            let count = online.get(b).copied().unwrap_or_default();
            trf!("{}/24 · {} máy đang bật", "{}/24 · {} online", b, count)
        };
        let mut items: Vec<_> = blocks.iter().map(|b| (*b, label(b))).collect();
        let place = blocks.iter().position(|b| *b == shown);
        if place.is_none() {
            items.push((shown, label(&shown)));
        }
        theme::at(ui, rect, |ui| {
            if let Some(b) = theme::select(ui, "block", 270.0, shown, &items) {
                self.scan_ui.block = Some(b);
            }
        });
        if let (true, Some(place)) = (with_place, place) {
            let text = trf!("Dải {} trên {}", "Range {} of {}", place + 1, blocks.len());
            let at = rect.left_center() + vec2(284.0, 0.0);
            theme::text(ui.painter(), at, 120.0, &text, theme::regular(12.5), pal().text2);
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
        let label = if rect.width() > 620.0 { tr("Xuất Excel", "Export") } else { "" };
        let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
        let free = !self.exporting && !self.rows.is_empty();
        let left = tools.with_max_x(tools.right() - button.natural_width(ui) - 8.0);
        let export = theme::at_right(ui, tools, |ui| ui.add_enabled(free, button));
        let export = export.on_hover_text(tr(
            "Lưu danh sách đang hiện thành tệp Excel hoặc CSV",
            "Save this list as an Excel or CSV file",
        ));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(left), |ui| {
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
        let table =
            export.clicked().then(|| self.device_table(tr("Quét mạng", "Scan"), &shown));

        let mut inner = theme::card_at(ui.painter(), rect);
        inner.max.y -= theme::TABLE_FOOT;
        let loaded = self.data.site == self.settings.site;
        if loaded && self.data.devices.is_empty() && self.rows.is_empty() {
            if !self.is_scanning_here() {
                let text = trf!(
                    "Bấm Quét để tìm các thiết bị trong {}. Thiết bị hiện ra ngay trong lúc quét.",
                    "Press Scan to find the devices in {}. They appear while the scan runs.",
                    self.scan_ui.targets
                );
                let title = tr("Chưa có thiết bị nào", "No devices yet");
                let icon = (icons::SCAN, (p.accent_soft, p.accent));
                let button = theme::button(Kind::Primary, tr("Quét", "Scan")).icon(icons::SCAN);
                if empty(ui, inner, Some(icon), (title, &text), Some(button)) {
                    self.scan_clicked();
                }
            }
            return;
        }
        let site = self.site();
        let wide = rect.width() > 620.0;
        let column = |title, min, share| Column { title, min, share };
        let mut columns = vec![
            column(tr("Địa chỉ IP", "Address"), 112.0, 0.1),
            column(tr("Tên", "Name"), 110.0, 1.2),
        ];
        if wide {
            columns.push(column(tr("Loại", "Type"), 146.0, 0.2));
        }
        columns.push(column(tr("Hãng, model", "Maker, model"), 100.0, 1.0));
        columns.push(column(tr("Trạng thái", "State"), 138.0, 0.0));
        let last = columns.len() - 1;
        let selected = self.scan_ui.selected;
        let is_selected = |i: usize| Some(shown[i].ip) == selected;
        let key = |i: usize| (shown[i].device, shown[i].ip);
        let tested = self.settings.port_list();
        let mut action = None;
        let menu = |ui: &mut Ui, i: usize| {
            if let Some(what) = menu::show(ui, shown[i], &tested) {
                action = Some((what, shown[i].clone()));
            }
        };
        let list = ("scan", &columns[..], shown.len(), theme::ROW_H);
        let paint = |ui: &mut theme::RowUi, i: usize| {
            let row = shown[i];
            ui.text(0, &row.ip.to_string(), theme::mono(12.5), p.text);
            let (name, color) = name_of(row);
            ui.text(1, name, theme::semi(13.0), color);
            if wide {
                ui.kind(2, kind_icon(row.kind()), &row.kind_text(), row.basis());
            }
            ui.text(last - 1, &maker_and_model(row, site), theme::regular(13.0), p.text2);
            let (label, tone) = theme::state_badge(row.state);
            ui.badge(last, label, tone);
        };
        let clicked = theme::table(ui, inner, list, key, is_selected, paint, menu);
        let nothing = shown.is_empty() && loaded && !self.is_scanning_here();
        let below = inner.with_min_y(inner.top() + theme::HEAD_H);
        let clear = nothing && no_match(ui, below, &self.scan_ui.search);
        let clicked = clicked.map(|i| shown[i].ip);
        if clear {
            self.scan_ui.filter = Filter::All;
            self.scan_ui.search.clear();
        }
        if let Some(ip) = clicked {
            self.scan_ui.choose(ip);
        }
        if let Some((what, row)) = action {
            self.device_action(ui, what, &row);
        }
        if let Some(table) = table {
            self.export(table);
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
        theme::page(ui, inner, "details", |ui| {
            facts(ui, &row, site.as_ref());
            self.device_profile(ui, &row);
        });

        let half = (buttons.width() - 8.0) / 2.0;
        let mut target = None;
        theme::at(ui, buttons, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let web = open::web_port(row.ports());
            let button = theme::button(Kind::Soft, tr("Mở trang web", "Web page"));
            let button = button.icon(icons::OPEN).width(half);
            ui.horizontal(|ui| {
                let ping = theme::button(Kind::Soft, "Ping").icon(icons::PULSE).width(half);
                if ui.add(ping).clicked() {
                    self.attempt(Then::Ping(row.ip));
                }
                let r = ui.add_enabled(web.is_some(), button);
                if let Some(port) = web.filter(|_| r.clicked()) {
                    open::web(row.ip, port);
                }
                r.on_disabled_hover_text(tr("Thiết bị không mở cổng web.", "No open web port."));
            });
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
                    let mut button = theme::button(kind, refuse).width(half);
                    if half > 140.0 {
                        button = button.icon(icons::BLOCK);
                    }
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
    theme::icon_tile(ui.painter(), tile, kind_icon(row.kind()), tone.colors());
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
    let words = row.basis().map_or("", basis_name);
    // In a small window the type needs the whole line, and how sure it is stands below it.
    let is_narrow = width < 280.0;
    let beside = row.basis().is_some() && !is_narrow;
    let room = if beside { theme::sureness_width(ui, words) + 12.0 } else { 0.0 };
    let mut at = theme::fact_with(ui, tr("Loại", "Type"), &row.kind_text(), false, room);
    if let Some(basis) = row.basis() {
        if is_narrow {
            at = theme::fact_with(ui, tr("Độ chắc chắn", "Certainty"), "", false, 0.0);
            at.x -= 12.0;
        }
        theme::sureness(ui, at, basis, words);
    }
    theme::fact(ui, tr("Hãng", "Maker"), &vendor_text(row, site), false);
    if let Some(model) = &row.identity.model {
        theme::fact(ui, "Model", &about::found_text(model), false);
    }
    if let Some(system) = &row.identity.system {
        theme::fact(ui, tr("Hệ điều hành", "System"), &about::system_text(system), false);
    }
    for (name, value) in [("Serial", &row.identity.serial), ("Firmware", &row.identity.firmware)] {
        if let Some(value) = value {
            theme::fact(ui, name, &value.value, true);
        }
    }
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

    if let Some(text) = about::chosen_text(row) {
        ui.add_space(8.0);
        hint_box(ui, Tone::Neutral, Some(icons::EDIT), &text);
    }
    let why = about::why(row);
    if !why.is_empty() {
        ui.add_space(8.0);
        let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
        frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = tr("Vì sao nhận ra", "Why the app thinks so");
            theme::label(ui, title, theme::semi(12.5), p.text);
            ui.add_space(3.0);
            theme::label(ui, &why, theme::regular(12.5), p.text2);
        });
    }

    let is_gateway = site.is_some_and(|s| s.gateway_ip == Some(row.ip));
    let opens_network = matches!(row.kind(), Some(IdKind::AccessPoint | IdKind::Router));
    let hint = match row.mac {
        _ if opens_network && row.state == State::Unknown && !is_gateway => Some((
            Tone::Warning,
            tr(
                "Một bộ phát Wi-Fi lạ có thể mở đường vào mạng nội bộ. Hãy hỏi người lắp đặt.",
                "An unknown router or access point can open a way into the network. Ask who \
                 installed it.",
            ),
        )),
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
        let icon = match tone {
            Tone::Warning => Some(icons::WARNING),
            _ => row.mac.is_none().then_some(icons::UNKNOWN),
        };
        hint_box(ui, tone, icon, text);
    }
}

/// A coloured box with one message. A neutral one is quiet.
pub fn hint_box(ui: &mut Ui, tone: Tone, icon: Option<icons::Icon>, text: &str) {
    let (bg, fg) = tone.colors();
    let color: Color32 = if tone == Tone::Neutral { pal().text2 } else { fg };
    let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            if let Some(icon) = icon {
                let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                theme::icon(ui.painter(), icon, at.center(), 15.0, color);
            }
            ui.vertical(|ui| theme::label(ui, text, theme::regular(12.5), color));
        });
    });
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
