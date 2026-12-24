//! What devices said about themselves.

use super::{Result, Store};
use crate::identify::{Clue, Field};
use rusqlite::params;
use std::collections::HashMap;

impl Store {
    /// Remembers clues of devices, and what a scan observed. A device that said nothing this time
    /// keeps what it said before, and is asked again soon. A device that is gone is left out.
    pub fn save_clues(&mut self, devices: &[(i64, Vec<Clue>)], now: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        for (device, clues) in devices {
            let told = clues.iter().any(|c| !c.field.is_observed());
            let known = tx.execute(
                "UPDATE device SET identified = CASE WHEN ?1 THEN ?2 ELSE identified END
                 WHERE id = ?3",
                params![told, now, device],
            )?;
            if known == 0 {
                continue;
            }
            let old: Vec<String> = tx
                .prepare_cached("SELECT DISTINCT field FROM device_clue WHERE device_id = ?1")?
                .query_map([device], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for code in old {
                if told || Field::from_code(&code).is_none_or(Field::is_observed) {
                    let sql = "DELETE FROM device_clue WHERE device_id = ?1 AND field = ?2";
                    tx.prepare_cached(sql)?.execute(params![device, code])?;
                }
            }
            for clue in clues {
                tx.prepare_cached("INSERT OR IGNORE INTO device_clue VALUES (?1, ?2, ?3)")?
                    .execute(params![device, clue.field.code(), clue.text])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The clues of every device of the site.
    pub fn clues(&self, site: i64) -> Result<HashMap<i64, Vec<Clue>>> {
        let mut query = self.db.prepare_cached(
            "SELECT c.* FROM device_clue c JOIN device d ON d.id = c.device_id
             WHERE d.site_id = ?1",
        )?;
        let mut out: HashMap<i64, Vec<Clue>> = HashMap::new();
        let mut rows = query.query([site])?;
        while let Some(r) = rows.next()? {
            // A field that a newer version wrote is left out.
            if let Some(field) = Field::from_code(&r.get::<_, String>("field")?) {
                let clue = Clue { field, text: r.get("text")? };
                out.entry(r.get("device_id")?).or_default().push(clue);
            }
        }
        for clues in out.values_mut() {
            clues.sort();
        }
        Ok(out)
    }
}
