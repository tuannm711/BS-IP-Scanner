//! The token of the Telegram bot, encrypted by Windows for this computer. The service runs as
//! another user than the window, so the key is that of the computer; the rights of the data folder
//! keep other users away.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_LOCAL_MACHINE, CRYPTPROTECT_UI_FORBIDDEN,
    CRYPT_INTEGER_BLOB,
};
use zeroize::{Zeroize, Zeroizing};

/// Only for this purpose: another program that uses the same key gets nothing.
const PURPOSE: &[u8] = b"BS IP Scanner, Telegram";
const FLAGS: u32 = CRYPTPROTECT_LOCAL_MACHINE | CRYPTPROTECT_UI_FORBIDDEN;

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }
}

/// SAFETY: `out` was filled by a successful call.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
    let copy = Zeroizing::new(data.to_vec());
    data.zeroize();
    LocalFree(out.pbData.cast());
    copy
}

/// Encrypted, as hexadecimal digits.
pub fn seal(text: &str) -> Option<String> {
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: the inputs live during the call and are not written to.
    let data = unsafe {
        let (data, purpose) = (blob(text.as_bytes()), blob(PURPOSE));
        if CryptProtectData(&data, null(), &purpose, null(), null(), FLAGS, &mut out) == 0 {
            return None;
        }
        take(out)
    };
    Some(data.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn reveal(sealed: &str) -> Option<Zeroizing<String>> {
    if sealed.is_empty() || !sealed.len().is_multiple_of(2) || !sealed.is_ascii() {
        return None;
    }
    let digits = |i| u8::from_str_radix(&sealed[i..i + 2], 16).ok();
    let sealed: Vec<u8> = (0..sealed.len()).step_by(2).map(digits).collect::<Option<_>>()?;
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: as above.
    let data = unsafe {
        let (data, purpose) = (blob(&sealed), blob(PURPOSE));
        let ok =
            CryptUnprotectData(&data, null_mut(), &purpose, null(), null(), FLAGS, &mut out);
        if ok == 0 {
            return None;
        }
        take(out)
    };
    std::str::from_utf8(&data).ok().map(|t| Zeroizing::new(t.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_comes_back_and_is_not_readable() {
        let sealed = seal("123:not-a-real-token").unwrap();
        assert!(sealed.len() > 100 && sealed.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(reveal(&sealed).unwrap().as_str(), "123:not-a-real-token");
        let mut other = sealed.clone();
        let last = if other.pop() == Some('0') { '1' } else { '0' };
        other.push(last);
        for bad in [other.as_str(), "", "abc", "zz", "00ff", "ô"] {
            assert!(reveal(bad).is_none(), "{bad}");
        }
    }
}
