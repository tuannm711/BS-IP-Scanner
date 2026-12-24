use bsip_core::device::{Details, State};
use bsip_core::diff::{compare, What};
use bsip_core::findings::Kind;
use bsip_core::identify::{Clue, Field};
use bsip_core::mac::Mac;
use bsip_core::probe::{Names, PingReply};
use bsip_core::scan::Host;
use bsip_core::site::{Range, Site, Vlan};
use bsip_core::store::{Status, Store, Summary};
use std::net::Ipv4Addr;
use std::path::PathBuf;

/// A folder that is removed at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("bsip-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn open(&self) -> Store {
        Store::open(&self.0.join("bs-ip-scanner.db")).unwrap()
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
fn mac(n: u8) -> Mac {
    Mac([0, 0x1D, 0xAA, 0, 0, n])
}
fn host(d: u8, m: Option<u8>) -> Host {
    let mac = m.map(mac);
    let ping = Some(PingReply { rtt_ms: 2, ttl: 64 });
    let names = Names::default();
    Host { ip: ip(d), mac, arp: mac.is_some(), ping, tcp: None, open_ports: vec![], names }
}
fn new_site(store: &mut Store, name: &str) -> i64 {
    store.save_site(&Site { name: name.into(), ..Site::default() }).unwrap()
}
fn scan(store: &mut Store, site: i64, hosts: &[Host], now: i64) -> Summary {
    let id = store.begin_scan(site, &[ip(1), ip(2)], &[80, 443], now).unwrap();
    store.save_hosts(id, hosts).unwrap();
    store.finish_scan(id, Status::Complete, now + 10).unwrap()
}
fn kinds(store: &Store, site: i64) -> Vec<Kind> {
    store.open_findings(site).unwrap().iter().map(|f| f.finding.kind).collect()
}

#[test]
fn sites_keep_everything() {
    let dir = Folder::new("sites");
    let mut store = dir.open();
    let range = |a: &str, b: &str| Range { include: a.into(), exclude: b.into() };
    let mut site = Site {
        id: 0,
        key: 0,
        name: "Văn phòng chính".into(),
        notes: "Tầng 1".into(),
        gateway_ip: Some(ip(1)),
        gateway_mac: Some(mac(1)),
        ranges: vec![range("192.168.1.0/24", ""), range("10.0.0.0/24", "10.0.0.9")],
        vlans: vec![Vlan { number: 20, name: "Kho".into(), ..Vlan::default() }],
    };
    site.id = store.save_site(&site).unwrap();
    site.key = store.sites().unwrap()[0].key;
    assert_eq!(store.sites().unwrap(), [site.clone()]);

    site.ranges.remove(0);
    site.vlans.clear();
    site.gateway_mac = None;
    assert_eq!(store.save_site(&site).unwrap(), site.id);
    drop(store);
    assert_eq!(dir.open().sites().unwrap(), [site.clone()]);

    let gone = Site { id: 99, ..site };
    assert!(dir.open().save_site(&gone).is_err(), "a deleted site does not come back");
}

#[test]
fn a_new_device_is_unknown_until_approved() {
    let dir = Folder::new("approve");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    let first = scan(&mut store, site, &[host(5, Some(5)), host(6, Some(6))], 100);
    assert_eq!(first, Summary { online: 2, new_devices: 2, new_findings: 2 });
    let devices = store.devices(site).unwrap();
    assert!(devices.iter().all(|d| d.state == State::Unknown));

    let again = scan(&mut store, site, &[host(5, Some(5)), host(6, Some(6))], 200);
    assert_eq!(again, Summary { online: 2, new_devices: 0, new_findings: 0 });
    assert_eq!(kinds(&store, site).len(), 2, "still open, but not repeated");

    store.set_state(&[devices[0].id, devices[1].id], State::Approved, 300).unwrap();
    assert!(kinds(&store, site).is_empty());
    let device = &store.devices(site).unwrap()[0];
    assert_eq!((device.state, device.first_seen, device.last_seen), (State::Approved, 110, 210));
}

