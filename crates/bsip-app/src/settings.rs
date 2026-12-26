//! What the user can set. Kept in the database as text, one row per setting.

use bsip_core::scan::ScanOptions;
use bsip_core::target::{parse_ports, COMMON_PORTS};
use std::net::Ipv4Addr;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ports {
    None,
    Common,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub english: bool,
    pub theme: Theme,
    pub gentle: bool,
    pub tcp_fallback: bool,
    /// Ask devices what they are.
    pub identify: bool,
    pub ports: Ports,
    pub custom_ports: String,
    pub discovery_workers: u32,
    pub port_workers: u32,
    pub per_host: u32,
    pub tcp_timeout_ms: u32,
    pub delete_old_scans: bool,
    pub keep_days: u32,
    /// The customer profiles lock after this time without the user, and with Windows.
    pub lock_minutes: u32,
    pub lock_with_windows: bool,
    /// How long a copied password stays in the clipboard.
    pub clip_seconds: u32,
    /// How long outages and measured hours are kept.
    pub history_days: u32,
    /// Show the icon in the corner of the screen while monitoring is on.
    pub tray: bool,
    /// Send notices with a bot of Telegram.
    pub telegram: bool,
    /// The token of the bot, as Windows encrypted it for this computer.
    pub telegram_token: String,
    pub telegram_to: String,
    /// Say what a device is instead of its name.
    pub telegram_types: bool,
    /// Ask once a day whether there is a newer version of the app.
    pub update_check: bool,
    /// When that was asked last.
    pub update_checked: i64,
    /// The newer version that was found then.
    pub update_known: String,
    /// A version that the user does not want.
    pub update_skip: String,
    /// Put the version that waits in place at the next start.
    pub update_later: bool,
    /// What is new in the version that was put in place, one point per line.
    pub update_notes: String,
    /// The version of the app that was here last.
    pub version: String,
    /// The next start is the first one of the installed app.
    pub just_installed: bool,
    /// Compare what devices run with the file of known weaknesses.
    pub flaws_compare: bool,
    /// Fetch a newer file once a week.
    pub flaws_auto: bool,
    /// When somebody looked for a newer one, and the day of the newest then.
    pub flaws_checked: i64,
    pub flaws_known: String,
    /// Who writes the reports for customers.
    pub report_by: String,
    /// The site that was open last.
    pub site: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            english: false,
            theme: Theme::Light,
            gentle: false,
            tcp_fallback: false,
            identify: true,
            ports: Ports::Common,
            custom_ports: String::new(),
            discovery_workers: 256,
            port_workers: 256,
            per_host: 8,
            tcp_timeout_ms: 500,
            delete_old_scans: true,
            keep_days: 365,
            lock_minutes: 5,
            lock_with_windows: true,
            clip_seconds: 30,
            history_days: 365,
            tray: true,
            telegram: false,
            telegram_token: String::new(),
            telegram_to: String::new(),
            telegram_types: false,
            update_check: true,
            update_checked: 0,
            update_known: String::new(),
            update_skip: String::new(),
            update_later: false,
            update_notes: String::new(),
            version: String::new(),
            just_installed: false,
            flaws_compare: true,
            flaws_auto: true,
            flaws_checked: 0,
            flaws_known: String::new(),
            report_by: String::new(),
            site: 0,
        }
    }
}

const THEMES: [(Theme, &str); 3] =
    [(Theme::Light, "light"), (Theme::Dark, "dark"), (Theme::System, "system")];
const PORTS: [(Ports, &str); 3] =
    [(Ports::None, "none"), (Ports::Common, "common"), (Ports::Custom, "custom")];

fn code<T: PartialEq>(list: &[(T, &str)], value: T) -> String {
    list.iter().find(|(v, _)| *v == value).map_or("", |(_, code)| code).into()
}

fn pick<T: Copy>(list: &[(T, &str)], code: &str, target: &mut T) {
    if let Some((value, _)) = list.iter().find(|(_, c)| *c == code) {
        *target = *value;
    }
}

