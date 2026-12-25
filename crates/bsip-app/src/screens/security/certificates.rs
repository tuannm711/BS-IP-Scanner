//! The certificates and when they end.

use crate::app::{App, Dialog};
use crate::i18n::{date, now, tr};
use crate::shield::Shield;
use crate::theme::{self, pal, Column, Tone};
use crate::{icons, trf};
use bsip_core::security::judge::{Issue, CERTIFICATE_DAYS};
use bsip_core::security::cert::Certificate;
use bsip_core::security::tls::Version;
use bsip_core::security::Tls;
use bsip_core::store::Told;
use chrono::{Datelike, Local, Months, NaiveDate, TimeZone};
use eframe::egui::{pos2, vec2, CornerRadius, Rect, Sense, Stroke, Ui};

const DAY: i64 = 86_400;
const MONTHS: u32 = 12;

fn of(told: &Told) -> Option<(&Tls, &Certificate)> {
    let tls = told.service.tls.as_ref()?;
    Some((tls, tls.certificate.as_ref()?))
}

pub fn count(shield: &Shield) -> usize {
    shield.told.iter().filter(|t| of(t).is_some()).count()
}

/// `TLS 1.2, 1.3`, or `TLS 1.0 đến 1.2` for more than two.
pub fn tls_text(versions: &[Version]) -> String {
    let short = |v: &Version| v.text();
    let text = |v: &Version| match v {
        Version::Ssl3 => v.text().to_string(),
        _ => format!("TLS {}", v.text()),
    };
    match versions {
        [] => String::new(),
        [one] => text(one),
        [first, .., last] if versions.len() > 2 => {
            trf!("{} đến {}", "{} to {}", text(first), short(last))
        }
        [first, last] => format!("{}, {}", text(first), short(last)),
        _ => String::new(),
    }
}

/// The first days of this month and of the twelve after it, and where a time lies between them:
/// 0 is the beginning, 12 the end.
fn place(time: i64, now: i64) -> Option<f32> {
    let day = |t: i64| Local.timestamp_opt(t, 0).single().map(|d| d.date_naive());
    let (then, today) = (day(time)?, day(now)?);
    let first = today.with_day(1)?;
    let months = (then.year() - first.year()) * 12 + then.month0() as i32 - first.month0() as i32;
    if !(0..MONTHS as i32).contains(&months) || time < now {
        return None;
    }
    let begin = then.with_day(1)?;
    let days = (begin.checked_add_months(Months::new(1))? - begin).num_days();
    Some(months as f32 + then.day0() as f32 / days as f32)
}

/// `T1` for the month that is so many after this one.
fn month_name(after: u32, now: i64) -> String {
    let first = Local.timestamp_opt(now, 0).single().map(|d| d.date_naive());
    let first = first.and_then(|d: NaiveDate| d.with_day(1));
    let month = first.and_then(|d| d.checked_add_months(Months::new(after)));
    let Some(month) = month else { return String::new() };
    match crate::i18n::is_english() {
        true => month.format("%b").to_string(),
        false => format!("T{}", month.month()),
    }
}

/// What is wrong with it, or how long it lasts.
pub fn result(shield: &Shield, told: &Told, now: i64) -> (String, Tone) {
    let all: Vec<_> = shield.at(told.device, told.service.port).collect();
    let has = |issue| all.iter().any(|d| d.issue == issue);
    if let Some(end) = all.iter().find_map(|d| d.until()) {
        let text = match (end - now).div_euclid(DAY) {
            ..0 => tr("Đã hết hạn", "Has ended").to_string(),
            0 => tr("Hết hạn hôm nay", "Ends today").to_string(),
            days => trf!("Còn {} ngày", "{} days left", days),
        };
        return (text, Tone::Warning);
    }
    if has(Issue::WeakKey) {
        return (tr("Khoá yếu", "Weak key").into(), Tone::Warning);
    }
    if has(Issue::OldTls) {
        return (tr("TLS cũ", "Old TLS").into(), Tone::Warning);
    }
    (tr("Ổn", "Good").into(), Tone::Good)
}

