//! Attached files while another program shows them. Only then a copy without encryption exists.

use crate::wide;
use bsip_core::profile::new_id;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Larger files are refused.
pub const MAX_SIZE: u64 = 50 * 1024 * 1024;

/// One folder for each running program, so that tests do not disturb each other.
pub fn folder() -> PathBuf {
    let name = if cfg!(test) { format!("-test-{}", std::process::id()) } else { String::new() };
    std::env::temp_dir().join(format!("BS IP Scanner{name}"))
}

/// Two threads must not write a copy and delete all of them at the same time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Deletes all copies. A file that another program still holds is tried again the next time.
pub fn remove_all() {
    remove_from(&folder());
}

fn remove_from(folder: &Path) {
    let _one = ONE_AT_A_TIME.lock();
    let Ok(copies) = std::fs::read_dir(folder) else { return };
    for copy in copies.flatten() {
        let _ = std::fs::remove_dir_all(copy.path());
    }
    let _ = std::fs::remove_dir(folder);
}

/// A name that Windows accepts, without any folder in it.
pub fn safe_name(name: &str) -> String {
    let allowed = |c: &char| !"\\/:*?\"<>|".contains(*c) && !c.is_control();
    let name: String = name.chars().filter(allowed).take(150).collect();
    let name = name.trim().trim_end_matches('.').to_string();
    if name.is_empty() { "file".into() } else { name }
}

/// Programs, scripts and links are kept but never started.
pub fn may_open(name: &str) -> bool {
    use windows_sys::Win32::UI::Shell::AssocIsDangerous;
    const NEVER: [&str; 24] = [
        "bat", "chm", "cmd", "com", "cpl", "exe", "hta", "inf", "jar", "js", "jse", "lnk", "msc",
        "msi", "ps1", "psm1", "py", "reg", "scf", "scr", "url", "vbe", "vbs", "wsf",
    ];
    let name = safe_name(name);
    let Some(kind) = Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase())
    else {
        return false;
    };
    // SAFETY: the string ends with 0 and lives until the call returns.
    let dangerous = unsafe { AssocIsDangerous(wide(&format!(".{kind}")).as_ptr()) } != 0;
    !dangerous && !NEVER.contains(&kind.as_str())
}

fn write_copy(folder: &Path, name: &str, content: &[u8]) -> io::Result<PathBuf> {
    let _one = ONE_AT_A_TIME.lock();
    let folder = folder.join(format!("{:016x}", new_id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(safe_name(name));
    std::fs::write(&path, content)?;
    // Changes in the copy would be lost, so programs should ask for another name.
    let mut rights = std::fs::metadata(&path)?.permissions();
    rights.set_readonly(true);
    std::fs::set_permissions(&path, rights)?;
    Ok(path)
}

/// Writes a copy and opens it with the program that Windows has for it.
pub fn open(name: &str, content: &[u8]) -> io::Result<()> {
    if !may_open(name) {
        return Err(io::Error::other("this kind of file is not opened"));
    }
    show(&write_copy(&folder(), name, content)?)
}

pub fn show(path: &Path) -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if cfg!(test) {
        return Ok(());
    }
    let (verb, path) = (wide("open"), wide(&path.to_string_lossy()));
    let null = std::ptr::null();
    // SAFETY: the strings end with 0 and live until the call returns.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), path.as_ptr(), null, null, SW_SHOWNORMAL)
    };
    // By its description a value above 32 means that it worked.
    if code as isize > 32 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// `182 KB`, `4,2 MB`, `12 MB`.
pub fn size_text(size: u64) -> String {
    match size {
        0..1_000 => format!("{size} B"),
        1_000..1_000_000 => format!("{} KB", size.div_ceil(1_000)),
        1_000_000..9_950_000 => format!("{} MB", crate::i18n::decimal(size as f32 / 1e6)),
        _ => format!("{:.0} MB", size as f32 / 1e6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_not_opened() {
        for name in ["a.exe", "a.BAT", "b.pdf.js", "x.lnk", "x.hta", "noend", "a.exe. ", "x.ps1"] {
            assert!(!may_open(name), "{name}");
        }
        for name in ["so-do.png", "Biên bản.pdf", "router.cfg", "a.txt"] {
            assert!(may_open(name), "{name}");
        }
    }

    #[test]
    fn a_name_never_leaves_its_folder() {
        assert_eq!(safe_name("..\\..\\a/b:c.txt"), "....abc.txt");
        assert_eq!(safe_name(" ... "), "file");
        // Other tests delete everything in the usual folder.
        let own = folder().with_extension("name");
        let path = write_copy(&own, "..\\..\\sơ đồ.txt", b"x").unwrap();
        assert!(path.starts_with(&own) && path.exists());
        remove_from(&own);
        assert!(!path.exists(), "also when it is read-only");
    }

    #[test]
    fn sizes_are_short() {
        let texts = [900, 182_000, 4_200_000].map(size_text);
        assert_eq!(texts, ["900 B", "182 KB", "4,2 MB"]);
    }
}
