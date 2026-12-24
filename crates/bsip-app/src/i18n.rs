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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_near_midnight() {
        let at = |d, h, m| Local.with_ymd_and_hms(2026, 12, d, h, m, 0).unwrap().timestamp();
        let now = at(24, 0, 10);
        assert_eq!(when(at(24, 0, 5), now), "Hôm nay 00:05");
        assert_eq!(when(at(23, 23, 59), now), "Hôm qua 23:59");
        assert_eq!(when(at(22, 23, 59), now), "22/12/2026");
        assert_eq!(when_short(at(1, 8, 0), now), "01/12/26");
        assert_eq!(days_until("12/03/2027", now), Some(78));
        assert_eq!(days_until("23/12/2026", now), Some(-1));
        assert_eq!(days_until("31/02/2027", now), None);
    }
}
