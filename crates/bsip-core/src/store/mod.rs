//! Everything the app remembers, in one SQLite file. Use one [`Store`] on one thread. The window,
//! the tray and the background service can have the same file open.

#[cfg(windows)]
mod assess;
mod clues;
mod devices;
#[cfg(windows)]
mod infra;
mod monitor;
mod scans;
mod security;
mod sites;
mod vault;

#[cfg(windows)]
pub use assess::{Assessment, LeftOut, Line, Measured, Server};
pub use devices::{HandledFinding, OpenFinding};
#[cfg(windows)]
pub use infra::{Access, Box, Saved, Use};
pub use monitor::{
    Beat, Latest, Notice, Sample, Service, State, Way, FOREVER, KEEP_MINUTES,
};
pub use scans::{Hosts, Scan, ScanLine, Sighting, Status, Summary};
pub use security::{Accepted, Checked, Safety, Span, Told};
pub use sites::SiteNumbers;
pub use vault::Files;

use crate::mac::Mac;
use crate::profile::vault::VaultError;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fmt, io};

/// One entry per schema version. Never change an entry that was released; add a new one.
const MIGRATIONS: &[&str] = &[
    include_str!("schema1.sql"),
    include_str!("schema2.sql"),
    include_str!("schema3.sql"),
    include_str!("schema4.sql"),
    include_str!("schema5.sql"),
    include_str!("schema6.sql"),
    include_str!("schema7.sql"),
    include_str!("schema8.sql"),
];

/// SQLite 3.24, the oldest with everything our SQL uses.
const OLDEST_SQLITE: i32 = 3_024_000;

