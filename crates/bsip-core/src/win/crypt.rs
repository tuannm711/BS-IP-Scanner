//! Hashes, AES and signatures, all done by Windows (CNG).

use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Cryptography::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hash {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Hash {
    pub fn size(self) -> usize {
        match self {
            Hash::Md5 => 16,
            Hash::Sha1 => 20,
            Hash::Sha256 => 32,
            Hash::Sha512 => 64,
        }
    }

    /// Without and with a key.
    fn handles(self) -> (BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE) {
        match self {
            Hash::Md5 => (BCRYPT_MD5_ALG_HANDLE, BCRYPT_HMAC_MD5_ALG_HANDLE),
            Hash::Sha1 => (BCRYPT_SHA1_ALG_HANDLE, BCRYPT_HMAC_SHA1_ALG_HANDLE),
            Hash::Sha256 => (BCRYPT_SHA256_ALG_HANDLE, BCRYPT_HMAC_SHA256_ALG_HANDLE),
            Hash::Sha512 => (BCRYPT_SHA512_ALG_HANDLE, BCRYPT_HMAC_SHA512_ALG_HANDLE),
        }
    }
}

fn run(handle: BCRYPT_ALG_HANDLE, size: usize, key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0; size];
    let (key_len, len) = (u32::try_from(key.len()).ok()?, u32::try_from(data.len()).ok()?);
    let key = if key.is_empty() { null() } else { key.as_ptr() };
    // SAFETY: the pointers and lengths belong together, and `out` has the size of the hash.
    let status = unsafe {
        BCryptHash(handle, key, key_len, data.as_ptr(), len, out.as_mut_ptr(), size as u32)
    };
    (status == 0).then_some(out)
}

pub fn hash(kind: Hash, data: &[u8]) -> Option<Vec<u8>> {
    run(kind.handles().0, kind.size(), &[], data)
}

pub fn hmac(kind: Hash, key: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    run(kind.handles().1, kind.size(), key, data)
}

