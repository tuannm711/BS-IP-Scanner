//! Checks of the security: what the services told, what is dangerous, and what the user accepted.

use super::{Owner, Result, Status, Store};
use crate::findings::{Finding, Kind as FindingKind};
use crate::security::cert::Certificate;
use crate::security::judge::{Danger, Issue, CERTIFICATE_DAYS};
use crate::security::product::Product;
use crate::security::tls::Version;
use crate::security::{Kind, Mark, Service, Tls};
use rusqlite::{params, Row, Transaction};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;

const DAY: i64 = 86_400;

/// One check of a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Safety {
    pub id: i64,
    pub started: i64,
    pub ended: Option<i64>,
    pub status: Status,
    pub devices: usize,
    pub by_service: bool,
}

/// When a device was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checked {
    pub first: i64,
    pub time: i64,
    /// It stopped answering, so it was left alone.
    pub silent: bool,
}

/// What a port of a device told last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub device: i64,
    /// When the port was seen first.
    pub first: i64,
    pub service: Service,
}

/// Since when a danger is there, and since when it is not there any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub first: i64,
    pub gone: Option<i64>,
}

/// A danger of a device that the user lives with for a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub id: i64,
    pub device: i64,
    pub issue: Issue,
    /// What was there when it was accepted, see [`Danger::sign`].
    pub signs: Vec<String>,
    pub reason: String,
    pub created: i64,
    pub until: i64,
}

impl Accepted {
    /// Is this danger one of those that were accepted, and is it still time?
    pub fn covers(&self, danger: &Danger, now: i64) -> bool {
        self.device == danger.device
            && self.issue == danger.issue
            && now < self.until
            && self.signs.contains(&danger.sign())
    }
}

fn read_safety(r: &Row) -> rusqlite::Result<Safety> {
    let status: String = r.get("status")?;
    let all = [Status::Running, Status::Complete, Status::Stopped];
    Ok(Safety {
        id: r.get("id")?,
        started: r.get("started")?,
        ended: r.get("ended")?,
        status: all.into_iter().find(|s| s.code() == status).unwrap_or(Status::Interrupted),
        devices: r.get::<_, i64>("devices")?.max(0) as usize,
        by_service: r.get("by_service")?,
    })
}

fn told(r: &Row) -> rusqlite::Result<Told> {
    let products: String = r.get("products")?;
    let marks: String = r.get("marks")?;
    let tls: Option<String> = r.get("tls")?;
    let subject: Option<String> = r.get("subject")?;
    let certificate = match subject {
        Some(subject) => Some(Certificate {
            subject,
            issuer: r.get("issuer")?,
            own: r.get("own")?,
            from: r.get("valid_from")?,
            until: r.get("valid_until")?,
            key: r.get("key")?,
            bits: r.get("bits")?,
            names: r.get::<_, String>("names")?.lines().map(String::from).collect(),
        }),
        None => None,
    };
    let product = |line: &str| {
        let (name, version) = line.split_once('\t').unwrap_or((line, ""));
        Product::new(name, version)
    };
    let service = Service {
        port: r.get("port")?,
        kind: Kind::from_code(&r.get::<_, String>("kind")?),
        text: r.get("text")?,
        products: products.lines().map(product).collect(),
        system: r.get("system")?,
        marks: marks.split(',').filter_map(Mark::from_code).collect(),
        tls: tls.map(|versions| Tls {
            versions: versions.split(',').filter_map(Version::from_text).collect(),
            certificate,
        }),
    };
    Ok(Told { device: r.get("device_id")?, first: r.get("first")?, service })
}

