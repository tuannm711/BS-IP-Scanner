//! Profiles in one encrypted file, to be read on another computer. It keeps both wrapped keys of
//! the day it was made, so the master password and the recovery key of that day open it.

use super::code::{put_field, record, take_field, Code, Damaged};
use super::history;
use super::model::{new_id, Customer, FileInfo, Profile};
use super::vault::{Header, Sort, Vault, VaultError, Vec8};
use crate::site::{Range, Site, Vlan};
use crate::store::Files;
use std::collections::{HashMap, HashSet};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"BSIPBAK1";

record! { pub struct RangeCopy { pub include: String, pub exclude: String, } }
record! {
    pub struct VlanCopy {
        pub number: u32,
        pub name: String,
        pub subnet: String,
        pub purpose: String,
    }
}
record! {
    /// What another computer needs to create the site.
    pub struct SiteCopy {
        pub key: i64,
        pub name: String,
        pub notes: String,
        pub gateway_ip: String,
        pub gateway_mac: String,
        pub ranges: Vec<RangeCopy>,
        pub vlans: Vec<VlanCopy>,
    }
}
record! {
    pub struct Body {
        pub customers: Vec<Customer>,
        pub sites: Vec<SiteCopy>,
    }
}
record! { pub struct Attached { pub id: u64, pub sealed: Vec8, } }
record! {
    /// The file. Only the keys, the time and the sizes can be seen without the password.
    pub struct Package {
        pub header: Header,
        pub created: i64,
        pub body: Vec8,
        pub files: Vec<Attached>,
    }
}

impl SiteCopy {
    fn of(site: &Site) -> Self {
        let range = |r: &Range| {
            RangeCopy { include: r.include.clone(), exclude: r.exclude.clone() }
        };
        let vlan = |v: &Vlan| VlanCopy {
            number: v.number.into(),
            name: v.name.clone(),
            subnet: v.subnet.clone(),
            purpose: v.purpose.clone(),
        };
        Self {
            key: site.key,
            name: site.name.clone(),
            notes: site.notes.clone(),
            gateway_ip: site.gateway_ip.map(|ip| ip.to_string()).unwrap_or_default(),
            gateway_mac: site.gateway_mac.map(|mac| mac.to_string()).unwrap_or_default(),
            ranges: site.ranges.iter().map(range).collect(),
            vlans: site.vlans.iter().map(vlan).collect(),
        }
    }

    /// A new site that is not saved yet.
    pub fn site(&self) -> Site {
        let range = |r: &RangeCopy| {
            Range { include: r.include.clone(), exclude: r.exclude.clone() }
        };
        let vlan = |v: &VlanCopy| {
            let number = u16::try_from(v.number).ok()?;
            let (name, subnet) = (v.name.clone(), v.subnet.clone());
            Some(Vlan { number, name, subnet, purpose: v.purpose.clone() })
        };
        Site {
            id: 0,
            key: 0,
            name: self.name.clone(),
            notes: self.notes.clone(),
            gateway_ip: self.gateway_ip.parse().ok(),
            gateway_mac: self.gateway_mac.parse().ok(),
            ranges: self.ranges.iter().map(range).collect(),
            vlans: self.vlans.iter().filter_map(vlan).collect(),
        }
    }
}

/// Brings the content of an attached file.
pub type Reader<'a, E> = &'a dyn Fn(u64) -> Result<Zeroizing<Vec<u8>>, E>;

/// A backup of these customers. `read` brings the content of a file; without it the backup has
/// no attached files.
pub fn write<E>(
    (header, vault): (&Header, &Vault),
    customers: &[Customer],
    sites: &[Site],
    read: Option<Reader<E>>,
    now: i64,
) -> Result<Vec<u8>, E> {
    let used: HashSet<i64> = customers.iter().flat_map(|c| &c.profiles).map(|p| p.site).collect();
    let sites = sites.iter().filter(|s| used.contains(&s.key)).map(SiteCopy::of).collect();
    let mut files = vec![];
    if let Some(read) = read {
        for file in customers.iter().flat_map(|c| &c.profiles).flat_map(|p| &p.files) {
            let sealed = Vec8(vault.seal(Sort::File, file.id, &read(file.id)?));
            files.push(Attached { id: file.id, sealed });
        }
    }
    let body = Zeroizing::new(Body { customers: customers.to_vec(), sites }.to_bytes());
    let body = Vec8(vault.seal(Sort::Backup, now as u64, &body));
    let mut out = MAGIC.to_vec();
    put_field(&Package { header: header.clone(), created: now, body, files }, &mut out);
    Ok(out)
}

