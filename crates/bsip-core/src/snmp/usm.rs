//! The security of version 3 (RFC 3414, 3826 and 7860): who asks, signatures and encryption.

use super::ber::{element, integer, sequence, Reader, OCTETS, SEQUENCE};
use super::packet::{answer, Answer};
use crate::win::crypt::{aes_cfb, hash, hmac, Hash};
use zeroize::Zeroizing;

const V3: i64 = 3;
/// We can read answers of this size.
pub const MOST: i64 = 8_192;
const USER_SECURITY: i64 = 3;
const SIGNED: u8 = 1;
const ENCRYPTED: u8 = 2;
const REPORTABLE: u8 = 4;

/// The passwords made into keys for one device.
pub struct Keys {
    pub hash: Hash,
    pub auth: Zeroizing<Vec<u8>>,
    /// Without it nothing is encrypted.
    pub privacy: Option<Zeroizing<[u8; 16]>>,
}

/// How many bytes of a signature are sent.
fn signature_size(hash: Hash) -> usize {
    match hash {
        Hash::Md5 | Hash::Sha1 => 12,
        Hash::Sha256 => 24,
        Hash::Sha512 => 48,
    }
}

/// Makes a password into the key for the device with this engine id.
pub fn key(kind: Hash, password: &str, engine: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    if password.is_empty() {
        return None;
    }
    // One megabyte of the password again and again, as the standard says.
    let long = password.bytes().cycle().take(1_048_576).collect::<Vec<u8>>();
    let first = Zeroizing::new(hash(kind, &Zeroizing::new(long))?);
    let mixed = Zeroizing::new([first.as_slice(), engine, first.as_slice()].concat());
    hash(kind, &mixed).map(Zeroizing::new)
}

/// What the device says about itself in every message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Engine {
    pub id: Vec<u8>,
    pub boots: i64,
    pub time: i64,
}

/// Writes a message. `salt` must never be the same twice with one key.
pub fn write(
    (id, salt): (i32, u64),
    engine: &Engine,
    user: &str,
    keys: Option<&Keys>,
    context: &str,
    question: Vec<u8>,
) -> Option<Vec<u8>> {
    let scoped = sequence(
        SEQUENCE,
        &[element(OCTETS, &engine.id), element(OCTETS, context.as_bytes()), question],
    );
    let mut flags = REPORTABLE;
    let (mut data, mut salted) = (scoped, vec![]);
    if let Some(keys) = keys {
        flags |= SIGNED;
        if let Some(privacy) = &keys.privacy {
            flags |= ENCRYPTED;
            salted = salt.to_be_bytes().to_vec();
            aes_cfb(privacy, iv(engine, &salted)?, &mut data, true)?;
            data = element(OCTETS, &data);
        }
    }
    let blank = vec![0; keys.map_or(0, |k| signature_size(k.hash))];
    let security = |signature: &[u8]| {
        let parts = [
            element(OCTETS, &engine.id),
            integer(engine.boots),
            integer(engine.time),
            element(OCTETS, user.as_bytes()),
            element(OCTETS, signature),
            element(OCTETS, &salted),
        ];
        element(OCTETS, &sequence(SEQUENCE, &parts))
    };
    let head = [integer(id.into()), integer(MOST), element(OCTETS, &[flags]),
        integer(USER_SECURITY)];
    let head = sequence(SEQUENCE, &head);
    let whole = |signature: &[u8]| {
        sequence(SEQUENCE, &[integer(V3), head.clone(), security(signature), data.clone()])
    };
    let message = whole(&blank);
    // The signature is over the message with zeros in its place.
    let Some(keys) = keys else { return Some(message) };
    let signature = hmac(keys.hash, &keys.auth, &message)?;
    Some(whole(&signature[..blank.len()]))
}

fn iv(engine: &Engine, salt: &[u8]) -> Option<[u8; 16]> {
    let boots = u32::try_from(engine.boots).ok()?.to_be_bytes();
    let time = u32::try_from(engine.time).ok()?.to_be_bytes();
    [&boots[..], &time[..], salt].concat().try_into().ok()
}

pub struct Message {
    pub id: i64,
    pub engine: Engine,
    /// The signature is there and right.
    pub signed: bool,
    pub encrypted: bool,
    pub answer: Answer,
}

