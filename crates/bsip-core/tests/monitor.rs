use bsip_core::monitor::incident::{incidents, What};
use bsip_core::monitor::picture::{strip, Numbers, Slot};
use bsip_core::monitor::schedule::{How, Repeat, Schedule};
use bsip_core::monitor::track::{Answer, Limits, Track};
use bsip_core::monitor::{notice, Goal, Hours, Monitor, Watch};
use bsip_core::probe::Names;
use bsip_core::scan::Host;
use bsip_core::site::Site;
use bsip_core::store::{Beat, Notice, Owner, Sample, State, Status, Store, Way, KEEP_MINUTES};
use std::net::Ipv4Addr;
use std::path::PathBuf;

const DAY: i64 = 86_400;
/// Some midnight.
const T0: i64 = 20_000 * DAY;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("bsip-mon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn open(&self, owner: Owner) -> Store {
        Store::open_as(&self.0.join("data.db"), owner).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ip(d: u8) -> Ipv4Addr {
    Ipv4Addr::new(192, 168, 1, d)
}

fn host(d: u8, ports: &[u16]) -> Host {
    let mac = Some(bsip_core::mac::Mac([0, 0x1D, 0xAA, 0, 0, d]));
    let open_ports = ports.to_vec();
    Host { ip: ip(d), mac, arp: true, ping: None, tcp: None, open_ports, names: Names::default() }
}

/// A site with devices .1 to .5.
fn site(store: &mut Store) -> i64 {
    let site = store.save_site(&Site { name: "Office".into(), ..Site::default() }).unwrap();
    let scan = store.begin_scan(site, &[ip(1)], &[80, 443], T0 - DAY).unwrap();
    let hosts: Vec<Host> = (1..=5).map(|d| host(d, &[80])).collect();
    store.save_hosts(scan, &hosts).unwrap();
    store.finish_scan(scan, Status::Complete, T0 - DAY + 60).unwrap();
    site
}

fn devices(store: &Store, site: i64) -> Vec<i64> {
    store.devices(site).unwrap().iter().map(|d| d.id).collect()
}

/// Watches like the service does: once a minute, silent in the given minutes.
fn watch(store: &mut Store, w: Watch, from: i64, minutes: i64, silent: std::ops::Range<i64>) {
    let limits = Limits { every: 60, fails: 3, slow_ms: 200 };
    let mut track = Track::default();
    for m in 0..minutes {
        let (now, here) = (from + m * 60, !silent.contains(&m));
        let answer = Answer { here, ms: here.then_some(4) };
        let events: Vec<_> =
            track.see(now, answer, limits).into_iter().map(|e| (w.id, e)).collect();
        let (slow, lost) = (track.is_slow(), track.is_lost());
        let sample = Sample { watch: w.id, answer, slow, lost };
        store.save_round(now, 60, &[sample], &events).unwrap();
    }
}

#[test]
fn what_the_user_sets_is_kept() {
    let dir = Folder::new("settings");
    let mut store = dir.open(Owner::Window);
    let site = site(&mut store);
    assert_eq!(store.monitor(site).unwrap(), Monitor::default());
    let m = Monitor {
        on: true,
        every: 30,
        internet: ip(9),
        quiet: false,
        kinds: vec![notice::Kind::Slow],
        ..Monitor::default()
    };
    store.save_monitor(site, &m).unwrap();
    assert_eq!(store.monitor(site).unwrap(), m);
    assert_eq!(store.monitored().unwrap(), [site]);
    store.stop_monitoring().unwrap();
    assert!(store.monitored().unwrap().is_empty());

    let repeat = Repeat::Daily { at: 1_080 };
    let new = Schedule { id: 0, on: true, how: How::Full, range: String::new(), repeat };
    store.save_schedule(site, &new, 100).unwrap();
    let (mut saved, last) = store.schedules(site).unwrap().remove(0);
    assert_eq!((last, &saved.how, &saved.repeat), (100, &new.how, &new.repeat));
    saved.on = false;
    store.save_schedule(site, &saved, 200).unwrap();
    store.schedule_ran(saved.id, 300).unwrap();
    assert_eq!(store.schedules(site).unwrap(), [(saved.clone(), 300)]);
    store.delete_schedule(saved.id).unwrap();
    assert!(store.schedules(site).unwrap().is_empty());

    let d = devices(&store, site);
    store.set_watched(site, &[(d[2], Hours::Work), (d[0], Hours::Always)]).unwrap();
    let all = store.watches(site).unwrap();
    let goals: Vec<Goal> = all.iter().map(|w| w.goal).collect();
    let expected = [Goal::Internet, Goal::Gateway, Goal::Device(d[0]), Goal::Device(d[2])];
    assert_eq!(goals, expected);
    assert_eq!(all[3].hours, Hours::Work);
    store.set_watched(site, &[(d[2], Hours::Always)]).unwrap();
    let now = store.watches(site).unwrap();
    assert_eq!((now.len(), now[2]), (3, Watch { hours: Hours::Always, ..all[3] }), "same id");
    assert_eq!(store.watch_of(site, Goal::Device(d[0])).unwrap(), Some(all[2].id));
    store.delete_site(site).unwrap();
    assert!(store.watches(site).unwrap().is_empty() && !store.monitor(site).unwrap().on);
}

#[test]
fn strips_numbers_and_outages_agree() {
    let dir = Folder::new("rounds");
    let mut store = dir.open(Owner::Service);
    let site = site(&mut store);
    let d = devices(&store, site);
    store.set_watched(site, &[(d[0], Hours::Always)]).unwrap();
    let w = store.watches(site).unwrap()[2];
    // Two hours; gone from 01:50 to 02:05 would cross the hour, here from 00:50 to 01:05.
    watch(&mut store, w, T0, 120, 50..65);
    let now = T0 + 120 * 60;
    let outages = store.outages(site, T0).unwrap();
    assert_eq!(outages.len(), 1);
    let o = &outages[0];
    assert_eq!((o.start, o.end, o.found), (T0 + 3_000, Some(T0 + 3_900), T0 + 3_120));

    let minutes = store.spans(w.id, T0, now, now).unwrap();
    let n = Numbers::of(&minutes);
    assert_eq!(minutes.len(), 120);
    assert_eq!((n.present, n.average_ms, n.max_ms), (Some(1.0 - 15.0 / 120.0), Some(4.0), Some(4)));
    // The hours say the same when the minutes are gone, also for the part marked afterwards.
    let later = now + KEEP_MINUTES + DAY;
    let hours = store.spans(w.id, T0, now, later).unwrap();
    assert_eq!((hours.len(), Numbers::of(&hours)), (2, n));
    assert_eq!((hours[0].lost, hours[1].lost), (600, 300));

    let recent = store.recent(site, T0, 1_800).unwrap();
    let slots = strip(T0, 1_800, 5, &recent[&w.id], &outages);
    use Slot::*;
    assert_eq!(slots, [Present, Lost, Lost, Present, NotMeasured]);
    let latest = store.latest(site).unwrap()[&w.id];
    assert_eq!((latest.time, latest.ms), (now, Some(4)));

    assert_eq!(incidents(&outages)[0].what, What::Device);
    store.handle_outages(&[o.id], "cable", now).unwrap();
    assert_eq!(store.outages(site, now).unwrap(), [], "over and handled");
    assert_eq!(store.outages(site, T0).unwrap()[0].note, "cable");
}

#[test]
fn a_short_interval_is_put_together_in_minutes() {
    let dir = Folder::new("short");
    let mut store = dir.open(Owner::Service);
    let site = site(&mut store);
    store.set_watched(site, &[]).unwrap();
    let w = store.watches(site).unwrap()[0].id;
    for (i, ms) in [Some(2), None, Some(8)].into_iter().enumerate() {
        let answer = Answer { here: ms.is_some(), ms };
        let sample = Sample { watch: w, answer, slow: false, lost: false };
        store.save_round(T0 + i as i64 * 10, 10, &[sample], &[]).unwrap();
    }
    let spans = store.spans(w, T0, T0 + 60, T0 + 60).unwrap();
    assert_eq!(spans.len(), 1);
    let s = spans[0];
    assert_eq!((s.seconds, s.lost, s.ms_sum, s.ms_count, s.ms_max), (60, 0, 10, 2, Some(8)));
}

#[test]
fn old_history_goes_step_by_step() {
    let dir = Folder::new("clean");
    let mut store = dir.open(Owner::Service);
    let site = site(&mut store);
    store.set_watched(site, &[]).unwrap();
    let w = store.watches(site).unwrap()[1];
    watch(&mut store, w, T0, 60, 10..20);
    assert!(store.history_size().unwrap() > 1_000);
    let now = T0 + 40 * DAY;
    store.clean_history(now, 365).unwrap();
    assert!(store.spans(w.id, T0, now, T0 + DAY).unwrap().is_empty(), "no minutes any more");
    assert_eq!(store.spans(w.id, T0, now, now).unwrap().len(), 1, "but the hour");
    let outages = store.outages(site, T0).unwrap();
    assert_eq!(outages[0].handled, Some(now), "nobody looked at it for a month");
    store.clean_history(now, 30).unwrap();
    assert!(store.spans(w.id, T0, now, now).unwrap().is_empty());
    assert!(store.outages(site, T0).unwrap().is_empty());
    watch(&mut store, w, now, 10, 0..5);
    store.delete_history().unwrap();
    assert_eq!(store.history_size().unwrap(), 0);
    assert_eq!(store.watches(site).unwrap().len(), 2, "what is watched stays");
}

#[test]
fn window_and_service_share_one_file() {
    let dir = Folder::new("two");
    let mut window = dir.open(Owner::Window);
    let site = site(&mut window);
    let own = window.begin_scan(site, &[ip(1)], &[], T0).unwrap();
    let service = dir.open(Owner::Service);
    let theirs = service.begin_scan(site, &[ip(1)], &[], T0 + 5).unwrap();
    let status = |store: &Store, id| store.side(id).unwrap().unwrap().scan.status;
    // Nobody ends the scan of the other one.
    drop(window);
    let tray = dir.open(Owner::Tray);
    assert_eq!((status(&tray, own), status(&tray, theirs)), (Status::Running, Status::Running));
    let window = dir.open(Owner::Window);
    let both = (status(&window, own), status(&window, theirs));
    assert_eq!(both, (Status::Interrupted, Status::Running));

    // One scans at a time, and a claim ends by itself.
    assert!(window.claim_scan(T0).unwrap() && window.claim_scan(T0 + 1).unwrap());
    assert!(!service.claim_scan(T0 + 10).unwrap() && service.other_scans(T0 + 10).unwrap());
    assert!(!window.other_scans(T0 + 10).unwrap());
    window.release_scan().unwrap();
    assert!(service.claim_scan(T0 + 10).unwrap());
    window.release_scan().unwrap();
    assert!(window.other_scans(T0 + 39).unwrap(), "only the own claim is released");
    assert!(window.claim_scan(T0 + 40).unwrap());

    let before = service.data_version().unwrap();
    assert_eq!(service.data_version().unwrap(), before);
    tray.want_scan().unwrap();
    tray.pause(500).unwrap();
    tray.silence(600).unwrap();
    assert_ne!(service.data_version().unwrap(), before);
    assert!(service.take_wanted_scan().unwrap() && !service.take_wanted_scan().unwrap());

    service.service_started("0.1.0", T0).unwrap();
    let next_scan = Some((T0 + 60, How::Find));
    let beat = Beat { state: State::Running, site, done: 3, total: 9, next_scan };
    service.beat(T0 + 7, beat).unwrap();
    service.bump().unwrap();
    let s = window.service().unwrap();
    assert_eq!((s.version.as_str(), s.state), ("0.1.0", State::Running));
    assert_eq!((s.started, s.alive), (T0, T0 + 7));
    assert_eq!((s.site, s.done, s.total, s.next_scan, s.revision), (site, 3, 9, next_scan, 1));
    assert_eq!((s.paused_until, s.silent_until, s.word.len()), (500, 600, 32));
}

#[test]
fn a_look_around_keeps_the_known_ports() {
    let dir = Folder::new("bare");
    let mut service = dir.open(Owner::Service);
    let site = site(&mut service);
    let scan = service.begin_scan(site, &[ip(1)], &[], T0).unwrap();
    service.save_hosts(scan, &[host(1, &[]), host(2, &[]), host(7, &[])]).unwrap();
    let summary = service.finish_scan(scan, Status::Complete, T0 + 9).unwrap();
    assert_eq!(summary.new_devices, 1);
    let ports: Vec<_> =
        service.picture(site).unwrap().into_iter().map(|s| s.host.open_ports).collect();
    assert_eq!(ports, [vec![80], vec![80], vec![]]);
    // Such scans are deleted early, but never the last one.
    service.clean_history(T0 + 30 * DAY, 365).unwrap();
    assert_eq!(service.scan_list(site).unwrap().len(), 2);
}

#[test]
fn notices_wait_for_their_way() {
    let dir = Folder::new("notices");
    let mut store = dir.open(Owner::Service);
    let site = site(&mut store);
    let notice = |topic: &str, title: &str, created| {
        let (topic, title) = (topic.to_string(), title.to_string());
        Notice { site, created, topic, title, ..Notice::default() }
    };
    let day = Way { held: false, windows: true, telegram: true };
    let night = Way { held: true, ..day };
    store.add_notice(&notice("lost:1", "gone", T0), day).unwrap();
    store.add_notice(&notice("lost:2", "gone 2", T0), night).unwrap();
    store.add_notice(&notice("lost:2", "back 2", T0 + 60), night).unwrap();
    store.add_notice(&notice("lost:3", "only here", T0), Way { telegram: false, ..day }).unwrap();
    let titles = |all: Vec<Notice>| all.into_iter().map(|n| n.title).collect::<Vec<_>>();
    assert_eq!(titles(store.notices_to_show(T0 + 9).unwrap()), ["gone", "only here"]);
    assert_eq!(titles(store.notices_to_send(T0 + 9).unwrap()), ["gone"]);
    store.notice_shown(1).unwrap();
    store.notice_sent(1).unwrap();
    assert_eq!(titles(store.notices_to_show(T0 + 9).unwrap()), ["only here"]);
    assert!(store.notices_to_send(T0 + 9).unwrap().is_empty());
    assert_eq!(titles(store.take_held(site).unwrap()), ["back 2"]);
    assert!(store.take_held(site).unwrap().is_empty());
}

#[test]
fn a_finding_of_watching_belongs_to_the_device() {
    let dir = Folder::new("finding");
    let mut store = dir.open(Owner::Service);
    let site = site(&mut store);
    let kind = bsip_core::findings::Kind::GatewayChanged;
    assert!(store.add_finding(site, kind, ip(1), "00:1D:AA:00:00:01", T0).unwrap());
    assert!(!store.add_finding(site, kind, ip(1), "", T0 + 60).unwrap(), "once is enough");
    assert!(!store.add_finding(site, kind, ip(99), "", T0).unwrap(), "no such device");
    let open = store.open_findings(site).unwrap();
    assert!(open.iter().any(|f| f.finding.kind == kind && f.finding.ip == ip(1)));
}
