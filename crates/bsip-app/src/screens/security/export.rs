//! The security of a site on paper, or as tables.

use super::services::{encryption, rating};
use super::{certificates, flaws};
use crate::app::App;
use crate::i18n::{date, date_time, now, tr};
use crate::infra::Infra;
use crate::print::save_pdf;
use crate::screens::dialogs::{action, actions, modal, violet};
use crate::screens::monitor::asks::{head, named};
use crate::screens::profiles::asks::measure;
use crate::screens::scan::hint_box;
use crate::sheet::{Sheet, Style, Writer};
use crate::shield::{self, Shield};
use crate::theme::{self, Kind, Tone};
use crate::{icons, issues, trf, words};
use bsip_core::export::{book, Table};
use bsip_core::security::judge::{is_managed, Danger, Level};
use bsip_core::store::Told;
use eframe::egui::{self, Ui};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Form {
    #[default]
    Pdf,
    Excel,
}

/// What goes into the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    form: Form,
    issues: bool,
    accepted: bool,
    tables: bool,
    /// Without them the devices have numbers.
    names: bool,
}

impl Default for Parts {
    fn default() -> Self {
        Self { form: Form::Pdf, issues: true, accepted: true, tables: true, names: true }
    }
}

pub fn ask(app: &mut App, ctx: &egui::Context, parts: &mut Parts) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "export-security", |ui| {
        let title = tr("Xuất báo cáo bảo mật", "Export the security report");
        let about = tr(
            "Để gửi khách hoặc giữ lại so sánh lần sau.",
            "For a customer, or to compare with the next one.",
        );
        head(ui, icons::DOWNLOAD, violet(), title, about);
        named(ui, tr("Dạng tệp", "Kind of file"), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let items =
                    [(Form::Pdf, tr("PDF, khổ A4", "PDF, A4 paper")), (Form::Excel, "Excel")];
                theme::choice(ui, &mut parts.form, &items);
            });
        });
        named(ui, tr("Gồm có", "It contains"), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let line = |ui: &mut Ui, value: &mut bool, label: &str| theme::check(ui, value, label);
            let label = tr("Vấn đề và cách khắc phục", "The dangers and how to repair them");
            line(ui, &mut parts.issues, label);
            let label = tr("Rủi ro đã chấp nhận, kèm lý do", "Accepted risks with the reasons");
            line(ui, &mut parts.accepted, label);
            let label = tr("Bảng dịch vụ và chứng chỉ", "The services and certificates");
            line(ui, &mut parts.tables, label);
            let label = tr("Địa chỉ IP và tên thiết bị", "Addresses and names of the devices");
            line(ui, &mut parts.names, label);
        });
        let text = tr(
            "Báo cáo chỉ rõ chỗ hở của mạng. Hãy gửi thẳng cho người phụ trách.",
            "The report shows where the network is open. Give it only to the person in charge.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        let ready = (parts.issues || parts.accepted || parts.tables) && !app.exporting;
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
        app.export_security(ctx, *parts);
    }
    answer.is_none() && !closed
}

/// What the report is about, and whether it may name the devices. The notes of the user stay out of
/// it, because customers read it.
struct Source<'a> {
    infra: &'a Infra,
    shield: &'a Shield,
    names: bool,
    now: i64,
    /// Their places are their numbers.
    order: Vec<i64>,
}

impl<'a> Source<'a> {
    fn new(infra: &'a Infra, shield: &'a Shield, names: bool, now: i64) -> Self {
        let mut order: Vec<i64> = shield.checked.keys().copied().collect();
        order.sort_by_key(|d| (infra.ip(*d), *d));
        Self { infra, shield, names, now, order }
    }

    fn name(&self, device: i64) -> String {
        if self.names {
            let name = self.infra.device_name(device);
            let ip = self.infra.ip(device).map(|ip| ip.to_string()).unwrap_or_default();
            return if name == ip { ip } else { format!("{name} ({ip})") };
        }
        let number = self.order.iter().position(|d| *d == device).map_or(0, |i| i + 1);
        trf!("Thiết bị {}", "Device {}", number)
    }

    fn at(&self, device: i64, port: u16) -> String {
        match port {
            0 => self.name(device),
            _ => trf!("{}, cổng {}", "{}, port {}", self.name(device), port),
        }
    }