/// What a backup holds, decrypted.
#[derive(Debug, Default)]
pub struct Content {
    pub customers: Vec<Customer>,
    pub sites: Vec<SiteCopy>,
    pub files: HashMap<u64, Zeroizing<Vec<u8>>>,
}

impl Package {
    pub fn read(bytes: &[u8]) -> Result<Self, Damaged> {
        let mut rest = bytes.strip_prefix(MAGIC).ok_or(Damaged)?;
        let package = Self::from_bytes(take_field(&mut rest)?)?;
        if rest.is_empty() { Ok(package) } else { Err(Damaged) }
    }

    /// Decrypts and checks everything, so that nothing is half read later.
    pub fn open(&self, vault: &Vault) -> Result<Content, VaultError> {
        let body = vault.unseal(Sort::Backup, self.created as u64, &self.body.0)?;
        let body = Body::from_bytes(&body)?;
        let mut files = HashMap::new();
        for file in &self.files {
            files.insert(file.id, vault.unseal(Sort::File, file.id, &file.sealed.0)?);
        }
        Ok(Content { customers: body.customers, sites: body.sites, files })
    }
}

/// What to do with a customer that this computer already has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Keep,
    Replace,
    Both,
}

/// What has to be saved. The profiles still have the site keys of the other computer.
#[derive(Debug, Default)]
pub struct Merged {
    pub customers: Vec<Customer>,
    pub files: Files,
}

/// Joins the backup with what is there. `copy` makes the name of a second copy.
pub fn merge(
    here: &[Customer],
    mut content: Content,
    choice: Choice,
    copy: impl Fn(&str) -> String,
    now: i64,
) -> Merged {
    let mut out = Merged::default();
    for mut new in std::mem::take(&mut content.customers) {
        let old = here.iter().find(|c| c.id == new.id);
        match (old, choice) {
            (Some(_), Choice::Keep) => continue,
            (Some(old), Choice::Replace) => {
                for profile in &mut new.profiles {
                    let was = old.profile(profile.id);
                    take_files(profile, was, &mut content.files, &mut out.files);
                    profile.history = was.map(|p| p.history.clone()).unwrap_or_default();
                }
                // A site that only this computer knows is not thrown away.
                let only_here = old.profiles.iter().filter(|p| new.profile(p.id).is_none());
                let only_here: Vec<_> = only_here.cloned().collect();
                new.profiles.extend(only_here);
                new.history = old.history.clone();
                history::note(Some(old), &mut new, now);
            }
            (_, _) => {
                if old.is_some() {
                    new.id = new_id();
                    new.name = copy(&new.name);
                }
                for profile in &mut new.profiles {
                    if old.is_some() {
                        profile.id = new_id();
                    }
                    take_files(profile, None, &mut content.files, &mut out.files);
                }
            }
        }
        out.customers.push(new);
    }
    out
}

