//! Scans and what they saw.

use super::devices::{state, vlans};
use super::{ip, mac, Owner, Result, Store};
use crate::diff::Side;
use crate::findings::{check, Before, Seen};
use crate::identity::{Index, Match};
use crate::probe::{Names, PingReply};
use crate::scan::Host;
use crate::target::{parse_ports, parse_targets, to_text};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Complete,
    /// Ended by the user. Missing hosts and ports mean nothing.
    Stopped,
    /// The app ended during the scan. Treated like a stopped one.
    Interrupted,
}

impl Status {
    pub(super) fn code(self) -> &'static str {
        match self {
            Status::Running => "running",
            Status::Complete => "complete",
            Status::Stopped => "stopped",
            Status::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub id: i64,
    pub started: i64,
    pub ended: Option<i64>,
    pub status: Status,
    pub targets: Vec<Ipv4Addr>,
    pub ports: Vec<u16>,
}

/// A scan as a line in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanLine {
    pub id: i64,
    pub started: i64,
    pub status: Status,
    pub online: usize,
}

/// The hosts of one scan, each with its device once the scan has ended.
pub type Hosts = Vec<(Host, Option<i64>)>;

/// A host and when a scan saw it last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    pub host: Host,
    pub device: Option<i64>,
    pub time: i64,
}

/// The result of a finished scan in numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    pub online: usize,
    pub new_devices: usize,
    pub new_findings: usize,
}

fn status(code: &str) -> Status {
    let all = [Status::Running, Status::Complete, Status::Stopped];
    all.into_iter().find(|s| s.code() == code).unwrap_or(Status::Interrupted)
}

fn read_scan(r: &Row) -> rusqlite::Result<Scan> {
    Ok(Scan {
        id: r.get("id")?,
        started: r.get("started")?,
        ended: r.get("ended")?,
        status: status(&r.get::<_, String>("status")?),
        targets: parse_targets(&r.get::<_, String>("targets")?, "").unwrap_or_default(),
        ports: parse_ports(&r.get::<_, String>("ports")?).unwrap_or_default(),
    })
}

fn text<T: ToString>(value: Option<T>) -> Option<String> {
    value.map(|v| v.to_string())
}

