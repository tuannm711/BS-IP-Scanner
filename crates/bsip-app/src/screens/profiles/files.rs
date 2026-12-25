//! Attached files.

use super::asks::Question;
use super::parts::{self, heading};
use super::{Act, OpenUi};
use crate::attach::{may_open, safe_name, size_text, MAX_SIZE};
use crate::book::{Ask, News};
use crate::i18n::{date, tr};
use crate::theme::{self, pal};
use crate::{icons, trf};
use bsip_core::profile::Profile;
use eframe::egui::{vec2, CornerRadius, Sense, Shape, Stroke, Ui};
use std::path::PathBuf;

/// Reads files for a profile, on a thread of its own.
fn read(profile: u64, paths: Vec<PathBuf>) -> News {
    let (mut files, mut bad) = (vec![], vec![]);
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_SIZE);
        match std::fs::read(&path) {
            Ok(content) if small => files.push((name, content.into())),
            _ => bad.push(name),
        }
    }
    News::FilesRead(profile, files, bad)
}

pub fn show(ui: &mut Ui, one: &Profile, state: &mut OpenUi, acts: &mut Vec<Act>) {
    let p = pal();
    let id = one.id;
    let sum = one.files.iter().map(|f| f.size).sum();
    let title = match one.files.len() {
        0 => tr("Chưa có tệp nào", "No file yet").into(),
        n => trf!("{} tệp, {}", "{} files, {}", n, size_text(sum)),
    };
    if heading(ui, &title, Some(tr("Thêm tệp", "Add files"))) {
        acts.push(Act::Aside(Box::new(move |help| {
            if let Some(paths) = help.files.pick_files() {
                (help.tell)(read(id, paths));
            }
        })));
    }
    if !one.files.is_empty() {
        let columns = [
            (tr("Tên tệp", "File"), 0.4),
            (tr("Thuộc về", "Belongs to"), 0.2),
            (tr("Cỡ", "Size"), 0.12),
            (tr("Ngày thêm", "Added"), 0.14),
            ("", 0.14),
        ];
        let size = (one.files.len(), 44.0);
        parts::list(ui, "files", &columns, size, None, |ui, i, cells| {
            let f = &one.files[i];
            let (at, width) = cells[0];
            let name = f.name.to_lowercase();
            let pictures = [".png", ".jpg", ".jpeg", ".bmp", ".gif", ".webp"];
            let is_picture = pictures.iter().any(|end| name.ends_with(end));
            let icon = if is_picture { icons::IMAGE } else { icons::FILE };
            theme::icon(ui.painter(), icon, at + vec2(8.0, 0.0), 16.0, p.text2);
            let cell = (at + vec2(26.0, 0.0), width - 26.0);
            parts::cell(ui, cell, &f.name, theme::semi(13.0), p.text);
            let owner = one.items.iter().find(|i| i.id == f.item).map(|i| i.name.as_str());
            let owner = owner.unwrap_or(tr("Địa điểm", "The site"));
            parts::cell(ui, cells[1], owner, theme::regular(13.0), p.text2);
            parts::cell(ui, cells[2], &size_text(f.size), theme::regular(13.0), p.text2);
            parts::cell(ui, cells[3], &date(f.added), theme::regular(13.0), p.text2);
            let (at, width) = cells[4];
            let place = |n: f32| at + vec2(width - 12.0 - 28.0 * n, 0.0);
            let salt = ui.id().with(("file", f.id));
            if may_open(&f.name) {
                let hint = tr("Mở", "Open");
                let open = theme::icon_button(ui, place(2.0), salt.with(0), icons::OPEN, hint);
                if open.clicked() {
                    acts.push(Act::Ask(Ask::OpenFile(f.id, f.name.clone())));
                }
            }
            let hint = tr("Lưu ra ngoài (không mã hoá)", "Save a copy (not encrypted)");
            if theme::icon_button(ui, place(1.0), salt.with(1), icons::DOWNLOAD, hint).clicked() {
                let (file, name) = (f.id, safe_name(&f.name));
                acts.push(Act::Aside(Box::new(move |help| {
                    if let Some(path) = help.files.set_file_name(name).save_file() {
                        (help.ask)(Ask::SaveFile(file, path));
                    }
                })));
            }
            let hint = tr("Xoá", "Delete");
            if theme::icon_button(ui, place(0.0), salt.with(2), icons::TRASH, hint).clicked() {
                state.ask(Question::DeleteFile { profile: id, file: f.id, name: f.name.clone() });
            }
        });
    }
    ui.add_space(4.0);
    drop_area(ui);
    let dropped = ui.input(|i| i.raw.dropped_files.clone());
    let paths: Vec<_> = dropped.into_iter().filter_map(|f| f.path).collect();
    if !paths.is_empty() {
        acts.push(Act::Aside(Box::new(move |help| (help.tell)(read(id, paths)))));
    }
    ui.add_space(2.0);
    let text = tr(
        "Tệp được mã hoá cùng hồ sơ, tệp gốc giữ nguyên. Khi bấm Mở, phần mềm tạo một bản tạm và \
         xoá đi khi hồ sơ khoá. Mỗi tệp tối đa 50 MB.",
        "Files are encrypted with the profile, and the original stays as it is. Open makes a \
         temporary copy, which is deleted when the profiles lock. At most 50 MB each.",
    );
    theme::label(ui, text, theme::regular(12.5), p.text2);
}

fn drop_area(ui: &mut Ui) {
    let p = pal();
    let size = vec2(ui.available_width(), 96.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let over = ui.input(|i| !i.raw.hovered_files.is_empty());
    let (fill, color) = if over { (p.accent_soft, p.accent) } else { (p.subtle, p.border_strong) };
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    let edge = rect.shrink(1.0);
    let corners = [
        edge.left_top(),
        edge.right_top(),
        edge.right_bottom(),
        edge.left_bottom(),
        edge.left_top(),
    ];
    let line = Stroke::new(1.0_f32, color);
    ui.painter().extend(Shape::dashed_line(&corners, line, 6.0, 4.0));
    let title = tr("Kéo tệp vào đây để thêm", "Drop files here to add them");
    let about = tr("Bản lưu cấu hình, ảnh, sơ đồ, biên bản", "Settings, pictures, plans, papers");
    let lines = [
        (title, theme::semi(13.5), p.text, -10.0),
        (about, theme::regular(12.5), p.text2, 11.0),
    ];
    for (text, font, color, y) in lines {
        let width = theme::width_of(ui, text, font.clone());
        let at = rect.center() + vec2(-width / 2.0, y);
        theme::text(ui.painter(), at, width + 4.0, text, font, color);
    }
}