/// Gives the files of a profile new numbers, so that they never replace those of another one.
/// Without their content the files that are here stay.
fn take_files(
    profile: &mut Profile,
    was: Option<&Profile>,
    contents: &mut HashMap<u64, Zeroizing<Vec<u8>>>,
    out: &mut Files,
) {
    let old = was.map(|p| p.files.clone()).unwrap_or_default();
    let mut files: Vec<FileInfo> = vec![];
    for file in std::mem::take(&mut profile.files) {
        if old.iter().any(|o| o.id == file.id) {
            // The content of a file never changes, only its name and place.
            files.push(file);
        } else if let Some(content) = contents.remove(&file.id) {
            let id = new_id();
            out.add.push((id, content));
            files.push(FileInfo { id, ..file });
        }
    }
    let left = old.into_iter().filter(|o| !files.iter().any(|f| f.id == o.id));
    let left: Vec<_> = left.collect();
    files.extend(left);
    profile.files = files;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::model::Wifi;
    use crate::profile::vault::Cost;
    use std::convert::Infallible;

    const QUICK: Cost = Cost { kib: 8, passes: 1 };

    fn customer(password: &str) -> Customer {
        let mut c = Customer { id: 1, ..Customer::new("Mẫu") };
        let mut p = Profile { id: 2, ..Profile::new(40, "Kho") };
        let password = password.into();
        p.network.wifi.push(Wifi { id: 3, name: "Kho".into(), password, ..Wifi::default() });
        p.files.push(FileInfo { id: 4, name: "a.cfg".into(), ..FileInfo::default() });
        c.profiles.push(p);
        c
    }

    fn site() -> Site {
        Site {
            id: 9,
            key: 40,
            name: "Kho".into(),
            gateway_mac: "00:1D:AA:4F:12:08".parse().ok(),
            ranges: vec![Range { include: "10.0.0.0/24".into(), exclude: String::new() }],
            vlans: vec![Vlan { number: 20, name: "Kho".into(), ..Vlan::default() }],
            ..Site::default()
        }
    }

    fn read(_: u64) -> Result<Zeroizing<Vec<u8>>, Infallible> {
        Ok(b"content".to_vec().into())
    }

    fn file(with_files: bool) -> Vec<u8> {
        let (header, vault, _) = Vault::create("pass", QUICK).unwrap();
        let read = with_files.then_some(&read as &dyn Fn(u64) -> _);
        let other = Site { key: 41, ..site() };
        write((&header, &vault), &[customer("new")], &[site(), other], read, 100).unwrap()
    }

    fn content(with_files: bool) -> Content {
        let package = Package::read(&file(with_files)).unwrap();
        assert_eq!(package.created, 100);
        package.open(&Vault::open(&package.header, "pass").unwrap()).unwrap()
    }

    fn joined(with_files: bool, choice: Choice) -> Merged {
        let copy = |name: &str| format!("{name} (2)");
        merge(&[customer("old")], content(with_files), choice, copy, 200)
    }

    #[test]
    fn a_backup_comes_back_on_another_computer() {
        let content = content(true);
        assert_eq!(content.customers, [customer("new")]);
        let expected = Site { id: 0, key: 0, ..site() };
        assert_eq!(content.sites.iter().map(SiteCopy::site).collect::<Vec<_>>(), [expected]);
        let merged = merge(&[], content, Choice::Keep, str::to_string, 200);
        let file = &merged.customers[0].profiles[0].files[0];
        let (id, content) = &merged.files.add[0];
        assert_eq!((*id, content.as_slice()), (file.id, &b"content"[..]));
    }

    #[test]
    fn a_customer_that_is_here_is_kept_replaced_or_doubled() {
        assert!(joined(true, Choice::Keep).customers.is_empty());

        let replaced = joined(true, Choice::Replace);
        let profile = &replaced.customers[0].profiles[0];
        assert_eq!(profile.history[0].before.as_str(), "old", "the replaced password is kept");
        assert_eq!((profile.files[0].id, replaced.files.add.len()), (4, 0));

        let both = joined(true, Choice::Both);
        let (c, p) = (&both.customers[0], &both.customers[0].profiles[0]);
        assert!(c.id != 1 && p.id != 2 && p.files[0].id != 4 && c.name == "Mẫu (2)");
        assert_eq!(both.files.add[0].0, p.files[0].id);

        // Without attached files those that are here stay, and a copy has none.
        assert_eq!(joined(false, Choice::Replace).customers[0].profiles[0].files.len(), 1);
        assert!(joined(false, Choice::Both).customers[0].profiles[0].files.is_empty());
    }

    #[test]
    fn a_damaged_or_foreign_file_is_refused() {
        let good = file(true);
        let header = Package::read(&good).unwrap().header;
        let read = |bytes: &[u8]| {
            let package = Package::read(bytes).ok()?;
            let vault = Vault::open(&package.header, "pass").ok()?;
            package.open(&vault).ok().map(|c| (c.customers, c.sites, c.files))
        };
        let whole = read(&good);
        assert!(whole.is_some());
        let mut accepted = 0;
        for i in (0..good.len()).step_by(3) {
            let mut bad = good.clone();
            bad[i] ^= 0x10;
            // The password does not need the copy of the key that the recovery key opens.
            if let Some(content) = read(&bad) {
                assert_eq!(Some(content), whole, "byte {i}");
                assert_ne!(Package::read(&bad).unwrap().header.recovery, header.recovery, "{i}");
                accepted += 1;
            }
            assert!(read(&good[..i]).is_none());
        }
        assert!(accepted > 0);
        assert!(Package::read(b"PK\x03\x04").is_err());
        assert!(!good.windows(3).any(|w| w == "Kho".as_bytes()));
    }
}
