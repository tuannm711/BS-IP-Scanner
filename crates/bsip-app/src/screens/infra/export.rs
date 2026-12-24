//! The network on paper, as a picture or as tables.

use super::drawing::{self, draw, Canvas, Face};
use super::{gears, switch, vlans, Shade};
use crate::app::App;
use crate::i18n::{date, date_time, now, tr};
use crate::icons;
use crate::infra::Infra;
use crate::plate::{save_pdf, save_png, Mark, Pages, Pen, Plate, A3};
use crate::screens::dialogs::{action, actions, modal, violet};
use crate::screens::monitor::asks::{head, named};
use crate::screens::scan::hint_box;
use crate::theme::{self, Kind, Tone};
use crate::trf;
use bsip_core::export::{book, Table};
use eframe::egui::{self, pos2, Color32, Ui};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Form {
    #[default]
    Pdf,
    Png,
    Excel,
}

/// What goes into the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    form: Form,
    map: bool,
    ports: bool,
    vlans: bool,
    serials: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self { form: Form::Pdf, map: true, ports: true, vlans: true, serials: false }
    }
}

impl Parts {
    /// The kinds of files hold different things.
    fn is_empty(self) -> bool {
        let tables = self.ports || self.vlans || self.serials;
        match self.form {
            Form::Pdf => !self.map && !tables,
            Form::Png => false,
            Form::Excel => !tables,
        }
    }
}

pub fn ask(app: &mut App, ctx: &egui::Context, parts: &mut Parts) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "export-infra", |ui| {
        let title = tr("Xuất hạ tầng mạng", "Export the network");
        let about = tr(
            "Để in, gửi khách hoặc đưa vào hồ sơ bàn giao.",
            "To print it, for a customer, or for the handover.",
        );
        head(ui, icons::DOWNLOAD, violet(), title, about);
        named(ui, tr("Dạng tệp", "Kind of file"), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let items = [
                    (Form::Pdf, tr("PDF, khổ A3", "PDF, A3 paper")),
                    (Form::Png, tr("Ảnh PNG", "PNG picture")),
                    (Form::Excel, "Excel"),
                ];
                theme::choice(ui, &mut parts.form, &items);
            });
        });
        named(ui, tr("Gồm có", "It contains"), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let line = |ui: &mut Ui, on: bool, value: &mut bool, label: &str| {
                ui.add_enabled_ui(on, |ui| {
                    // What this kind of file cannot hold is not ticked either.
                    let mut shown = *value && on;
                    theme::check(ui, &mut shown, label);
                    if on {
                        *value = shown;
                    }
                });
            };
            let is_paper = parts.form == Form::Pdf;
            if parts.form == Form::Png {
                let mut always = true;
                let label = tr("Sơ đồ mạng", "The map");
                ui.add_enabled_ui(false, |ui| theme::check(ui, &mut always, label));
            } else {
                line(ui, is_paper, &mut parts.map, tr("Sơ đồ mạng", "The map"));
            }
            let more = parts.form != Form::Png;
            let label = tr("Bảng cổng của từng switch", "The ports of every switch");
            line(ui, more, &mut parts.ports, label);
            let label = tr("VLAN và kết quả rà soát", "The VLANs and their review");
            line(ui, more, &mut parts.vlans, label);
            let label = tr(
                "Số serial và phiên bản phần mềm",
                "Serial numbers and firmware versions",
            );
            line(ui, more, &mut parts.serials, label);
        });
        let text = tr(
            "Tệp không bao giờ có chuỗi đọc hay mật khẩu SNMP.",
            "The file never contains communities or passwords of SNMP.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::SHIELD), text);
        let ready = !parts.is_empty() && !app.exporting;
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Xuất", "Export"), true)
                    .icon(icons::DOWNLOAD)
                    .enabled(ready),
            ],
        );
    });
    if answer == Some(1) {
        app.export_infra(ctx, *parts);
    }
    answer.is_none() && !closed
}

