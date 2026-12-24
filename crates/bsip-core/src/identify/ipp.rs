//! The question that every IPP printer answers: which model it is.

use super::{Clue, Field};
use std::net::Ipv4Addr;

pub const PATH: &str = "/ipp/print";
pub const CONTENT_TYPE: &str = "application/ipp";

const MODEL: &str = "printer-make-and-model";
const FIRMWARE: &str = "printer-firmware-string-version";

/// Get-Printer-Attributes. It reads and prints nothing.
pub fn request(ip: Ipv4Addr) -> Vec<u8> {
    // Version 1.1, operation 0x000B, request 1, then the operation attributes.
    let mut out = vec![1, 1, 0, 0x0B, 0, 0, 0, 1, 1];
    let mut add = |tag: u8, name: &str, value: &str| {
        out.push(tag);
        for text in [name, value] {
            out.extend((text.len() as u16).to_be_bytes());
            out.extend(text.as_bytes());
        }
    };
    add(0x47, "attributes-charset", "utf-8");
    add(0x48, "attributes-natural-language", "en");
    add(0x45, "printer-uri", &format!("ipp://{ip}:631{PATH}"));
    add(0x44, "requested-attributes", MODEL);
    add(0x44, "", FIRMWARE);
    out.push(3);
    out
}

fn part<'a>(data: &'a [u8], at: &mut usize) -> Option<&'a [u8]> {
    let len = usize::from(u16::from_be_bytes([*data.get(*at)?, *data.get(*at + 1)?]));
    let part = data.get(*at + 2..*at + 2 + len)?;
    *at += 2 + len;
    Some(part)
}

pub fn answer(data: &[u8]) -> Vec<Clue> {
    let mut out = vec![];
    // Every successful status is below 0x0100.
    if data.first().is_none_or(|v| !(1..=2).contains(v)) || data.get(2) != Some(&0) {
        return out;
    }
    let mut at = 8;
    while let Some(tag) = data.get(at) {
        at += 1;
        if *tag == 3 {
            break;
        }
        if *tag < 0x10 {
            continue;
        }
        let Some(name) = part(data, &mut at) else { break };
        let Some(value) = part(data, &mut at) else { break };
        let field = match std::str::from_utf8(name) {
            Ok(MODEL) => Field::IppModel,
            Ok(FIRMWARE) => Field::IppFirmware,
            _ => continue,
        };
        out.extend(Clue::new(field, &String::from_utf8_lossy(value)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_printer_tells_its_model() {
        let mut data = vec![1, 1, 0, 0, 0, 0, 0, 1, 1];
        let mut add = |tag: u8, name: &str, value: &str| {
            data.push(tag);
            data.extend([0, name.len() as u8]);
            data.extend(name.bytes());
            data.extend([0, value.len() as u8]);
            data.extend(value.bytes());
        };
        add(0x47, "attributes-charset", "utf-8");
        add(0x41, MODEL, "HP LaserJet M404dn");
        add(0x41, FIRMWARE, "20230101");
        data.push(3);
        let clues = answer(&data);
        assert_eq!(clues[0], Clue { field: Field::IppModel, text: "HP LaserJet M404dn".into() });
        assert_eq!(clues[1].text, "20230101");
        for end in 0..data.len() {
            answer(&data[..end]);
        }
        data[2] = 4;
        assert!(answer(&data).is_empty(), "an error says nothing");
    }

    #[test]
    fn the_question_can_be_read_by_the_same_rules() {
        let text = request(Ipv4Addr::new(10, 0, 0, 5));
        assert_eq!(text.last(), Some(&3));
        assert!(text.windows(29).any(|w| w == b"ipp://10.0.0.5:631/ipp/print\x44"));
    }
}
