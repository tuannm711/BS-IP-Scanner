//! Customers and what was installed for them.

use super::code::{record, Code, Damaged};
use super::vault::random;
use std::fmt;
use std::ops::{Deref, DerefMut};
use zeroize::Zeroize;

/// A password. It is overwritten when it is dropped and never printed.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "Secret(empty)" } else { "Secret(…)" })
    }
}

impl Deref for Secret {
    type Target = String;
    fn deref(&self) -> &String {
        &self.0
    }
}

impl DerefMut for Secret {
    fn deref_mut(&mut self) -> &mut String {
        &mut self.0
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl Code for Secret {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn take(input: &mut &[u8]) -> Result<Self, Damaged> {
        String::take(input).map(Self)
    }
    fn wipe(&mut self) {
        self.0.zeroize();
    }
}

/// A number that no other part has, so that a part can be found again after it was renamed.
pub fn new_id() -> u64 {
    u64::from_le_bytes(random()).max(1)
}

record! {
    pub struct Contact {
        pub id: u64,
        pub name: String,
        pub role: String,
        pub phone: String,
        pub email: String,
    }
}

record! {
    /// One line to the internet.
    pub struct Internet {
        pub id: u64,
        pub name: String,
        pub provider: String,
        pub contract: String,
        pub support: String,
        pub plan: String,
        /// Such as PPPoE, as the user typed or chose it.
        pub way: String,
        pub vlan: String,
        pub user: String,
        pub password: Secret,
        pub address: String,
        pub gateway: String,
        pub dns: String,
        pub notes: String,
        pub pinned: bool,
    }
}

record! {
    /// How to log in to a device. The app only keeps it.
    pub struct Account {
        pub id: u64,
        pub label: String,
        pub user: String,
        pub password: Secret,
        pub pinned: bool,
    }
}

record! {
    /// An installed device.
    pub struct Item {
        pub id: u64,
        /// It stands for a scanned device of the site: the one with this MAC address, or, when
        /// there is none, the one with this IP address.
        pub linked: bool,
        pub mac: String,
        pub name: String,
        /// The code of [`crate::identity::Kind`], or nothing.
        pub kind: String,
        pub model: String,
        pub serial: String,
        pub place: String,
        pub address: String,
        pub web: String,
        pub notes: String,
        pub accounts: Vec<Account>,
    }
}

record! {
    pub struct Wifi {
        pub id: u64,
        pub name: String,
        pub password: Secret,
        pub security: String,
        pub vlan: String,
        pub pinned: bool,
    }
}

record! {
    pub struct Dhcp {
        pub id: u64,
        pub vlan: String,
        pub range: String,
    }
}

record! {
    /// A port that is open to the internet.
    pub struct Forward {
        pub id: u64,
        pub outside: String,
        pub inside: String,
    }
}

record! {
    /// How the installer gets in from outside.
    pub struct Remote {
        pub way: String,
        pub host: String,
        pub user: String,
        pub password: Secret,
        pub pinned: bool,
    }
}

record! {
    pub struct Network {
        pub wifi: Vec<Wifi>,
        pub dhcp: Vec<Dhcp>,
        pub forwards: Vec<Forward>,
        pub remote: Remote,
    }
}

record! {
    /// An attached file; its content has its own block.
    pub struct FileInfo {
        pub id: u64,
        pub name: String,
        pub size: u64,
        pub added: i64,
        /// The [`Item`] it belongs to, or 0 for the whole site.
        pub item: u64,
    }
}

record! {
    /// A value that changed.
    pub struct Change {
        pub time: i64,
        /// The code of the field, see [`super::history::Field`].
        pub field: u32,
        /// Which part it belongs to, such as the name of a device.
        pub item: String,
        pub before: Secret,
        pub after: Secret,
    }
}

record! {
    /// What was installed at one site.
    pub struct Profile {
        pub id: u64,
        /// The key of the site, see [`crate::site::Site::key`]. Its number is given again after
        /// a site was deleted, and then a profile would belong to a stranger.
        pub site: i64,
        /// The name the site had when the profile was saved.
        pub name: String,
        pub installed: String,
        pub installer: String,
        pub warranty: String,
        pub notes: String,
        pub lines: Vec<Internet>,
        pub items: Vec<Item>,
        pub network: Network,
        pub files: Vec<FileInfo>,
        /// The newest first.
        pub history: Vec<Change>,
    }
}

record! {
    pub struct Customer {
        pub id: u64,
        pub name: String,
        pub address: String,
        pub contacts: Vec<Contact>,
        pub profiles: Vec<Profile>,
        /// When it was last saved.
        pub changed: i64,
        /// Changes of name, address and contacts, the newest first.
        pub history: Vec<Change>,
    }
}

impl Customer {
    pub fn new(name: &str) -> Self {
        Self { id: new_id(), name: name.into(), ..Self::default() }
    }

    /// Whether both say the same, apart from their history.
    pub fn says_the_same(&self, other: &Self) -> bool {
        let plain = |c: &Self| {
            let mut c = c.clone();
            (c.changed, c.history) = (0, vec![]);
            c.profiles.iter_mut().for_each(|p| p.history.clear());
            c
        };
        plain(self) == plain(other)
    }

    pub fn profile_mut(&mut self, id: u64) -> Option<&mut Profile> {
        self.profiles.iter_mut().find(|p| p.id == id)
    }

    pub fn profile(&self, id: u64) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }
}

impl Profile {
    pub fn new(site: i64, name: &str) -> Self {
        Self { id: new_id(), site, name: name.into(), ..Self::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_never_printed() {
        let wifi = Wifi { password: "hoa-mai-2025".into(), ..Wifi::default() };
        let text = format!("{wifi:?}");
        assert!(!text.contains("hoa-mai") && text.contains("Secret(…)"), "{text}");
    }

    #[test]
    fn a_customer_comes_back() {
        let mut customer = Customer::new("Công ty Mẫu");
        let mut profile = Profile::new(4, "Văn phòng");
        let account = Account { password: "x y".into(), pinned: true, ..Account::default() };
        profile.items.push(Item { name: "GW".into(), accounts: vec![account], ..Item::default() });
        profile.network.wifi.push(Wifi { name: "Mẫu".into(), ..Wifi::default() });
        customer.profiles.push(profile);
        assert_eq!(Customer::from_bytes(&customer.to_bytes()), Ok(customer.clone()));
        customer.wipe();
        let item = &customer.profiles[0].items[0];
        let left = [&customer.name, &customer.profiles[0].name, &item.name];
        assert!(left.iter().all(|t| t.is_empty()) && item.accounts[0].password.is_empty());
    }
}