fn measure(ctx: &egui::Context) -> impl Fn(&str, Face, f32) -> f32 + '_ {
    |text, face, size| {
        // Larger than on the screen, so that rounding matters less.
        let size = size * 2.0;
        let font = match face {
            Face::Plain => theme::regular(size),
            Face::Semi => theme::semi(size),
            Face::Code => theme::mono(size),
        };
        ctx.fonts(|f| f.layout_no_wrap(text.into(), font, Color32::BLACK).size().x) / 2.0
    }
}

/// The page with the map.
fn map_page(infra: &Infra, shade: Shade, measure: &dyn Fn(&str, Face, f32) -> f32) -> Vec<Mark> {
    let p = theme::paper();
    let (left, right) = (42.0, A3.0 - 42.0);
    let mut pen = Pen::new(measure);
    let title = trf!("Sơ đồ mạng, {}", "Network map, {}", infra.site.name);
    pen.text(pos2(left, 52.0), 800.0, &title, Face::Semi, 18.0, p.text);
    let read = infra.times().map(|(_, last)| date_time(last));
    let about = match read {
        Some(read) => trf!("Đọc từ switch lúc {}", "Read from the switches at {}", read),
        None => trf!("Ghi ngày {}", "Written on {}", date(now())),
    };
    pen.text(pos2(left, 74.0), 800.0, &about, Face::Plain, 10.5, p.text2);

    let layout = drawing::layout(infra);
    let (top, bottom) = (100.0, A3.1 - 84.0);
    let scale = ((right - left) / layout.size.x.max(1.0))
        .min((bottom - top) / layout.size.y.max(1.0))
        .min(1.25);
    let mut chart = Pen::new(measure);
    chart.scale = scale;
    chart.origin = pos2((A3.0 - layout.size.x * scale) / 2.0, top);
    draw(&mut chart, infra, &layout, &p, (shade, None));
    pen.marks.append(&mut chart.marks);

    let (mut x, y) = (left, A3.1 - 60.0);
    for (mood, dash, text) in drawing::legend(shade) {
        let color = drawing::legend_color(mood, &p);
        pen.line(&[pos2(x, y), pos2(x + 24.0, y)], 2.0, color, dash);
        pen.text(pos2(x + 31.0, y), 300.0, &text, Face::Plain, 10.0, p.text2);
        x += 31.0 + measure(&text, Face::Plain, 10.0) + 22.0;
    }
    pen.marks
}

fn tables(infra: &Infra, parts: Parts) -> Vec<Table> {
    let mut all = vec![];
    let mut read: Vec<i64> = infra.saved.iter().map(|s| s.device).collect();
    read.sort_by_key(|id| infra.ip(*id));
    if parts.serials {
        all.push(gears::gear_table(infra, &read));
    }
    if parts.vlans {
        all.push(vlans::review_table(infra));
        all.push(issue_table(infra));
    }
    if parts.ports {
        all.extend(read.iter().map(|id| switch::port_table(infra, *id)));
    }
    all
}

fn issue_table(infra: &Infra) -> Table {
    let line = |i: &bsip_core::infra::review::Issue| {
        let (title, text) = vlans::issue_texts(infra, i);
        let kind = if i.is_hint() { tr("Gợi ý", "Hint") } else { tr("Cần xem", "Look at it") };
        vec![kind.to_string(), title, text]
    };
    let head = [tr("Mức", "Kind"), tr("Điều thấy", "Finding"), tr("Giải thích", "Explanation")];
    Table {
        name: tr("Kết quả rà soát VLAN", "Review of the VLANs").into(),
        head: head.map(String::from).to_vec(),
        rows: infra.issues.iter().map(line).collect(),
    }
}

