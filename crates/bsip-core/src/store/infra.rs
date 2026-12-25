//! Switches: how to ask them, what they told, and what the user wrote down about them.

use super::{mac, maybe_ip, Result, Store};
use crate::findings::Finding;
use crate::infra::map::{Node, Record, Seat};
use crate::infra::review::At;
use crate::infra::{About, Learned, Neighbour, Port, Reading};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use std::collections::BTreeMap;

const DAY: i64 = 86_400;

/// One way to ask devices. The secrets are as Windows encrypted them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Access {
    /// 0 until it is saved.
    pub id: i64,
    pub name: String,
    /// 2 or 3.
    pub version: u8,
    pub user: String,
    /// `sha1`, `sha256`, `sha512`, `md5`, or empty for no signature.
    pub hash: String,
    /// The community, or the password for signatures.
    pub secret: String,
    pub privacy_secret: String,
}

/// A device that is asked with an access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub device: i64,
    pub access: i64,
    /// 0 when it was never asked.
    pub tried: i64,
    /// The code of what went wrong; empty when nothing did.
    pub trouble: String,
}

/// The last good reading of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub device: i64,
    pub time: i64,
    pub reading: Reading,
}

/// A switch without an address that the user wrote down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Box {
    pub id: i64,
    pub name: String,
}

fn list(numbers: &[u16]) -> String {
    numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(",")
}

fn port(r: &Row) -> rusqlite::Result<Port> {
    Ok(Port {
        index: r.get("port")?,
        name: r.get("name")?,
        text: r.get("text")?,
        up: r.get("up")?,
        enabled: r.get("enabled")?,
        speed: r.get("speed")?,
        fastest: r.get("fastest")?,
        errors: r.get("errors")?,
        native: r.get("native")?,
        tagged: super::devices::vlans(&r.get::<_, String>("tagged")?),
        group: r.get("grouped")?,
        feeds: r.get("feeds")?,
        power: r.get("power")?,
    })
}