impl Store {
    pub fn begin_scan(
        &self,
        site: i64,
        targets: &[Ipv4Addr],
        ports: &[u16],
        now: i64,
    ) -> Result<i64> {
        let ports: Vec<String> = ports.iter().map(u16::to_string).collect();
        self.db.execute(
            "INSERT INTO scan (site_id, started, status, targets, ports, by_service)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                site,
                now,
                Status::Running.code(),
                to_text(targets),
                ports.join(","),
                self.owner == Owner::Service
            ],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    /// Saves hosts of a running scan. A host saved before is replaced, so this can be called with
    /// everything known so far.
    pub fn save_hosts(&mut self, scan: i64, hosts: &[Host]) -> Result<()> {
        let tx = self.db.transaction()?;
        for h in hosts {
            let key = u32::from(h.ip);
            tx.execute("DELETE FROM scan_host WHERE scan_id = ?1 AND ip = ?2", params![scan, key])?;
            tx.prepare_cached(
                "INSERT INTO scan_host (scan_id, ip, mac, arp, ping_ms, ttl, tcp, dns, netbios,
                 mdns, netbios_mac) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![
                scan,
                key,
                text(h.mac),
                h.arp,
                h.ping.map(|p| p.rtt_ms),
                h.ping.map(|p| p.ttl),
                h.tcp,
                h.names.dns,
                h.names.netbios,
                h.names.mdns,
                text(h.names.netbios_mac),
            ])?;
            for port in &h.open_ports {
                tx.prepare_cached("INSERT INTO scan_port VALUES (?1, ?2, ?3)")?
                    .execute(params![scan, key, port])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Ends a scan: finds the device of every host, remembers new ones and adds findings.
    pub fn finish_scan(&mut self, scan: i64, status: Status, now: i64) -> Result<Summary> {
        let site_id: i64 =
            self.db.query_row("SELECT site_id FROM scan WHERE id = ?1", [scan], |r| r.get(0))?;
        let sites = self.sites()?;
        let site = sites.iter().find(|s| s.id == site_id).expect("a scan belongs to a site");
        let mut hosts = self.scan_hosts(scan)?;
        // Hosts with a MAC address first: they are certain.
        hosts.sort_by_key(|(h, _)| h.mac.or(h.names.netbios_mac).is_none());
        let known = self.devices(site_id)?;

        let tx = self.db.transaction()?;
        let before = before(&tx, site_id)?;
        let mut index = Index::default();
        let mut oldest_first: Vec<_> = known.iter().collect();
        oldest_first.sort_by_key(|d| (d.last_seen, d.id));
        for d in oldest_first {
            index.add(d.id, d.ip, d.mac);
        }

        // The addresses and the name of each device in this scan.
        let mut devices: BTreeMap<i64, (Vec<Ipv4Addr>, Option<String>)> = BTreeMap::new();
        let mut seen = Vec::new();
        let mut summary = Summary { online: hosts.len(), ..Summary::default() };
        for (h, _) in &hosts {
            let mac = h.mac.or(h.names.netbios_mac);
            let found = match index.find(h.ip, mac) {
                // That device was already seen under its MAC address, so this is another one that
                // got its old IP.
                Match::Known(id) if mac.is_none() && devices.contains_key(&id) => Match::New,
                found => found,
            };
            let id = match found {
                Match::Known(id) => id,
                Match::Adopt(id) => {
                    let sql = "UPDATE device SET mac = ?1 WHERE id = ?2";
                    tx.execute(sql, params![text(mac), id])?;
                    id
                }
                Match::New => {
                    tx.execute(
                        "INSERT INTO device (site_id, mac, ip, first_seen, last_seen)
                         VALUES (?1, ?2, ?3, ?4, ?4)",
                        params![site_id, text(mac), u32::from(h.ip), now],
                    )?;
                    summary.new_devices += 1;
                    tx.last_insert_rowid()
                }
            };
            if found != Match::Known(id) {
                index.add(id, h.ip, mac);
            }
            let (ips, name) = devices.entry(id).or_default();
            ips.push(h.ip);
            if name.is_none() {
                *name = h.names.best().map(str::to_string);
            }
            tx.execute(
                "UPDATE scan_host SET device_id = ?1 WHERE scan_id = ?2 AND ip = ?3",
                params![id, scan, u32::from(h.ip)],
            )?;
            tx.execute(
                "INSERT INTO device_address VALUES (?1, ?2, ?3, ?3)
                 ON CONFLICT (device_id, ip) DO UPDATE SET last_seen = excluded.last_seen",
                params![id, u32::from(h.ip), now],
            )?;
            let (state, allowed_vlans) = tx.query_row(
                "SELECT state, allowed_vlans FROM device WHERE id = ?1",
                [id],
                |r| Ok((state(r.get(0)?), vlans(&r.get::<_, String>(1)?))),
            )?;
            let is_new = found == Match::New;
            seen.push(Seen { device: id, ip: h.ip, mac, is_new, state, allowed_vlans });
        }
        for (id, (ips, name)) in &devices {
            // A device with several addresses keeps the one it is known by.
            let old = known.iter().find(|d| d.id == *id).map(|d| d.ip);
            let ip = old.filter(|ip| ips.contains(ip)).unwrap_or(ips[0]);
            tx.execute(
                "UPDATE device SET ip = ?1, last_seen = ?2,
                 network_name = coalesce(?3, network_name) WHERE id = ?4",
                params![u32::from(ip), now, name, id],
            )?;
        }
        for f in check(site, &seen, &before) {
            summary.new_findings += tx.execute(
                "INSERT INTO finding (device_id, kind, ip, detail, created)
                 VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING",
                params![f.device, f.kind.code(), u32::from(f.ip), f.detail, now],
            )?;
        }
        tx.execute(
            "UPDATE scan SET ended = ?1, status = ?2 WHERE id = ?3",
            params![now, status.code(), scan],
        )?;
        tx.commit()?;
        Ok(summary)
    }

    pub(super) fn finish_interrupted(&mut self) -> Result<()> {
        let running: Vec<(i64, i64)> = self
            .db
            .prepare(
                "SELECT id, started FROM scan WHERE status = 'running' AND by_service = ?1
                 ORDER BY id",
            )?
            .query_map([self.owner == Owner::Service], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (scan, started) in running {
            self.finish_scan(scan, Status::Interrupted, started)?;
        }
        Ok(())
    }

    /// Scans of the site, the newest first.
    pub fn scans(&self, site: i64) -> Result<Vec<Scan>> {
        let sql = "SELECT * FROM scan WHERE site_id = ?1 ORDER BY started DESC, id DESC";
        let mut query = self.db.prepare_cached(sql)?;
        let scans = query.query_map([site], read_scan)?;
        Ok(scans.collect::<rusqlite::Result<_>>()?)
    }

    /// The same scans without their addresses and ports, which take long to read.
    pub fn scan_list(&self, site: i64) -> Result<Vec<ScanLine>> {
        let mut query = self.db.prepare_cached(
            "SELECT id, started, status,
             (SELECT count(*) FROM scan_host h WHERE h.scan_id = scan.id) AS online
             FROM scan WHERE site_id = ?1 AND status <> 'running'
             ORDER BY started DESC, id DESC",
        )?;
        let lines = query.query_map([site], |r| {
            Ok(ScanLine {
                id: r.get("id")?,
                started: r.get("started")?,
                status: status(&r.get::<_, String>("status")?),
                online: r.get("online")?,
            })
        })?;
        Ok(lines.collect::<rusqlite::Result<_>>()?)
    }

    /// One scan with everything it found. Nothing when it was deleted.
    pub fn side(&self, scan: i64) -> Result<Option<Side>> {
        let mut query = self.db.prepare_cached("SELECT * FROM scan WHERE id = ?1")?;
        let Some(scan) = query.query_row([scan], read_scan).optional()? else { return Ok(None) };
        let hosts = self.scan_hosts(scan.id)?;
        Ok(Some(Side { scan, hosts }))
    }

    /// Hosts of a scan by IP.
    pub fn scan_hosts(&self, scan: i64) -> Result<Hosts> {
        let mut ports: HashMap<u32, Vec<u16>> = HashMap::new();
        let mut query = self
            .db
            .prepare_cached("SELECT ip, port FROM scan_port WHERE scan_id = ?1 ORDER BY port")?;
        for row in query.query_map([scan], |r| Ok((r.get(0)?, r.get(1)?)))? {
            let (ip, port) = row?;
            ports.entry(ip).or_default().push(port);
        }
        let mut query =
            self.db.prepare_cached("SELECT * FROM scan_host WHERE scan_id = ?1 ORDER BY ip")?;
        let hosts = query.query_map([scan], |r| {
            let ip = ip(r, "ip")?;
            let (rtt, ttl): (Option<u32>, Option<u8>) = (r.get("ping_ms")?, r.get("ttl")?);
            let host = Host {
                ip,
                mac: mac(r, "mac")?,
                arp: r.get("arp")?,
                ping: rtt.zip(ttl).map(|(rtt_ms, ttl)| PingReply { rtt_ms, ttl }),
                tcp: r.get("tcp")?,
                open_ports: ports.remove(&u32::from(ip)).unwrap_or_default(),
                names: Names {
                    dns: r.get("dns")?,
                    netbios: r.get("netbios")?,
                    mdns: r.get("mdns")?,
                    netbios_mac: mac(r, "netbios_mac")?,
                },
            };
            Ok((host, r.get("device_id")?))
        })?;
        Ok(hosts.collect::<rusqlite::Result<_>>()?)
    }

    /// The latest known picture of the site: the last complete scan, with what stopped scans saw
    /// after it. A stopped scan says nothing about the addresses it did not reach.
    pub fn picture(&self, site: i64) -> Result<Vec<Sighting>> {
        let mut out: BTreeMap<Ipv4Addr, Sighting> = BTreeMap::new();
        let mut placed = HashSet::new();
        // Only the first few are needed, and there can be thousands.
        let mut scans = self.db.prepare_cached(
            "SELECT id, ifnull(ended, started), status, by_service AND ports = '' FROM scan
             WHERE site_id = ?1 AND status <> 'running' ORDER BY started DESC, id DESC",
        )?;
        let mut scans = scans.query([site])?;
        let mut without_ports = false;
        while let Some(scan) = scans.next()? {
            let (id, time, bare): (i64, i64, bool) = (scan.get(0)?, scan.get(1)?, scan.get(3)?);
            let hosts = self.scan_hosts(id)?;
            without_ports |= bare;
            // A device that moved is shown only where it was seen last. In one scan it may well
            // have two addresses.
            let new: Vec<_> = hosts
                .into_iter()
                .filter(|(h, _)| !out.contains_key(&h.ip))
                .filter(|(_, d)| !d.is_some_and(|d| placed.contains(&d)))
                .collect();
            placed.extend(new.iter().filter_map(|(_, d)| *d));
            let new = new.into_iter().map(|(host, device)| Sighting { host, device, time });
            out.extend(new.map(|s| (s.host.ip, s)));
            if scan.get::<_, String>(2)? == Status::Complete.code() {
                break;
            }
        }
        let mut out: Vec<Sighting> = out.into_values().collect();
        if without_ports {
            self.add_known_ports(site, &mut out)?;
        }
        Ok(out)
    }

    /// The service often only looks who is there. Then the ports of the last scan that tried some
    /// are still the best that is known.
    fn add_known_ports(&self, site: i64, picture: &mut [Sighting]) -> Result<()> {
        let mut query = self.db.prepare_cached(
            "SELECT id FROM scan WHERE site_id = ?1 AND status = 'complete' AND ports <> ''
             ORDER BY started DESC, id DESC LIMIT 1",
        )?;
        let Some(scan) = query.query_row([site], |r| r.get(0)).optional()? else { return Ok(()) };
        let ports: HashMap<i64, Vec<u16>> = self
            .scan_hosts(scan)?
            .into_iter()
            .filter_map(|(host, device)| Some((device?, host.open_ports)))
            .collect();
        for s in picture.iter_mut().filter(|s| s.host.open_ports.is_empty()) {
            if let Some(known) = s.device.and_then(|d| ports.get(&d)) {
                s.host.open_ports = known.clone();
            }
        }
        Ok(())
    }

    /// Deletes scans that started before `time`. Devices and findings stay.
    pub fn delete_scans_before(&self, time: i64) -> Result<usize> {
        let sql = "DELETE FROM scan WHERE started < ?1 AND status <> 'running'";
        Ok(self.db.execute(sql, [time])?)
    }
}

/// Who used which address before the scan that is being finished.
fn before(tx: &Transaction, site: i64) -> Result<Before> {
    let mut out = Before::default();
    let mut query = tx.prepare(
        "SELECT a.ip, d.mac FROM device_address a JOIN device d ON d.id = a.device_id
         WHERE d.site_id = ?1 AND d.mac IS NOT NULL ORDER BY a.last_seen",
    )?;
    let mut rows = query.query([site])?;
    while let Some(r) = rows.next()? {
        if let Some(mac) = mac(r, "mac")? {
            out.macs.insert(ip(r, "ip")?, mac);
        }
    }
    let sql = "SELECT fixed_ip, id FROM device WHERE site_id = ?1 AND fixed_ip IS NOT NULL";
    let mut query = tx.prepare(sql)?;
    let mut rows = query.query([site])?;
    while let Some(r) = rows.next()? {
        out.fixed.insert(ip(r, "fixed_ip")?, r.get("id")?);
    }
    Ok(out)
}