#[test]
fn a_banned_device_is_reported_until_allowed() {
    let dir = Folder::new("banned");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    scan(&mut store, site, &[host(5, Some(5))], 100);
    let id = store.devices(site).unwrap()[0].id;
    store.set_state(&[id], State::NotAllowed, 150).unwrap();
    scan(&mut store, site, &[host(5, Some(5))], 200);
    assert_eq!(kinds(&store, site), [Kind::NotAllowed]);

    let open = store.open_findings(site).unwrap()[0].id;
    store.handle_finding(open, "đã rút nguồn", 250).unwrap();
    assert!(kinds(&store, site).is_empty());
    scan(&mut store, site, &[host(5, Some(5))], 300);
    assert_eq!(kinds(&store, site), [Kind::NotAllowed], "it is back, so it is reported again");
    store.set_state(&[id], State::Approved, 350).unwrap();
    assert!(kinds(&store, site).is_empty());
}

#[test]
fn two_sites_with_the_same_addresses_never_mix() {
    let dir = Folder::new("sites-apart");
    let mut store = dir.open();
    let (a, b) = (new_site(&mut store, "A"), new_site(&mut store, "B"));
    scan(&mut store, a, &[host(5, Some(5))], 100);
    let id = store.devices(a).unwrap()[0].id;
    store.set_state(&[id], State::Approved, 150).unwrap();
    let second = scan(&mut store, b, &[host(5, Some(5))], 200);
    assert_eq!(second.new_devices, 1);
    assert_eq!(store.devices(b).unwrap()[0].state, State::Unknown);
    assert_eq!((kinds(&store, a).len(), kinds(&store, b).len()), (0, 1));

    store.delete_site(b).unwrap();
    assert!(store.devices(b).unwrap().is_empty() && store.scans(b).unwrap().is_empty());
    assert_eq!(store.devices(a).unwrap().len(), 1);
}

#[test]
fn a_mac_address_follows_the_device() {
    let dir = Folder::new("moves");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    scan(&mut store, site, &[host(5, Some(5)), host(6, Some(6))], 100);
    // Device 5 moves to the address of 6, which is off; both addresses of 5 answer.
    let moved = scan(&mut store, site, &[host(5, Some(5)), host(6, Some(5))], 200);
    assert_eq!(moved.new_devices, 0);
    let devices = store.devices(site).unwrap();
    assert_eq!(devices.iter().map(|d| d.ip).collect::<Vec<_>>(), [ip(5), ip(6)]);
    assert_eq!(devices[0].last_seen, 210);
    assert_eq!(devices[1].last_seen, 110);
    assert!(kinds(&store, site).contains(&Kind::MacChanged));
}

#[test]
fn without_a_mac_address_the_ip_decides() {
    let dir = Folder::new("no-mac");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    scan(&mut store, site, &[host(5, None)], 100);
    assert_eq!(scan(&mut store, site, &[host(5, None)], 200).new_devices, 0);
    let id = store.devices(site).unwrap()[0].id;
    store.save_details(id, &Details { name: "Máy in".into(), ..Details::default() }).unwrap();

    // It shows its MAC address for the first time: still the same device.
    assert_eq!(scan(&mut store, site, &[host(5, Some(5))], 300).new_devices, 0);
    let devices = store.devices(site).unwrap();
    assert_eq!((devices.len(), devices[0].mac), (1, Some(mac(5))));
    assert_eq!(devices[0].name(), Some("Máy in"));
}

#[test]
fn a_stranger_on_an_old_address_is_not_the_device_that_moved() {
    let dir = Folder::new("old-ip");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    let mut moving = host(5, None);
    moving.names.netbios_mac = Some(mac(5));
    scan(&mut store, site, &[moving.clone()], 100);
    moving.ip = ip(9);
    let result = scan(&mut store, site, &[host(5, None), moving], 200);
    assert_eq!(result.new_devices, 1);
    let macs: Vec<_> = store.devices(site).unwrap().iter().map(|d| (d.ip, d.mac)).collect();
    assert_eq!(macs, [(ip(5), None), (ip(9), Some(mac(5)))]);
}

