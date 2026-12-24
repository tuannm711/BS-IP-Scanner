//! Sites with their ranges and VLANs.

use super::{mac, maybe_ip, Result, Store};
use crate::site::{Range, Site, Vlan};
use rusqlite::params;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SiteNumbers {
    pub devices: usize,
    pub scans: usize,
    /// When the last scan started.
    pub last_scan: Option<i64>,
}

impl Store {
    pub fn site_numbers(&self) -> Result<HashMap<i64, SiteNumbers>> {
        let mut query = self.db.prepare_cached(
            "SELECT id, (SELECT count(*) FROM device WHERE site_id = s.id),
             (SELECT count(*) FROM scan WHERE site_id = s.id),
             (SELECT max(started) FROM scan WHERE site_id = s.id) FROM site s",
        )?;
        let rows = query.query_map([], |r| {
            let (devices, scans): (i64, i64) = (r.get(1)?, r.get(2)?);
            let (devices, scans) = (devices as usize, scans as usize);
            Ok((r.get(0)?, SiteNumbers { devices, scans, last_scan: r.get(3)? }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All sites by name.
    pub fn sites(&self) -> Result<Vec<Site>> {
        let mut query = self.db.prepare_cached("SELECT * FROM site ORDER BY name, id")?;
        let mut sites = query
            .query_map([], |r| {
                Ok(Site {
                    id: r.get("id")?,
                    key: r.get("key")?,
                    name: r.get("name")?,
                    notes: r.get("notes")?,
                    gateway_ip: maybe_ip(r, "gateway_ip")?,
                    gateway_mac: mac(r, "gateway_mac")?,
                    ranges: vec![],
                    vlans: vec![],
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut ranges = self.db.prepare_cached(
            "SELECT include, exclude FROM site_range WHERE site_id = ?1 ORDER BY position",
        )?;
        let mut vlans = self.db.prepare_cached(
            "SELECT number, name, subnet, purpose FROM vlan WHERE site_id = ?1 ORDER BY number",
        )?;
        for site in &mut sites {
            site.ranges = ranges
                .query_map([site.id], |r| Ok(Range { include: r.get(0)?, exclude: r.get(1)? }))?
                .collect::<rusqlite::Result<_>>()?;
            site.vlans = vlans
                .query_map([site.id], |r| {
                    Ok(Vlan {
                        number: r.get(0)?,
                        name: r.get(1)?,
                        subnet: r.get(2)?,
                        purpose: r.get(3)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(sites)
    }

    /// Saves a new site (id 0) or replaces a saved one, and returns its id. The key is made
    /// here and never changes.
    pub fn save_site(&mut self, site: &Site) -> Result<i64> {
        let tx = self.db.transaction()?;
        let gateway = (site.gateway_ip.map(u32::from), site.gateway_mac.map(|m| m.to_string()));
        let id = if site.id == 0 {
            tx.execute(
                "INSERT INTO site (name, notes, gateway_ip, gateway_mac, key)
                 VALUES (?1, ?2, ?3, ?4, random())",
                params![site.name, site.notes, gateway.0, gateway.1],
            )?;
            tx.last_insert_rowid()
        } else {
            let changed = tx.execute(
                "UPDATE site SET name = ?1, notes = ?2, gateway_ip = ?3, gateway_mac = ?4
                 WHERE id = ?5",
                params![site.name, site.notes, gateway.0, gateway.1, site.id],
            )?;
            if changed == 0 {
                return Err(rusqlite::Error::QueryReturnedNoRows.into());
            }
            site.id
        };
        tx.execute("DELETE FROM site_range WHERE site_id = ?1", [id])?;
        for (position, range) in site.ranges.iter().enumerate() {
            tx.execute(
                "INSERT INTO site_range VALUES (?1, ?2, ?3, ?4)",
                params![id, position as i64, range.include, range.exclude],
            )?;
        }
        tx.execute("DELETE FROM vlan WHERE site_id = ?1", [id])?;
        for vlan in &site.vlans {
            tx.execute(
                "INSERT INTO vlan VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, vlan.number, vlan.name, vlan.subnet, vlan.purpose],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Deletes the site with its devices, scans and findings. Ask the user first.
    pub fn delete_site(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM site WHERE id = ?1", [id])?;
        Ok(())
    }
}
