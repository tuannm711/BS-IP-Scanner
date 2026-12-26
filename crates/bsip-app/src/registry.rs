//! The part of the registry that belongs to the user.

use crate::wide;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};

/// Writes a text. Without a name it is the value of the key itself.
pub fn write(key: &str, name: Option<&str>, value: &str) -> io::Result<()> {
    let bytes: Vec<u8> = wide(value).into_iter().flat_map(u16::to_le_bytes).collect();
    set(key, name, REG_SZ, &bytes)
}

pub fn write_number(key: &str, name: &str, value: u32) -> io::Result<()> {
    set(key, Some(name), REG_DWORD, &value.to_le_bytes())
}

fn set(key: &str, name: Option<&str>, kind: REG_VALUE_TYPE, bytes: &[u8]) -> io::Result<()> {
    let (key, name) = (wide(key), name.map(wide));
    let mut open: HKEY = null_mut();
    // SAFETY: texts end with 0, the length is in bytes, and the key is closed.
    let error = unsafe {
        let made = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut open,
            null_mut(),
        );
        if made != 0 {
            made
        } else {
            let name = name.as_ref().map_or(null(), |n| n.as_ptr());
            let set = RegSetValueExW(open, name, 0, kind, bytes.as_ptr(), bytes.len() as u32);
            RegCloseKey(open);
            set
        }
    };
    if error == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error as i32))
    }
}

/// Deletes a key with everything in it. What is not there needs no deleting.
pub fn delete(key: &str) {
    // SAFETY: the text ends with 0.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) };
}

pub fn delete_value(key: &str, name: &str) {
    // SAFETY: both texts end with 0.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
}