    /// Something that a device said, which often has its name in it.
    fn words(&self, text: &str) -> String {
        if self.names { text.into() } else { tr("Đã lược", "Left out").into() }
    }

    fn services(&self) -> Vec<&'a Told> {
        let mut all: Vec<&Told> = self.shield.told.iter().collect();
        all.sort_by_key(|t| (self.infra.ip(t.device), t.service.port));
        all
    }

    fn service_name(&self, told: &Told) -> &'static str {
        let kind = self.infra.known(told.device).and_then(|k| k.kind);
        issues::service_name(told.service.kind, is_managed(kind))
    }

    /// Only the names of programs that the app knows are free of names of devices.
    fn program(&self, told: &Told) -> String {
        let known = !told.service.products.is_empty();
        match issues::program(&told.service) {
            Some(program) if self.names || known => program,
            _ => tr("Không cho biết", "Not known").into(),
        }
    }

    fn places(&self, all: &[&Danger]) -> String {
        let mut out: Vec<String> = vec![];
        for d in all {
            let mut text = self.at(d.device, d.port);
            if let Some(until) = d.until() {
                text += &format!(", {}", issues::end_text(until, self.now));
            }
            if !out.contains(&text) {
                out.push(text);
            }
        }
        out.join("\n")
    }
}

fn paper(source: &Source, parts: Parts, measure: &dyn Fn(&str, Style) -> f32) -> Sheet {
    let shield = source.shield;
    let site = &source.infra.site.name;
    let title = tr("Báo cáo bảo mật mạng", "Network security report");
    let checked = shield.checks.first().map(|c| {
        let time = date_time(c.started);
        trf!("Kiểm tra lúc {}, {} thiết bị", "Checked at {}, {} devices", time, c.devices)
    });
    let mut w = Writer::new(&format!("{title}, {site}"), measure);
    let day = trf!("Ngày in {}", "Printed {}", date(source.now));
    w.top(title, site, &day);
    if let Some(checked) = checked {
        w.text(&checked, Style::Body);
    }
    if let Some(day) = &shield.data {
        let day = crate::flaws::day(day);
        let text = trf!("Đối chiếu với dữ liệu lỗ hổng ngày {}", "Compared with data of {}", day);
        w.text(&text, Style::Body);
    }
    let text = tr(
        "Phần mềm chỉ đọc những gì dịch vụ tự nói ra. Phần mềm không đăng nhập, không thử mật khẩu \
         và không thử khai thác lỗ hổng, nên báo cáo này không phải là lời bảo đảm rằng mạng an \
         toàn.",
        "The app only reads what the services say. It does not log in, tries no passwords and no \
         weaknesses, so this report is no promise that the network is safe.",
    );
    w.text(text, Style::Small);

    if parts.issues {
        let open = shield.open(source.now);
        w.head(tr("Tóm tắt", "Summary"));
        for level in [Level::High, Level::Warning, Level::Advice] {
            let number = shield::count(&open, level).to_string();
            w.row(issues::level_name(level), &number, Style::Body);
        }
        let accepted = shield.in_force(source.now).len().to_string();
        w.row(tr("Đã chấp nhận", "Accepted"), &accepted, Style::Body);
        for (issue, all) in &open {
            w.head(&format!("{}: {}", issues::level_name(issue.level()), issues::title(*issue)));
            w.row(tr("Thiết bị", "Devices"), &source.places(all), Style::Body);
            w.row(tr("Vì sao", "Why"), issues::why(*issue), Style::Body);
            // The last step is about the app, which the customer does not have.
            let mut steps = issues::steps(*issue, shield::devices(all).len());
            steps.pop();
            for (i, (title, text)) in steps.iter().enumerate() {
                let name = trf!("Bước {}", "Step {}", i + 1);
                w.row(&name, &format!("{title}. {text}"), Style::Body);
            }
        }
        let found = flaws::lines(shield);
        if !found.is_empty() {
            w.head(tr("Lỗ hổng đã biết", "Known weaknesses"));
        }
        for (flaw, devices) in found {
            let names: Vec<_> = devices.iter().map(|d| source.name(*d)).collect();
            let text = trf!(
                "{}, điểm {}. {}. {}, {}. {}.",
                "{}, score {}. {}. {}, {}. {}.",
                flaw.product.text(),
                issues::points(flaw.flaw.points),
                issues::flaw_text(&flaw.flaw).trim_end_matches('.'),
                issues::fit_text(flaw.fit, &flaw.system),
                flaws::repaired_text(flaw),
                words::list(&names)
            );
            w.row(&flaw.flaw.number, &text, Style::Body);
        }
    }
    let accepted = shield.in_force(source.now);
    if parts.accepted {
        w.head(tr("Rủi ro đã chấp nhận", "Accepted risks"));
        if accepted.is_empty() {
            w.text(tr("Không có.", "None."), Style::Body);
        }
        for a in accepted {
            let text = trf!(
                "{}. {}. Chấp nhận {}, xem lại {}.",
                "{}. {}. Accepted on {}, until {}.",
                source.name(a.device),
                a.reason.trim_end_matches('.'),
                date(a.created),
                date(a.until)
            );
            w.row(issues::title(a.issue), &text, Style::Body);
        }
    }
    if parts.tables {
        w.head(tr("Dịch vụ", "Services"));
        for told in source.services() {
            let (way, _) = encryption(&told.service);
            let (rating, _) = rating(shield, told, source.now);
            let text = trf!(
                "{}: {}. Mã hoá: {}. {}.",
                "{}: {}. Encryption: {}. {}.",
                source.service_name(told),
                source.program(told),
                way,
                rating
            );
            w.row(&source.at(told.device, told.service.port), &text, Style::Body);
        }
        if certificates::count(shield) > 0 {
            w.head(tr("Chứng chỉ", "Certificates"));
        }
        for told in source.services() {
            let Some(tls) = &told.service.tls else { continue };
            let Some(c) = &tls.certificate else { continue };
            let text = trf!(
                "{}, {} {}, tới {}. {}.",
                "{}, {} {}, until {}. {}.",
                source.words(&c.subject),
                c.key,
                c.bits,
                date(c.until),
                certificates::result(shield, told, source.now).0
            );
            w.row(&source.at(told.device, told.service.port), &text, Style::Body);
        }
    }
    w.finish()
}

