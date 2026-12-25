//! One search over all customers. Passwords are never searched: the result would show that one
//! matches.

use super::history::{customer_parts, profile_parts, Field, Part};
use super::model::Customer;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub customer: u64,
    /// None for the customer itself and its contacts.
    pub profile: Option<u64>,
    pub sort: Field,
    pub id: u64,
    pub name: String,
    /// The value that matched, when it is not the name.
    pub value: String,
}

/// Small letters; a MAC address is also found when it is typed with other separators.
fn has(text: &str, search: &str, digits: &str) -> bool {
    text.to_lowercase().contains(search) || !digits.is_empty() && plain(text).contains(digits)
}

fn plain(text: &str) -> String {
    text.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase()
}

/// The typed MAC address without separators, or nothing when it is not one.
fn as_mac(search: &str) -> String {
    let allowed = |c: char| c.is_ascii_hexdigit() || ":-.".contains(c);
    let groups = search.contains([':', '-']) && search.chars().all(allowed);
    let digits = plain(search);
    if groups && digits.len() >= 6 { digits } else { String::new() }
}

pub fn search(customers: &[Customer], text: &str) -> Vec<Hit> {
    let search = text.trim().to_lowercase();
    if search.is_empty() {
        return vec![];
    }
    let digits = as_mac(&search);
    let mut hits = vec![];
    for customer in customers {
        let mut look = |profile: Option<u64>, parts: Vec<Part>| {
            for part in parts {
                let mut shown = part.values.iter().filter(|(field, _)| !field.is_secret());
                let mac = |f: &Field| if *f == Field::Mac { digits.as_str() } else { "" };
                let Some((_, value)) = shown.find(|(f, v)| has(v, &search, mac(f))) else {
                    continue;
                };
                let value = if value.trim() == part.name { "" } else { value.trim() };
                let (sort, id, name) = (part.sort, part.id, part.name.clone());
                let value = value.to_string();
                hits.push(Hit { customer: customer.id, profile, sort, id, name, value });
            }
        };
        look(None, customer_parts(customer));
        for profile in &customer.profiles {
            if has(&profile.name, &search, "") {
                let values = vec![(Field::Name, profile.name.as_str())];
                let name = profile.name.clone();
                look(Some(profile.id), vec![Part { id: 0, sort: Field::Profile, name, values }]);
            }
            look(Some(profile.id), profile_parts(profile));
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::model::{Contact, Item, Profile, Wifi};

    fn customers() -> Vec<Customer> {
        let mut a = Customer::new("Công ty Mẫu");
        let phone = "0900 000 001".into();
        a.contacts.push(Contact { id: 2, name: "Lan".into(), phone, ..Contact::default() });
        let mut p = Profile::new(1, "Văn phòng");
        let mac = "00:1D:AA:4F:12:08".into();
        let address = "192.168.1.1".into();
        p.items.push(Item { id: 3, name: "GW".into(), mac, address, ..Item::default() });
        let password = "mat-khau-rieng".into();
        p.network.wifi.push(Wifi { id: 4, name: "Mẫu".into(), password, ..Wifi::default() });
        a.profiles.push(p);
        vec![a, Customer::new("Nhà hàng Sông")]
    }

    fn names(text: &str) -> Vec<(Field, String, String)> {
        search(&customers(), text).into_iter().map(|h| (h.sort, h.name, h.value)).collect()
    }

    #[test]
    fn everything_but_passwords_is_found() {
        let one = |sort, name: &str, value: &str| vec![(sort, name.to_string(), value.to_string())];
        assert_eq!(names("192.168.1.1"), one(Field::Item, "GW", "192.168.1.1"));
        assert_eq!(names("001d-aa4f"), one(Field::Item, "GW", "00:1D:AA:4F:12:08"));
        assert_eq!(names("lan"), one(Field::Contact, "Lan", ""));
        assert_eq!(names("0900"), one(Field::Contact, "Lan", "0900 000 001"));
        assert_eq!(names("văn"), one(Field::Profile, "Văn phòng", ""));
        assert_eq!(names("SÔNG"), one(Field::Name, "", "Nhà hàng Sông"));
        assert_eq!(names("mẫu").len(), 2);
        assert!(names("mat-khau").is_empty() && names("rieng").is_empty());
        assert!(names("  ").is_empty() && names("HD-9999").is_empty());
    }
}
