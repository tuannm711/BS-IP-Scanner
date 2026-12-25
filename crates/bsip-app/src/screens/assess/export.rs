//! The assessment on paper for a customer, or as tables.

use super::checks::{points_text, result};
use super::overview::{critical_text, first_three, since_text};
use super::todo::urgency_name;
use super::{group_tone, Filter};
use crate::advice::{self, Teller};
use crate::app::App;
use crate::book::Shared;
use crate::i18n::{clock, date, date_time, decimal, now, tr};
use crate::print::save_pdf;
use crate::screens::dialogs::{action, actions, modal, violet};
use crate::screens::monitor::asks::{head, named};
use crate::screens::profiles::asks::measure;
use crate::screens::scan::hint_box;
use crate::screens::tools::speed::mbps;
use crate::screens::tools::way::Way;
use crate::sheet::{Ink, Sheet, Style, Writer};
use crate::theme::{self, Kind, Tone};
use crate::{icons, trf};
use bsip_core::assess::{tasks, Group, Level, Mark};
use bsip_core::export::{book, Table};
use bsip_core::store::Assessment;
use eframe::egui;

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
    scores: bool,
    tasks: bool,
    checks: bool,
    speeds: bool,
    addresses: bool,
}

impl Default for Parts {
    fn default() -> Self {
        let form = Form::Pdf;
        Self { form, scores: true, tasks: true, checks: true, speeds: true, addresses: false }
    }
}

pub fn ask(app: &mut App, ctx: &egui::Context, parts: &mut Parts) -> bool {
    let rating = app.data.rating.clone();
    let Some(last) = rating.last() else { return false };
    let mut answer = None;
    let closed = modal(ctx, "export-assessment", |ui| {
        let title = tr("Xuất báo cáo đánh giá", "Export the assessment");
        let site = app.site().map(|s| s.name.clone()).unwrap_or_default();
        let about = trf!(
            "{}, đánh giá lúc {} ngày {}.",
            "{}, assessed at {} on {}.",
            site,
            clock(last.time),
            date(last.time)
        );
        head(ui, icons::DOWNLOAD, violet(), title, &about);
        let half = (ui.available_width() - 12.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.set_width(half);
                named(ui, tr("Loại tệp", "Kind of file"), |ui| {
                    let items = [
                        (Form::Pdf, tr("PDF, để gửi khách hàng", "PDF, for the customer").into()),
                        (Form::Excel, tr("Excel, để tự lọc", "Excel, to filter it").to_string()),
                    ];
                    let form = theme::select(ui, "form", half, parts.form, &items);
                    parts.form = form.unwrap_or(parts.form);
                });
            });
            ui.vertical(|ui| {
                named(ui, tr("Người lập", "Written by"), |ui| {
                    let hint = tr("Phòng kỹ thuật", "The IT department");
                    let by = &mut app.settings.report_by;
                    ui.add_enabled(parts.form == Form::Pdf, theme::input(by, hint, half));
                });
            });
        });
        named(ui, tr("Gồm có", "It contains"), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let label =
                tr("Điểm và so sánh với lần trước", "The score, compared with the one before");
            theme::check(ui, &mut parts.scores, label);
            let n = tasks(&last.outcomes).len();
            let label = trf!("{} khuyến nghị, kèm cách làm", "{} things to do, and how", n);
            theme::check(ui, &mut parts.tasks, &label);
            let label = trf!("Đủ {} điểm kiểm tra", "All {} checks", last.outcomes.len());
            theme::check(ui, &mut parts.checks, &label);
            let label = tr("Kết quả đo tốc độ và đường đi", "Speeds and the way to the internet");
            theme::check(ui, &mut parts.speeds, label);
            let label = tr("Địa chỉ IP của thiết bị", "Addresses of the devices");
            theme::check(ui, &mut parts.addresses, label);
        });
        let text = tr(
            "Báo cáo không có mật khẩu, tài khoản nhà mạng hay ghi chú riêng của bạn.",
            "It contains no passwords, no accounts of the provider and none of your notes.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::LOCK), text);
        let any = parts.scores || parts.tasks || parts.checks || parts.speeds;
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Chọn nơi lưu", "Choose where"), true)
                    .icon(icons::DOWNLOAD)
                    .enabled(any && !app.exporting),
            ],
        );
    });
    if answer == Some(1) {
        app.export_assessment(ctx, *parts);
    }
    answer.is_none() && !closed
}

/// What the report is about.
struct Source<'a> {
    teller: Teller<'a>,
    last: &'a Assessment,
    way: Option<&'a Way>,
    /// The customer, while the profile is open.
    customer: String,
    by: String,
    now: i64,
}

