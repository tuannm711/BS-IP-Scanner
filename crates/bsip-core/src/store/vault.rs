//! The encrypted customer profiles. Only sealed blocks ever reach the database.

use super::{Result, Store};
use crate::profile::code::Code;
use crate::profile::model::Customer;
use crate::profile::vault::{Header, Sort, Vault, VaultError};
use rusqlite::{params, Connection, OptionalExtension};
use zeroize::Zeroizing;

/// There is one draft at most.
const DRAFT: u64 = 1;

/// Changes of attached files, saved together with their customer.
#[derive(Debug, Default)]
pub struct Files {
    pub add: Vec<(u64, Zeroizing<Vec<u8>>)>,
    pub remove: Vec<u64>,
}

/// SQLite knows only signed numbers.
fn key(id: u64) -> i64 {
    id as i64
}

fn put(db: &Connection, vault: &Vault, sort: Sort, id: u64, plain: &[u8]) -> Result<()> {
    let sql = "INSERT INTO sealed (sort, id, bytes) VALUES (?1, ?2, ?3)
               ON CONFLICT (sort, id) DO UPDATE SET bytes = excluded.bytes";
    db.execute(sql, params![sort.code(), key(id), vault.seal(sort, id, plain)])?;
    Ok(())
}

fn remove(db: &Connection, sort: Sort, id: u64) -> Result<()> {
    db.execute("DELETE FROM sealed WHERE sort = ?1 AND id = ?2", [sort.code(), key(id)])?;
    Ok(())
}

impl Store {
    /// None as long as no master password was made.
    pub fn vault_header(&self) -> Result<Option<Header>> {
        let sql = "SELECT header FROM vault";
        let bytes: Option<Vec<u8>> = self.db.query_row(sql, [], |r| r.get(0)).optional()?;
        let header = bytes.map(|b| Header::from_bytes(&b)).transpose();
        Ok(header.map_err(VaultError::from)?)
    }

    /// Fails when there is a vault already: its data would be lost.
    pub fn create_vault(&self, header: &Header) -> Result<()> {
        self.db.execute("INSERT INTO vault VALUES (1, ?1)", [header.to_bytes()])?;
        Ok(())
    }

    /// Saves new wrapped keys of the same vault.
    pub fn change_vault(&self, header: &Header) -> Result<()> {
        let old = self.vault_header()?.ok_or(VaultError::Damaged)?;
        if old.vault != header.vault {
            return Err(VaultError::Damaged.into());
        }
        self.db.execute("UPDATE vault SET header = ?1", [header.to_bytes()])?;
        // The log would keep the old one for a while.
        self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// All customers by name, and how many could not be read.
    pub fn customers(&self, vault: &Vault) -> Result<(Vec<Customer>, usize)> {
        let mut query = self.db.prepare_cached("SELECT id, bytes FROM sealed WHERE sort = ?1")?;
        let rows = query.query_map([Sort::Customer.code()], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?))
        })?;
        let (mut all, mut damaged) = (vec![], 0);
        for row in rows {
            let (id, bytes) = row?;
            let plain = vault.unseal(Sort::Customer, id, &bytes);
            match plain.ok().and_then(|p| Customer::from_bytes(&p).ok()) {
                Some(customer) if customer.id == id => all.push(customer),
                _ => damaged += 1,
            }
        }
        all.sort_by_key(|c| (c.name.to_lowercase(), c.id));
        Ok((all, damaged))
    }

    /// Saves one customer and the files that were added or removed: all of it or nothing.
    pub fn save_customer(&mut self, vault: &Vault, one: &Customer, files: &Files) -> Result<()> {
        self.save_customers(vault, std::slice::from_ref(one), files)
    }

    pub fn save_customers(&mut self, vault: &Vault, all: &[Customer], files: &Files) -> Result<()> {
        let tx = self.db.transaction()?;
        for (id, content) in &files.add {
            put(&tx, vault, Sort::File, *id, content)?;
        }
        for id in &files.remove {
            remove(&tx, Sort::File, *id)?;
        }
        for one in all {
            put(&tx, vault, Sort::Customer, one.id, &Zeroizing::new(one.to_bytes()))?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes the customer with all files. Ask the user first.
    pub fn delete_customer(&mut self, customer: &Customer) -> Result<()> {
        let tx = self.db.transaction()?;
        for file in customer.profiles.iter().flat_map(|p| &p.files) {
            remove(&tx, Sort::File, file.id)?;
        }
        remove(&tx, Sort::Customer, customer.id)?;
        tx.commit()?;
        Ok(())
    }

    /// The content of an attached file.
    pub fn file(&self, vault: &Vault, id: u64) -> Result<Zeroizing<Vec<u8>>> {
        self.sealed(vault, Sort::File, id)?.ok_or(VaultError::Damaged.into())
    }

    fn sealed(&self, vault: &Vault, sort: Sort, id: u64) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let sql = "SELECT bytes FROM sealed WHERE sort = ?1 AND id = ?2";
        let mut query = self.db.prepare_cached(sql)?;
        let row = query.query_row([sort.code(), key(id)], |r| r.get::<_, Vec<u8>>(0));
        Ok(row.optional()?.map(|bytes| vault.unseal(sort, id, &bytes)).transpose()?)
    }

    /// Keeps an edit that was not saved, or forgets it.
    pub fn set_draft(&self, vault: &Vault, draft: Option<&Customer>) -> Result<()> {
        match draft {
            Some(c) => put(&self.db, vault, Sort::Draft, DRAFT, &Zeroizing::new(c.to_bytes())),
            None => remove(&self.db, Sort::Draft, DRAFT),
        }
    }

    pub fn draft(&self, vault: &Vault) -> Result<Option<Customer>> {
        let plain = self.sealed(vault, Sort::Draft, DRAFT)?;
        let draft = plain.map(|p| Customer::from_bytes(&p)).transpose();
        Ok(draft.map_err(VaultError::from)?)
    }
}
