//! Texts in two languages, and how numbers and times are written.

use chrono::{DateTime, Local, TimeZone};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(test))]
static ENGLISH: AtomicBool = AtomicBool::new(false);

// Tests run side by side in one program, and each has its own language.
#[cfg(test)]
thread_local!(static ENGLISH: AtomicBool = const { AtomicBool::new(false) });

pub fn set_english(on: bool) {
    #[cfg(test)]
    ENGLISH.with(|e| e.store(on, Ordering::Relaxed));
    #[cfg(not(test))]
    ENGLISH.store(on, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    #[cfg(test)]
    return ENGLISH.with(|e| e.load(Ordering::Relaxed));
    #[cfg(not(test))]
    ENGLISH.load(Ordering::Relaxed)
}

/// The Vietnamese or the English text.
pub fn tr<'a>(vi: &'a str, en: &'a str) -> &'a str {
    if is_english() {
        en
    } else {
        vi
    }
}

/// [`tr`] for texts with values in them. Both are formatted; that is cheap enough.
#[macro_export]
macro_rules! trf {
    ($vi:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_english() { format!($en $(, $arg)*) } else { format!($vi $(, $arg)*) }
    };
}

pub fn now() -> i64 {
    Local::now().timestamp()
}

/// The local time as seconds since 1970, for schedules.
pub fn local_seconds(time: i64) -> i64 {
    time + i64::from(local(time).offset().local_minus_utc())
}

/// The last time that it was this minute on this day of a month. Days are 1 to 28, which every
/// month has.
pub fn last_monthly(day: u8, minute: u16, now: i64) -> i64 {
    use chrono::{Datelike, Months, NaiveTime};
    let clock = NaiveTime::MIN + chrono::Duration::minutes(minute.into());
    let today = local(now).date_naive();
    let day = today.with_day(day.clamp(1, 28).into()).unwrap_or(today);
    let real = |day: chrono::NaiveDate| {
        Local.from_local_datetime(&day.and_time(clock)).earliest().map_or(0, |t| t.timestamp())
    };
    match real(day) {
        time if time <= now => time,
        _ => real(day.checked_sub_months(Months::new(1)).unwrap_or(day)),
    }
}

fn local(time: i64) -> DateTime<Local> {
    Local.timestamp_opt(time, 0).earliest().unwrap_or_default()
}

/// Days between the two dates, not periods of 24 hours.
fn days_ago(time: i64, now: i64) -> i64 {
    (local(now).date_naive() - local(time).date_naive()).num_days()
}

pub fn date(time: i64) -> String {
    local(time).format("%d/%m/%Y").to_string()
}

/// `2026-12-24`, for the names of files.
pub fn iso_date(time: i64) -> String {
    local(time).format("%Y-%m-%d").to_string()
}

/// A day as the user types it, `24/12/2026`.
pub fn read_date(text: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(text.trim(), "%d/%m/%Y").ok()
}

/// How many days are left until a typed day; less than 0 when it is over.
pub fn days_until(text: &str, now: i64) -> Option<i64> {
    Some((read_date(text)? - local(now).date_naive()).num_days())
}

/// `24/12/2026 09:42`, for lists and files.
pub fn date_time(time: i64) -> String {
    local(time).format("%d/%m/%Y %H:%M").to_string()
}

/// One digit after the comma, or after the point in English.
pub fn decimal(value: f32) -> String {
    let text = format!("{value:.1}");
    if is_english() { text } else { text.replace('.', ",") }
}

pub fn clock(time: i64) -> String {
    local(time).format("%H:%M").to_string()
}

/// `1 port`, `2 ports`, `2 cổng`.
pub fn count(n: usize, vietnamese: &str, one: &str, more: &str) -> String {
    format!("{n} {}", tr(vietnamese, if n == 1 { one } else { more }))
}

/// `1.284`, or `1,284` in English.
pub fn grouped(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut out = String::from(if number < 0 { "-" } else { "" });
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push_str(tr(".", ","));
        }
        out.push(digit);
    }
    out
}

/// `today 09:42`, `yesterday 18:05`, `14/12/2026`.
pub fn when(time: i64, now: i64) -> String {
    match days_ago(time, now) {
        0 => trf!("Hôm nay {}", "Today {}", clock(time)),
        1 => trf!("Hôm qua {}", "Yesterday {}", clock(time)),
        _ => date(time),
    }
}

/// The same in a few letters, for table cells.
pub fn when_short(time: i64, now: i64) -> String {
    match days_ago(time, now) {
        0 => clock(time),
        1 => tr("Hôm qua", "Yesterday").into(),
        _ => local(time).format("%d/%m/%y").to_string(),
    }
}

