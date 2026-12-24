//! The state of monitoring in a few words, for the icon in the corner as well as for the window.

use crate::i18n::{how_long, now, tr};
use crate::trf;
use bsip_core::monitor::incident::Kind;
use bsip_core::monitor::Goal;
use bsip_core::store::{Service, State, Store, StoreError, FOREVER};

/// A service that did not say anything for so long does not run.
pub const SILENT: i64 = 60;

/// The state, seen from outside: a service that crashed cannot say so.
pub fn state(service: &Service, now: i64) -> State {
    if now - service.alive > SILENT {
        State::Stopped
    } else {
        service.state
    }
}

pub fn state_text(state: State) -> &'static str {
    match state {
        State::Running => tr("Đang chạy", "Running"),
        State::Paused => tr("Tạm dừng", "Paused"),
        State::Stopped => tr("Không chạy", "Not running"),
        State::NoNetwork => tr("Không có mạng", "No network"),
        State::Elsewhere => tr("Máy ở nơi khác", "At another place"),
        State::Unclear => tr("Chưa rõ địa điểm", "Place unclear"),
        State::Idle => tr("Chưa bật", "Turned off"),
    }
}

/// The choices of "Pause", with the time when each ends.
pub fn pauses(now: i64) -> [(&'static str, i64); 4] {
    let local = crate::i18n::local_seconds(now);
    let morning = now - local.rem_euclid(86_400) + 8 * 3_600;
    // Before eight, "tomorrow morning" is still today for somebody who works at night.
    let (morning, words) = if morning > now {
        (morning, tr("Đến 08:00 sáng nay", "Until 08:00 this morning"))
    } else {
        (morning + 86_400, tr("Đến 08:00 sáng mai", "Until 08:00 tomorrow"))
    };
    [
        (tr("30 phút", "30 minutes"), now + 1_800),
        (tr("2 giờ", "2 hours"), now + 7_200),
        (words, morning),
        (tr("Đến khi tôi bật lại", "Until I turn it on"), FOREVER),
    ]
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Glance {
    pub state: State,
    pub site: String,
    /// `1 mất kết nối`, `Tất cả có mặt`, or why nothing is measured.
    pub title: String,
    /// `NAS-BACKUP, 12 phút`. May be empty.
    pub about: String,
    pub is_bad: bool,
}

impl Glance {
    pub fn read(store: &Store, now: i64) -> Result<Self, StoreError> {
        let service = store.service()?;
        let state = state(&service, now);
        let sites = store.sites()?;
        let site = sites.iter().find(|s| s.id == service.site);
        let mut glance = Self {
            state,
            site: site.map_or(crate::NAME, |s| &s.name).to_string(),
            title: state_text(state).into(),
            ..Self::default()
        };
        let Some(site) = site.filter(|_| state == State::Running) else {
            glance.is_bad = state == State::Stopped;
            return Ok(glance);
        };
        let watches = store.watches(site.id)?;
        let mut lost: Vec<_> = store.outages(site.id, now)?;
        lost.retain(|o| {
            o.kind == Kind::Lost && o.end.is_none() && watches.iter().any(|w| w.id == o.watch)
        });
        lost.sort_by_key(|o| o.start);
        let devices = store.devices(site.id)?;
        let name = |goal| match goal {
            Goal::Internet => "Internet".to_string(),
            Goal::Gateway => "Gateway".to_string(),
            Goal::Device(id) => devices.iter().find(|d| d.id == id).map_or_else(String::new, |d| {
                d.name().map_or_else(|| d.ip.to_string(), str::to_string)
            }),
        };
        if lost.is_empty() {
            glance.title = tr("Tất cả có mặt", "Everything answers").into();
        } else {
            glance.is_bad = true;
            glance.title = trf!("{} mất kết nối", "{} not answering", lost.len());
            let names: Vec<String> = lost.iter().map(|o| name(o.goal)).collect();
            let names = crate::words::list(&names);
            glance.about = format!("{names}, {}", how_long(now - lost[0].start));
        }
        Ok(glance)
    }

    pub fn now(store: &Store) -> Self {
        Self::read(store, now()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_service_does_not_run() {
        let mut s = Service { state: State::Running, alive: 1_000, ..Service::default() };
        assert_eq!(state(&s, 1_050), State::Running);
        assert_eq!(state(&s, 1_061), State::Stopped);
        s.state = State::Paused;
        assert_eq!(state(&s, 1_010), State::Paused);
    }

    #[test]
    fn a_pause_until_the_morning_ends_at_eight() {
        let now = now();
        let [half, two, morning, forever] = pauses(now).map(|p| p.1);
        assert_eq!((half - now, two - now, forever), (1_800, 7_200, FOREVER));
        assert!(morning > now && morning <= now + 86_400);
        assert_eq!(crate::i18n::local_seconds(morning).rem_euclid(86_400), 8 * 3_600);
    }
}
