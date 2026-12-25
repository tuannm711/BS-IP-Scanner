//! The part of DNS needed to ask for the name of an address, over DNS and over mDNS, and for the
//! services that a device offers over mDNS.

use crate::identify::{Clue, Field};
use crate::text::clean;
use std::net::Ipv4Addr;

const PTR: u16 = 12;
const TXT: u16 = 16;

/// Services whose name or description tells what a device is.
const SERVICES: [&str; 17] = [
    "_ipp._tcp",
    "_printer._tcp",
    "_pdl-datastream._tcp",
    "_airplay._tcp",
    "_raop._tcp",
    "_googlecast._tcp",
    "_hap._tcp",
    "_smb._tcp",
    "_http._tcp",
    "_workstation._tcp",
    "_qdiscover._tcp",
    "_sonos._tcp",
    "_apple-mobdev2._tcp",
    "_companion-link._tcp",
    "_androidtvremote2._tcp",
    "_esphomelib._tcp",
    "_shelly._tcp",
];
/// How many services of one device are asked for their description.
const MAX_INSTANCES: usize = 8;

/// The parts of a name. A part may hold dots and spaces.
type Labels = Vec<Vec<u8>>;

/// Asks for the name of `ip`. `unicast_reply` sets the mDNS bit that asks for a direct answer.
pub fn ptr_query(id: u16, ip: Ipv4Addr, unicast_reply: bool) -> Vec<u8> {
    let recursion = if unicast_reply { 0 } else { 1 };
    let mut out = vec![(id >> 8) as u8, id as u8, recursion, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    let [a, b, c, d] = ip.octets();
    for label in format!("{d}.{c}.{b}.{a}.in-addr.arpa").split('.') {
        out.push(label.len() as u8);
        out.extend(label.as_bytes());
    }
    out.extend([0, 0, PTR as u8, if unicast_reply { 0x80 } else { 0 }, 1]);
    out
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

/// Reads a name and returns it with the position after it. Follows at most 16 pointers, so a
/// packet whose pointers form a circle ends as an error.
fn labels_at(data: &[u8], mut at: usize) -> Option<(Labels, usize)> {
    let (mut out, mut total, mut after, mut jumps) = (Labels::new(), 0, None, 0);
    loop {
        let len = *data.get(at)? as usize;
        match len {
            0 => return Some((out, after.unwrap_or(at + 1))),
            1..=63 => {
                out.push(data.get(at + 1..at + 1 + len)?.to_vec());
                total += 1 + len;
                if total > 255 {
                    return None;
                }
                at += 1 + len;
            }
            0xC0.. => {
                jumps += 1;
                if jumps > 16 {
                    return None;
                }
                after.get_or_insert(at + 2);
                at = usize::from(u16_at(data, at)? & 0x3FFF);
            }
            _ => return None,
        }
    }
}

fn name_at(data: &[u8], at: usize) -> Option<(String, usize)> {
    let (labels, after) = labels_at(data, at)?;
    Some((String::from_utf8_lossy(&labels.join(&b'.')).into_owned(), after))
}

/// The first name in a reply to [`ptr_query`] with the same `id`.
pub fn ptr_answer(data: &[u8], id: u16) -> Option<String> {
    let is_reply = data.get(2)? & 0x80 != 0;
    if u16_at(data, 0)? != id || !is_reply {
        return None;
    }
    let (questions, answers) = (u16_at(data, 4)?, u16_at(data, 6)?);
    let mut at = 12;
    for _ in 0..questions {
        at = name_at(data, at)?.1 + 4;
    }
    for _ in 0..answers {
        let start = name_at(data, at)?.1;
        let (kind, len) = (u16_at(data, start)?, usize::from(u16_at(data, start + 8)?));
        let body = start + 10;
        data.get(body..body + len)?;
        if kind == PTR {
            let name = name_at(data, body)?.0;
            return clean(name.trim_end_matches(".local"));
        }
        at = body + len;
    }
    None
}

fn labels(name: &str) -> Labels {
    name.split('.').map(|part| part.as_bytes().to_vec()).collect()
}

fn mdns_query(questions: &[(Labels, u16)]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 0, 0, questions.len() as u8, 0, 0, 0, 0, 0, 0];
    for (name, kind) in questions {
        for label in name {
            out.push(label.len() as u8);
            out.extend(label);
        }
        // The highest bit of the class asks for a direct answer.
        out.extend([0, (kind >> 8) as u8, *kind as u8, 0x80, 1]);
    }
    out
}

/// Asks which of the known services a device offers.
pub fn services_query() -> Vec<u8> {
    let name = |service: &&str| (labels(&format!("{service}.local")), PTR);
    mdns_query(&SERVICES.iter().map(name).collect::<Vec<_>>())
}

struct Record {
    name: Labels,
    kind: u16,
    body: std::ops::Range<usize>,
}

/// Every record of an mDNS answer, up to the first damaged one.
fn records(data: &[u8]) -> Vec<Record> {
    let mut out = vec![];
    let mut read = || {
        if data.get(2)? & 0x80 == 0 {
            return None;
        }
        let count = |at| u16_at(data, at).map(usize::from);
        let mut at = 12;
        for _ in 0..count(4)? {
            at = labels_at(data, at)?.1 + 4;
        }
        for _ in 0..count(6)? + count(8)? + count(10)? {
            let (name, start) = labels_at(data, at)?;
            let (kind, len) = (u16_at(data, start)?, usize::from(u16_at(data, start + 8)?));
            let body = start + 10..start + 10 + len;
            data.get(body.clone())?;
            at = body.end;
            out.push(Record { name, kind, body });
        }
        Some(())
    };
    read();
    out
}

/// The service in a name such as `Printer 1._ipp._tcp.local`.
fn service_of(name: &Labels) -> Option<String> {
    let [.., service, protocol, local] = &name[..] else { return None };
    let text = |label: &Vec<u8>| String::from_utf8_lossy(label).to_ascii_lowercase();
    (text(local) == "local").then(|| format!("{}.{}", text(service), text(protocol)))
}

/// The entries `key=value` of a description, without empty ones.
fn entries(mut body: &[u8]) -> Vec<(String, String)> {
    let mut out = vec![];
    while let Some((len, rest)) = body.split_first() {
        let Some(entry) = rest.get(..usize::from(*len)) else { break };
        body = &rest[entry.len()..];
        if let Some((key, value)) = String::from_utf8_lossy(entry).split_once('=') {
            if !value.trim().is_empty() {
                out.push((key.to_ascii_lowercase(), value.to_string()));
            }
        }
    }
    out
}

/// What a description says. The same key means different things in different services.
fn described(service: &str, body: &[u8]) -> Vec<Clue> {
    use Field::*;
    let mut entries = entries(body);
    let fields: &[(&str, Field)] = match service {
        "_ipp._tcp" | "_printer._tcp" | "_pdl-datastream._tcp" => &[("ty", MdnsPrinter)],
        "_device-info._tcp" => &[("model", MdnsModel)],
        "_airplay._tcp" => {
            &[("model", MdnsModel), ("manufacturer", MdnsMaker), ("serialnumber", MdnsSerial)]
        }
        "_raop._tcp" => &[("am", MdnsModel)],
        "_googlecast._tcp" => &[("md", MdnsModel), ("fn", MdnsName)],
        "_hap._tcp" => &[("md", MdnsModel), ("ci", MdnsCategory)],
        // Synology describes itself here.
        "_http._tcp" if entries.iter().any(|(key, _)| key == "vendor") => {
            &[("vendor", MdnsMaker), ("model", MdnsModel), ("serial", MdnsSerial)]
        }
        "_qdiscover._tcp" => {
            // QNAP puts everything into one entry: accessType=http,model=…,displayModel=…
            let all: Vec<String> = entries.iter().map(|(k, v)| format!("{k}={v}")).collect();
            let parts = all.iter().flat_map(|entry| entry.split(','));
            entries = parts
                .filter_map(|part| part.split_once('='))
                .map(|(key, value)| (key.to_ascii_lowercase(), value.to_string()))
                .collect();
            match entries.iter().any(|(key, _)| key == "displaymodel") {
                true => &[("displaymodel", MdnsModel), ("fwver", MdnsFirmware)],
                false => &[("model", MdnsModel), ("fwver", MdnsFirmware)],
            }
        }
        _ => &[],
    };
    let clue = |(key, field): &(&str, Field)| {
        let (_, value) = entries.iter().find(|(k, _)| k == key)?;
        Clue::new(*field, value)
    };
    fields.iter().filter_map(clue).collect()
}

/// Clues in an mDNS answer.
pub fn mdns_clues(data: &[u8]) -> Vec<Clue> {
    let mut out = vec![];
    for record in records(data) {
        let Some(service) = service_of(&record.name) else { continue };
        match record.kind {
            PTR if SERVICES.contains(&service.as_str()) => {
                out.extend(Clue::new(Field::MdnsService, &service));
            }
            TXT => out.extend(described(&service, &data[record.body])),
            _ => {}
        }
    }
    out
}

/// Asks for the descriptions of the services in an answer, and for the model of the device.
/// Nothing when no service was offered.
pub fn describe_query(data: &[u8]) -> Option<Vec<u8>> {
    let mut questions: Vec<(Labels, u16)> = vec![];
    for record in records(data).into_iter().filter(|r| r.kind == PTR) {
        let Some((name, _)) = labels_at(data, record.body.start) else { continue };
        let Some(service) = service_of(&name) else { continue };
        if name.len() != 4 || !SERVICES.contains(&service.as_str()) {
            continue;
        }
        let model = [&name[..1], &labels("_device-info._tcp.local")[..]].concat();
        for question in [(name, TXT), (model, TXT)] {
            if questions.len() < MAX_INSTANCES && !questions.contains(&question) {
                questions.push(question);
            }
        }
    }
    (!questions.is_empty()).then(|| mdns_query(&questions))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &Labels, kind: u16, body: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        for label in name {
            out.push(label.len() as u8);
            out.extend(label);
        }
        out.extend([0, 0, kind as u8, 0x80, 1, 0, 0, 0, 120, 0, body.len() as u8]);
        out.extend(body);
        out
    }

    fn answer(records: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![0, 0, 0x84, 0, 0, 0, 0, records.len() as u8, 0, 0, 0, 0];
        out.extend(records.concat());
        out
    }

    fn wire(name: &Labels) -> Vec<u8> {
        let mut out = vec![];
        for label in name {
            out.push(label.len() as u8);
            out.extend(label);
        }
        out.push(0);
        out
    }

    fn txt(entries: &[&str]) -> Vec<u8> {
        entries.iter().flat_map(|e| [&[e.len() as u8], e.as_bytes()].concat()).collect()
    }

    fn texts(data: &[u8]) -> Vec<(&'static str, String)> {
        mdns_clues(data).into_iter().map(|c| (c.field.code(), c.text)).collect()
    }

    /// A name whose first part holds a dot, as printers have.
    fn instance() -> Labels {
        [vec![b"Phong 2.1 [A]".to_vec()], labels("_ipp._tcp.local")].concat()
    }

    #[test]
    fn a_printer_describes_itself() {
        let offer = record(&labels("_ipp._tcp.local"), PTR, &wire(&instance()));
        let about = txt(&["txtvers=1", "TY=HP LaserJet M404dn", "note="]);
        let about = record(&instance(), TXT, &about);
        let data = answer(&[offer, about]);
        let expected = [("mdns.service", "_ipp._tcp"), ("mdns.printer", "HP LaserJet M404dn")];
        assert_eq!(texts(&data), expected.map(|(f, t)| (f, t.to_string())));
        for end in 0..data.len() {
            mdns_clues(&data[..end]);
            describe_query(&data[..end]);
        }
    }

    #[test]
    fn descriptions_are_asked_by_the_whole_name() {
        let data = answer(&[record(&labels("_ipp._tcp.local"), PTR, &wire(&instance()))]);
        let query = describe_query(&data).unwrap();
        let (first, after) = labels_at(&query, 12).unwrap();
        assert_eq!(first, instance());
        let (second, _) = labels_at(&query, after + 4).unwrap();
        assert_eq!(second[0], b"Phong 2.1 [A]");
        assert_eq!(second[1], b"_device-info");
        assert_eq!(query[5], 2);
        assert!(describe_query(&answer(&[])).is_none());
        assert!(mdns_clues(&query).is_empty(), "a question is not an answer");
    }

    #[test]
    fn each_service_has_its_own_words() {
        let one = |service: &str, entries: &[&str]| {
            let name = [vec![b"x".to_vec()], labels(&format!("{service}.local"))].concat();
            texts(&answer(&[record(&name, TXT, &txt(entries))]))
        };
        let nas = ["vendor=Synology", "model=DS923+", "serial=X1"];
        assert_eq!(one("_http._tcp", &nas)[1], ("mdns.model", "DS923+".into()));
        assert!(one("_http._tcp", &["model=x"]).is_empty());
        let qnap = ["accessType=https,accessPort=443,model=TS-X53D,displayModel=TS-253D,fwVer=5.1"];
        let expected = [("mdns.model", "TS-253D"), ("mdns.firmware", "5.1")];
        assert_eq!(one("_qdiscover._tcp", &qnap), expected.map(|(f, t)| (f, t.to_string())));
        assert_eq!(one("_hap._tcp", &["ci=5", "md=Lamp"]).len(), 2);
        assert!(one("_smb._tcp", &["model=x"]).is_empty());
    }

    #[test]
    fn the_question_fits_into_one_packet() {
        let query = services_query();
        assert!(query.len() < 1200 && query[5] as usize == SERVICES.len());
        assert!(records(&query).is_empty());
    }
}