fn ink(tone: Tone) -> Ink {
    match tone {
        Tone::Good => Ink::Good,
        Tone::Bad => Ink::Bad,
        _ => Ink::Warning,
    }
}

fn paper(source: &Source, parts: Parts, measure: &dyn Fn(&str, Style) -> f32) -> Sheet {
    let Source { teller, last, .. } = source;
    let site = &teller.infra.site.name;
    let title = tr("Báo cáo đánh giá mạng", "Network assessment report");
    let mut w = Writer::new(&format!("{title}, {site}"), measure);
    let below = match source.customer.as_str() {
        "" => site.clone(),
        customer => format!("{customer}, {site}"),
    };
    w.top(title, &below, &date(last.time));
    let mut foot = "BS IP Scanner".to_string();
    if !source.by.trim().is_empty() {
        let by = source.by.trim();
        foot = trf!("Lập bởi {}, bằng BS IP Scanner", "Written by {} with BS IP Scanner", by);
    }
    w.sign(&foot);
    let all = tasks(&last.outcomes);
    let counted = |filter: Filter| last.outcomes.iter().filter(|o| filter.fits(o)).count();
    let known = counted(Filter::Passed) + counted(Filter::Failed);

    if parts.scores {
        let score = last.score.map_or("–".into(), |s| s.to_string());
        let mut lines = vec![];
        let level = last.score.map(|s| advice::level_name(Level::of(s)));
        let since = since_text(&teller.rating.assessments);
        let since = since.map(|s| first_small(&s));
        let first: Vec<String> =
            [level.map(String::from), since].into_iter().flatten().collect();
        lines.push(first.join(", "));
        let more: Vec<String> = [critical_text(last), first_three(last)]
            .into_iter()
            .flatten()
            .map(|t| format!("{t}."))
            .collect();
        lines.push(more.join(" "));
        w.score(&score, "/ 100", &lines);

        w.head(tr("Điểm theo nhóm", "Points of the groups"));
        for group in Group::ALL {
            let got = last.group(group);
            let share = got.unwrap_or(0) as f32 / group.points() as f32;
            let numbers = match got {
                Some(got) => format!("{got} / {}", group.points()),
                None => tr("chưa đo", "not measured").into(),
            };
            w.bar(advice::group_name(group), share, ink(group_tone(got, group)), &numbers);
        }
        w.head(tr("Nên làm trước", "Do this first"));
        if all.is_empty() {
            w.text(tr("Không còn việc nào.", "Nothing is left."), Style::Body);
        }
        for (i, task) in all.iter().take(4).enumerate() {
            let Some(o) = last.outcome(task.check) else { continue };
            let title = format!("{}. {}", i + 1, teller.title(o));
            let gain = trf!("+{} điểm", "+{} points", task.gain);
            w.point(&title, &gain, &format!("{}.", teller.reason(o)));
        }
    }
    w.head(tr("Phạm vi", "What was looked at"));
    let count = last.outcomes.len();
    let mut scope =
        trf!("Đã đo {} trên {} điểm.", "{} of {} checks were measured.", known, count);
    let unknown = counted(Filter::Unknown);
    if unknown > 0 {
        scope += &trf!(
            " {} điểm chưa đo được không bị trừ điểm.",
            " {} that were not measured cost no points.",
            unknown
        );
    }
    let left = counted(Filter::LeftOut);
    if left > 0 {
        scope += &trf!(" {} điểm không áp dụng ở đây.", " {} do not apply here.", left);
    }
    scope += tr(
        " Phần mềm chỉ đọc thông tin, không thử đăng nhập và không đổi gì trên thiết bị. Đây là \
         thang điểm của riêng phần mềm, không phải chứng nhận theo tiêu chuẩn nào.",
        " The app only reads. It tries no logins and changes nothing on any device. The scale \
         belongs to this app and is no certificate of any standard.",
    );
    w.text(&scope, Style::Body);

    if parts.tasks && !all.is_empty() {
        w.head(tr("Khuyến nghị và cách làm", "What to do, and how"));
        for task in &all {
            let Some(o) = last.outcome(task.check) else { continue };
            let end = trf!(
                "{}, {}, +{} điểm",
                "{}, {}, +{} points",
                urgency_name(task.urgency),
                advice::effort_text(o),
                task.gain
            );
            w.point(&teller.title(o), &end, &teller.why(o));
            for (name, value) in teller.facts(o) {
                w.row(name, &value, Style::Body);
            }
            // The last step is about the app, which the customer does not have.
            let mut steps = teller.steps(o);
            steps.pop();
            for (i, (title, text)) in steps.iter().enumerate() {
                let name = trf!("Bước {}", "Step {}", i + 1);
                w.row(&name, &format!("{title}. {text}"), Style::Body);
            }
            w.gap();
        }
    }
    if parts.checks {
        for group in Group::ALL {
            w.head(&trf!("Điểm kiểm tra: {}", "Checks: {}", advice::group_name(group)));
            for o in last.outcomes.iter().filter(|o| o.check.group() == group) {
                let (label, _) = result(o);
                let text = match &o.mark {
                    Mark::Points(_) => trf!(
                        "{}, {} điểm. {}. Nên đạt: {}.",
                        "{}, {} points. {}. It should be: {}.",
                        label,
                        points_text(o),
                        teller.measured(o),
                        advice::goal(o.check)
                    ),
                    _ => format!("{label}. {}.", teller.measured(o).trim_end_matches('.')),
                };
                w.row(advice::name(o.check), &text, Style::Body);
            }
        }
    }
    if parts.speeds {
        speeds(source, &mut w);
    }
    w.finish()
}