/// Reads a message. One with a wrong signature, or one that cannot be decrypted, is None.
pub fn read(message: &[u8], user: &str, keys: Option<&Keys>) -> Option<Message> {
    let mut r = Reader(message).inside(SEQUENCE)?;
    if r.integer()? != V3 {
        return None;
    }
    let mut head = r.inside(SEQUENCE)?;
    let (id, _) = (head.integer()?, head.integer()?);
    let flags = *head.expect(OCTETS)?.first()?;
    if head.integer()? != USER_SECURITY {
        return None;
    }
    let mut security = Reader(r.expect(OCTETS)?).inside(SEQUENCE)?;
    let engine = Engine {
        id: security.expect(OCTETS)?.to_vec(),
        boots: security.integer()?,
        time: security.integer()?,
    };
    let name = security.expect(OCTETS)?;
    let (signature, salt) = (security.expect(OCTETS)?, security.expect(OCTETS)?);
    let signed = flags & SIGNED != 0;
    if signed {
        let keys = keys.filter(|k| signature.len() == signature_size(k.hash))?;
        if name != user.as_bytes() {
            return None;
        }
        let at = signature.as_ptr() as usize - message.as_ptr() as usize;
        let mut blank = message.to_vec();
        blank[at..at + signature.len()].fill(0);
        let right = hmac(keys.hash, &keys.auth, &blank)?;
        // Every byte is compared, so that the time tells nothing.
        if right.iter().zip(signature).fold(0, |bad, (a, b)| bad | (a ^ b)) != 0 {
            return None;
        }
    }
    let encrypted = flags & ENCRYPTED != 0;
    let plain;
    let mut scoped = if encrypted {
        let privacy = keys.filter(|_| signed)?.privacy.as_ref()?;
        let mut data = r.expect(OCTETS)?.to_vec();
        aes_cfb(privacy, iv(&engine, salt)?, &mut data, false)?;
        plain = data;
        Reader(&plain).inside(SEQUENCE)?
    } else {
        r.inside(SEQUENCE)?
    };
    let _ = (scoped.expect(OCTETS)?, scoped.expect(OCTETS)?);
    Some(Message { id, engine, signed, encrypted, answer: answer(&mut scoped)? })
}

#[cfg(test)]
mod tests {
    use super::super::ber::Oid;
    use super::super::packet::{question, Ask, RESPONSE};
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn keys_agree_with_the_examples_of_the_standard() {
        // RFC 3414, A.3.
        let engine = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];
        let md5 = key(Hash::Md5, "maplesyrup", &engine).unwrap();
        assert_eq!(hex(&md5), "526f5eed9fcce26f8964c2930787d82b");
        let sha = key(Hash::Sha1, "maplesyrup", &engine).unwrap();
        assert_eq!(hex(&sha), "6695febc9288e36282235fc7151f128497b38f3f");
        assert!(key(Hash::Sha1, "", &engine).is_none());
    }

    fn keys(privacy: bool) -> Keys {
        let auth = key(Hash::Sha256, "a long password", &[1, 2, 3, 4, 5]).unwrap();
        let privacy = privacy.then(|| Zeroizing::new([7; 16]));
        Keys { hash: Hash::Sha256, auth, privacy }
    }

    /// An answer made from a question by changing its tag.
    fn reply(keys: Option<&Keys>) -> Vec<u8> {
        let engine = Engine { id: vec![1, 2, 3, 4, 5], boots: 3, time: 4_000 };
        let mut question = question(Ask::Get, 77, &[Oid::new(&[1, 3, 6, 1])]);
        question[0] = RESPONSE;
        write((5, 9), &engine, "bsip-doc", keys, "", question).unwrap()
    }

    #[test]
    fn a_message_comes_back_and_no_byte_of_it_can_be_changed() {
        for privacy in [false, true] {
            let keys = keys(privacy);
            let message = reply(Some(&keys));
            let back = read(&message, "bsip-doc", Some(&keys)).unwrap();
            assert_eq!((back.id, back.answer.id, back.signed), (5, 77, true));
            assert_eq!((back.encrypted, back.engine.time), (privacy, 4_000));
            for i in 0..message.len() {
                let mut other = message.clone();
                other[i] ^= 0x10;
                let read = read(&other, "bsip-doc", Some(&keys));
                assert!(read.is_none_or(|m| !m.signed), "byte {i}");
            }
            for end in 0..message.len() {
                assert!(read(&message[..end], "bsip-doc", Some(&keys)).is_none());
            }
        }
    }

    #[test]
    fn nothing_is_signed_without_a_key() {
        let message = reply(None);
        let back = read(&message, "bsip-doc", Some(&keys(true))).unwrap();
        assert!(!back.signed && !back.encrypted);
        assert!(read(&reply(Some(&keys(false))), "bsip-doc", None).is_none());
    }
}