impl Settings {
    /// Reads every setting; missing or damaged ones keep their default.
    pub fn load(read: impl Fn(&str) -> Option<String>) -> Self {
        let mut s = Self::default();
        let flag = |key: &str, target: &mut bool| match read(key).as_deref() {
            Some("1") => *target = true,
            Some("0") => *target = false,
            _ => {}
        };
        flag("english", &mut s.english);
        flag("gentle", &mut s.gentle);
        flag("tcp_fallback", &mut s.tcp_fallback);
        flag("identify", &mut s.identify);
        flag("delete_old_scans", &mut s.delete_old_scans);
        flag("lock_with_windows", &mut s.lock_with_windows);
        flag("tray", &mut s.tray);
        flag("telegram", &mut s.telegram);
        flag("telegram_types", &mut s.telegram_types);
        flag("update_check", &mut s.update_check);
        flag("update_later", &mut s.update_later);
        flag("just_installed", &mut s.just_installed);
        flag("flaws_compare", &mut s.flaws_compare);
        flag("flaws_auto", &mut s.flaws_auto);
        let number = |key: &str, min: u32, max: u32, target: &mut u32| {
            if let Some(n) = read(key).and_then(|text| text.parse::<u32>().ok()) {
                *target = n.clamp(min, max);
            }
        };
        number("discovery_workers", 1, 256, &mut s.discovery_workers);
        number("port_workers", 1, 512, &mut s.port_workers);
        number("per_host", 1, 32, &mut s.per_host);
        number("tcp_timeout_ms", 100, 5_000, &mut s.tcp_timeout_ms);
        number("keep_days", 1, 9_999, &mut s.keep_days);
        number("lock_minutes", 1, 60, &mut s.lock_minutes);
        number("clip_seconds", 10, 120, &mut s.clip_seconds);
        number("history_days", 30, 3_650, &mut s.history_days);
        pick(&THEMES, &read("theme").unwrap_or_default(), &mut s.theme);
        pick(&PORTS, &read("ports").unwrap_or_default(), &mut s.ports);
        s.custom_ports = read("custom_ports").unwrap_or_default();
        s.telegram_token = read("telegram_token").unwrap_or_default();
        s.telegram_to = read("telegram_to").unwrap_or_default();
        s.update_known = read("update_known").unwrap_or_default();
        s.update_skip = read("update_skip").unwrap_or_default();
        s.update_notes = read("update_notes").unwrap_or_default();
        s.version = read("version").unwrap_or_default();
        s.flaws_known = read("flaws_known").unwrap_or_default();
        s.report_by = read("report_by").unwrap_or_default();
        let whole = |key: &str| read(key).and_then(|t| t.parse().ok()).unwrap_or_default();
        s.update_checked = whole("update_checked");
        s.flaws_checked = whole("flaws_checked");
        s.site = whole("site");
        s
    }

