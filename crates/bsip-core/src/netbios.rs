//! NetBIOS node status: the computer name and MAC address of Windows and Samba machines.

use crate::mac::Mac;
use crate::text::clean;

/// Asks a computer for all its names (RFC 1002, 4.2.17).
pub fn status_query(id: u16) -> Vec<u8> {
    let mut out = vec![(id >> 8) as u8, id as u8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20];
    // "*" and 15 zero bytes, each half byte written as a letter from A.
    out.extend(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    out.extend([0, 0, 0x21, 0, 1]);
    out
}

/// Computer name and MAC address from a reply to [`status_query`] with the same `id`.
pub fn status_answer(data: &[u8], id: u16) -> Option<(Option<String>, Option<Mac>)> {
    let is_reply = data.get(2)? & 0x80 != 0;
    if data.get(..2)? != id.to_be_bytes() || !is_reply {
        return None;
    }
    // Header 12, name 34, type and class 4, time to live 4, length 2.
    let count = usize::from(*data.get(56)?);
    let names = data.get(57..57 + count * 18)?;
    let name = names.chunks(18).find_map(|entry| {
        let group = entry[16] & 0x80 != 0;
        let computer = entry[15] == 0 && !group;
        computer.then(|| clean(&String::from_utf8_lossy(&entry[..15]))).flatten()
    });
    let mac = data
        .get(57 + count * 18..63 + count * 18)
        .and_then(|m| Mac::from_device(m.try_into().ok()?));
    Some((name, mac))
}