#[test]
fn a_scan_never_changes_what_the_user_typed() {
    let dir = Folder::new("typed");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    let mut named = host(5, Some(5));
    named.names.netbios = Some("PC-01".into());
    scan(&mut store, site, &[named], 100);
    let details = Details {
        name: "Máy kế toán".into(),
        kind: Some(bsip_core::identify::Kind::Server),
        owner: "Phòng kế toán".into(),
        location: "Tầng 2".into(),
        notes: "=1+1".into(),
        allowed_vlans: vec![1, 30],
        fixed_ip: Some(ip(5)),
    };
    let id = store.devices(site).unwrap()[0].id;
    for kind in bsip_core::identify::Kind::all().map(Some).chain([None]) {
        store.save_details(id, &Details { kind, ..details.clone() }).unwrap();
        assert_eq!(store.devices(site).unwrap()[0].details.kind, kind);
    }
    store.save_details(id, &details).unwrap();
    scan(&mut store, site, &[host(5, Some(5))], 200);
    let device = store.devices(site).unwrap().remove(0);
    assert_eq!(device.details, details);
    assert_eq!(device.network_name.as_deref(), Some("PC-01"), "a silent scan keeps the name");

    scan(&mut store, site, &[host(5, Some(8))], 300);
    assert!(kinds(&store, site).contains(&Kind::FixedIpTaken));
}

#[test]
fn scans_keep_everything() {
    let dir = Folder::new("scans");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    let mut full = host(5, Some(5));
    full.open_ports = vec![80, 443];
    full.names = Names {
        dns: Some("a.lan".into()),
        netbios: Some("A".into()),
        mdns: Some("a".into()),
        netbios_mac: Some(mac(6)),
    };
    let bare = Host { ping: None, tcp: Some(445), ..host(6, None) };
    let id = store.begin_scan(site, &[ip(5), ip(6), ip(9)], &[80, 443], 100).unwrap();
    store.save_hosts(id, &[host(5, Some(5))]).unwrap();
    store.save_hosts(id, &[full.clone(), bare.clone()]).unwrap();
    assert_eq!(store.scans(site).unwrap()[0].status, Status::Running);
    store.finish_scan(id, Status::Stopped, 130).unwrap();

    let hosts = store.scan_hosts(id).unwrap();
    assert!(hosts.iter().all(|(_, device)| device.is_some()));
    assert_eq!(hosts.into_iter().map(|(h, _)| h).collect::<Vec<_>>(), [full, bare]);
    let saved = store.scans(site).unwrap().remove(0);
    assert_eq!((saved.status, saved.started, saved.ended), (Status::Stopped, 100, Some(130)));
    assert_eq!((saved.targets, saved.ports), (vec![ip(5), ip(6), ip(9)], vec![80, 443]));

    assert_eq!(store.delete_scans_before(101).unwrap(), 1);
    assert!(store.scan_hosts(id).unwrap().is_empty());
    assert_eq!(store.devices(site).unwrap().len(), 2, "devices stay");
}

#[test]
fn an_interrupted_scan_is_closed_at_the_next_start() {
    let dir = Folder::new("interrupted");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    let id = store.begin_scan(site, &[ip(5)], &[], 100).unwrap();
    store.save_hosts(id, &[host(5, Some(5))]).unwrap();
    drop(store);
    let store = dir.open();
    assert_eq!(store.scans(site).unwrap()[0].status, Status::Interrupted);
    assert_eq!(store.devices(site).unwrap().len(), 1, "what was found is kept");
}

#[test]
fn settings() {
    let dir = Folder::new("settings");
    let store = dir.open();
    assert_eq!(store.setting("theme").unwrap(), None);
    store.set_setting("theme", "dark").unwrap();
    store.set_setting("theme", "light").unwrap();
    assert_eq!(store.setting("theme").unwrap().as_deref(), Some("light"));
}

#[test]
fn a_large_network_is_saved_quickly() {
    let dir = Folder::new("large");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    let hosts: Vec<Host> = (0..5000u32)
        .map(|n| {
            let mut h = host(0, None);
            let [_, _, b, c] = n.to_be_bytes();
            h.ip = (u32::from(Ipv4Addr::new(10, 0, 0, 1)) + n).into();
            h.mac = Some(Mac([0, 0x1D, 0xAA, 0, b, c]));
            h.open_ports = vec![22, 80, 443];
            h
        })
        .collect();
    let start = std::time::Instant::now();
    for round in 0..2 {
        let summary = scan(&mut store, site, &hosts, 100 * (round + 1));
        assert_eq!(summary.new_devices, if round == 0 { 5000 } else { 0 });
    }
    println!("two scans of 5000 devices: {:?}", start.elapsed());
    assert!(start.elapsed().as_secs() < 20);
}

