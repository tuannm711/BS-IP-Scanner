//! Vendor names from the IEEE registry.

use crate::mac::Mac;
use std::sync::OnceLock;

/// Lines of `PREFIX<TAB>Vendor`, sorted, with prefixes of 6, 7 or 9 hexadecimal digits.
/// Written by `scripts/update-oui.ps1`.
static DATA: &str = include_str!("../data/oui.tsv");

pub struct Table<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Table<'a> {
    pub fn parse(text: &'a str) -> Self {
        let mut rows: Vec<_> = text.lines().filter_map(|l| l.split_once('\t')).collect();
        rows.sort_unstable();
        Self(rows)
    }

    /// The longest matching prefix wins, because small blocks are cut out of large ones.
    pub fn vendor(&self, mac: Mac) -> Option<&'a str> {
        let digits = mac.to_string().replace(':', "");
        [9, 7, 6].iter().find_map(|len| {
            let at = self.0.binary_search_by(|(p, _)| (*p).cmp(&digits[..*len])).ok()?;
            Some(self.0[at].1)
        })
    }
}

/// Vendor of a real hardware address; nothing for a randomised one.
pub fn vendor(mac: Mac) -> Option<&'static str> {
    static TABLE: OnceLock<Table<'static>> = OnceLock::new();
    if mac.is_randomised() {
        return None;
    }
    TABLE.get_or_init(|| Table::parse(DATA)).vendor(mac)
}
