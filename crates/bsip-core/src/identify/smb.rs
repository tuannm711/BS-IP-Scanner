//! The start of an SMB2 connection. Windows names its version, computer and domain before anyone
//! logs in, and the connection ends there: no name or password is ever sent.

use super::{Clue, Field};
use std::io::{Read, Write};

const NTLM: &[u8; 8] = b"NTLMSSP\0";
const MAX_REPLY: usize = 64 * 1024;

/// Header of a command, with the length in front that SMB over TCP needs.
fn message(command: u16, number: u64, body: &[u8]) -> Vec<u8> {
    let mut out = ((64 + body.len()) as u32).to_be_bytes().to_vec();
    out.extend(b"\xFESMB");
    out.extend(64u16.to_le_bytes());
    out.extend([0; 6]);
    out.extend(command.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend([0; 8]);
    out.extend(number.to_le_bytes());
    out.extend([0; 32]);
    out.extend(body);
    out
}

fn negotiate() -> Vec<u8> {
    let dialects = [0x0202u16, 0x0210, 0x0300, 0x0302];
    let mut body = vec![36, 0, dialects.len() as u8, 0, 1, 0, 0, 0, 0, 0, 0, 0];
    body.extend(*b"BS IP Scanner id");
    body.extend([0; 8]);
    body.extend(dialects.iter().flat_map(|d| d.to_le_bytes()));
    message(0, 0, &body)
}

/// One element of the format that wraps the question.
fn wrap(tag: u8, inside: &[u8]) -> Vec<u8> {
    debug_assert!(inside.len() < 128);
    [&[tag, inside.len() as u8], inside].concat()
}

/// Asks for a challenge, which carries the version. It is never answered.
fn session_setup() -> Vec<u8> {
    let mut ntlm = NTLM.to_vec();
    ntlm.extend(1u32.to_le_bytes());
    // Unicode, target, NTLM, always sign, extended security, target info, version, 128, 56.
    ntlm.extend(0xA288_8205u32.to_le_bytes());
    ntlm.extend([0; 16]);
    ntlm.extend([10, 0, 0, 0, 0, 0, 0, 15]);
    let kinds = wrap(0xA0, &wrap(0x30, b"\x06\x0A\x2B\x06\x01\x04\x01\x82\x37\x02\x02\x0A"));
    let token = wrap(0xA2, &wrap(0x04, &ntlm));
    let inside = wrap(0xA0, &wrap(0x30, &[kinds, token].concat()));
    let blob = wrap(0x60, &[b"\x06\x06\x2B\x06\x01\x05\x05\x02".to_vec(), inside].concat());
    let mut body = vec![25, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    body.extend((64u16 + 24).to_le_bytes());
    body.extend((blob.len() as u16).to_le_bytes());
    body.extend([0; 8]);
    body.extend(blob);
    message(1, 1, &body)
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]).into())
}

fn utf16(data: &[u8]) -> String {
    let units: Vec<u16> = data.as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&units)
}

/// Reads the challenge. Samba, which many NAS use, sends the build number 0.
fn challenge(reply: &[u8]) -> Option<Vec<Clue>> {
    let at = reply.windows(8).position(|w| w == NTLM)?;
    let data = &reply[at..];
    if data.get(8..12)? != [2, 0, 0, 0] {
        return None;
    }
    let mut out = vec![];
    let flags = u32::from_le_bytes(data.get(20..24)?.try_into().ok()?);
    if let (true, Some(v)) = (flags & 0x0200_0000 != 0, data.get(48..56)) {
        let build = u16_at(v, 2)?;
        if build != 0 {
            let version = format!("{}.{}.{build}", v[0], v[1]);
            out.extend(Clue::new(Field::SmbVersion, &version));
        }
    }
    let (len, mut at) = (u16_at(data, 40)?, u16_at(data, 44)?);
    let info = data.get(..at + len)?;
    while let (Some(kind), Some(size)) = (u16_at(info, at), u16_at(info, at + 2)) {
        let Some(value) = info.get(at + 4..at + 4 + size) else { break };
        match kind {
            0 => break,
            1 => out.extend(Clue::new(Field::SmbName, &utf16(value))),
            4 => out.extend(Clue::new(Field::SmbDomain, &utf16(value))),
            _ => {}
        }
        at += 4 + size;
    }
    Some(out)
}

fn read(stream: &mut impl Read) -> Option<Vec<u8>> {
    let mut head = [0; 4];
    stream.read_exact(&mut head).ok()?;
    let len = u32::from_be_bytes([0, head[1], head[2], head[3]]) as usize;
    if head[0] != 0 || !(64..=MAX_REPLY).contains(&len) {
        return None;
    }
    let mut out = vec![0; len];
    stream.read_exact(&mut out).ok()?;
    out.starts_with(b"\xFESMB").then_some(out)
}

pub fn talk(stream: &mut (impl Read + Write)) -> Option<Vec<Clue>> {
    stream.write_all(&negotiate()).ok()?;
    read(stream)?;
    stream.write_all(&session_setup()).ok()?;
    challenge(&read(stream)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(build: u16) -> Vec<u8> {
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let mut info = vec![];
        for (kind, text) in [(2u16, "FIRMA"), (1, "PC-01"), (4, "firma.example")] {
            info.extend(kind.to_le_bytes());
            info.extend((wide(text).len() as u16).to_le_bytes());
            info.extend(wide(text));
        }
        info.extend([0; 4]);
        let mut out = b"\x60\x10wrapped".to_vec();
        out.extend(NTLM);
        out.extend([2, 0, 0, 0]);
        out.extend([0; 8]);
        out.extend(0xA289_8205u32.to_le_bytes());
        out.extend([7; 8]);
        out.extend([0; 8]);
        out.extend((info.len() as u16).to_le_bytes());
        out.extend((info.len() as u16).to_le_bytes());
        out.extend(56u32.to_le_bytes());
        out.extend([10, 0]);
        out.extend(build.to_le_bytes());
        out.extend([0, 0, 0, 15]);
        out.extend(info);
        out
    }

    fn texts(data: &[u8]) -> Vec<String> {
        challenge(data).unwrap_or_default().into_iter().map(|c| c.text).collect()
    }

    #[test]
    fn windows_names_its_version_and_samba_does_not() {
        assert_eq!(texts(&sample(20348)), ["10.0.20348", "PC-01", "firma.example"]);
        assert_eq!(texts(&sample(0)), ["PC-01", "firma.example"]);
    }

    #[test]
    fn damaged_answers_do_no_harm() {
        let data = sample(1);
        for end in 0..data.len() {
            challenge(&data[..end]);
        }
        for i in 0..data.len() {
            let mut data = data.clone();
            data[i] = 0xFF;
            challenge(&data);
        }
    }

    #[test]
    fn the_lengths_in_the_questions_are_right() {
        for m in [negotiate(), session_setup()] {
            assert_eq!(u32::from_be_bytes(m[..4].try_into().unwrap()) as usize, m.len() - 4);
        }
        let m = session_setup();
        let (at, len) = (u16_at(&m, 4 + 64 + 12).unwrap(), u16_at(&m, 4 + 64 + 14).unwrap());
        assert_eq!(4 + at + len, m.len());
        assert_eq!(m[4 + at], 0x60);
        assert_eq!(usize::from(m[4 + at + 1]) + 2, len);
    }
}
