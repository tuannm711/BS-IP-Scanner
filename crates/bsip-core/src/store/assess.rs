//! Assessments of a site, and the measurements that belong to them.

use super::{ip, maybe_ip, Owner, Result, Store};
use crate::assess::{group_points, Check, Group, Mark, Outcome, Seen, Why};
use crate::dhcp::Offer;
use crate::findings::Kind;
use crate::speed::{Partner, Speed};
use rusqlite::{params, OptionalExtension, Row};
use std::collections::HashMap;
use std::net::Ipv4Addr;

/// Measurements of the speed are kept so long.
const KEEP: i64 = 366 * 86_400;
const LEFT_OUT: &str = "left_out";

#[derive(Debug, Clone, PartialEq)]
pub struct Assessment {
    pub id: i64,
    pub time: i64,
    pub score: Option<u32>,
    pub by_service: bool,
    pub outcomes: Vec<Outcome>,
}

impl Assessment {
    pub fn outcome(&self, check: Check) -> Option<&Outcome> {
        self.outcomes.iter().find(|o| o.check == check)
    }

    pub fn group(&self, group: Group) -> Option<u32> {
        group_points(&self.outcomes, group)
    }
}

/// A check that does not apply at a site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub check: Check,
    pub reason: String,
    pub created: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    pub id: i64,
    pub time: i64,
    /// None for the internet.
    pub partner: Option<Partner>,
    pub speed: Speed,
    /// This computer was in a Wi-Fi.
    pub wireless: bool,
    pub by_service: bool,
}

/// What the user told about the line and the range of the DHCP server.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Line {
    pub plan_down: Option<f32>,
    pub plan_up: Option<f32>,
    pub range: Option<(Ipv4Addr, Ipv4Addr)>,
    /// When DHCP servers were looked for last.
    pub searched: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub offer: Offer,
    pub first: i64,
    pub last: i64,
    pub allowed: bool,
    pub note: String,
}

fn numbers<T: ToString>(all: impl IntoIterator<Item = T>) -> String {
    all.into_iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",")
}

/// None for a check that another version knows.
fn outcome(r: &Row) -> rusqlite::Result<Option<Outcome>> {
    let Some(check) = Check::from_code(&r.get::<_, String>("code")?) else { return Ok(None) };
    let (points, why): (Option<u32>, String) = (r.get("points")?, r.get("why")?);
    let mark = match points {
        Some(n) => Mark::Points(n),
        None if why == LEFT_OUT => Mark::LeftOut,
        None => Mark::Unknown(Why::from_code(&why).unwrap_or(Why::Nothing)),
    };
    let devices: String = r.get("devices")?;
    let ports: String = r.get("ports")?;
    let port = |text: &str| {
        let (gear, port) = text.split_once(':')?;
        Some((gear.parse().ok()?, port.parse().ok()?))
    };
    let seen = Seen {
        have: r.get("have")?,
        of: r.get("whole")?,
        devices: devices.split(',').filter_map(|d| d.parse().ok()).collect(),
        ports: ports.split(',').filter_map(port).collect(),
    };
    Ok(Some(Outcome { check, mark, seen, kept: r.get("kept")? }))
}

fn measured(r: &Row) -> rusqlite::Result<Measured> {
    let name: String = r.get("partner")?;
    let speed = Speed {
        down: r.get("down")?,
        up: r.get("up")?,
        delay: r.get("delay")?,
        busy: r.get("busy")?,
        loss: r.get("loss")?,
    };
    Ok(Measured {
        id: r.get("id")?,
        time: r.get("time")?,
        partner: maybe_ip(r, "partner_ip")?.map(|ip| Partner { ip, name }),
        speed,
        wireless: r.get("wireless")?,
        by_service: r.get("by_service")?,
    })
}

