//! An assessment that runs: what is old is measured again, one thing after the other, and then
//! the site is judged.

use super::asks::Wish;
use super::View;
use crate::app::{App, Dialog};
use crate::checking::Order;
use crate::i18n::{clock, count, now, tr};
use crate::screens::infra::Asking;
use crate::theme::Tone;
use crate::trf;
use bsip_core::dhcp::Stand;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Scan,
    Security,
    Servers,
    Speed,
    Score,
}

impl Part {
    pub const ALL: [Part; 5] =
        [Part::Scan, Part::Security, Part::Servers, Part::Speed, Part::Score];

    pub fn name(self) -> &'static str {
        match self {
            Part::Scan => tr("Quét mạng và đọc switch", "Scan and read the switches"),
            Part::Security => tr("Kiểm tra bảo mật", "Check the security"),
            Part::Servers => tr("Tìm máy cấp địa chỉ IP", "Search for address servers"),
            Part::Speed => tr("Đo tốc độ internet", "Measure the internet"),
            Part::Score => tr("Chấm điểm", "Count the points"),
        }
    }
}

/// How far a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    /// The results that are there are used.
    Kept,
    Waits,
    Runs,
    Done,
}

pub struct Assessing {
    pub site: i64,
    wish: [bool; 4],
    at: usize,
    /// The part at `at` was begun.
    begun: bool,
    /// The scan is done and the switches are read.
    reads: bool,
    began: Instant,
    /// When the last scan ended before this one.
    scanned: Option<i64>,
    seconds: [f32; 5],
}

impl Assessing {
    fn part(&self) -> Part {
        Part::ALL[self.at.min(4)]
    }

    fn wants(&self, part: Part) -> bool {
        self.wish.get(part as usize).copied().unwrap_or(true)
    }

    pub fn now(&self, part: Part) -> Now {
        match (part as usize).cmp(&self.at) {
            _ if !self.wants(part) => Now::Kept,
            std::cmp::Ordering::Less => Now::Done,
            std::cmp::Ordering::Equal => Now::Runs,
            std::cmp::Ordering::Greater => Now::Waits,
        }
    }

    /// How long all wanted parts take together, and how much of it is over.
    fn time(&self, share: f32) -> (f32, f32) {
        let mine = |i: &usize| self.wants(Part::ALL[*i]);
        let all: f32 = (0..5).filter(mine).map(|i| self.seconds[i]).sum();
        let done: f32 = (0..self.at).filter(mine).map(|i| self.seconds[i]).sum();
        (all, done + self.seconds[self.at.min(4)] * share.clamp(0.0, 1.0))
    }

    fn next(&mut self) {
        self.at += 1;
        self.begun = false;
        self.began = Instant::now();
    }
}

impl App {
    /// Measures what is wished and judges the open site.
    pub fn begin_assessing(&mut self, wish: &Wish) {
        if self.assessing.is_some() {
            return;
        }
        let devices = self.online_devices().len().max(20) as f32;
        let security = (self.data.shield.seconds as f32).max(20.0);
        self.assessing = Some(Assessing {
            site: self.settings.site,
            wish: [wish.scan, wish.security, wish.servers, wish.speed],
            at: 0,
            begun: false,
            reads: false,
            began: Instant::now(),
            scanned: None,
            seconds: [30.0 + devices * 0.4, security, 10.0, 25.0, 2.0],
        });
        self.dialog = Some(Dialog::Assessing);
        self.go_on_assessing();
    }

    fn is_scanning(&self) -> bool {
        let asks = matches!(self.dialog, Some(Dialog::WrongSite { .. } | Dialog::Public { .. }));
        asks || self.running.is_some() || self.wanted.is_some() || self.identifying
    }

    /// The next step, when the last one is done. Called with every frame.
    pub fn go_on_assessing(&mut self) {
        while let Some(run) = &self.assessing {
            if run.site != self.settings.site {
                // The user went to another site.
                self.assessing = None;
                return;
            }
            let (part, begun) = (run.part(), run.begun);
            if !run.wants(part) {
                self.assessing_mut(Assessing::next);
                continue;
            }
            let goes_on = match (part, begun) {
                (Part::Scan, false) => {
                    if self.is_scanning() {
                        // One that the user began himself.
                        true
                    } else {
                        let scanned = self.ended.as_ref().map(|e| e.time);
                        self.assessing_mut(|r| r.scanned = scanned);
                        match self.site().map(|s| s.targets()) {
                            Some(Ok(targets)) => {
                                self.assessing_mut(|r| r.begun = true);
                                self.scan(targets);
                                true
                            }
                            _ => return self.assessing_failed(),
                        }
                    }
                }
                (Part::Scan, true) => self.after_scan(),
                (Part::Security, false) => {
                    self.check_security(None, Order::default());
                    self.guarding.is_some()
                }
                (Part::Security, true) => self.guarding.is_some(),
                (Part::Servers, false) => {
                    self.search_servers();
                    self.searching.is_some()
                }
                (Part::Servers, true) => self.searching.is_some(),
                (Part::Speed, false) => {
                    self.measure_internet();
                    self.measuring.is_some()
                }
                (Part::Speed, true) => self.measuring.is_some(),
                (Part::Score, false) => {
                    self.worker.assess(self.settings.site);
                    true
                }
                (Part::Score, true) => true,
            };
            if goes_on {
                if part != Part::Scan {
                    self.assessing_mut(|r| r.begun = true);
                }
                return;
            }
            self.assessing_mut(Assessing::next);
        }
    }