fn tables(source: &Source, parts: Parts) -> Vec<Table> {
    let shield = source.shield;
    let head = |all: &[&str]| all.iter().map(|h| h.to_string()).collect::<Vec<_>>();
    let mut out = vec![];
    if parts.issues {
        let mut rows = vec![];
        for (issue, all) in shield.open(source.now) {
            let mut steps = issues::steps(issue, shield::devices(&all).len());
            steps.pop();
            let steps: Vec<_> = steps.iter().map(|(title, _)| title.to_string()).collect();
            for place in source.places(&all).lines() {
                rows.push(vec![
                    issues::level_name(issue.level()).into(),
                    issues::title(issue).into(),
                    place.into(),
                    issues::sentence(issue).into(),
                    steps.join("; "),
                ]);
            }
        }
        out.push(Table {
            name: tr("Cần xử lý", "To do").into(),
            head: head(&[
                tr("Mức", "Level"),
                tr("Vấn đề", "Danger"),
                tr("Thiết bị", "Device"),
                tr("Giải thích", "Explanation"),
                tr("Cách khắc phục", "How to repair it"),
            ]),
            rows,
        });
        let line = |(w, devices): (&bsip_core::security::judge::Weakness, Vec<i64>)| {
            let one = |device: &i64| {
                vec![
                    w.flaw.number.clone(),
                    source.name(*device),
                    w.product.text(),
                    w.flaw.repaired.clone(),
                    issues::points(w.flaw.points),
                    issues::fit_text(w.fit, &w.system),
                    flaws::level_text(w).0.into(),
                    issues::flaw_text(&w.flaw),
                ]
            };
            devices.iter().map(one).collect::<Vec<_>>()
        };
        out.push(Table {
            name: tr("Lỗ hổng", "Weaknesses").into(),
            head: head(&[
                "CVE",
                tr("Thiết bị", "Device"),
                tr("Đang chạy", "It runs"),
                tr("Đã vá từ", "Repaired in"),
                tr("Điểm", "Score"),
                tr("Độ khớp", "How it fits"),
                tr("Mức", "Level"),
                tr("Giải thích", "Explanation"),
            ]),
            rows: flaws::lines(shield).into_iter().flat_map(line).collect(),
        });
    }
    if parts.accepted {
        let line = |a: &&bsip_core::store::Accepted| {
            vec![
                issues::title(a.issue).to_string(),
                source.name(a.device),
                a.reason.clone(),
                date(a.created),
                date(a.until),
            ]
        };
        out.push(Table {
            name: tr("Rủi ro đã chấp nhận", "Accepted risks").into(),
            head: head(&[
                tr("Vấn đề", "Danger"),
                tr("Thiết bị", "Device"),
                tr("Lý do", "Reason"),
                tr("Chấp nhận", "Accepted"),
                tr("Xem lại", "Until"),
            ]),
            rows: shield.in_force(source.now).iter().map(line).collect(),
        });
    }
    if parts.tables {
        let line = |t: &&Told| {
            vec![
                source.name(t.device),
                t.service.port.to_string(),
                source.service_name(t).into(),
                source.program(t),
                encryption(&t.service).0,
                rating(shield, t, source.now).0.into(),
            ]
        };
        out.push(Table {
            name: tr("Dịch vụ", "Services").into(),
            head: head(&[
                tr("Thiết bị", "Device"),
                tr("Cổng", "Port"),
                tr("Dịch vụ", "Service"),
                tr("Phần mềm và phiên bản", "Software and version"),
                tr("Mã hoá", "Encryption"),
                tr("Đánh giá", "Rating"),
            ]),
            rows: source.services().iter().map(line).collect(),
        });
        let line = |t: &&Told| {
            let tls = t.service.tls.as_ref()?;
            let c = tls.certificate.as_ref()?;
            let by = if c.own { tr("Tự ký", "Itself") } else { c.issuer.as_str() };
            Some(vec![
                source.at(t.device, t.service.port),
                source.words(&c.subject),
                by.to_string(),
                date(c.until),
                format!("{} {}", c.key, c.bits),
                certificates::tls_text(&tls.versions),
                certificates::result(shield, t, source.now).0,
            ])
        };
        out.push(Table {
            name: tr("Chứng chỉ", "Certificates").into(),
            head: head(&[
                tr("Thiết bị", "Device"),
                tr("Cấp cho", "For"),
                tr("Cấp bởi", "By"),
                tr("Hết hạn", "Ends"),
                tr("Khoá", "Key"),
                "TLS",
                tr("Kết quả", "Result"),
            ]),
            rows: source.services().iter().filter_map(line).collect(),
        });
    }
    out
}