fn first_small(text: &str) -> String {
    let mut all = text.chars();
    all.next().map_or(String::new(), |c| c.to_lowercase().chain(all).collect())
}

fn speeds(source: &Source, w: &mut Writer) {
    let rating = source.teller.rating;
    w.head(tr("Tốc độ đã đo", "Measured speeds"));
    if rating.speeds.is_empty() {
        w.text(tr("Chưa đo lần nào.", "Nothing was measured."), Style::Body);
    }
    if let Some(plan) = rating.line.plan_down {
        w.row(tr("Gói cước", "Plan"), &mbps(plan), Style::Body);
    }
    for m in rating.speeds.iter().take(10) {
        let delay = m.speed.delay.map(|d| trf!(", độ trễ {} ms", ", delay {} ms", decimal(d)));
        let what = match (&m.partner, m.wireless) {
            (Some(_), _) => tr("Giữa hai máy", "Between two computers"),
            (None, true) => tr("Internet qua Wi-Fi", "Internet over Wi-Fi"),
            (None, false) => "Internet",
        };
        let text = trf!(
            "{}: xuống {}, lên {}{}",
            "{}: {} down, {} up{}",
            what,
            mbps(m.speed.down),
            mbps(m.speed.up),
            delay.unwrap_or_default()
        );
        w.row(&date_time(m.time), &text, Style::Body);
    }
    if let Some(way) = source.way.filter(|w| w.rounds() > 0) {
        w.head(tr("Đường đi ra ngoài", "The way out"));
        // Addresses inside the network are never in it.
        way.message().lines().for_each(|line| w.text(line, Style::Body));
    }
}