impl Store {
    pub fn accesses(&self, site: i64) -> Result<Vec<Access>> {
        let sql = "SELECT * FROM snmp_access WHERE site_id = ?1 ORDER BY name, id";
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map([site], |r| {
            Ok(Access {
                id: r.get("id")?,
                name: r.get("name")?,
                version: r.get("version")?,
                user: r.get("user")?,
                hash: r.get("hash")?,
                secret: r.get("secret")?,
                privacy_secret: r.get("privacy_secret")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn uses(&self, site: i64) -> Result<Vec<Use>> {
        let mut query = self.db.prepare_cached(
            "SELECT u.* FROM snmp_use u JOIN device d ON d.id = u.device_id
             WHERE d.site_id = ?1 ORDER BY d.ip, d.id",
        )?;
        let rows = query.query_map([site], |r| {
            Ok(Use {
                device: r.get("device_id")?,
                access: r.get("access_id")?,
                tried: r.get("tried")?,
                trouble: r.get("trouble")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves an access, new or not, and the devices that are asked with it. Returns its id.
    pub fn save_access(&mut self, site: i64, a: &Access, devices: &[i64]) -> Result<i64> {
        let tx = self.db.transaction()?;
        let id = Some(a.id).filter(|id| *id != 0);
        tx.execute(
            "INSERT OR IGNORE INTO snmp_access VALUES (?1, ?2, '', 2, '', '', '', '')",
            params![id, site],
        )?;
        let id = id.unwrap_or_else(|| tx.last_insert_rowid());
        tx.execute(
            "UPDATE snmp_access SET name = ?1, version = ?2, user = ?3, hash = ?4, secret = ?5,
             privacy_secret = ?6 WHERE id = ?7 AND site_id = ?8",
            params![a.name, a.version, a.user, a.hash, a.secret, a.privacy_secret, id, site],
        )?;
        let old: Vec<i64> = tx
            .prepare("SELECT device_id FROM snmp_use WHERE access_id = ?1")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for device in old.iter().filter(|d| !devices.contains(d)) {
            tx.execute("DELETE FROM snmp_use WHERE device_id = ?1", [device])?;
        }
        for device in devices {
            // Whether it works is not known until it is asked again.
            tx.execute(
                "INSERT OR REPLACE INTO snmp_use (device_id, access_id)
                 SELECT id, ?2 FROM device WHERE id = ?1 AND site_id = ?3",
                params![device, id, site],
            )?;
        }
        forget_unused(&tx)?;
        tx.commit()?;
        Ok(id)
    }

    /// Deletes the access and what the devices told that were asked with it.
    pub fn delete_access(&mut self, id: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM snmp_access WHERE id = ?1", [id])?;
        forget_unused(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Everything the devices of a site told last.
    pub fn gears(&self, site: i64) -> Result<Vec<Saved>> {
        let mut query = self.db.prepare_cached(
            "SELECT g.* FROM gear g JOIN device d ON d.id = g.device_id
             WHERE d.site_id = ?1 ORDER BY d.ip, d.id",
        )?;
        let mut all = query
            .query_map([site], |r| {
                let power: (Option<u32>, Option<u32>) =
                    (r.get("power_used")?, r.get("power_most")?);
                let about = About {
                    name: r.get("name")?,
                    description: r.get("description")?,
                    contact: r.get("contact")?,
                    place: r.get("place")?,
                    uptime: r.get("uptime")?,
                    maker: r.get("maker")?,
                    model: r.get("model")?,
                    serial: r.get("serial")?,
                    firmware: r.get("firmware")?,
                    power: power.0.zip(power.1),
                };
                let reading = Reading { about, ..Reading::default() };
                Ok(Saved { device: r.get("device_id")?, time: r.get("time")?, reading })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for saved in &mut all {
            self.fill(saved.device, &mut saved.reading)?;
        }
        Ok(all)
    }

    fn fill(&self, device: i64, out: &mut Reading) -> Result<()> {
        let sql = |table: &str, order: &str| {
            format!("SELECT * FROM {table} WHERE device_id = ?1 ORDER BY {order}")
        };
        let mut query = self.db.prepare_cached(&sql("gear_port", "port"))?;
        out.ports = query.query_map([device], port)?.collect::<rusqlite::Result<_>>()?;
        let mut query = self.db.prepare_cached(&sql("gear_vlan", "number"))?;
        let rows = query.query_map([device], |r| Ok((r.get("number")?, r.get("name")?)))?;
        out.vlans = rows.collect::<rusqlite::Result<_>>()?;
        let mut query = self.db.prepare_cached(&sql("gear_learned", "rowid"))?;
        let mut rows = query.query([device])?;
        while let Some(r) = rows.next()? {
            if let Some(mac) = mac(r, "mac")? {
                out.learned.push(Learned { mac, port: r.get("port")?, vlan: r.get("vlan")? });
            }
        }
        let mut query = self.db.prepare_cached(&sql("gear_near", "rowid"))?;
        let rows = query.query_map([device], |r| {
            Ok(Neighbour {
                port: r.get("port")?,
                name: r.get("name")?,
                mac: mac(r, "mac")?,
                ip: maybe_ip(r, "ip")?,
                far_port: r.get("far_port")?,
                model: r.get("model")?,
            })
        })?;
        out.near = rows.collect::<rusqlite::Result<_>>()?;
        let mut query = self.db.prepare_cached(&sql("gear_address", "rowid"))?;
        let mut rows = query.query([device])?;
        while let Some(r) = rows.next()? {
            match (r.get("own")?, maybe_ip(r, "ip")?, mac(r, "mac")?) {
                (true, Some(ip), _) => out.addresses.push((ip, r.get("prefix")?)),
                (true, None, Some(mac)) => out.own.push(mac),
                (false, Some(ip), Some(mac)) => out.arp.push((ip, mac)),
                _ => {}
            }
        }
        Ok(())
    }

    /// Keeps a good reading instead of the one before. False when nobody wants it any more.
    pub fn save_reading(&mut self, device: i64, r: &Reading, now: i64) -> Result<bool> {
        let tx = self.db.transaction()?;
        let sql = "UPDATE snmp_use SET tried = ?2, trouble = '' WHERE device_id = ?1";
        if tx.execute(sql, params![device, now])? == 0 {
            return Ok(false);
        }
        // The counters are of more than this reading, so the row itself stays.
        let a = &r.about;
        tx.execute(
            "INSERT INTO gear VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT (device_id) DO UPDATE SET time = excluded.time, name = excluded.name,
             description = excluded.description, contact = excluded.contact,
             place = excluded.place, uptime = excluded.uptime, maker = excluded.maker,
             model = excluded.model, serial = excluded.serial, firmware = excluded.firmware,
             power_used = excluded.power_used, power_most = excluded.power_most",
            params![
                device,
                now,
                a.name,
                a.description,
                a.contact,
                a.place,
                a.uptime,
                a.maker,
                a.model,
                a.serial,
                a.firmware,
                a.power.map(|p| p.0),
                a.power.map(|p| p.1)
            ],
        )?;
        for table in ["gear_port", "gear_vlan", "gear_learned", "gear_near", "gear_address"] {
            tx.execute(&format!("DELETE FROM {table} WHERE device_id = ?1"), [device])?;
        }
        save_parts(&tx, device, r, now)?;
        tx.commit()?;
        Ok(true)
    }

    /// Remembers that a device could not be read. What it told before stays.
    pub fn reading_failed(&self, device: i64, trouble: &str, now: i64) -> Result<()> {
        let sql = "UPDATE snmp_use SET tried = ?2, trouble = ?3 WHERE device_id = ?1";
        self.db.execute(sql, params![device, now, trouble])?;
        Ok(())
    }

    /// Damaged packets of every port in the last 24 hours. Ports without any are left out.
    pub fn port_errors(&self, site: i64, now: i64) -> Result<BTreeMap<At, i64>> {
        let mut query = self.db.prepare_cached(
            "SELECT e.device_id, e.port, e.errors FROM gear_error e
             JOIN device d ON d.id = e.device_id WHERE d.site_id = ?1 AND e.time >= ?2
             ORDER BY e.device_id, e.port, e.time",
        )?;
        let mut rows = query.query(params![site, now - DAY])?;
        let mut out = BTreeMap::new();
        let mut last: Option<(At, i64)> = None;
        while let Some(r) = rows.next()? {
            let (at, count): (At, i64) = ((r.get(0)?, r.get(1)?), r.get(2)?);
            if let Some((_, before)) = last.filter(|(a, _)| *a == at) {
                // A counter that is smaller than before began again at zero.
                let more = if count >= before { count - before } else { count };
                if more > 0 {
                    *out.entry(at).or_default() += more;
                }
            }
            last = Some((at, count));
        }
        Ok(out)
    }

    pub fn seats(&self, site: i64) -> Result<Vec<Seat>> {
        let mut query = self.db.prepare_cached(
            "SELECT s.* FROM seat s JOIN device d ON d.id = s.device_id
             WHERE d.site_id = ?1 ORDER BY s.device_id",
        )?;
        let rows = query.query_map([site], |r| {
            Ok(Seat {
                device: r.get("device_id")?,
                gear: r.get("gear_id")?,
                port: r.get("port")?,
                vlan: r.get("vlan")?,
                wireless: r.get("wireless")?,
                since: r.get("since")?,
                last: r.get("last")?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves where devices are and what changed. A finding that the user settled in the last day
    /// does not come back; the number of damaged packets makes no other finding. Returns those
    /// that are new.
    pub fn save_changes(
        &mut self,
        seats: &[Seat],
        findings: &[Finding],
        now: i64,
    ) -> Result<Vec<Finding>> {
        let tx = self.db.transaction()?;
        for s in seats {
            // The device can have been deleted in the meantime.
            tx.execute(
                "INSERT OR REPLACE INTO seat SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
                 WHERE EXISTS (SELECT 1 FROM device WHERE id = ?1)
                 AND EXISTS (SELECT 1 FROM device WHERE id = ?2)",
                params![s.device, s.gear, s.port, s.vlan, s.wireless, s.since, s.last],
            )?;
        }
        let mut new = Vec::new();
        for f in findings {
            let added = tx.execute(
                "INSERT INTO finding (device_id, kind, ip, detail, created, place)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE EXISTS (SELECT 1 FROM device WHERE id = ?1)
                 AND NOT EXISTS (SELECT 1 FROM finding WHERE device_id = ?1 AND kind = ?2
                 AND place = ?6 AND (detail = ?4 OR kind = 'port_errors')
                 AND handled > ?5 - 86400)
                 ON CONFLICT DO NOTHING",
                params![f.device, f.kind.code(), u32::from(f.ip), f.detail, now, f.place],
            )?;
            if added > 0 {
                new.push(f.clone());
            }
        }
        tx.commit()?;
        Ok(new)
    }

    pub fn boxes(&self, site: i64) -> Result<Vec<Box>> {
        let sql = "SELECT id, name FROM box WHERE site_id = ?1 ORDER BY name, id";
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map([site], |r| Ok(Box { id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_box(&self, site: i64, name: &str) -> Result<i64> {
        self.db.execute("INSERT INTO box (site_id, name) VALUES (?1, ?2)", params![site, name])?;
        Ok(self.db.last_insert_rowid())
    }

    /// Deletes a switch the user wrote down, with everything that was connected to it.
    pub fn delete_box(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM box WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn records(&self, site: i64) -> Result<Vec<Record>> {
        let sql = "SELECT * FROM link WHERE site_id = ?1 ORDER BY id";
        let mut query = self.db.prepare_cached(sql)?;
        let mut rows = query.query([site])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let node = |device: &str, a_box: &str| -> rusqlite::Result<Option<Node>> {
                let device: Option<i64> = r.get(device)?;
                let a_box: Option<i64> = r.get(a_box)?;
                Ok(device.map(Node::Device).or(a_box.map(Node::Box)))
            };
            let child = node("child_device", "child_box")?;
            let parent = node("parent_device", "parent_box")?;
            if let (Some(child), Some(parent)) = (child, parent) {
                out.push(Record { id: r.get("id")?, child, parent, port: r.get("port")? });
            }
        }
        Ok(out)
    }

    /// Writes down what something is connected to; it is connected to one thing only.
    pub fn save_record(&mut self, site: i64, r: &Record) -> Result<()> {
        let split = |n: Node| match n {
            Node::Device(id) => (Some(id), None),
            Node::Box(id) => (None, Some(id)),
            Node::Hidden { .. } => (None, None),
        };
        let (child, parent) = (split(r.child), split(r.parent));
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM link WHERE site_id = ?1 AND child_device IS ?2 AND child_box IS ?3",
            params![site, child.0, child.1],
        )?;
        tx.execute(
            "INSERT INTO link (site_id, child_device, child_box, parent_device, parent_box, port)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![site, child.0, child.1, parent.0, parent.1, r.port],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_record(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM link WHERE id = ?1", [id])?;
        Ok(())
    }

    /// When the service read the switches of a site last, or tried to.
    pub fn last_reading(&self, site: i64) -> Result<Option<i64>> {
        let sql = "SELECT max(u.tried) FROM snmp_use u JOIN device d ON d.id = u.device_id
                   WHERE d.site_id = ?1";
        let last: Option<Option<i64>> =
            self.db.prepare_cached(sql)?.query_row([site], |r| r.get(0)).optional()?;
        Ok(last.flatten())
    }
}

fn save_parts(tx: &Transaction, device: i64, r: &Reading, now: i64) -> Result<()> {
    let mut port = tx.prepare(
        "INSERT INTO gear_port VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
         ?14)",
    )?;
    let mut count = tx.prepare("INSERT OR REPLACE INTO gear_error VALUES (?1, ?2, ?3, ?4)")?;
    for p in &r.ports {
        port.execute(params![
            device,
            p.index,
            p.name,
            p.text,
            p.up,
            p.enabled,
            p.speed,
            p.fastest,
            p.errors,
            p.native,
            list(&p.tagged),
            p.group,
            p.feeds,
            p.power
        ])?;
        count.execute(params![device, p.index, now, p.errors])?;
    }
    tx.execute("DELETE FROM gear_error WHERE time < ?1", [now - DAY - 3_600])?;
    let mut vlan = tx.prepare("INSERT INTO gear_vlan VALUES (?1, ?2, ?3)")?;
    for (number, name) in &r.vlans {
        vlan.execute(params![device, number, name])?;
    }
    let mut learned = tx.prepare("INSERT INTO gear_learned VALUES (?1, ?2, ?3, ?4)")?;
    for l in &r.learned {
        learned.execute(params![device, l.mac.to_string(), l.port, l.vlan])?;
    }
    let mut near = tx.prepare("INSERT INTO gear_near VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
    for n in &r.near {
        let (mac, ip) = (n.mac.map(|m| m.to_string()), n.ip.map(u32::from));
        near.execute(params![device, n.port, n.name, mac, ip, n.far_port, n.model])?;
    }
    let mut address = tx.prepare("INSERT INTO gear_address VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for (ip, prefix) in &r.addresses {
        address.execute(params![device, true, u32::from(*ip), prefix, None::<String>])?;
    }
    for mac in &r.own {
        address.execute(params![device, true, None::<u32>, None::<u8>, mac.to_string()])?;
    }
    for (ip, mac) in &r.arp {
        address.execute(params![device, false, u32::from(*ip), None::<u8>, mac.to_string()])?;
    }
    Ok(())
}

/// What a device told is of no use when nobody asks it any more: it would only grow old.
fn forget_unused(tx: &Transaction) -> Result<()> {
    tx.execute("DELETE FROM gear WHERE device_id NOT IN (SELECT device_id FROM snmp_use)", [])?;
    tx.execute("DELETE FROM seat WHERE gear_id NOT IN (SELECT device_id FROM snmp_use)", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::findings::Kind;
    use crate::mac::Mac;
    use crate::site::Site;
    use std::path::Path;

    /// A site with three devices.
    fn store() -> (Store, i64) {
        let mut store = Store::open(Path::new(":memory:")).unwrap();
        let site = store.save_site(&Site { name: "A".into(), ..Site::default() }).unwrap();
        for ip in 1..=3 {
            let sql = "INSERT INTO device (site_id, ip, first_seen, last_seen)
                       VALUES (?1, ?2, 0, 0)";
            store.db.execute(sql, [site, ip]).unwrap();
        }
        (store, site)
    }

    fn reading(errors: i64) -> Reading {
        let port = Port {
            index: 7,
            name: "gi7".into(),
            text: "Kho".into(),
            up: true,
            enabled: true,
            speed: 1_000,
            fastest: Some(1_000),
            errors,
            native: Some(1),
            tagged: vec![20, 30],
            group: Some(6),
            feeds: Some(false),
            power: Some(4_100),
        };
        let about = About { model: "CBS350".into(), power: Some((36, 195)), ..About::default() };
        let mac = Mac([2, 0, 0, 0, 0, 1]);
        Reading {
            about,
            ports: vec![port],
            vlans: [(20, "Kho".into())].into(),
            learned: vec![Learned { mac, port: 7, vlan: Some(20) }],
            near: vec![Neighbour {
                port: 7,
                name: "SW".into(),
                mac: Some(mac),
                ip: Some([10, 0, 0, 1].into()),
                ..Neighbour::default()
            }],
            own: vec![mac],
            addresses: vec![([10, 0, 0, 2].into(), 24)],
            arp: vec![([10, 0, 0, 3].into(), mac)],
        }
    }

    fn access(name: &str) -> Access {
        let (name, secret) = (name.to_string(), "00ff".to_string());
        Access { name, version: 2, secret, ..Access::default() }
    }

    #[test]
    fn a_reading_comes_back_and_a_failure_keeps_it() {
        let (mut s, site) = store();
        assert!(!s.save_reading(1, &reading(0), 100).unwrap(), "nobody asked for it");
        let id = s.save_access(site, &access("Tủ mạng"), &[1, 2]).unwrap();
        assert!(s.save_reading(1, &reading(5), 100).unwrap());
        assert!(s.save_reading(1, &reading(6), 200).unwrap());
        s.reading_failed(1, "silent", 300).unwrap();
        let gears = s.gears(site).unwrap();
        assert_eq!(gears, [Saved { device: 1, time: 200, reading: reading(6) }]);
        let of = |device, tried, trouble: &str| Use {
            device,
            access: id,
            tried,
            trouble: trouble.into(),
        };
        assert_eq!(s.uses(site).unwrap(), [of(1, 300, "silent"), of(2, 0, "")]);
        assert_eq!(s.last_reading(site).unwrap(), Some(300));
        assert_eq!(s.accesses(site).unwrap(), [Access { id, ..access("Tủ mạng") }]);

        // Another access takes the device over; the first one keeps the other device.
        let second = s.save_access(site, &access("B"), &[1]).unwrap();
        assert_ne!(id, second);
        assert_eq!(s.uses(site).unwrap().len(), 2);
        s.delete_access(second).unwrap();
        assert!(s.gears(site).unwrap().is_empty());
        assert_eq!(s.uses(site).unwrap(), [of(2, 0, "")]);
        let again = Access { id, ..access("C") };
        assert_eq!(s.save_access(site, &again, &[]).unwrap(), id);
        assert!(s.uses(site).unwrap().is_empty());
    }

    #[test]
    fn damaged_packets_are_counted_for_a_day() {
        let (mut s, site) = store();
        s.save_access(site, &access("A"), &[1]).unwrap();
        let hour = 3_600;
        // The switch began again between the second and the third.
        for (time, count) in [(0, 100), (20 * hour, 150), (25 * hour, 7), (30 * hour, 1_000)] {
            s.save_reading(1, &reading(count), time).unwrap();
        }
        let errors = |now| s.port_errors(site, now).unwrap().get(&(1, 7)).copied();
        assert_eq!(errors(30 * hour), Some(7 + 993));
        assert_eq!(errors(60 * hour), None);
    }

    #[test]
    fn changes_are_told_once() {
        let (mut s, site) = store();
        let finding = |place: &str| Finding {
            kind: Kind::PortErrors,
            device: 1,
            ip: [0, 0, 0, 1].into(),
            detail: "1284".into(),
            place: place.into(),
        };
        let seat = Seat {
            device: 2,
            gear: 1,
            port: 7,
            vlan: None,
            wireless: true,
            since: 5,
            last: 9,
        };
        let gone = Seat { device: 99, ..seat };
        let both = [finding("gi7"), finding("gi8")];
        assert_eq!(s.save_changes(&[seat, gone], &both, 100).unwrap(), both);
        assert_eq!(s.save_changes(&[seat], &both, 200).unwrap(), []);
        assert_eq!(s.seats(site).unwrap(), [seat]);
        for f in s.open_findings(site).unwrap() {
            s.handle_finding(f.id, "", 300).unwrap();
        }
        assert_eq!(s.save_changes(&[], &both, 400).unwrap(), [], "the user knows");
        assert_eq!(s.save_changes(&[], &both, 300 + DAY).unwrap(), both);
    }

    #[test]
    fn what_the_user_wrote_down() {
        let (mut s, site) = store();
        let a_box = s.save_box(site, "Switch quầy").unwrap();
        let record = |child, parent, port: &str| Record { id: 0, child, parent, port: port.into() };
        let (device, on_box) = (Node::Device, Node::Box(a_box));
        s.save_record(site, &record(on_box, device(1), "gi5")).unwrap();
        s.save_record(site, &record(device(2), device(1), "gi1")).unwrap();
        s.save_record(site, &record(device(2), on_box, "")).unwrap();
        let all: Vec<_> =
            s.records(site).unwrap().into_iter().map(|r| (r.child, r.parent, r.port)).collect();
        assert_eq!(all, [(on_box, device(1), "gi5".into()), (device(2), on_box, "".into())]);
        assert_eq!(s.boxes(site).unwrap()[0].name, "Switch quầy");
        s.delete_box(a_box).unwrap();
        assert!(s.records(site).unwrap().is_empty());
    }
}