/// Every word of the report and of the tables.
#[cfg(test)]
pub fn everything(infra: &Infra, shield: &Shield, names: bool) -> String {
    use crate::sheet::Piece;
    let source = Source::new(infra, shield, names, now());
    let parts = Parts { names, ..Parts::default() };
    // Letters without a width, so that no line is broken.
    let sheet = paper(&source, parts, &|_, _| 0.0);
    let text = |piece: &Piece| match piece {
        Piece::Text { text, .. } => text.to_string(),
        Piece::Line { .. } | Piece::Area { .. } => String::new(),
    };
    let mut out: Vec<String> = sheet.pages.iter().flatten().map(text).collect();
    for table in tables(&source, parts) {
        assert!(table.rows.iter().all(|r| r.len() == table.head.len()), "{}", table.name);
        out.extend(table.rows.into_iter().flatten());
    }
    out.join("\n")
}

/// Both files in this folder, to look at them.
#[cfg(test)]
pub fn write_both(ctx: &egui::Context, infra: &Infra, shield: &Shield, folder: &std::path::Path) {
    let source = Source::new(infra, shield, true, now());
    let sheet = paper(&source, Parts::default(), &measure(ctx));
    save_pdf(&sheet, &folder.join("bsip-security.pdf")).unwrap();
    let tables = book(&tables(&source, Parts::default())).unwrap();
    std::fs::write(folder.join("bsip-security.xlsx"), tables).unwrap();
}

impl App {
    fn export_security(&mut self, ctx: &egui::Context, parts: Parts) {
        let (infra, shield) = (self.data.infra.clone(), self.data.shield.clone());
        let source = Source::new(&infra, &shield, parts.names, now());
        self.exporting = true;
        let name = trf!("Bảo mật {} {}", "Security {} {}", infra.site.name, date(source.now));
        let name = name.replace('/', "-");
        let (kind, end, write): (_, _, crate::worker::Writer) = match parts.form {
            Form::Pdf => {
                let sheet = paper(&source, parts, &measure(ctx));
                ("PDF", "pdf", Box::new(move |path| save_pdf(&sheet, path)))
            }
            Form::Excel => {
                let tables = tables(&source, parts);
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
