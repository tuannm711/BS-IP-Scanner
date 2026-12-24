//! The part of DNS needed to ask for the name of an address, over DNS and over mDNS.

use crate::text::clean;
use std::net::Ipv4Addr;

const PTR: u16 = 12;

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
fn name_at(data: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut out, mut after, mut jumps) = (Vec::new(), None, 0);
    loop {
        let len = *data.get(at)? as usize;
        match len {
            0 => {
                let name = String::from_utf8_lossy(&out).into_owned();
                return Some((name, after.unwrap_or(at + 1)));
            }
            1..=63 => {
                if !out.is_empty() {
                    out.push(b'.');
                }
                out.extend(data.get(at + 1..at + 1 + len)?);
                if out.len() > 255 {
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