impl Store {
    pub fn save_assessment(
        &mut self,
        site: i64,
        score: Option<u32>,
        outcomes: &[Outcome],
        now: i64,
    ) -> Result<i64> {
        let by_service = self.owner == Owner::Service;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO assessment (site_id, time, score, by_service) VALUES (?1, ?2, ?3, ?4)",
            params![site, now, score, by_service],
        )?;
        let id = tx.last_insert_rowid();
        for o in outcomes {
            let why = match &o.mark {
                Mark::Points(_) => "",
                Mark::Unknown(why) => why.code(),
                Mark::LeftOut => LEFT_OUT,
            };
            let ports = o.seen.ports.iter().map(|(gear, port)| format!("{gear}:{port}"));
            tx.prepare_cached("INSERT INTO outcome VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)")?
                .execute(params![
                    id,
                    o.check.code(),
                    o.points(),
                    why,
                    o.seen.have,
                    o.seen.of,
                    numbers(&o.seen.devices),
                    numbers(ports),
                    o.kept
                ])?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// The last assessments of a site, the newest first.
    pub fn assessments(&self, site: i64, limit: usize) -> Result<Vec<Assessment>> {
        let mut query = self.db.prepare_cached(
            "SELECT * FROM assessment WHERE site_id = ?1 ORDER BY time DESC, id DESC LIMIT ?2",
        )?;
        let rows = query.query_map(params![site, limit as i64], |r| {
            Ok(Assessment {
                id: r.get("id")?,
                time: r.get("time")?,
                score: r.get("score")?,
                by_service: r.get("by_service")?,
                outcomes: vec![],
            })
        })?;
        let mut all: Vec<Assessment> = rows.collect::<rusqlite::Result<_>>()?;
        let mut query =
            self.db.prepare_cached("SELECT * FROM outcome WHERE assessment_id = ?1")?;
        for a in &mut all {
            let rows = query.query_map([a.id], outcome)?;
            let found: Vec<Option<Outcome>> = rows.collect::<rusqlite::Result<_>>()?;
            a.outcomes = found.into_iter().flatten().collect();
            a.outcomes.sort_by_key(|o| o.check);
        }
        Ok(all)
    }

    pub fn left_out(&self, site: i64) -> Result<Vec<LeftOut>> {
        let sql = "SELECT code, reason, created FROM left_out WHERE site_id = ?1";
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map([site], |r| {
            let check = Check::from_code(&r.get::<_, String>(0)?);
            Ok((check, r.get(1)?, r.get(2)?))
        })?;
        let rows: Vec<_> = rows.collect::<rusqlite::Result<_>>()?;
        let one = |(check, reason, created): (Option<Check>, String, i64)| {
            Some(LeftOut { check: check?, reason, created })
        };
        Ok(rows.into_iter().filter_map(one).collect())
    }

    /// Leaves a check out at a site, or brings it back when there is no reason.
    pub fn leave_out(&self, site: i64, check: Check, reason: Option<&str>, now: i64) -> Result<()> {
        match reason {
            Some(reason) => self.db.execute(
                "INSERT OR REPLACE INTO left_out VALUES (?1, ?2, ?3, ?4)",
                params![site, check.code(), reason.trim(), now],
            )?,
            None => self.db.execute(
                "DELETE FROM left_out WHERE site_id = ?1 AND code = ?2",
                params![site, check.code()],
            )?,
        };
        Ok(())
    }

    pub fn save_speed(
        &self,
        site: i64,
        partner: Option<&Partner>,
        speed: &Speed,
        wireless: bool,
        now: i64,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO speed (site_id, time, partner_ip, partner, down, up, delay, busy, loss,
             wireless, by_service) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                site,
                now,
                partner.map(|p| u32::from(p.ip)),
                partner.map_or("", |p| p.name.as_str()),
                speed.down,
                speed.up,
                speed.delay,
                speed.busy,
                speed.loss,
                wireless,
                self.owner == Owner::Service
            ],
        )?;
        self.db.execute("DELETE FROM speed WHERE time < ?1", [now - KEEP])?;
        Ok(())
    }

    /// The newest first.
    pub fn speeds(&self, site: i64) -> Result<Vec<Measured>> {
        let sql = "SELECT * FROM speed WHERE site_id = ?1 ORDER BY time DESC, id DESC LIMIT 500";
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map([site], measured)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn line(&self, site: i64) -> Result<Line> {
        let mut query = self.db.prepare_cached("SELECT * FROM line WHERE site_id = ?1")?;
        let found = query.query_row([site], |r| {
            Ok(Line {
                plan_down: r.get("plan_down")?,
                plan_up: r.get("plan_up")?,
                range: maybe_ip(r, "range_first")?.zip(maybe_ip(r, "range_last")?),
                searched: r.get("searched")?,
            })
        });
        Ok(found.optional()?.unwrap_or_default())
    }

    pub fn save_plan(&self, site: i64, down: Option<f32>, up: Option<f32>) -> Result<()> {
        self.db.execute(
            "INSERT INTO line (site_id, plan_down, plan_up) VALUES (?1, ?2, ?3)
             ON CONFLICT (site_id) DO UPDATE SET plan_down = ?2, plan_up = ?3",
            params![site, down, up],
        )?;
        Ok(())
    }

    pub fn save_range(&self, site: i64, range: Option<(Ipv4Addr, Ipv4Addr)>) -> Result<()> {
        let range = range.map(|(first, last)| (u32::from(first), u32::from(last)));
        self.db.execute(
            "INSERT INTO line (site_id, range_first, range_last) VALUES (?1, ?2, ?3)
             ON CONFLICT (site_id) DO UPDATE SET range_first = ?2, range_last = ?3",
            params![site, range.map(|r| r.0), range.map(|r| r.1)],
        )?;
        Ok(())
    }

    /// Keeps the answers of a search. Servers that did not answer stay in the list with the time
    /// at which they answered last.
    pub fn save_offers(&mut self, site: i64, offers: &[Offer], now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO line (site_id, searched) VALUES (?1, ?2)
             ON CONFLICT (site_id) DO UPDATE SET searched = ?2",
            [site, now],
        )?;
        for o in offers {
            tx.execute(
                "INSERT INTO dhcp_server (site_id, ip, address, gateway, dns, lease, first, last)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
                 ON CONFLICT (site_id, ip) DO UPDATE SET address = ?3, gateway = ?4, dns = ?5,
                 lease = ?6, last = ?7",
                params![
                    site,
                    u32::from(o.server),
                    u32::from(o.address),
                    o.gateway.map(u32::from),
                    numbers(&o.dns),
                    o.lease,
                    now
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every server that ever answered, by address.
    pub fn servers(&self, site: i64) -> Result<Vec<Server>> {
        let sql = "SELECT * FROM dhcp_server WHERE site_id = ?1 ORDER BY ip";
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map([site], |r| {
            let dns: String = r.get("dns")?;
            Ok(Server {
                offer: Offer {
                    server: ip(r, "ip")?,
                    address: ip(r, "address")?,
                    gateway: maybe_ip(r, "gateway")?,
                    dns: dns.split(',').filter_map(|d| d.parse().ok()).collect(),
                    lease: r.get("lease")?,
                },
                first: r.get("first")?,
                last: r.get("last")?,
                allowed: r.get("allowed")?,
                note: r.get("note")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The user says whether this server belongs here. A finding about it is handled with that.
    pub fn allow_server(
        &mut self,
        site: i64,
        server: Ipv4Addr,
        allowed: bool,
        note: &str,
        now: i64,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE dhcp_server SET allowed = ?3, note = ?4 WHERE site_id = ?1 AND ip = ?2",
            params![site, u32::from(server), allowed, note.trim()],
        )?;
        if allowed {
            tx.execute(
                "UPDATE finding SET handled = ?1, note = ?2 WHERE handled IS NULL AND kind = ?3
                 AND place = ?4 AND device_id IN (SELECT id FROM device WHERE site_id = ?5)",
                params![now, note.trim(), Kind::DhcpServer.code(), server.to_string(), site],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remembers something about the whole site. It hangs on the device with this address, or on
    /// the gateway. False when it is known already, or the site has no such device. What is open
    /// of the same kind and place gets the new text.
    pub fn add_news(
        &mut self,
        site: i64,
        kind: Kind,
        about: Option<Ipv4Addr>,
        place: &str,
        detail: &str,
        now: i64,
    ) -> Result<bool> {
        let tx = self.db.transaction()?;
        let changed = tx.execute(
            "UPDATE finding SET detail = ?1 WHERE handled IS NULL AND kind = ?2 AND place = ?3
             AND device_id IN (SELECT id FROM device WHERE site_id = ?4)",
            params![detail, kind.code(), place, site],
        )?;
        if changed > 0 {
            tx.commit()?;
            return Ok(false);
        }
        let added = tx.execute(
            "INSERT INTO finding (device_id, kind, ip, detail, created, place)
             SELECT d.id, ?2, d.ip, ?3, ?4, ?5 FROM device d JOIN site s ON s.id = d.site_id
             WHERE s.id = ?1 AND (d.ip = ?6 OR d.ip = s.gateway_ip)
             ORDER BY d.ip = ?6 DESC, d.last_seen DESC LIMIT 1",
            params![site, kind.code(), detail, now, place, about.map(u32::from)],
        )?;
        tx.commit()?;
        Ok(added > 0)
    }

    /// Something about the whole site is over: what is open of this kind and place is handled.
    pub fn end_news(&self, site: i64, kind: Kind, place: &str, now: i64) -> Result<usize> {
        Ok(self.db.execute(
            "UPDATE finding SET handled = ?1 WHERE handled IS NULL AND kind = ?2 AND place = ?3
             AND device_id IN (SELECT id FROM device WHERE site_id = ?4)",
            params![now, kind.code(), place, site],
        )?)
    }

    /// How many addresses of a range were used by somebody since a time.
    pub fn used_since(&self, site: i64, range: (Ipv4Addr, Ipv4Addr), since: i64) -> Result<usize> {
        let (first, last) = (u32::from(range.0), u32::from(range.1));
        let count: i64 = self.db.query_row(
            "SELECT count(DISTINCT ip) FROM device
             WHERE site_id = ?1 AND ip BETWEEN ?2 AND ?3 AND last_seen >= ?4",
            params![site, first, last, since],
            |r| r.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Devices of which another one took the address since a time.
    pub fn conflicts(&self, site: i64, since: i64) -> Result<Vec<i64>> {
        let mut query = self.db.prepare_cached(
            "SELECT DISTINCT f.device_id FROM finding f JOIN device d ON d.id = f.device_id
             WHERE d.site_id = ?1 AND f.kind = ?2 AND (f.handled IS NULL OR f.created >= ?3)",
        )?;
        let rows = query.query_map(params![site, Kind::FixedIpTaken.code(), since], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How often each target was gone since a time.
    pub fn outage_counts(&self, site: i64, since: i64) -> Result<HashMap<i64, usize>> {
        let mut query = self.db.prepare_cached(
            "SELECT o.watch_id, count(*) FROM outage o JOIN watch w ON w.id = o.watch_id
             WHERE w.site_id = ?1 AND o.kind = 'lost' AND o.started >= ?2 GROUP BY o.watch_id",
        )?;
        let rows = query.query_map([site, since], |r| {
            Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as usize))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::Site;

    const NOW: i64 = 1_800_000_000;

    fn at(d: u8) -> Ipv4Addr {
        [192, 168, 1, d].into()
    }

    /// A site with a gateway and two more devices.
    fn store() -> (Store, i64) {
        let mut store = Store::open(std::path::Path::new(":memory:")).unwrap();
        let gateway_ip = Some(at(1));
        let site = Site { name: "A".into(), gateway_ip, ..Site::default() };
        let site = store.save_site(&site).unwrap();
        for ip in [at(1), at(100), at(110)] {
            let sql = "INSERT INTO device (site_id, ip, first_seen, last_seen)
                       VALUES (?1, ?2, 1, ?3)";
            store.db.execute(sql, params![site, u32::from(ip), NOW]).unwrap();
        }
        (store, site)
    }

    #[test]
    fn an_assessment_comes_back() {
        let (mut store, site) = store();
        let seen =
            Seen { have: 97.1, of: 3.0, devices: vec![4, 2], ports: vec![(4, 7), (2, 1)] };
        let one = |check, mark, seen, kept| Outcome { check, mark, seen, kept };
        let all = vec![
            one(Check::Exploited, Mark::Points(0), seen, None),
            one(Check::Floors, Mark::Unknown(Why::Partner), Seen::default(), None),
            one(Check::Plan, Mark::Points(2), Seen::default(), Some(9)),
            one(Check::Loss, Mark::LeftOut, Seen::default(), None),
        ];
        store.save_assessment(site, Some(41), &all, NOW - 9).unwrap();
        store.save_assessment(site, None, &[], NOW).unwrap();
        let got = store.assessments(site, 9).unwrap();
        assert_eq!((got.len(), got[0].score, got[1].score), (2, None, Some(41)));
        assert_eq!(got[1].outcomes, all);
        assert_eq!(store.assessments(site, 1).unwrap().len(), 1);
        store.delete_site(site).unwrap();
        let left: i64 =
            store.db.query_row("SELECT count(*) FROM outcome", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_check_is_left_out_and_comes_back() {
        let (store, site) = store();
        store.leave_out(site, Check::Separate, Some(" Chỉ có 1 camera "), NOW).unwrap();
        let all = store.left_out(site).unwrap();
        let reason = "Chỉ có 1 camera".to_string();
        assert_eq!(all, [LeftOut { check: Check::Separate, reason, created: NOW }]);
        store.leave_out(site, Check::Separate, None, NOW).unwrap();
        assert_eq!(store.left_out(site).unwrap(), []);
    }

    #[test]
    fn speeds_plan_and_range() {
        let (store, site) = store();
        let speed = Speed { down: 212.5, up: 205.0, delay: Some(22.0), busy: None, loss: None };
        let partner = Partner { ip: at(142), name: "PC-KHO-02".into() };
        store.save_speed(site, None, &speed, false, NOW - KEEP - 1).unwrap();
        store.save_speed(site, None, &speed, true, NOW - 5).unwrap();
        store.save_speed(site, Some(&partner), &speed, false, NOW).unwrap();
        let all = store.speeds(site).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((&all[0].partner, all[1].partner.is_none()), (&Some(partner), true));
        assert_eq!((all[1].speed, all[1].wireless), (speed, true));
        assert_eq!(store.line(site).unwrap(), Line::default());
        store.save_plan(site, Some(300.0), None).unwrap();
        store.save_range(site, Some((at(100), at(140)))).unwrap();
        let line = store.line(site).unwrap();
        assert_eq!((line.plan_down, line.range), (Some(300.0), Some((at(100), at(140)))));
        assert_eq!(store.used_since(site, line.range.unwrap(), NOW - 9).unwrap(), 2);
        assert_eq!(store.used_since(site, line.range.unwrap(), NOW + 9).unwrap(), 0);
    }

    #[test]
    fn servers_and_what_is_said_about_them() {
        let (mut store, site) = store();
        let offer = |server, gateway| Offer {
            server: at(server),
            address: at(138),
            gateway: Some(at(gateway)),
            dns: vec![at(1), [9, 9, 9, 9].into()],
            lease: Some(7_200),
        };
        store.save_offers(site, &[offer(1, 1), offer(110, 9)], NOW - 60).unwrap();
        store.allow_server(site, at(1), true, "", NOW).unwrap();
        store.save_offers(site, &[offer(1, 1)], NOW).unwrap();
        let all = store.servers(site).unwrap();
        assert_eq!((&all[0].offer, all[0].allowed, all[0].last), (&offer(1, 1), true, NOW));
        assert_eq!((all[0].first, all[1].last), (NOW - 60, NOW - 60));
        assert_eq!(store.line(site).unwrap().searched, Some(NOW));

        let mut add = |about, place: &str, detail: &str| {
            store.add_news(site, Kind::DhcpServer, about, place, detail, NOW).unwrap()
        };
        assert!(add(Some(at(110)), "192.168.1.110", "192.168.0.1"));
        // Known already, and one whose device nobody has seen: it hangs on the gateway.
        assert!(!add(Some(at(110)), "192.168.1.110", "192.168.0.2"));
        assert!(add(Some(at(77)), "192.168.1.77", "x"));
        let open = store.open_findings(site).unwrap();
        let mut of: Vec<_> =
            open.iter().map(|f| (f.finding.ip, f.finding.detail.as_str())).collect();
        of.sort_unstable();
        assert_eq!(of, [(at(1), "x"), (at(110), "192.168.0.2")]);
        store.allow_server(site, at(110), true, "phòng họp", NOW).unwrap();
        assert_eq!(store.open_findings(site).unwrap().len(), 1);
        assert_eq!(store.end_news(site, Kind::DhcpServer, "192.168.1.77", NOW).unwrap(), 1);
        assert_eq!(store.open_findings(site).unwrap(), []);
    }
}