impl App {
    pub(super) fn security_certificates(&mut self, ui: &mut Ui, shield: &Shield) {
        let p = pal();
        let mut rest = ui.max_rect();
        self.security_head(ui, shield, &mut rest);
        let mut rows: Vec<(&Told, &Tls, &Certificate)> = shield
            .told
            .iter()
            .filter_map(|t| of(t).map(|(tls, c)| (t, tls, c)))
            .collect();
        // What ends first comes first.
        rows.sort_by_key(|(t, _, c)| (c.until, t.device, t.service.port));
        let now = now();
        if rows.is_empty() {
            let inner = theme::card_at(ui.painter(), rest);
            let look = (icons::CERTIFICATE, (p.accent_soft, p.accent));
            let texts = (
                tr("Không thấy chứng chỉ nào", "No certificate was seen"),
                tr(
                    "Không có dịch vụ nào dùng HTTPS hay TLS, hoặc chúng chỉ nhận TLS 1.3 và giấu \
                     chứng chỉ.",
                    "No service uses HTTPS or TLS, or they only speak TLS 1.3, which hides it.",
                ),
            );
            crate::screens::empty(ui, inner, Some(look), texts, None);
            return;
        }
        let card = super::line(&mut rest, 124.0, 14.0);
        theme::card_at(ui.painter(), card);
        self.year(ui, card.shrink2(vec2(18.0, 14.0)), &rows, now);

        let note = Rect::from_min_max(pos2(rest.left(), rest.bottom() - 18.0), rest.max);
        rest.max.y -= 28.0;
        let text = tr(
            "Thiết bị mạng thường dùng chứng chỉ tự ký, nên phần mềm không coi riêng điều đó là \
             lỗi.",
            "Network devices usually sign their certificates themselves. That alone is no fault.",
        );
        let font = theme::regular(12.5);
        theme::text(ui.painter(), note.left_center(), note.width(), text, font, p.text2);

        let inner = theme::card_at(ui.painter(), rest);
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Thiết bị", "Device"), 170.0, 0.4),
            column(tr("Cấp cho", "For"), 110.0, 1.0),
            column(tr("Cấp bởi", "By"), 90.0, 0.4),
            column(tr("Hết hạn", "Ends"), 86.0, 0.0),
            column(tr("Khoá", "Key"), 88.0, 0.0),
            column("TLS", 88.0, 0.0),
            column(tr("Kết quả", "Result"), 116.0, 0.0),
        ];
        let warning = Tone::Warning.colors().1;
        let paint = |row: &mut theme::RowUi, i: usize| {
            let (t, tls, c) = rows[i];
            let ip = self.data.infra.ip(t.device).map(|ip| ip.to_string()).unwrap_or_default();
            let below = format!("{ip}:{}", t.service.port);
            self.device_cell(row, 0, t.device, Some(&below));
            let plain = theme::regular(13.0);
            row.text(1, &c.subject, plain.clone(), p.text);
            match c.own {
                true => row.text(2, tr("Tự ký", "Itself"), plain.clone(), p.text2),
                false => row.text(2, &c.issuer, plain.clone(), p.text),
            }
            let soon = c.days_left(now) <= CERTIFICATE_DAYS;
            let color = |bad: bool| if bad { warning } else { p.text };
            row.text(3, &date(c.until), plain.clone(), color(soon));
            let key = format!("{} {}", c.key, c.bits);
            row.text(4, key.trim_end_matches(" 0"), plain.clone(), color(c.is_weak()));
            let old = tls.versions.iter().any(|v| v.is_old());
            let versions = tls_text(&tls.versions);
            row.text(5, versions.trim_start_matches("TLS "), plain, color(old));
            let (label, tone) = result(shield, t, now);
            row.badge(6, &label, tone);
        };
        let body = inner.with_max_y(inner.bottom() - theme::TABLE_FOOT);
        let key = |i: usize| (rows[i].0.device, rows[i].0.service.port);
        let table = ("certificates", &columns[..], rows.len(), 54.0);
        let clicked = theme::table(ui, body, table, key, |_| false, paint, |_, _| {});
        if let Some(i) = clicked {
            let (device, port) = key(i);
            self.dialog = Some(Dialog::Service { device, port });
        }
    }

    /// Twelve months in a line, with a dot where a certificate ends.
    fn year(&self, ui: &mut Ui, rect: Rect, rows: &[(&Told, &Tls, &Certificate)], now: i64) {
        let p = pal();
        let title = tr("Hết hạn trong 12 tháng tới", "They end in the next 12 months");
        let at = rect.min + vec2(0.0, 9.0);
        theme::text(ui.painter(), at, 400.0, title, theme::semi(14.5), p.text);
        let hint = trf!("Báo trước {} ngày", "Told {} days before", CERTIFICATE_DAYS);
        let width = theme::width_of(ui, &hint, theme::regular(12.5)) + 2.0;
        let at = pos2(rect.right() - width, at.y);
        theme::text(ui.painter(), at, width, &hint, theme::regular(12.5), p.text2);

        let month = rect.width() / MONTHS as f32;
        let bar_y = rect.top() + 62.0;
        let last = place(now + CERTIFICATE_DAYS * DAY, now).unwrap_or(1.0) as u32;
        for m in 0..MONTHS {
            let min = pos2(rect.left() + m as f32 * month, bar_y);
            let bar = Rect::from_min_size(min, vec2(month - 4.0, 8.0));
            // The months in which the app tells about it.
            let fill = if m <= last { Tone::Warning.colors().0 } else { p.hover };
            ui.painter().rect_filled(bar, CornerRadius::same(4), fill);
            let at = min + vec2(0.0, 24.0);
            let name = month_name(m, now);
            theme::text(ui.painter(), at, month, &name, theme::regular(12.0), p.text2);
        }
        // Where the last name ended, so that names do not cover each other.
        let mut free = rect.left();
        for (t, _, c) in rows {
            let Some(x) = place(c.until, now).map(|m| rect.left() + m * month) else { continue };
            let soon = c.days_left(now) <= CERTIFICATE_DAYS;
            let color = if soon { p.cell_unknown } else { p.cell_approved };
            let center = pos2(x.min(rect.right() - 12.0) + 4.0, bar_y + 4.0);
            ui.painter().circle(center, 7.0, color, Stroke::new(3.0_f32, p.surface));
            let name = self.data.infra.device_name(t.device);
            let day = date(c.until);
            let text = format!("{name}, {}", &day[..day.len().min(5)]);
            let hit = Rect::from_center_size(center, vec2(20.0, 20.0));
            let id = ui.id().with(("end", t.device, t.service.port));
            ui.interact(hit, id, Sense::hover()).on_hover_text(format!("{name}, {day}"));
            let width = theme::width_of(ui, &text, theme::regular(12.0)) + 2.0;
            let x = (center.x - 7.0).min(rect.right() - width);
            if x >= free {
                let at = pos2(x, bar_y - 14.0);
                theme::text(ui.painter(), at, width, &text, theme::regular(12.0), p.text);
                free = x + width + 10.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_short() {
        use Version::*;
        assert_eq!(tls_text(&[Tls12, Tls13]), "TLS 1.2, 1.3");
        assert_eq!(tls_text(&[Tls10, Tls11, Tls12]), "TLS 1.0 đến 1.2");
        assert_eq!(tls_text(&[Tls12]), "TLS 1.2");
        assert_eq!(tls_text(&[]), "");
    }

    #[test]
    fn ends_have_their_place_in_the_year() {
        let at = |y, m, d| Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap().timestamp();
        let now = at(2026, 12, 25);
        assert_eq!(place(at(2027, 1, 1), now), Some(1.0));
        assert_eq!(place(at(2027, 11, 16), now), Some(11.5));
        for far in [at(2027, 12, 1), at(2026, 12, 24), at(2022, 1, 1)] {
            assert_eq!(place(far, now), None);
        }
        assert_eq!((month_name(0, now), month_name(1, now)), ("T12".into(), "T1".into()));
    }
}