#[test]
fn an_address_is_compared_with_its_last_user() {
    let dir = Folder::new("last-user");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    scan(&mut store, site, &[host(5, Some(5))], 100);
    scan(&mut store, site, &[host(5, Some(6))], 200);
    let changed = |store: &Store| {
        let open = store.open_findings(site).unwrap();
        open.into_iter().find(|f| f.finding.kind == Kind::MacChanged)
    };
    let first = changed(&store).unwrap();
    assert_eq!(first.finding.detail, mac(5).to_string());
    store.handle_finding(first.id, "", 250).unwrap();
    scan(&mut store, site, &[host(5, Some(6))], 300);
    assert_eq!(changed(&store), None, "nothing changed since the last scan");
}

#[test]
fn the_folder_may_have_a_vietnamese_name() {
    let dir = Folder::new("Dữ liệu của Tuấn");
    let mut store = dir.open();
    new_site(&mut store, "A");
    drop(store);
    assert!(dir.0.join("bs-ip-scanner.db").exists());
    assert_eq!(dir.open().sites().unwrap().len(), 1);
}

fn stopped_scan(store: &mut Store, site: i64, hosts: &[Host], now: i64) {
    let id = store.begin_scan(site, &[ip(1), ip(2)], &[80], now).unwrap();
    store.save_hosts(id, hosts).unwrap();
    store.finish_scan(id, Status::Stopped, now + 10).unwrap();
}

#[test]
fn a_stopped_scan_only_updates_the_picture() {
    let dir = Folder::new("picture");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    assert!(store.picture(site).unwrap().is_empty());
    scan(&mut store, site, &[host(9, Some(9))], 100);
    scan(&mut store, site, &[host(1, Some(1)), host(2, Some(2)), host(3, None)], 1000);
    // The device of .2 moved to .5, and .3 was not reached before the scan was stopped.
    stopped_scan(&mut store, site, &[host(5, Some(2)), host(7, Some(7))], 2000);
    let picture = store.picture(site).unwrap();
    let seen: Vec<_> = picture.iter().map(|s| (s.host.ip, s.time)).collect();
    assert_eq!(seen, [(ip(1), 1010), (ip(3), 1010), (ip(5), 2010), (ip(7), 2010)]);
    assert!(picture.iter().all(|s| s.device.is_some()));
    // A complete scan is the whole truth again.
    scan(&mut store, site, &[host(1, Some(1))], 3000);
    assert_eq!(store.picture(site).unwrap().len(), 1);
}

#[test]
fn handled_findings_keep_their_note() {
    let dir = Folder::new("handled");
    let mut store = dir.open();
    let (a, b) = (new_site(&mut store, "A"), new_site(&mut store, "B"));
    scan(&mut store, a, &[host(1, Some(1)), host(2, Some(2)), host(3, Some(3))], 100);
    scan(&mut store, b, &[host(1, Some(1))], 100);
    let open = store.open_findings(a).unwrap();
    store.handle_finding(open[0].id, "friend", 500).unwrap();
    store.handle_finding(open[1].id, "", 600).unwrap();
    let done = store.handled_findings(a, 10).unwrap();
    let short: Vec<_> = done.iter().map(|f| (f.finding.ip, f.handled, f.note.as_str())).collect();
    assert_eq!(short, [(open[1].finding.ip, 600, ""), (open[0].finding.ip, 500, "friend")]);
    assert_eq!(store.handled_findings(a, 1).unwrap().len(), 1);
    assert!(store.handled_findings(b, 10).unwrap().is_empty());
}

#[test]
fn numbers_of_every_site() {
    let dir = Folder::new("numbers");
    let mut store = dir.open();
    let (a, b) = (new_site(&mut store, "A"), new_site(&mut store, "B"));
    scan(&mut store, a, &[host(1, Some(1)), host(2, Some(2))], 100);
    scan(&mut store, a, &[host(1, Some(1))], 700);
    let numbers = store.site_numbers().unwrap();
    assert_eq!((numbers[&a].devices, numbers[&a].scans, numbers[&a].last_scan), (2, 2, Some(700)));
    assert_eq!((numbers[&b].devices, numbers[&b].scans, numbers[&b].last_scan), (0, 0, None));
}

