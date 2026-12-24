//! The log of the service: when it ran, what it did and what went wrong. No names of devices and
//! no secrets.

use crate::i18n::{date_time, now};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FILE: &str = "service.log";
/// A longer log starts again; the last one is kept beside it.
const MAX: u64 = 512 * 1024;

#[derive(Debug, Clone)]
pub struct Log(PathBuf);

impl Log {
    pub fn new(folder: &Path) -> Self {
        Self(folder.join(FILE))
    }

    /// Writing the log never stops the service.
    pub fn write(&self, text: &str) {
        if std::fs::metadata(&self.0).is_ok_and(|m| m.len() > MAX) {
            let _ = std::fs::rename(&self.0, self.0.with_extension("old.log"));
        }
        let mut options = std::fs::OpenOptions::new();
        if let Ok(mut file) = options.create(true).append(true).open(&self.0) {
            let _ = writeln!(file, "{}  {text}\r", date_time(now()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_log_starts_again() {
        let folder = std::env::temp_dir().join(format!("bsip-log-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let log = Log::new(&folder);
        std::fs::write(folder.join(FILE), vec![b'x'; MAX as usize + 1]).unwrap();
        log.write("one");
        log.write("two");
        let text = std::fs::read_to_string(folder.join(FILE)).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.contains("  one\r\n") && folder.join("service.old.log").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