    fn assessing_mut(&mut self, change: impl FnOnce(&mut Assessing)) {
        if let Some(run) = &mut self.assessing {
            change(run);
        }
    }

    /// Does the scan, or the reading of the switches behind it, still go on?
    fn after_scan(&mut self) -> bool {
        if self.is_scanning() {
            return true;
        }
        let Some(run) = &self.assessing else { return false };
        if run.reads {
            return self.is_asking();
        }
        let ended = self.ended.as_ref().filter(|e| e.saved.is_ok()).map(|e| e.time);
        if ended == run.scanned || ended.is_none() {
            // Nothing was scanned: this is another network, or the user said no.
            self.assessing_failed();
            return true;
        }
        self.assessing_mut(|r| r.reads = true);
        self.ask_switches(None);
        self.is_asking()
    }

    fn assessing_failed(&mut self) {
        self.end_assessing();
        let text = tr(
            "Chưa quét được nên chưa đánh giá.",
            "Nothing was scanned, so the network was not assessed.",
        );
        self.toast(text, Tone::Neutral);
    }

    fn end_assessing(&mut self) {
        self.assessing = None;
        if matches!(self.dialog, Some(Dialog::Assessing)) {
            self.dialog = None;
        }
    }

    /// Stops what is being measured now. What was measured before stays.
    pub fn stop_assessing(&mut self) {
        let Some(run) = &self.assessing else { return };
        match run.part() {
            Part::Scan => {
                self.wanted = None;
                if let Some(running) = &self.running {
                    running.stop.stop();
                }
                if let Some(asking) = &self.asking {
                    asking.stop.stop();
                }
            }
            Part::Security => {
                if let Some(guarding) = &self.guarding {
                    guarding.stop.stop();
                }
            }
            Part::Servers => self.stop_search(),
            Part::Speed => self.stop_speed(),
            Part::Score => {}
        }
        self.end_assessing();
    }

    /// The site was judged, by the button or by the service.
    pub fn assessed(&mut self, site: i64, before: Option<u32>, score: Option<u32>) {
        if site != self.settings.site || self.assessing.is_none() {
            return;
        }
        self.end_assessing();
        self.assess_ui.view = View::Overview;
        let text = match (score, before) {
            (None, _) => tr(
                "Chưa có số liệu nào để chấm điểm.",
                "Nothing was measured yet, so there is no score.",
            )
            .into(),
            (Some(score), Some(before)) if score != before => {
                let (now, old) = (score, before);
                trf!("Đã đánh giá: {} điểm, trước là {}.", "The score is {}, it was {}.", now, old)
            }
            (Some(score), _) => trf!("Đã đánh giá: {} điểm.", "The score is {}.", score),
        };
        self.toast(text, if score.is_some() { Tone::Good } else { Tone::Neutral });
    }

    /// How far the part that runs is, from 0 to 1.
    fn part_share(&self, part: Part) -> f32 {
        let run = self.assessing.as_ref();
        let since = run.map_or(0.0, |r| r.began.elapsed().as_secs_f32());
        match part {
            Part::Scan => match (&self.running, run.is_some_and(|r| r.reads)) {
                (_, true) => 0.9,
                (Some(r), _) => 0.85 * r.done as f32 / r.total.max(1) as f32,
                _ => 0.0,
            },
            Part::Security => self.guarding.as_ref().map_or(0.0, |g| g.share()),
            Part::Servers => since / 10.0,
            Part::Speed => self.measuring.as_ref().map_or(0.0, |m| m.share()),
            Part::Score => 0.5,
        }
    }

    /// The share of the whole that is done, and the seconds that are left.
    pub fn assessing_share(&self) -> (f32, f32) {
        let Some(run) = &self.assessing else { return (0.0, 0.0) };
        let (all, done) = run.time(self.part_share(run.part()));
        (done / all.max(1.0), (all - done).max(0.0))
    }