fn clue(field: Field, text: &str) -> Clue {
    Clue::new(field, text).unwrap()
}

#[test]
fn what_a_device_said_is_kept_until_it_says_more() {
    let dir = Folder::new("clues");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    scan(&mut store, site, &[host(5, Some(5))], 100);
    let id = store.devices(site).unwrap()[0].id;
    assert_eq!(store.devices(site).unwrap()[0].identified, None);

    let title = clue(Field::WebTitle, "TL-WA1201");
    let port = |n: &str| clue(Field::Port, n);
    store.save_clues(&[(id, vec![title.clone(), port("80"), port("80")])], 200).unwrap();
    assert_eq!(store.clues(site).unwrap()[&id], [title.clone(), port("80")]);
    assert_eq!(store.devices(site).unwrap()[0].identified, Some(200));

    // Silent this time: only what the scan saw is replaced.
    store.save_clues(&[(id, vec![port("22")]), (999, vec![port("1")])], 300).unwrap();
    assert_eq!(store.clues(site).unwrap()[&id], [title, port("22")]);
    assert_eq!(store.devices(site).unwrap()[0].identified, Some(200));

    let ssh = clue(Field::Ssh, "SSH-2.0-x");
    store.save_clues(&[(id, vec![ssh.clone()])], 400).unwrap();
    assert_eq!(store.clues(site).unwrap()[&id], [ssh]);
    store.delete_site(site).unwrap();
    assert!(store.clues(site).unwrap().is_empty());
}