fn save_service(tx: &Transaction, device: i64, first: i64, s: &Service) -> Result<()> {
    let products: Vec<String> =
        s.products.iter().map(|p| format!("{}\t{}", p.name, p.version)).collect();
    let marks: Vec<&str> = s.marks.iter().map(|m| m.code()).collect();
    let tls = s.tls.as_ref().map(|t| {
        t.versions.iter().map(|v| v.text()).collect::<Vec<_>>().join(",")
    });
    tx.prepare_cached("INSERT INTO answer VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)")?
        .execute(params![
            device,
            s.port,
            first,
            s.kind.code(),
            s.text,
            products.join("\n"),
            s.system,
            marks.join(","),
            tls
        ])?;
    if let Some(c) = s.tls.as_ref().and_then(|t| t.certificate.as_ref()) {
        tx.prepare_cached(
            "INSERT INTO certificate VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?
        .execute(params![
            device,
            s.port,
            c.subject,
            c.issuer,
            c.own,
            c.from,
            c.until,
            c.key,
            c.bits,
            c.names.join("\n")
        ])?;
    }
    Ok(())
}

/// How near the end of a certificate is.
fn stage(until: i64, now: i64) -> i64 {
    let days = (until - now).div_euclid(DAY);
    i64::from(days <= CERTIFICATE_DAYS) + i64::from(days <= 7)
}

impl Store {
    pub fn begin_safety(&self, site: i64, now: i64) -> Result<i64> {
        self.db.execute(
            "INSERT INTO safety (site_id, started, status, by_service) VALUES (?1, ?2, ?3, ?4)",
            params![site, now, Status::Running.code(), self.owner == Owner::Service],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn finish_safety(&self, id: i64, status: Status, devices: usize, now: i64) -> Result<()> {
        self.db.execute(
            "UPDATE safety SET ended = ?2, status = ?3, devices = ?4 WHERE id = ?1",
            params![id, now, status.code(), devices as i64],
        )?;
        Ok(())
    }

    /// The last checks of a site, the newest first.
    pub fn safeties(&self, site: i64, most: usize) -> Result<Vec<Safety>> {
        let sql = "SELECT * FROM safety WHERE site_id = ?1 ORDER BY started DESC, id DESC LIMIT ?2";
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map(params![site, most as i64], read_safety)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves what a device told. `asked` are the ports that it was asked at: one that told
    /// nothing is closed now. All other ports keep what they told before.
    pub fn save_services(
        &mut self,
        device: i64,
        asked: &[u16],
        services: &[Service],
        silent: bool,
        now: i64,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        let known = tx.execute(
            "INSERT INTO checked SELECT id, ?2, ?2, ?3 FROM device WHERE id = ?1
             ON CONFLICT (device_id) DO UPDATE SET time = ?2, silent = ?3",
            params![device, now, silent],
        )?;
        // The device can have been deleted in the meantime.
        if known == 0 {
            return Ok(());
        }
        let firsts: HashMap<u16, i64> = tx
            .prepare_cached("SELECT port, first FROM answer WHERE device_id = ?1")?
            .query_map([device], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for port in asked {
            tx.prepare_cached("DELETE FROM answer WHERE device_id = ?1 AND port = ?2")?
                .execute(params![device, port])?;
        }
        for s in services.iter().filter(|s| asked.contains(&s.port)) {
            save_service(&tx, device, firsts.get(&s.port).copied().unwrap_or(now), s)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Everything the services of a site told last.
    pub fn services(&self, site: i64) -> Result<Vec<Told>> {
        let mut query = self.db.prepare_cached(
            "SELECT a.*, c.subject, c.issuer, c.own, c.valid_from, c.valid_until, c.key, c.bits,
             c.names FROM answer a JOIN device d ON d.id = a.device_id
             LEFT JOIN certificate c ON c.device_id = a.device_id AND c.port = a.port
             WHERE d.site_id = ?1 ORDER BY d.ip, d.id, a.port",
        )?;
        let rows = query.query_map([site], told)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn checked(&self, site: i64) -> Result<HashMap<i64, Checked>> {
        let mut query = self.db.prepare_cached(
            "SELECT c.* FROM checked c JOIN device d ON d.id = c.device_id WHERE d.site_id = ?1",
        )?;
        let rows = query.query_map([site], |r| {
            let checked =
                Checked { first: r.get("first")?, time: r.get("time")?, silent: r.get("silent")? };
            Ok((r.get("device_id")?, checked))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Since when each danger is there. Those that are gone are in it too.
    pub fn dangers(&self, site: i64) -> Result<BTreeMap<Danger, Span>> {
        let mut query = self.db.prepare_cached(
            "SELECT g.* FROM danger g JOIN device d ON d.id = g.device_id WHERE d.site_id = ?1",
        )?;
        let mut rows = query.query([site])?;
        let mut out = BTreeMap::new();
        while let Some(r) = rows.next()? {
            // A kind that a newer version wrote is left out.
            let Some(issue) = Issue::from_code(&r.get::<_, String>("issue")?) else { continue };
            let (device, port, mark) = (r.get("device_id")?, r.get("port")?, r.get("mark")?);
            let span = Span { first: r.get("first")?, gone: r.get("gone")? };
            out.insert(Danger { issue, device, port, mark }, span);
        }
        Ok(out)
    }

    /// Remembers which dangers are there now, and finds out what the user should hear about.
    pub fn settle(&mut self, site: i64, dangers: &[Danger], now: i64) -> Result<Vec<Finding>> {
        let (before, checked) = (self.dangers(site)?, self.checked(site)?);
        let accepted = self.accepted(site)?;
        let ips: HashMap<i64, Ipv4Addr> =
            self.devices(site)?.into_iter().map(|d| (d.id, d.ip)).collect();
        let tx = self.db.transaction()?;
        let mut new = vec![];
        let finding = |kind, d: &Danger, detail: String| Finding {
            kind,
            device: d.device,
            ip: ips.get(&d.device).copied().unwrap_or(Ipv4Addr::UNSPECIFIED),
            detail,
            place: format!("{}:{}", d.issue.code(), d.port),
        };
        for d in dangers.iter().filter(|d| ips.contains_key(&d.device)) {
            let is_new = before.get(d).is_none_or(|span| span.gone.is_some());
            let key = params![d.device, d.issue.code(), d.port, d.mark, now];
            if is_new {
                let sql = "INSERT OR REPLACE INTO danger VALUES (?1, ?2, ?3, ?4, ?5, NULL, 0)";
                tx.prepare_cached(sql)?.execute(key)?;
            }
            // At the first check of a device everything is new, so only the worst is told.
            let is_first =
                checked.get(&d.device).is_none_or(|c| c.first == c.time && now < c.time + DAY);
            let is_accepted = accepted.iter().any(|a| a.covers(d, now));
            if let Some(until) = d.until() {
                let stage = stage(until, now);
                let changed = tx.execute(
                    "UPDATE danger SET told = ?5 WHERE device_id = ?1 AND issue = ?2 AND port = ?3
                     AND mark = ?4 AND told < ?5",
                    params![d.device, d.issue.code(), d.port, d.mark, stage],
                )?;
                // One that ended long ago is on the list, but it is no news.
                let is_news = changed > 0 && !(is_new && is_first) && until > now - DAY;
                if is_news && !is_accepted {
                    new.push(finding(FindingKind::Certificate, d, until.to_string()));
                }
            } else if is_new && !is_accepted {
                match d.issue {
                    Issue::Exploited | Issue::NoPassword => {
                        new.push(finding(FindingKind::Danger, d, d.mark.clone()));
                    }
                    issue if issue.is_risky_port() && !is_first => {
                        new.push(finding(FindingKind::RiskyPort, d, String::new()));
                    }
                    _ => {}
                }
            }
        }
        let is_gone = |(d, span): &(&Danger, &Span)| span.gone.is_none() && !dangers.contains(d);
        for (d, _) in before.iter().filter(is_gone) {
            tx.prepare_cached(
                "UPDATE danger SET gone = ?5, told = 0 WHERE device_id = ?1 AND issue = ?2
                 AND port = ?3 AND mark = ?4",
            )?
            .execute(params![d.device, d.issue.code(), d.port, d.mark, now])?;
        }
        for a in accepted.iter().filter(|a| a.until <= now) {
            let sql = "UPDATE accepted SET told = 1 WHERE id = ?1 AND told = 0";
            let first = tx.execute(sql, [a.id])?;
            let still = dangers.iter().find(|d| d.device == a.device && d.issue == a.issue);
            if let (true, Some(d)) = (first > 0, still) {
                new.push(finding(FindingKind::AcceptedDue, d, String::new()));
            }
        }
        let mut told = vec![];
        for f in new {
            // The same place again, such as a certificate that is nearer to its end, takes the
            // place of what is still open.
            tx.execute(
                "DELETE FROM finding WHERE device_id = ?1 AND kind = ?2 AND place = ?3
                 AND handled IS NULL AND kind = 'certificate'",
                params![f.device, f.kind.code(), f.place],
            )?;
            let added = tx.execute(
                "INSERT INTO finding (device_id, kind, ip, detail, created, place)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING",
                params![f.device, f.kind.code(), u32::from(f.ip), f.detail, now, f.place],
            )?;
            if added > 0 {
                told.push(f);
            }
        }
        tx.commit()?;
        Ok(told)
    }

    pub fn accepted(&self, site: i64) -> Result<Vec<Accepted>> {
        let mut query = self.db.prepare_cached(
            "SELECT a.* FROM accepted a JOIN device d ON d.id = a.device_id
             WHERE d.site_id = ?1 ORDER BY a.until, a.id",
        )?;
        let mut rows = query.query([site])?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let Some(issue) = Issue::from_code(&r.get::<_, String>("issue")?) else { continue };
            out.push(Accepted {
                id: r.get("id")?,
                device: r.get("device_id")?,
                issue,
                signs: r.get::<_, String>("signs")?.lines().map(String::from).collect(),
                reason: r.get("reason")?,
                created: r.get("created")?,
                until: r.get("until")?,
            });
        }
        Ok(out)
    }

    /// Accepts what these devices have of one danger, until a day.
    pub fn accept(&mut self, dangers: &[Danger], reason: &str, until: i64, now: i64) -> Result<()> {
        let mut signs: BTreeMap<(i64, Issue), Vec<String>> = BTreeMap::new();
        for d in dangers {
            signs.entry((d.device, d.issue)).or_default().push(d.sign());
        }
        let tx = self.db.transaction()?;
        for ((device, issue), signs) in signs {
            tx.execute(
                "INSERT OR REPLACE INTO accepted
                 (device_id, issue, signs, reason, created, until, told)
                 SELECT id, ?2, ?3, ?4, ?5, ?6, 0 FROM device WHERE id = ?1",
                params![device, issue.code(), signs.join("\n"), reason, now, until],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes back that a danger was accepted.
    pub fn unaccept(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM accepted WHERE id = ?1", [id])?;
        Ok(())
    }

    /// What the user wrote about the dangers of a site.
    pub fn danger_notes(&self, site: i64) -> Result<HashMap<Issue, String>> {
        let mut query =
            self.db.prepare_cached("SELECT issue, text FROM danger_note WHERE site_id = ?1")?;
        let rows = query.query_map([site], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
        let all: Vec<(String, String)> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(all.into_iter().filter_map(|(i, text)| Some((Issue::from_code(&i)?, text))).collect())
    }

    pub fn save_danger_note(&self, site: i64, issue: Issue, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            let sql = "DELETE FROM danger_note WHERE site_id = ?1 AND issue = ?2";
            self.db.execute(sql, params![site, issue.code()])?;
        } else {
            let sql = "INSERT OR REPLACE INTO danger_note VALUES (?1, ?2, ?3)";
            self.db.execute(sql, params![site, issue.code(), text.trim()])?;
        }
        Ok(())
    }

    /// Checks of this program that were running when it ended.
    pub(super) fn stop_safeties(&self) -> Result<()> {
        self.db.execute(
            "UPDATE safety SET status = ?1, ended = started WHERE status = ?2 AND by_service = ?3",
            params![
                Status::Interrupted.code(),
                Status::Running.code(),
                self.owner == Owner::Service
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::judge::{judge, Subject};
    use crate::site::Site;

    fn store() -> (Store, i64, Vec<i64>) {
        let mut store = Store::open(std::path::Path::new(":memory:")).unwrap();
        let site = store.save_site(&Site { name: "A".into(), ..Site::default() }).unwrap();
        for ip in [5, 6] {
            store
                .db
                .execute(
                    "INSERT INTO device (site_id, ip, first_seen, last_seen) VALUES (?1, ?2, 1, 1)",
                    params![site, ip],
                )
                .unwrap();
        }
        let ids = store.devices(site).unwrap().iter().map(|d| d.id).collect();
        (store, site, ids)
    }

    fn telnet() -> Service {
        Service::new(23, Kind::Telnet)
    }

    fn page(until: i64) -> Service {
        let certificate = Certificate {
            subject: "nas.example".into(),
            issuer: "Ours".into(),
            own: true,
            from: 1,
            until,
            key: "RSA".into(),
            bits: 2_048,
            names: vec!["a".into(), "b".into()],
        };
        Service {
            text: "HTTP 200\nServer: nginx".into(),
            products: vec![Product::new("nginx", ""), Product::new("PHP", "7.4")],
            system: "Ubuntu".into(),
            marks: vec![Mark::Login, Mark::ToSecure],
            tls: Some(Tls {
                versions: vec![Version::Tls12, Version::Tls13],
                certificate: Some(certificate),
            }),
            ..Service::new(443, Kind::Web)
        }
    }

    /// Judges what is saved and settles it.
    fn settle(store: &mut Store, site: i64, now: i64) -> Vec<(FindingKind, String)> {
        let told = store.services(site).unwrap();
        let mut all: BTreeMap<i64, Subject> = BTreeMap::new();
        for t in &told {
            let new = Subject { device: t.device, ..Subject::default() };
            all.entry(t.device).or_insert(new).services.push(&t.service);
        }
        let dangers = judge(&all.into_values().collect::<Vec<_>>(), None, now).dangers;
        let new = store.settle(site, &dangers, now).unwrap();
        new.into_iter().map(|f| (f.kind, f.place)).collect()
    }

    #[test]
    fn services_are_read_back_as_they_were() {
        let (mut store, site, ids) = store();
        let services = [telnet(), page(99)];
        store.save_services(ids[0], &[23, 443], &services, false, 10).unwrap();
        let all = store.services(site).unwrap();
        assert_eq!(all.iter().map(|t| t.service.clone()).collect::<Vec<_>>(), services);
        // The page is not asked, Telnet is closed, and a new port appears.
        let ssh = Service::new(22, Kind::Ssh);
        store.save_services(ids[0], &[22, 23], &[ssh], true, 20).unwrap();
        let all: Vec<_> = store.services(site).unwrap();
        let firsts: Vec<_> = all.iter().map(|t| (t.service.port, t.first)).collect();
        assert_eq!(firsts, [(22, 20), (443, 10)]);
        let checked = store.checked(site).unwrap()[&ids[0]];
        assert_eq!(checked, Checked { first: 10, time: 20, silent: true });
        store.save_services(999, &[22], &[Service::new(22, Kind::Ssh)], false, 20).unwrap();
        assert_eq!(store.services(site).unwrap().len(), 2);
    }

    #[test]
    fn news_is_told_once_and_not_at_the_first_check() {
        let (mut store, site, ids) = store();
        let vnc = Service { marks: vec![Mark::NoPassword], ..Service::new(5900, Kind::Vnc) };
        store.save_services(ids[0], &[23, 5900], &[telnet(), vnc], false, 10).unwrap();
        let open = (FindingKind::Danger, "no_password:5900".into());
        assert_eq!(settle(&mut store, site, 10), [open]);
        assert_eq!(settle(&mut store, site, 11), []);
        let ftp = Service::new(21, Kind::Ftp);
        store.save_services(ids[0], &[21, 23, 5900], &[telnet(), ftp], false, 20).unwrap();
        assert_eq!(settle(&mut store, site, 20), [(FindingKind::RiskyPort, "ftp:21".into())]);
        let spans = store.dangers(site).unwrap();
        let of = |issue| spans.iter().find(|(d, _)| d.issue == issue).map(|(_, s)| *s).unwrap();
        assert_eq!(of(Issue::NoPassword), Span { first: 10, gone: Some(20) });
        assert_eq!(of(Issue::Telnet), Span { first: 10, gone: None });
    }

    #[test]
    fn a_certificate_is_told_thirty_and_seven_days_before() {
        let (mut store, site, ids) = store();
        let end = 100 * DAY;
        store.save_services(ids[0], &[443], &[page(end)], false, 10).unwrap();
        let told = || [(FindingKind::Certificate, "certificate:443".to_string())];
        let mut at = |day: i64| settle(&mut store, site, day * DAY);
        assert_eq!(at(60), []);
        assert_eq!(at(71), told());
        assert_eq!(at(80), []);
        assert_eq!(at(94), told());
        assert_eq!(at(99), []);
        assert_eq!(at(120), []);
        assert_eq!(store.open_findings(site).unwrap().len(), 1);
    }

    #[test]
    fn an_accepted_danger_comes_back_on_its_day() {
        let (mut store, site, ids) = store();
        for id in &ids {
            store.save_services(*id, &[23], &[telnet()], false, 10).unwrap();
        }
        settle(&mut store, site, 10);
        let (issue, mark) = (Issue::Telnet, String::new());
        let danger = |device, port| Danger { issue, device, port, mark: mark.clone() };
        store.accept(&[danger(ids[0], 23)], "Old printer", 50, 20).unwrap();
        let all = store.accepted(site).unwrap();
        assert_eq!((all.len(), all[0].reason.as_str()), (1, "Old printer"));
        let covers = |device, port, now| all[0].covers(&danger(device, port), now);
        assert!(covers(ids[0], 23, 49) && !covers(ids[0], 23, 50));
        assert!(!covers(ids[0], 2323, 49) && !covers(ids[1], 23, 49));
        assert_eq!(settle(&mut store, site, 40), []);
        assert_eq!(settle(&mut store, site, 50), [(FindingKind::AcceptedDue, "telnet:23".into())]);
        assert_eq!(settle(&mut store, site, 60), []);
        store.unaccept(all[0].id).unwrap();
        assert!(store.accepted(site).unwrap().is_empty());
    }

    #[test]
    fn checks_and_notes_are_kept() {
        let (store, site, _) = store();
        let id = store.begin_safety(site, 10).unwrap();
        assert_eq!(store.safeties(site, 5).unwrap()[0].status, Status::Running);
        store.finish_safety(id, Status::Complete, 7, 20).unwrap();
        store.begin_safety(site, 30).unwrap();
        store.stop_safeties().unwrap();
        let all = store.safeties(site, 5).unwrap();
        assert_eq!((all[0].status, all[1].status), (Status::Interrupted, Status::Complete));
        assert_eq!((all[1].devices, all[1].ended, all[1].by_service), (7, Some(20), false));
        store.save_danger_note(site, Issue::Telnet, " Monday ").unwrap();
        assert_eq!(store.danger_notes(site).unwrap()[&Issue::Telnet], "Monday");
        store.save_danger_note(site, Issue::Telnet, " ").unwrap();
        assert!(store.danger_notes(site).unwrap().is_empty());
    }
}