/// How much of a time, `99,2%`. It is never rounded up: 100% means always.
pub fn share(part: f64) -> String {
    let tenths = (part * 1_000.0 + 1e-6).floor() as i64;
    match tenths % 10 {
        0 => format!("{}%", tenths / 10),
        rest => format!("{}{}{rest}%", tenths / 10, tr(",", ".")),
    }
}

/// `15:48`, `22:10 hôm qua`, `02:00 ngày mai`, `19/12 02:10`: a time inside a sentence.
pub fn moment(time: i64, now: i64) -> String {
    match days_ago(time, now) {
        0 => clock(time),
        1 => trf!("{} hôm qua", "{} yesterday", clock(time)),
        -1 => trf!("{} ngày mai", "{} tomorrow", clock(time)),
        _ => local(time).format("%d/%m %H:%M").to_string(),
    }
}

/// `02:10 đến 02:14`, with the day when it is not today.
pub fn from_to(from: i64, to: i64, now: i64) -> String {
    let end = if days_ago(from, to) == 0 { clock(to) } else { moment(to, now) };
    match days_ago(from, now) {
        // Said once for both.
        1 if days_ago(from, to) == 0 => {
            trf!("{} đến {} hôm qua", "{} to {} yesterday", clock(from), end)
        }
        _ => trf!("{} đến {}", "{} to {}", moment(from, now), end),
    }
}

/// `41 phút`, `1 giờ 15 phút`, `3 ngày 2 giờ`.
pub fn how_long(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    let (hours, days) = (minutes / 60, minutes / 1_440);
    let one = |n: i64, vi: &str, en: &str| match n {
        _ if !is_english() => format!("{n} {vi}"),
        1 => format!("1 {en}"),
        _ => format!("{n} {en}s"),
    };
    let minute = |n| one(n, "phút", "minute");
    let hour = |n| one(n, "giờ", "hour");
    let two = |first: String, rest: i64, second: String| match rest {
        0 => first,
        _ => format!("{first} {second}"),
    };
    match minutes {
        ..1 => tr("chưa đến 1 phút", "less than a minute").into(),
        1..60 => minute(minutes),
        60..1_440 => two(hour(hours), minutes % 60, minute(minutes % 60)),
        _ => two(one(days, "ngày", "day"), hours % 24, hour(hours % 24)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_a_month() {
        let at = |m, d, h| Local.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap().timestamp();
        assert_eq!(last_monthly(1, 7 * 60, at(12, 24, 9)), at(12, 1, 7));
        assert_eq!(last_monthly(24, 7 * 60, at(12, 24, 7)), at(12, 24, 7));
        assert_eq!(last_monthly(24, 7 * 60, at(12, 24, 6)), at(11, 24, 7));
        assert_eq!(last_monthly(28, 7 * 60, at(3, 1, 9)), at(2, 28, 7));
        // No month has a day 31 for sure.
        assert_eq!(last_monthly(31, 7 * 60, at(3, 1, 9)), at(2, 28, 7));
    }

    #[test]
    fn times_near_midnight() {
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap().timestamp();
        let now = at(24, 0, 10);
        assert_eq!(when(at(24, 0, 5), now), "Hôm nay 00:05");
        assert_eq!(when(at(23, 23, 59), now), "Hôm qua 23:59");
        assert_eq!(when(at(22, 23, 59), now), "22/12/2026");
        assert_eq!(when_short(at(1, 8, 0), now), "01/12/26");
        assert_eq!(moment(at(23, 22, 10), now), "22:10 hôm qua");
        assert_eq!(from_to(at(23, 22, 10), at(23, 22, 14), now), "22:10 đến 22:14 hôm qua");
        assert_eq!(from_to(at(23, 23, 50), at(24, 0, 4), now), "23:50 hôm qua đến 00:04");
        assert_eq!(from_to(at(19, 2, 10), at(19, 2, 21), now), "19/12 02:10 đến 02:21");
        let texts = [10, 60, 725, 4_500, 7_200, 90_000, 266_400].map(how_long);
        assert_eq!(texts[..4], ["chưa đến 1 phút", "1 phút", "12 phút", "1 giờ 15 phút"]);
        assert_eq!(texts[4..], ["2 giờ", "1 ngày 1 giờ", "3 ngày 2 giờ"]);
        assert_eq!(local_seconds(now).rem_euclid(86_400), 10 * 60);
        assert_eq!(days_until("12/03/2027", now), Some(78));
        assert_eq!(days_until("23/12/2026", now), Some(-1));
        assert_eq!(days_until("31/02/2027", now), None);
        let texts = [0, 999, 1_284, -12_345, 1_000_000].map(grouped);
        assert_eq!(texts, ["0", "999", "1.284", "-12.345", "1.000.000"]);
    }
}