struct Key(BCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from Windows and is closed once.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

/// AES-128 as a stream (CFB, 128 bits), in place. The same block cipher direction serves both.
pub fn aes_cfb(key: &[u8; 16], iv: [u8; 16], data: &mut [u8], encrypt: bool) -> Option<()> {
    let mut raw = null_mut();
    // SAFETY: Windows copies the key; the handle is closed by `Key`.
    let status = unsafe {
        let aes = BCRYPT_AES_ECB_ALG_HANDLE;
        BCryptGenerateSymmetricKey(aes, &mut raw, null_mut(), 0, key.as_ptr(), 16, 0)
    };
    if status != 0 {
        return None;
    }
    let (cipher, mut last) = (Key(raw), iv);
    for part in data.chunks_mut(16) {
        let (mut mask, mut got) = ([0u8; 16], 0);
        // SAFETY: input and output are 16 bytes each, one block.
        let status = unsafe {
            let out = mask.as_mut_ptr();
            BCryptEncrypt(
                cipher.0, last.as_ptr(), 16, null(), null_mut(), 0, out, 16, &mut got, 0,
            )
        };
        if status != 0 || got != 16 {
            return None;
        }
        for (i, byte) in part.iter_mut().enumerate() {
            let before = *byte;
            *byte ^= mask[i];
            last[i] = if encrypt { *byte } else { before };
        }
    }
    Some(())
}

const P256: BCRYPT_ALG_HANDLE = BCRYPT_ECDSA_P256_ALG_HANDLE;
/// Magic number, length of a number, then the numbers.
const HEAD: usize = 8;

/// Is this signature (ECDSA P-256 over SHA-256, two numbers of 32 bytes) one of the public key?
pub fn is_signed(public: &[u8; 64], message: &[u8], signature: &[u8]) -> bool {
    let Some(digest) = hash(Hash::Sha256, message) else { return false };
    if signature.len() != 64 {
        return false;
    }
    let mut blob = Vec::with_capacity(HEAD + 64);
    blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    blob.extend(32u32.to_le_bytes());
    blob.extend(public);
    let (mut raw, len) = (null_mut(), blob.len() as u32);
    // SAFETY: the blob has the form that Windows documents, and every length is that of its
    // pointer.
    unsafe {
        let kind = BCRYPT_ECCPUBLIC_BLOB;
        if BCryptImportKeyPair(P256, null_mut(), kind, &mut raw, blob.as_ptr(), len, 0) != 0 {
            return false;
        }
        let key = Key(raw);
        BCryptVerifySignature(key.0, null(), digest.as_ptr(), 32, signature.as_ptr(), 64, 0) == 0
    }
}

/// A key that signs, for tests. It lives only as long as this value.
pub struct Signer(Key);

// SAFETY: a key handle of BCrypt belongs to the process, not to a thread.
unsafe impl Send for Signer {}

impl Signer {
    pub fn new() -> Option<Self> {
        let mut raw = null_mut();
        // SAFETY: the handle is closed by `Key`.
        unsafe {
            if BCryptGenerateKeyPair(P256, &mut raw, 256, 0) != 0 {
                return None;
            }
            let key = Key(raw);
            (BCryptFinalizeKeyPair(key.0, 0) == 0).then_some(Self(key))
        }
    }

    pub fn public(&self) -> Option<[u8; 64]> {
        let (mut blob, mut got) = ([0u8; HEAD + 64], 0);
        // SAFETY: the buffer has the size of such a blob.
        let status = unsafe {
            let (kind, len) = (BCRYPT_ECCPUBLIC_BLOB, blob.len() as u32);
            BCryptExportKey(self.0 .0, null_mut(), kind, blob.as_mut_ptr(), len, &mut got, 0)
        };
        (status == 0 && got as usize == blob.len()).then(|| blob[HEAD..].try_into().ok()).flatten()
    }

    pub fn sign(&self, message: &[u8]) -> Option<Vec<u8>> {
        let digest = hash(Hash::Sha256, message)?;
        let (mut out, mut got) = (vec![0u8; 64], 0);
        // SAFETY: a signature of this kind has 64 bytes.
        let status = unsafe {
            let (from, to) = (digest.as_ptr(), out.as_mut_ptr());
            BCryptSignHash(self.0 .0, null(), from, 32, to, 64, &mut got, 0)
        };
        (status == 0 && got == 64).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn hashes_agree_with_known_ones() {
        let of = |kind, text: &str| hex(&hash(kind, text.as_bytes()).unwrap());
        assert_eq!(of(Hash::Md5, "abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(of(Hash::Sha1, "abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        let sha256 = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(of(Hash::Sha256, "abc"), sha256);
        assert!(of(Hash::Sha512, "abc").starts_with("ddaf35a193617abacc417349ae204131"));
        // RFC 4231, case 2.
        let mac = hmac(Hash::Sha256, b"Jefe", b"what do ya want for nothing?").unwrap();
        assert!(hex(&mac).starts_with("5bdcc146bf60754e6a042426089575c7"));
    }

    #[test]
    fn aes_agrees_with_the_example_of_nist() {
        // SP 800-38A, F.3.13, the first two blocks.
        let bytes = |text: &str| -> Vec<u8> {
            (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
                .collect()
        };
        let key = bytes("2b7e151628aed2a6abf7158809cf4f3c").try_into().unwrap();
        let iv: [u8; 16] = bytes("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let plain = "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51";
        let mut data = bytes(plain);
        aes_cfb(&key, iv, &mut data, true).unwrap();
        assert_eq!(hex(&data), "3b3fd92eb72dad20333449f8e83cfb4ac8a64537a0b3a93fcde3cdad9f1ce58b");
        aes_cfb(&key, iv, &mut data, false).unwrap();
        assert_eq!(hex(&data), plain);
    }

    #[test]
    fn a_signature_fits_one_message_and_one_key() {
        let (signer, other) = (Signer::new().unwrap(), Signer::new().unwrap());
        let signature = signer.sign(b"0.2.0").unwrap();
        let public = signer.public().unwrap();
        assert!(is_signed(&public, b"0.2.0", &signature));
        assert!(!is_signed(&public, b"0.2.1", &signature));
        assert!(!is_signed(&other.public().unwrap(), b"0.2.0", &signature));
        assert!(!is_signed(&public, b"0.2.0", &signature[..63]));
        assert!(!is_signed(&[0; 64], b"0.2.0", &signature));
    }
}
