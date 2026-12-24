//! What changed between two versions of a profile, with earlier passwords kept.

use super::model::{Change, Customer, Profile, Secret};
use std::collections::HashMap;

/// Makes the codes that are stored. Never give a code a new meaning.
macro_rules! fields {
    ($($name:ident = $code:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Field { $($name = $code,)* }

        impl Field {
            pub fn from_code(code: u32) -> Option<Self> {
                match code { $($code => Some(Self::$name),)* _ => None }
            }
        }
    };
}

fields! {
    // A whole part that was added or removed.
    Profile = 1,
    Contact = 2,
    Line = 3,
    Item = 4,
    Account = 5,
    Wifi = 6,
    Dhcp = 7,
    Forward = 8,
    File = 9,
    // One value.
    Name = 20,
    Address = 21,
    Role = 22,
    Phone = 23,
    Email = 24,
    Installed = 25,
    Installer = 26,
    Warranty = 27,
    Notes = 28,
    Provider = 29,
    Contract = 30,
    Support = 31,
    Plan = 32,
    Way = 33,
    Vlan = 34,
    User = 35,
    Password = 36,
    StaticAddress = 37,
    Gateway = 38,
    Dns = 39,
    Mac = 40,
    Kind = 41,
    Model = 42,
    Serial = 43,
    Place = 44,
    Web = 45,
    Security = 46,
    Range = 47,
    Outside = 48,
    Inside = 49,
    RemoteWay = 50,
    RemoteHost = 51,
    RemoteUser = 52,
    RemotePassword = 53,
    Label = 54,
}

impl Field {
    pub fn is_secret(self) -> bool {
        matches!(self, Self::Password | Self::RemotePassword)
    }
}

/// A part of a profile that has a name and can be found again by its id.
pub struct Part<'a> {
    pub id: u64,
    pub sort: Field,
    pub name: String,
    pub values: Vec<(Field, &'a str)>,
}

fn part<'a>(id: u64, sort: Field, name: &str, values: Vec<(Field, &'a str)>) -> Part<'a> {
    Part { id, sort, name: name.trim().into(), values }
}

/// Two names in one, without a lonely comma.
fn both(a: &str, b: &str) -> String {
    let names: Vec<_> = [a.trim(), b.trim()].into_iter().filter(|n| !n.is_empty()).collect();
    names.join(", ")
}

pub fn customer_parts(c: &Customer) -> Vec<Part<'_>> {
    use Field as F;
    let mut all = vec![part(0, F::Name, "", vec![(F::Name, &c.name), (F::Address, &c.address)])];
    all.extend(c.contacts.iter().map(|p| {
        let values = vec![
            (F::Name, p.name.as_str()),
            (F::Role, &p.role),
            (F::Phone, &p.phone),
            (F::Email, &p.email),
        ];
        part(p.id, F::Contact, &p.name, values)
    }));
    all
}

pub fn profile_parts(p: &Profile) -> Vec<Part<'_>> {
    use Field as F;
    let remote = &p.network.remote;
    let root = vec![
        (F::Installed, p.installed.as_str()),
        (F::Installer, &p.installer),
        (F::Warranty, &p.warranty),
        (F::Notes, &p.notes),
        (F::RemoteWay, &remote.way),
        (F::RemoteHost, &remote.host),
        (F::RemoteUser, &remote.user),
        (F::RemotePassword, &remote.password),
    ];
    let mut all = vec![part(0, F::Profile, "", root)];
    for l in &p.lines {
        let values = vec![
            (F::Name, l.name.as_str()),
            (F::Provider, &l.provider),
            (F::Contract, &l.contract),
            (F::Support, &l.support),
            (F::Plan, &l.plan),
            (F::Way, &l.way),
            (F::Vlan, &l.vlan),
            (F::User, &l.user),
            (F::Password, &l.password),
            (F::StaticAddress, &l.address),
            (F::Gateway, &l.gateway),
            (F::Dns, &l.dns),
            (F::Notes, &l.notes),
        ];
        let name = if l.name.trim().is_empty() { &l.provider } else { &l.name };
        all.push(part(l.id, F::Line, name, values));
    }
    for i in &p.items {
        let values = vec![
            (F::Name, i.name.as_str()),
            (F::Kind, &i.kind),
            (F::Model, &i.model),
            (F::Serial, &i.serial),
            (F::Mac, &i.mac),
            (F::Place, &i.place),
            (F::Address, &i.address),
            (F::Web, &i.web),
            (F::Notes, &i.notes),
        ];
        all.push(part(i.id, F::Item, &i.name, values));
        for a in &i.accounts {
            let values = vec![
                (F::Label, a.label.as_str()),
                (F::User, &a.user),
                (F::Password, &a.password),
            ];
            let label = if a.label.trim().is_empty() { &a.user } else { &a.label };
            all.push(part(a.id, F::Account, &both(&i.name, label), values));
        }
    }
    for w in &p.network.wifi {
        let values = vec![
            (F::Name, w.name.as_str()),
            (F::Password, &w.password),
            (F::Security, &w.security),
            (F::Vlan, &w.vlan),
        ];
        all.push(part(w.id, F::Wifi, &w.name, values));
    }
    for d in &p.network.dhcp {
        let values = vec![(F::Vlan, d.vlan.as_str()), (F::Range, &d.range)];
        all.push(part(d.id, F::Dhcp, &d.vlan, values));
    }
    for f in &p.network.forwards {
        let values = vec![(F::Outside, f.outside.as_str()), (F::Inside, &f.inside)];
        all.push(part(f.id, F::Forward, &f.outside, values));
    }
    all.extend(p.files.iter().map(|f| part(f.id, F::File, &f.name, vec![(F::Name, &f.name)])));
    all
}