#[derive(Debug)]
pub enum StoreError {
    /// This Windows has an SQLite that is too old; its version.
    OldSqlite(&'static str),
    /// The file was written by a newer version of the app. Nothing was changed.
    NewerFile,
    Sqlite(rusqlite::Error),
    Io(io::Error),
    /// The encrypted profiles cannot be opened.
    Vault(VaultError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OldSqlite(version) => write!(f, "SQLite {version} of this Windows is too old"),
            Self::NewerFile => write!(f, "the data was written by a newer version"),
            Self::Sqlite(e) => e.fmt(f),
            Self::Io(e) => e.fmt(f),
            Self::Vault(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<VaultError> for StoreError {
    fn from(e: VaultError) -> Self {
        Self::Vault(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// The program that uses the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Window,
    Service,
    /// Only reads and leaves wishes.
    Tray,
}

pub struct Store {
    db: Connection,
    owner: Owner,
}

impl Store {
    /// Opens or creates the file for the window.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_as(path, Owner::Window)
    }

    /// Opens or creates the file. Scans of this program that were running when it ended are
    /// finished as interrupted, so each program may run only once.
    pub fn open_as(path: &Path, owner: Owner) -> Result<Self> {
        let mut store = Self { db: open_with(path, MIGRATIONS)?, owner };
        if owner != Owner::Tray {
            store.finish_interrupted()?;
            store.stop_safeties()?;
        }
        Ok(store)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let mut query = self.db.prepare_cached("SELECT value FROM setting WHERE key = ?1")?;
        Ok(query.query_row([key], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let sql = "INSERT INTO setting (key, value) VALUES (?1, ?2)
                   ON CONFLICT (key) DO UPDATE SET value = excluded.value";
        self.db.execute(sql, [key, value])?;
        Ok(())
    }
}

/// Writes everything that is in this file into a new one, while others may use it.
pub fn copy(from: &Path, to: &Path) -> Result<()> {
    use rusqlite::OpenFlags;
    let db = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.execute("VACUUM INTO ?1", [to.to_string_lossy()])?;
    Ok(())
}

fn open_with(path: &Path, migrations: &[&str]) -> Result<Connection> {
    if rusqlite::version_number() < OLDEST_SQLITE {
        return Err(StoreError::OldSqlite(rusqlite::version()));
    }
    let mut db = Connection::open(path)?;
    // Another program may be writing. Taking the lock at the start of a transaction means that it
    // waits there, and never fails in the middle.
    db.busy_timeout(Duration::from_secs(10))?;
    db.set_transaction_behavior(TransactionBehavior::Immediate);
    let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > migrations.len() {
        return Err(StoreError::NewerFile);
    }
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
    // An old wrapped key must not stay behind in a free page.
    db.query_row("PRAGMA secure_delete = ON", [], |_| Ok(()))?;
    if 0 < version && version < migrations.len() {
        // Moves everything from the log into the file, so the copy is complete.
        db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        std::fs::copy(path, backup_path(path, version))?;
    }
    for (done, sql) in migrations.iter().enumerate().skip(version) {
        let tx = db.transaction()?;
        let now: usize = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if now > done {
            // Another program did it in the meantime.
            continue;
        }
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", done + 1))?;
        tx.commit()?;
    }
    Ok(db)
}

/// How much is in a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    pub sites: usize,
    pub devices: usize,
    pub scans: usize,
    pub customers: usize,
    /// Files that are attached to customers.
    pub files: usize,
    /// The first hour that monitoring measured.
    pub since: Option<i64>,
}

/// Reads from a file of any version, also while others use it, and never brings it to the newest
/// form.
pub struct Peek(Connection);

impl Peek {
    pub fn open(path: &Path) -> Result<Self> {
        use rusqlite::OpenFlags;
        // One that may only read leaves the files beside it behind.
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(Duration::from_secs(2))?;
        Ok(Self(db))
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.0.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    /// What an older file does not have counts as nothing.
    pub fn counts(&self) -> Counts {
        let number = |sql: &str| self.0.query_row(sql, [], |r| r.get::<_, i64>(0)).ok();
        let count = |sql: &str| number(sql).map_or(0, |n| n as usize);
        Counts {
            sites: count("SELECT count(*) FROM site"),
            devices: count("SELECT count(*) FROM device"),
            scans: count("SELECT count(*) FROM scan"),
            customers: count("SELECT count(*) FROM sealed WHERE sort = 1"),
            files: count("SELECT count(*) FROM sealed WHERE sort = 2"),
            since: number("SELECT min(first) FROM hour"),
        }
    }
}

fn backup_path(path: &Path, version: usize) -> PathBuf {
    path.with_extension(format!("v{version}.bak"))
}

fn ip(row: &Row, column: &str) -> rusqlite::Result<Ipv4Addr> {
    Ok(row.get::<_, u32>(column)?.into())
}

fn maybe_ip(row: &Row, column: &str) -> rusqlite::Result<Option<Ipv4Addr>> {
    Ok(row.get::<_, Option<u32>>(column)?.map(Ipv4Addr::from))
}

fn mac(row: &Row, column: &str) -> rusqlite::Result<Option<Mac>> {
    Ok(row.get::<_, Option<String>>(column)?.and_then(|text| text.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bsip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_new_version_copies_the_file_first() {
        let dir = folder("migrate");
        let path = dir.join("data.db");
        let first = "CREATE TABLE a (x); INSERT INTO a VALUES (7);";
        drop(open_with(&path, &[first]).unwrap());
        assert!(!backup_path(&path, 1).exists(), "nothing to save in a new file");

        let db = open_with(&path, &[first, "DELETE FROM a;"]).unwrap();
        let count = |db: &Connection| db.query_row("SELECT count(*) FROM a", [], |r| r.get(0));
        assert_eq!(count(&db), Ok(0));
        let copy = Connection::open(backup_path(&path, 1)).unwrap();
        assert_eq!(count(&copy), Ok(1));
        drop((db, copy));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_look_changes_nothing() {
        let dir = folder("peek");
        let path = dir.join("data.db");
        assert!(Peek::open(&path).is_err() && !path.exists());
        let db = open_with(&path, &MIGRATIONS[..1]).unwrap();
        db.execute_batch(
            "INSERT INTO site (id, name, notes) VALUES (1, 'A', '');
             INSERT INTO setting VALUES ('english', '1');",
        )
        .unwrap();
        let peek = Peek::open(&path).unwrap();
        assert_eq!(peek.counts(), Counts { sites: 1, ..Counts::default() });
        assert_eq!((peek.setting("english").as_deref(), peek.setting("x")), (Some("1"), None));
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 1, "still the first version");
        drop((db, peek));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn devices_of_the_second_version_are_kept() {
        let dir = folder("second");
        let path = dir.join("data.db");
        let db = open_with(&path, &MIGRATIONS[..2]).unwrap();
        db.execute_batch(
            "INSERT INTO site (id, name, notes) VALUES (1, 'A', '');
             INSERT INTO device (site_id, ip, name, first_seen, last_seen)
             VALUES (1, 5, 'Door', 7, 8);",
        )
        .unwrap();
        drop(db);
        let devices = Store::open(&path).unwrap().devices(1).unwrap();
        assert_eq!((devices[0].details.name.as_str(), devices[0].details.kind), ("Door", None));
        assert!(backup_path(&path, 2).exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_migration_changes_nothing() {
        let dir = folder("failed");
        let path = dir.join("data.db");
        let first = "CREATE TABLE a (x);";
        drop(open_with(&path, &[first]).unwrap());
        assert!(open_with(&path, &[first, "DROP TABLE a; nonsense;"]).is_err());
        let db = open_with(&path, &[first]).unwrap();
        db.execute("INSERT INTO a VALUES (1)", []).unwrap();
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_of_a_newer_version_is_left_alone() {
        let dir = folder("newer");
        let path = dir.join("data.db");
        Connection::open(&path).unwrap().execute_batch("PRAGMA user_version = 99").unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(matches!(open_with(&path, MIGRATIONS), Err(StoreError::NewerFile)));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no other file appeared");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