#[test]
fn a_file_of_the_first_version_is_brought_up_to_date() {
    let dir = Folder::new("version1");
    let path = dir.0.join("bs-ip-scanner.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(include_str!("../src/store/schema1.sql")).unwrap();
    db.execute_batch(
        "PRAGMA user_version = 1;
         INSERT INTO site VALUES (1, 'A', '', NULL, NULL);
         INSERT INTO device (site_id, ip, first_seen, last_seen) VALUES (1, 5, 6, 7);",
    )
    .unwrap();
    drop(db);
    let devices = dir.open().devices(1).unwrap();
    assert_eq!((devices[0].last_seen, devices[0].identified), (7, None));
    assert!(dir.0.join("bs-ip-scanner.v1.bak").exists());
}

#[test]
fn two_scans_are_compared() {
    let dir = Folder::new("compare");
    let mut store = dir.open();
    let site = new_site(&mut store, "A");
    scan(&mut store, site, &[host(1, Some(1))], 100);
    scan(&mut store, site, &[host(1, Some(1)), host(2, Some(2))], 200);
    store.begin_scan(site, &[ip(1)], &[], 300).unwrap();
    let list = store.scan_list(site).unwrap();
    let short: Vec<_> = list.iter().map(|s| (s.started, s.status, s.online)).collect();
    assert_eq!(short, [(200, Status::Complete, 2), (100, Status::Complete, 1)]);
    let side = |n: usize| store.side(list[n].id).unwrap().unwrap();
    let changes = compare(&side(1), &side(0));
    assert_eq!((changes.len(), &changes[0].what, changes[0].ip), (1, &What::New, ip(2)));
    assert_eq!(store.side(99).unwrap(), None);
}

mod profiles {
    use super::*;
    use bsip_core::profile::vault::{Cost, Vault};
    use bsip_core::profile::{Contact, Customer, FileInfo, Profile, Wifi};
    use bsip_core::store::{Files, StoreError};

    const QUICK: Cost = Cost { kib: 8, passes: 1 };

    fn customer(name: &str) -> Customer {
        let mut c = Customer::new(name);
        c.contacts.push(Contact { name: "Zebulon".into(), ..Contact::default() });
        let mut p = Profile::new(1, "Quarterdeck");
        let password = "Hollyhock-77".into();
        p.network.wifi.push(Wifi { name: "Marigold".into(), password, ..Wifi::default() });
        p.files.push(FileInfo { id: 77, name: "blueprint.cfg".into(), ..FileInfo::default() });
        c.profiles.push(p);
        c
    }

    fn with_file() -> Files {
        Files { add: vec![(77, b"Snapdragon content".to_vec().into())], remove: vec![] }
    }

    #[test]
    fn customers_come_back_after_the_app_was_closed() {
        let dir = Folder::new("vault");
        let mut store = dir.open();
        assert!(store.vault_header().unwrap().is_none());
        let (header, vault, _) = Vault::create("correct horse", QUICK).unwrap();
        store.create_vault(&header).unwrap();
        assert!(store.create_vault(&header).is_err(), "never over an old one");
        let (b, a) = (customer("Beta"), customer("alpha"));
        store.save_customer(&vault, &b, &with_file()).unwrap();
        store.save_customer(&vault, &a, &Files::default()).unwrap();
        store.set_draft(&vault, Some(&b)).unwrap();
        drop(store);

        let mut store = dir.open();
        let header = store.vault_header().unwrap().unwrap();
        assert!(Vault::open(&header, "wrong horse").is_err());
        let vault = Vault::open(&header, "correct horse").unwrap();
        assert_eq!(store.customers(&vault).unwrap(), (vec![a, b.clone()], 0));
        assert_eq!(store.file(&vault, 77).unwrap().as_slice(), b"Snapdragon content");
        assert_eq!(store.draft(&vault).unwrap(), Some(b.clone()));
        store.set_draft(&vault, None).unwrap();
        assert_eq!(store.draft(&vault).unwrap(), None);
        store.delete_customer(&b).unwrap();
        assert_eq!(store.customers(&vault).unwrap().0.len(), 1);
        assert!(matches!(store.file(&vault, 77), Err(StoreError::Vault(_))));
    }

    #[test]
    fn nothing_can_be_read_in_the_files() {
        let dir = Folder::new("vault-secret");
        let mut store = dir.open();
        let password = "correct horse";
        let (header, vault, recovery) = Vault::create(password, QUICK).unwrap();
        store.create_vault(&header).unwrap();
        let c = customer("Periwinkle");
        store.save_customer(&vault, &c, &with_file()).unwrap();
        store.set_draft(&vault, Some(&c)).unwrap();
        let words = [
            password, "Periwinkle", "Zebulon", "Quarterdeck", "Marigold", "Hollyhock",
            "blueprint", "Snapdragon", &recovery.text(), &recovery.text().replace('-', ""),
        ];
        let look = || {
            let mut size = 0;
            for entry in std::fs::read_dir(&dir.0).unwrap() {
                let bytes = std::fs::read(entry.unwrap().path()).unwrap_or_default();
                size += bytes.len();
                for word in words {
                    let wide: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
                    for text in [word.as_bytes(), &wide] {
                        assert!(!bytes.windows(text.len()).any(|w| w == text), "{word}");
                    }
                }
            }
            size
        };
        assert!(look() > 0, "with the log of the open database");
        drop(store);
        look();
    }

    #[test]
    fn a_replaced_key_is_gone_from_the_files() {
        let dir = Folder::new("vault-key");
        let store = dir.open();
        let (mut header, vault, _) = Vault::create("old", QUICK).unwrap();
        store.create_vault(&header).unwrap();
        let old = header.password.sealed.0.clone();
        vault.set_password(&mut header, "new", QUICK).unwrap();
        store.change_vault(&header).unwrap();
        for entry in std::fs::read_dir(&dir.0).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap_or_default();
            assert!(!bytes.windows(old.len()).any(|w| w == old), "the old wrapped key is left");
        }
        let (stranger, ..) = Vault::create("x", QUICK).unwrap();
        assert!(store.change_vault(&stranger).is_err(), "its blocks could not be read any more");
    }

    #[test]
    fn a_new_site_never_takes_the_profile_of_a_deleted_one() {
        let dir = Folder::new("vault-site");
        let mut store = dir.open();
        let first = new_site(&mut store, "A");
        let key = store.sites().unwrap()[0].key;
        store.delete_site(first).unwrap();
        let second = new_site(&mut store, "B");
        assert_eq!(first, second, "SQLite gives the id again");
        let mut site = store.sites().unwrap().remove(0);
        assert!(site.key != 0 && site.key != key);
        let kept = site.key;
        site.name = "C".into();
        store.save_site(&site).unwrap();
        assert_eq!(store.sites().unwrap()[0].key, kept);
    }
}