fn change(time: i64, field: Field, item: &str, before: &str, after: &str) -> Change {
    let (before, after) = (Secret::from(before), Secret::from(after));
    Change { time, field: field as u32, item: item.into(), before, after }
}

/// Everything that is different, in the order of the parts.
fn compare(before: &[Part], after: &[Part], now: i64) -> Vec<Change> {
    let find = |all: &[Part]| -> HashMap<(u64, Field), usize> {
        all.iter().enumerate().map(|(i, p)| ((p.id, p.sort), i)).collect()
    };
    let (old, new) = (find(before), find(after));
    let mut all = vec![];
    for part in after {
        let Some(was) = old.get(&(part.id, part.sort)).map(|i| &before[*i]) else {
            all.push(change(now, part.sort, &part.name, "", &part.name));
            continue;
        };
        for ((field, a), (_, b)) in was.values.iter().zip(&part.values) {
            if a.trim() != b.trim() {
                all.push(change(now, *field, &part.name, a, b));
            }
        }
    }
    for part in before.iter().filter(|p| !new.contains_key(&(p.id, p.sort))) {
        all.push(change(now, part.sort, &part.name, &part.name, ""));
        // Its passwords may still be needed.
        let secrets = part.values.iter().filter(|(f, v)| f.is_secret() && !v.is_empty());
        all.extend(secrets.map(|(field, v)| change(now, *field, &part.name, v, "")));
    }
    all
}

/// Writes what is different from the version before into the history of the new one.
pub fn note(before: Option<&Customer>, after: &mut Customer, now: i64) {
    after.changed = now;
    if let Some(before) = before {
        let mut new = compare(&customer_parts(before), &customer_parts(after), now);
        new.append(&mut after.history);
        after.history = new;
    }
    for profile in &mut after.profiles {
        let mut new = match before.and_then(|b| b.profile(profile.id)) {
            Some(was) => compare(&profile_parts(was), &profile_parts(profile), now),
            None => vec![change(now, Field::Profile, "", "", &profile.name)],
        };
        new.append(&mut profile.history);
        profile.history = new;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::model::{Account, Contact, Item, Wifi};

    fn customer() -> Customer {
        let mut c = Customer::new("Công ty Mẫu");
        let mut p = Profile::new(1, "Văn phòng");
        let password: Secret = "cu-1".into();
        let user = "admin".into();
        let account = Account { id: 5, user, password: password.clone(), ..Account::default() };
        p.items.push(Item { id: 4, name: "GW".into(), accounts: vec![account], ..Item::default() });
        p.network.wifi.push(Wifi { id: 6, name: "Mẫu".into(), password, ..Wifi::default() });
        c.profiles.push(p);
        c
    }

    fn lines(all: &[Change]) -> Vec<(Field, &str, &str, &str)> {
        let field = |c: &Change| Field::from_code(c.field).unwrap();
        all.iter().map(|c| (field(c), &*c.item, &**c.before, &**c.after)).collect()
    }

    #[test]
    fn old_passwords_stay() {
        let before = customer();
        let mut after = before.clone();
        after.profiles[0].items[0].accounts[0].password = "moi-2".into();
        after.profiles[0].items[0].name = "GW-1".into();
        after.profiles[0].network.wifi.clear();
        note(Some(&before), &mut after, 100);
        let expected = [
            (Field::Name, "GW-1", "GW", "GW-1"),
            (Field::Password, "GW-1, admin", "cu-1", "moi-2"),
            (Field::Wifi, "Mẫu", "Mẫu", ""),
            (Field::Password, "Mẫu", "cu-1", ""),
        ];
        assert_eq!(lines(&after.profiles[0].history), expected);
        assert_eq!((after.changed, after.history.len()), (100, 0));

        // The newest comes first, and saving without a change adds nothing.
        let mut again = after.clone();
        again.profiles[0].installer = "Tổ 1".into();
        again.contacts.push(Contact { id: 9, name: "Lan".into(), ..Contact::default() });
        note(Some(&after), &mut again, 200);
        assert_eq!(lines(&again.profiles[0].history)[0], (Field::Installer, "", "", "Tổ 1"));
        assert_eq!(again.profiles[0].history.len(), 5);
        assert_eq!(lines(&again.history), [(Field::Contact, "Lan", "", "Lan")]);
        let mut same = again.clone();
        note(Some(&again), &mut same, 300);
        assert_eq!(same.profiles, again.profiles);
    }

    #[test]
    fn a_new_profile_is_one_line() {
        let mut new = customer();
        note(None, &mut new, 1);
        assert_eq!(lines(&new.profiles[0].history), [(Field::Profile, "", "", "Văn phòng")]);
    }

    #[test]
    fn codes_are_kept() {
        for code in 0..100 {
            if let Some(field) = Field::from_code(code) {
                assert_eq!(field as u32, code);
            }
        }
    }
}
