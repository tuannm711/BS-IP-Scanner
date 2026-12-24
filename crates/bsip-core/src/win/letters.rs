//! One way of writing a letter. Vietnamese keyboards make "ậ" as one letter or as three.

use windows_sys::Win32::Globalization::{NormalizeString, NormalizationC};
use zeroize::Zeroizing;

/// The text with composed letters (Unicode NFC). Text that is not valid stays as it is.
pub fn composed(text: &str) -> Zeroizing<String> {
    let unchanged = Zeroizing::new(text.to_string());
    let from = Zeroizing::new(text.encode_utf16().collect::<Vec<_>>());
    let Ok(n) = i32::try_from(from.len()) else { return unchanged };
    if text.is_ascii() || n == 0 {
        return unchanged;
    }
    // Composing never makes a text longer than three times its length.
    let mut to = Zeroizing::new(vec![0u16; from.len() * 3 + 8]);
    // SAFETY: both pointers are valid for the lengths that are given.
    let done = unsafe {
        NormalizeString(NormalizationC, from.as_ptr(), n, to.as_mut_ptr(), to.len() as i32)
    };
    let done = usize::try_from(done).ok().filter(|n| *n > 0 && *n <= to.len());
    match done.map(|n| String::from_utf16(&to[..n])) {
        Some(Ok(text)) => Zeroizing::new(text),
        _ => unchanged,
    }
}
