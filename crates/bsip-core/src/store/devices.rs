//! Devices and findings.

use super::{ip, mac, maybe_ip, Result, Store};
use crate::device::{Details, Device, State};
use crate::findings::{Finding, Kind};
use crate::identify;
use rusqlite::{params, Row};

/// A finding the user has not handled yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenFinding {
    pub id: i64,
    pub created: i64,
    pub finding: Finding,
}

/// A finding the user, or a decision about its device, has settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandledFinding {
    pub finding: Finding,
    pub handled: i64,
    pub note: String,
}

/// None for a kind that a newer version wrote.
fn finding(r: &Row) -> rusqlite::Result<Option<Finding>> {
    let code: String = r.get("kind")?;
    let Some(kind) = Kind::ALL.into_iter().find(|k| k.code() == code) else { return Ok(None) };
    let (device, ip) = (r.get("device_id")?, ip(r, "ip")?);
    Ok(Some(Finding { kind, device, ip, detail: r.get("detail")?, place: r.get("place")? }))
}

pub(super) fn state(number: i64) -> State {
    match number {
        1 => State::Approved,
        2 => State::NotAllowed,
        _ => State::Unknown,
    }
}

pub(super) fn vlans(text: &str) -> Vec<u16> {
    text.split(',').filter_map(|n| n.parse().ok()).collect()
}

fn device(r: &Row) -> rusqlite::Result<Device> {
    Ok(Device {
        id: r.get("id")?,
        mac: mac(r, "mac")?,
        ip: ip(r, "ip")?,
        network_name: r.get("network_name")?,
        state: state(r.get("state")?),
        details: Details {
            name: r.get("name")?,
            kind: identify::Kind::from_code(&r.get::<_, String>("kind")?),
            owner: r.get("owner")?,
            location: r.get("location")?,
            notes: r.get("notes")?,
            allowed_vlans: vlans(&r.get::<_, String>("allowed_vlans")?),
            fixed_ip: maybe_ip(r, "fixed_ip")?,
        },
        first_seen: r.get("first_seen")?,
        last_seen: r.get("last_seen")?,
        identified: r.get("identified")?,
    })
}

impl Store {
    /// Every device ever seen at the site, by IP.
    pub fn devices(&self, site: i64) -> Result<Vec<Device>> {
        let sql = "SELECT * FROM device WHERE site_id = ?1 ORDER BY ip, id";
        let mut query = self.db.prepare_cached(sql)?;
        let devices = query.query_map([site], device)?.collect::<rusqlite::Result<_>>()?;
        Ok(devices)
    }

    /// Sets the state of many devices at once. Findings that ask for this decision are handled.
    pub fn set_state(&mut self, devices: &[i64], state: State, now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        for id in devices {
            tx.execute("UPDATE device SET state = ?1 WHERE id = ?2", params![state as i64, id])?;
            let mut settled = vec![];
            if state != State::Unknown {
                settled.push(Kind::NewDevice);
            }
            if state != State::NotAllowed {
                settled.push(Kind::NotAllowed);
            }
            for kind in settled {
                tx.execute(
                    "UPDATE finding SET handled = ?1
                     WHERE device_id = ?2 AND kind = ?3 AND handled IS NULL",
                    params![now, id, kind.code()],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_details(&self, device: i64, d: &Details) -> Result<()> {
        let vlans: Vec<String> = d.allowed_vlans.iter().map(u16::to_string).collect();
        self.db.execute(
            "UPDATE device SET name = ?1, owner = ?2, location = ?3, notes = ?4,
             allowed_vlans = ?5, fixed_ip = ?6, kind = ?7 WHERE id = ?8",
            params![
                d.name,
                d.owner,
                d.location,
                d.notes,
                vlans.join(","),
                d.fixed_ip.map(u32::from),
                d.kind.map_or("", identify::Kind::code),
                device
            ],
        )?;
        Ok(())
    }

    /// Findings of the site that wait for the user, the most serious first.
    pub fn open_findings(&self, site: i64) -> Result<Vec<OpenFinding>> {
        let mut query = self.db.prepare_cached(
            "SELECT f.* FROM finding f JOIN device d ON d.id = f.device_id
             WHERE d.site_id = ?1 AND f.handled IS NULL ORDER BY f.created DESC, f.id",
        )?;
        let mut out = Vec::new();
        let mut rows = query.query([site])?;
        while let Some(r) = rows.next()? {
            if let Some(finding) = finding(r)? {
                out.push(OpenFinding { id: r.get("id")?, created: r.get("created")?, finding });
            }
        }
        out.sort_by_key(|f| f.finding.kind.severity());
        Ok(out)
    }

    /// The findings that were handled last, the newest first.
    pub fn handled_findings(&self, site: i64, limit: usize) -> Result<Vec<HandledFinding>> {
        let mut query = self.db.prepare_cached(
            "SELECT f.* FROM finding f JOIN device d ON d.id = f.device_id
             WHERE d.site_id = ?1 AND f.handled IS NOT NULL
             ORDER BY f.handled DESC, f.id DESC LIMIT ?2",
        )?;
        let mut out = Vec::new();
        let mut rows = query.query(params![site, limit as i64])?;
        while let Some(r) = rows.next()? {
            if let Some(finding) = finding(r)? {
                let (handled, note) = (r.get("handled")?, r.get("note")?);
                out.push(HandledFinding { finding, handled, note });
            }
        }
        Ok(out)
    }

    pub fn handle_finding(&self, id: i64, note: &str, now: i64) -> Result<()> {
        let sql = "UPDATE finding SET handled = ?1, note = ?2 WHERE id = ?3 AND handled IS NULL";
        self.db.execute(sql, params![now, note, id])?;
        Ok(())
    }
}
