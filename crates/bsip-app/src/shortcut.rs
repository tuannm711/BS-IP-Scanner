//! A shortcut in the Start menu or on the desktop.

use crate::com::{check, Object, Owned};
use crate::wide;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::core::{GUID, HRESULT, PCWSTR};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};

const SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
const LINK: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
const FILE: GUID = GUID::from_u128(0x0000010B_0000_0000_C000_000000000046);
/// Places in the tables of `IShellLinkW` and `IPersistFile`.
const SET_DESCRIPTION: usize = 7;
const SET_FOLDER: usize = 9;
const SET_PATH: usize = 20;
const SAVE: usize = 6;

/// Writes the file `at`, which starts `exe`.
pub fn write(at: &Path, exe: &Path, about: &str) -> std::io::Result<()> {
    // SAFETY: what was begun on this thread is ended on it, after every object is gone.
    let done = unsafe {
        let begun = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let done = make(at, exe, about);
        if begun {
            CoUninitialize();
        }
        done
    };
    done.map_err(std::io::Error::from_raw_os_error)
}

fn make(at: &Path, exe: &Path, about: &str) -> Result<(), HRESULT> {
    type SetText = unsafe extern "system" fn(Object, PCWSTR) -> HRESULT;
    type Save = unsafe extern "system" fn(Object, PCWSTR, i32) -> HRESULT;
    let mut raw = null_mut();
    // SAFETY: the ids are those of the interfaces that the places belong to, and every text ends
    // with 0 and lives during its call.
    unsafe {
        check(CoCreateInstance(&SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &LINK, &mut raw))?;
        let link = Owned(raw);
        let set = |place: usize, text: &str| {
            check(link.function::<SetText>(place)(link.0, wide(text).as_ptr()))
        };
        set(SET_PATH, &exe.to_string_lossy())?;
        set(SET_FOLDER, &exe.parent().unwrap_or(exe).to_string_lossy())?;
        set(SET_DESCRIPTION, about)?;
        let file = link.as_a(&FILE)?;
        let at = wide(&at.to_string_lossy());
        check(file.function::<Save>(SAVE)(file.0, at.as_ptr(), 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_names_its_program() {
        let folder = std::env::temp_dir().join(format!("bsip-link-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (at, exe) = (folder.join("Đường tắt.lnk"), folder.join("A program.exe"));
        std::fs::write(&exe, b"x").unwrap();
        write(&at, &exe, "About it").unwrap();
        let bytes = std::fs::read(&at).unwrap();
        // The size of the head and the id that every shortcut starts with.
        assert_eq!(bytes[..8], [0x4C, 0, 0, 0, 1, 0x14, 2, 0]);
        let has = |text: &str| {
            let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            bytes.windows(text.len()).any(|w| w == text)
        };
        assert!(has("A program.exe") && has("About it"));
        assert!(write(&folder.join("no such folder").join("a.lnk"), &exe, "").is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