    pub fn save(&self) -> Vec<(&'static str, String)> {
        let flag = |on: bool| if on { "1" } else { "0" }.to_string();
        vec![
            ("english", flag(self.english)),
            ("theme", code(&THEMES, self.theme)),
            ("gentle", flag(self.gentle)),
            ("tcp_fallback", flag(self.tcp_fallback)),
            ("identify", flag(self.identify)),
            ("ports", code(&PORTS, self.ports)),
            ("custom_ports", self.custom_ports.clone()),
            ("discovery_workers", self.discovery_workers.to_string()),
            ("port_workers", self.port_workers.to_string()),
            ("per_host", self.per_host.to_string()),
            ("tcp_timeout_ms", self.tcp_timeout_ms.to_string()),
            ("delete_old_scans", flag(self.delete_old_scans)),
            ("keep_days", self.keep_days.to_string()),
            ("lock_minutes", self.lock_minutes.to_string()),
            ("lock_with_windows", flag(self.lock_with_windows)),
            ("clip_seconds", self.clip_seconds.to_string()),
            ("history_days", self.history_days.to_string()),
            ("tray", flag(self.tray)),
            ("telegram", flag(self.telegram)),
            ("telegram_token", self.telegram_token.clone()),
            ("telegram_to", self.telegram_to.clone()),
            ("telegram_types", flag(self.telegram_types)),
            ("update_check", flag(self.update_check)),
            ("update_checked", self.update_checked.to_string()),
            ("update_known", self.update_known.clone()),
            ("update_skip", self.update_skip.clone()),
            ("update_later", flag(self.update_later)),
            ("just_installed", flag(self.just_installed)),
            ("update_notes", self.update_notes.clone()),
            ("version", self.version.clone()),
            ("flaws_compare", flag(self.flaws_compare)),
            ("flaws_auto", flag(self.flaws_auto)),
            ("flaws_checked", self.flaws_checked.to_string()),
            ("flaws_known", self.flaws_known.clone()),
            ("report_by", self.report_by.clone()),
            ("site", self.site.to_string()),
        ]
    }

    pub fn port_list(&self) -> Vec<u16> {
        match self.ports {
            Ports::None => vec![],
            Ports::Common => COMMON_PORTS.to_vec(),
            Ports::Custom => parse_ports(&self.custom_ports).unwrap_or_default(),
        }
    }

    pub fn scan_options(&self, targets: Vec<Ipv4Addr>) -> ScanOptions {
        let mut o = ScanOptions::new(targets, self.port_list());
        o.discovery_workers = self.discovery_workers as usize;
        o.port_workers = self.port_workers as usize;
        o.per_host = self.per_host as usize;
        o.tcp_timeout = Duration::from_millis(self.tcp_timeout_ms.into());
        o.tcp_fallback = self.tcp_fallback;
        o.identify = self.identify;
        if self.gentle {
            o = o.gentle();
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let s = Settings {
            english: true,
            theme: Theme::System,
            gentle: true,
            tcp_fallback: true,
            identify: false,
            ports: Ports::Custom,
            custom_ports: "22, 80".into(),
            discovery_workers: 10,
            port_workers: 20,
            per_host: 3,
            tcp_timeout_ms: 900,
            delete_old_scans: false,
            keep_days: 30,
            lock_minutes: 15,
            lock_with_windows: false,
            clip_seconds: 60,
            history_days: 90,
            tray: false,
            telegram: true,
            telegram_token: "00ff".into(),
            telegram_to: "123".into(),
            telegram_types: true,
            update_check: false,
            update_checked: 1_800_000_000,
            update_known: "0.2.0".into(),
            update_skip: "0.2.0".into(),
            update_later: true,
            update_notes: "A\nB".into(),
            just_installed: true,
            version: "0.1.0".into(),
            flaws_compare: false,
            flaws_auto: false,
            flaws_checked: 1_790_000_000,
            flaws_known: "2026-12-20".into(),
            report_by: "Phòng kỹ thuật".into(),
            site: 7,
        };
        let saved: HashMap<_, _> = s.save().into_iter().collect();
        assert_eq!(Settings::load(|key| saved.get(key).cloned()), s);
        assert_eq!(s.port_list(), [22, 80]);
        assert_eq!(s.scan_options(vec![]).per_host, 2, "gentle wins");
    }

    #[test]
    fn damaged_settings_do_no_harm() {
        let broken = Settings::load(|_| Some("??".into()));
        let text = || "??".to_string();
        let expected = Settings {
            custom_ports: text(),
            telegram_token: text(),
            telegram_to: text(),
            update_known: text(),
            update_skip: text(),
            update_notes: text(),
            version: text(),
            flaws_known: text(),
            report_by: text(),
            ..Settings::default()
        };
        assert_eq!(broken, expected);
        assert_eq!(Settings::load(|_| Some("999999999".into())).per_host, 32);
    }
}