fn plate(
    infra: &Infra,
    parts: Parts,
    shade: Shade,
    measure: &dyn Fn(&str, Face, f32) -> f32,
) -> Plate {
    let map = parts.map.then(|| map_page(infra, shade, measure));
    let mut pages = Pages::new(measure, map.into_iter().collect());
    for table in tables(infra, parts) {
        pages.title(&table.name);
        match table.rows.is_empty() {
            true => pages.note(tr("Không có gì.", "Nothing.")),
            false => pages.table(&table),
        }
    }
    pages.finish(&trf!("Hạ tầng mạng {}", "Network of {}", infra.site.name))
}

impl App {
    fn export_infra(&mut self, ctx: &egui::Context, parts: Parts) {
        let infra = self.data.infra.clone();
        self.exporting = true;
        let shade = self.infra_ui.shade;
        let name = trf!("Hạ tầng mạng {} {}", "Network {} {}", infra.site.name, date(now()));
        let name = name.replace('/', "-");
        let measure = measure(ctx);
        let (kind, end, write): (_, _, crate::worker::Writer) = match parts.form {
            Form::Pdf => {
                let plate = plate(&infra, parts, shade, &measure);
                ("PDF", "pdf", Box::new(move |path| save_pdf(&plate, path)))
            }
            Form::Png => {
                let marks = map_page(&infra, shade, &measure);
                ("PNG", "png", Box::new(move |path| save_png(&marks, A3, path)))
            }
            Form::Excel => {
                let tables = tables(&infra, parts);
                let write = move |path: &std::path::Path| {
                    std::fs::write(path, book(&tables).map_err(std::io::Error::other)?)
                };
                ("Excel", "xlsx", Box::new(write))
            }
        };
        let name = crate::attach::safe_name(&format!("{name}.{end}"));
        let files = self.files.clone().add_filter(kind, &[end]).set_file_name(name);
        self.worker.write_file(files, write);
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    /// The files as the user gets them, in the folder for temporary files.
    #[test]
    #[ignore = "needs the PDF printer of Windows"]
    fn the_files_can_be_opened() {
        let infra = drawing::tests::sample("files");
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let measure = measure(&ctx);
        let all = Parts { serials: true, ..Parts::default() };
        let folder = std::env::temp_dir();
        let (pdf, png) = (folder.join("bsip-map.pdf"), folder.join("bsip-map.png"));
        let _ = std::fs::remove_file(&pdf);
        let marks = map_page(&infra, Shade::default(), &measure);
        save_png(&marks, A3, &png).unwrap();
        assert!(std::fs::metadata(&png).unwrap().len() < 1_000_000);
        save_pdf(&plate(&infra, all, Shade::default(), &measure), &pdf).unwrap();
        // The printer writes the file a moment later.
        let is_whole = || std::fs::read(&pdf).is_ok_and(|f| f.len() > 1_000);
        for _ in 0..100 {
            if is_whole() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("no PDF was written");
    }

    #[test]
    fn everything_is_on_paper_but_no_secrets() {
        let infra = drawing::tests::sample("paper");
        let measure = |text: &str, _: Face, size: f32| text.chars().count() as f32 * size * 0.5;
        let all = Parts { serials: true, ..Parts::default() };
        let plate = plate(&infra, all, Shade::default(), &measure);
        assert!(plate.pages.len() >= 3);
        let mut texts = String::new();
        for mark in plate.pages.iter().flatten() {
            if let Mark::Text { text, at, .. } = mark {
                assert!(at.x >= 40.0 && at.x < A3.0 && at.y > 0.0 && at.y < A3.1, "{text} {at:?}");
                texts += text;
                texts.push('\n');
            }
        }
        for wanted in ["SW-TANG-1", "DEMO2350A001", "VLAN 99 chưa được khai báo", "23 – 24"] {
            assert!(texts.contains(wanted), "{wanted}");
        }
        assert!(!infra.accesses.is_empty());
        for access in &infra.accesses {
            for secret in [&access.secret, &access.privacy_secret, &access.user] {
                assert!(secret.is_empty() || !texts.contains(secret.as_str()));
            }
        }
        assert!(book(&tables(&infra, all)).unwrap().starts_with(b"PK"));
    }
}