    pub fn assessing_text(&self) -> String {
        let (_, left) = self.assessing_share();
        match left {
            l if l < 8.0 => tr("Sắp xong.", "Nearly done.").into(),
            l if l < 55.0 => {
                trf!("Còn khoảng {:.0} giây.", "About {:.0} seconds left.", (l / 5.0).ceil() * 5.0)
            }
            l => {
                let minutes = count((l / 60.0).ceil() as usize, "phút", "minute", "minutes");
                trf!("Còn khoảng {}.", "About {} left.", minutes)
            }
        }
    }

    /// The line below a part of the list.
    pub fn part_text(&self, part: Part) -> String {
        let Some(run) = &self.assessing else { return String::new() };
        let state = run.now(part);
        let (rating, shield) = (&self.data.rating, &self.data.shield);
        match (part, state) {
            (_, Now::Kept) => {
                let time = match part {
                    Part::Scan => self.last_scan(),
                    Part::Security => shield.time(),
                    Part::Servers => rating.line.searched,
                    Part::Speed => rating.internet().map(|m| m.time),
                    Part::Score => None,
                };
                match time {
                    Some(time) => {
                        let day = crate::screens::tools::servers::asked(time);
                        trf!("Dùng kết quả {}", "Uses the results {}", day)
                    }
                    None => tr("Bỏ qua, ghi là chưa đo", "Left out, not measured").into(),
                }
            }
            (Part::Scan, Now::Runs) if run.reads => {
                let told = self.asking.as_ref().map_or(0, |a: &Asking| a.told.len());
                let total = self.asking.as_ref().map_or(0, |a| a.total);
                trf!("Đang đọc switch, {} trên {}", "Reading the switches, {} of {}", told, total)
            }
            (Part::Scan, Now::Runs) => match &self.running {
                Some(r) => trf!(
                    "Đang quét, thấy {} thiết bị",
                    "Scanning, {} devices so far",
                    r.hosts.len()
                ),
                None => tr("Đang xem máy ở mạng nào", "Finding out which network this is").into(),
            },
            (Part::Scan, Now::Done) => {
                let online = self.online_devices().len();
                trf!("{} thiết bị đang bật", "{} devices are online", online)
            }
            (Part::Security, Now::Runs) => {
                let text = self.guarding.as_ref().map(|g| g.progress()).unwrap_or_default();
                text.trim_end_matches('.').into()
            }
            (Part::Security, Now::Done) => {
                let open = shield.open(now()).len();
                count(open, "vấn đề cần xử lý", "danger", "dangers")
            }
            (Part::Servers, Now::Runs) => {
                tr("Đang hỏi cả mạng, chờ 10 giây", "Asking the network for 10 seconds").into()
            }
            (Part::Servers, Now::Done) => {
                let Some(site) = self.site() else { return String::new() };
                let all = rating.answered(site);
                let strange = all.iter().filter(|(_, s)| *s == Stand::Stranger).count();
                match strange {
                    0 => trf!("{} máy trả lời", "{} answered", all.len()),
                    n => {
                        let all = all.len();
                        trf!("{} máy trả lời, {} máy lạ", "{} answered, {} strangers", all, n)
                    }
                }
            }
            (Part::Speed, Now::Runs) => {
                self.measuring.as_ref().map(|m| m.text()).unwrap_or_default()
            }
            (Part::Speed, Now::Done) => match rating.internet() {
                Some(m) => trf!(
                    "{} tải xuống",
                    "{} down",
                    crate::screens::tools::speed::mbps(m.speed.down)
                ),
                None => tr("Chưa đo được", "Not measured").into(),
            },
            (Part::Score, Now::Runs) => tr("Đang chấm điểm", "Counting").into(),
            (Part::Score, _) => tr("Sau khi đo xong", "When all is measured").into(),
            (_, Now::Waits) => tr("Chờ tới lượt", "Waits").into(),
        }
    }

    /// When this site was scanned last.
    pub fn last_scan(&self) -> Option<i64> {
        let ended = self.ended.as_ref().map(|e| e.time);
        let seen = self.numbers.get(&self.settings.site).and_then(|n| n.last_scan);
        ended.max(seen)
    }
}

/// How often the window looks while something is measured.
pub const SOON: Duration = Duration::from_millis(300);

/// `14:05 hôm nay`
pub fn day_text(time: i64) -> String {
    let day = crate::i18n::when(time, now());
    match day.strip_prefix(tr("Hôm nay ", "Today ")) {
        Some(_) => trf!("{} hôm nay", "{} today", clock(time)),
        None => day,
    }
}