fn tables(source: &Source, parts: Parts) -> Vec<Table> {
    let Source { teller, last, .. } = source;
    let head = |all: &[&str]| all.iter().map(|h| h.to_string()).collect::<Vec<_>>();
    let mut out = vec![];
    if parts.scores {
        let mut names = vec![tr("Ngày", "Day"), tr("Điểm", "Score")];
        names.extend(Group::ALL.map(advice::group_name));
        let line = |a: &Assessment| {
            let number = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
            let mut row = vec![date_time(a.time), number(a.score)];
            row.extend(Group::ALL.map(|g| number(a.group(g))));
            row
        };
        out.push(Table {
            name: tr("Điểm", "Scores").into(),
            head: head(&names),
            rows: teller.rating.assessments.iter().map(line).collect(),
        });
    }
    if parts.tasks {
        let line = |task: &bsip_core::assess::Task| {
            let o = last.outcome(task.check)?;
            let mut steps = teller.steps(o);
            steps.pop();
            let steps: Vec<_> = steps.into_iter().map(|(title, _)| title).collect();
            Some(vec![
                urgency_name(task.urgency).to_string(),
                teller.title(o),
                advice::group_name(task.check.group()).into(),
                task.gain.to_string(),
                advice::effort_text(o),
                teller.why(o),
                steps.join("; "),
            ])
        };
        out.push(Table {
            name: tr("Khuyến nghị", "To do").into(),
            head: head(&[
                tr("Khi nào", "When"),
                tr("Việc", "Task"),
                tr("Nhóm", "Group"),
                tr("Điểm tăng", "Points"),
                tr("Thời gian", "Time"),
                tr("Vì sao", "Why"),
                tr("Cách làm", "How"),
            ]),
            rows: tasks(&last.outcomes).iter().filter_map(line).collect(),
        });
    }
    if parts.checks {
        let line = |o: &bsip_core::assess::Outcome| {
            vec![
                advice::group_name(o.check.group()).to_string(),
                advice::name(o.check).into(),
                teller.measured(o),
                advice::goal(o.check).into(),
                o.points().map(|n| n.to_string()).unwrap_or_default(),
                o.check.points().to_string(),
                result(o).0.into(),
            ]
        };
        out.push(Table {
            name: tr("Điểm kiểm tra", "Checks").into(),
            head: head(&[
                tr("Nhóm", "Group"),
                tr("Điểm kiểm tra", "Check"),
                tr("Đo được", "Measured"),
                tr("Mức nên đạt", "Should be"),
                tr("Điểm", "Points"),
                tr("Tối đa", "At most"),
                tr("Kết quả", "Result"),
            ]),
            rows: last.outcomes.iter().map(line).collect(),
        });
    }
    if parts.speeds {
        let line = |m: &bsip_core::store::Measured| {
            let ms = |v: Option<f32>| v.map(decimal).unwrap_or_default();
            vec![
                date_time(m.time),
                match (&m.partner, m.wireless) {
                    (Some(_), _) => tr("Giữa hai máy", "Between two computers"),
                    (None, true) => tr("Internet qua Wi-Fi", "Internet over Wi-Fi"),
                    (None, false) => "Internet",
                }
                .to_string(),
                decimal(m.speed.down),
                decimal(m.speed.up),
                ms(m.speed.delay),
                ms(m.speed.busy),
            ]
        };
        out.push(Table {
            name: tr("Tốc độ", "Speeds").into(),
            head: head(&[
                tr("Thời điểm", "Time"),
                tr("Loại", "Kind"),
                tr("Xuống (Mbps)", "Down (Mbps)"),
                tr("Lên (Mbps)", "Up (Mbps)"),
                tr("Độ trễ (ms)", "Delay (ms)"),
                tr("Độ trễ khi bận (ms)", "Delay while busy (ms)"),
            ]),
            rows: teller.rating.speeds.iter().map(line).collect(),
        });
    }
    out
}

/// The customer of the open site, while the profiles are open.
fn customer(book: &Shared, key: i64) -> String {
    let book = book.lock();
    let Some(open) = &book.open else { return String::new() };
    let mine = |c: &&bsip_core::profile::Customer| {
        key != 0 && c.profiles.iter().any(|p| p.site == key)
    };
    open.customers.iter().find(mine).map(|c| c.name.clone()).unwrap_or_default()
}

impl App {
    fn export_assessment(&mut self, ctx: &egui::Context, parts: Parts) {
        let (infra, shield) = (self.data.infra.clone(), self.data.shield.clone());
        let rating = self.data.rating.clone();
        let Some(last) = rating.last() else { return };
        let addresses = parts.addresses;
        let source = Source {
            teller: Teller { infra: &infra, shield: &shield, rating: &rating, addresses },
            last,
            way: self.tools_ui.way.as_ref(),
            customer: customer(&self.book, infra.site.key),
            by: self.settings.report_by.clone(),
            now: now(),
        };
        self.exporting = true;
        let name = trf!("Đánh giá {} {}", "Assessment {} {}", infra.site.name, date(source.now));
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

/// Every word of the report and of the tables.
#[cfg(test)]
pub fn everything(app: &App, addresses: bool) -> String {
    use crate::sheet::Piece;
    let (infra, shield, rating) = (&app.data.infra, &app.data.shield, &app.data.rating);
    let parts = Parts { addresses, ..Parts::default() };
    let way = crate::demo_rate::way();
    let source = Source {
        teller: Teller { infra, shield, rating, addresses },
        last: rating.last().unwrap(),
        way: Some(&way),
        customer: "Company".into(),
        by: "IT".into(),
        now: now(),
    };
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
pub fn write_both(ctx: &egui::Context, app: &App, folder: &std::path::Path) {
    let (infra, shield, rating) = (&app.data.infra, &app.data.shield, &app.data.rating);
    let way = crate::demo_rate::way();
    let source = Source {
        teller: Teller { infra, shield, rating, addresses: false },
        last: rating.last().unwrap(),
        way: Some(&way),
        customer: "Công ty Mẫu".into(),
        by: "Phòng kỹ thuật".into(),
        now: now(),
    };
    let sheet = paper(&source, Parts::default(), &measure(ctx));
    save_pdf(&sheet, &folder.join("bsip-assessment.pdf")).unwrap();
    let tables = book(&tables(&source, Parts::default())).unwrap();
    std::fs::write(folder.join("bsip-assessment.xlsx"), tables).unwrap();
}
