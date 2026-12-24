//! A notice of Windows with buttons.
//!
//! It is made of objects of the Windows Runtime. The only crate with their declarations is large,
//! so the few functions that are needed are called by their place in the table of each object.
//! These places are part of the interface and never change.

use crate::i18n::tr;
use crate::{icons, logo, png, wide};
use bsip_core::store::Notice;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// The name of this app for Windows.
pub const APP_ID: &str = "BSIPScanner";
/// Links that the buttons open start with this.
pub const SCHEME: &str = "bsip-scanner";

const DOCUMENT_IO: GUID = GUID::from_u128(0x6CD0E74E_EE65_4489_9EBF_CA43E87BA637);
const DOCUMENT: GUID = GUID::from_u128(0xF7F3A506_1E87_42D6_BCFB_B8C809FA5494);
const MANAGER: GUID = GUID::from_u128(0x50AC103F_D235_4598_BBEF_98FE4D1A3AD4);
const FACTORY: GUID = GUID::from_u128(0x04124B20_82C6_4229_B109_FD9ED4662B53);

type Object = *mut c_void;
type Text = *mut c_void;

/// The functions of `combase.dll` that are used.
struct Runtime {
    start: unsafe extern "system" fn(i32) -> HRESULT,
    make_text: unsafe extern "system" fn(*const u16, u32, *mut Text) -> HRESULT,
    free_text: unsafe extern "system" fn(Text) -> HRESULT,
    activate: unsafe extern "system" fn(Text, *mut Object) -> HRESULT,
    factory: unsafe extern "system" fn(Text, *const GUID, *mut Object) -> HRESULT,
}

fn runtime() -> Option<&'static Runtime> {
    static RUNTIME: OnceLock<Option<Runtime>> = OnceLock::new();
    let load = || {
        // SAFETY: a library of Windows itself; the names end with 0, and each function has the
        // type of its documentation.
        unsafe {
            let name = wide("combase.dll");
            let library =
                LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let find = |name: &[u8]| GetProcAddress(library, name.as_ptr());
            use std::mem::transmute;
            Some(Runtime {
                start: transmute::<_, unsafe extern "system" fn(i32) -> HRESULT>(find(
                    b"RoInitialize\0",
                )?),
                make_text: transmute::<
                    _,
                    unsafe extern "system" fn(*const u16, u32, *mut Text) -> HRESULT,
                >(find(b"WindowsCreateString\0")?),
                free_text: transmute::<_, unsafe extern "system" fn(Text) -> HRESULT>(find(
                    b"WindowsDeleteString\0",
                )?),
                activate: transmute::<
                    _,
                    unsafe extern "system" fn(Text, *mut Object) -> HRESULT,
                >(find(b"RoActivateInstance\0")?),
                factory: transmute::<
                    _,
                    unsafe extern "system" fn(Text, *const GUID, *mut Object) -> HRESULT,
                >(find(b"RoGetActivationFactory\0")?),
            })
        }
    };
    RUNTIME.get_or_init(load).as_ref()
}

fn check(code: HRESULT) -> Result<(), HRESULT> {
    if code < 0 {
        Err(code)
    } else {
        Ok(())
    }
}

struct Owned(Object);

impl Owned {
    /// SAFETY: `T` is the type of the function at this place of the table of the object.
    unsafe fn function<T: Copy>(&self, place: usize) -> T {
        let table = *self.0.cast::<*const *const c_void>();
        std::mem::transmute_copy(&*table.add(place))
    }

    fn as_a(&self, id: &GUID) -> Result<Owned, HRESULT> {
        let mut out = null_mut();
        // SAFETY: the first function of every object is `QueryInterface`.
        unsafe {
            let query: unsafe extern "system" fn(Object, *const GUID, *mut Object) -> HRESULT =
                self.function(0);
            check(query(self.0, id, &mut out))?;
        }
        Ok(Owned(out))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the third function of every object is `Release`, and this one is owned.
        unsafe {
            let release: unsafe extern "system" fn(Object) -> u32 = self.function(2);
            release(self.0);
        }
    }
}

struct Name<'a>(Text, &'a Runtime);

impl<'a> Name<'a> {
    fn new(runtime: &'a Runtime, text: &str) -> Result<Self, HRESULT> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut out = null_mut();
        // SAFETY: the length is that of the text, which is copied.
        check(unsafe { (runtime.make_text)(units.as_ptr(), units.len() as u32, &mut out) })?;
        Ok(Self(out, runtime))
    }
}

impl Drop for Name<'_> {
    fn drop(&mut self) {
        // SAFETY: made by `new` and freed once.
        unsafe { (self.1.free_text)(self.0) };
    }
}

fn factory(runtime: &Runtime, class: &str, id: &GUID) -> Result<Owned, HRESULT> {
    let class = Name::new(runtime, class)?;
    let mut out = null_mut();
    // SAFETY: the class and the id live during the call.
    check(unsafe { (runtime.factory)(class.0, id, &mut out) })?;
    Ok(Owned(out))
}

/// The notifier of this app, and the notice that it can show.
fn make(runtime: &Runtime, xml: &str) -> Result<(Owned, Owned), HRESULT> {
    // SAFETY: a second call on a thread changes nothing. Every object lives until the end of the
    // function, and the numbers are the places in the tables of the interfaces asked for before.
    unsafe {
        (runtime.start)(0);
        let class = Name::new(runtime, "Windows.Data.Xml.Dom.XmlDocument")?;
        let mut raw = null_mut();
        check((runtime.activate)(class.0, &mut raw))?;
        let document = Owned(raw);
        let io = document.as_a(&DOCUMENT_IO)?;
        let text = Name::new(runtime, xml)?;
        let load: unsafe extern "system" fn(Object, Text) -> HRESULT = io.function(6);
        check(load(io.0, text.0))?;

        let makes = "Windows.UI.Notifications.ToastNotification";
        let makes = factory(runtime, makes, &FACTORY)?;
        let document = document.as_a(&DOCUMENT)?;
        let create: unsafe extern "system" fn(Object, Object, *mut Object) -> HRESULT =
            makes.function(6);
        let mut raw = null_mut();
        check(create(makes.0, document.0, &mut raw))?;
        let toast = Owned(raw);

        let manager = "Windows.UI.Notifications.ToastNotificationManager";
        let manager = factory(runtime, manager, &MANAGER)?;
        let app = Name::new(runtime, APP_ID)?;
        let with_id: unsafe extern "system" fn(Object, Text, *mut Object) -> HRESULT =
            manager.function(7);
        let mut raw = null_mut();
        check(with_id(manager.0, app.0, &mut raw))?;
        Ok((Owned(raw), toast))
    }
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&apos;",
            // Names come from the network, and XML does not take these.
            c if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// What a link of a notice asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// Open the window at this screen.
    Monitor,
    Changes,
    Silence,
}

impl Wish {
    const ALL: [Wish; 3] = [Wish::Monitor, Wish::Changes, Wish::Silence];

    pub fn code(self) -> &'static str {
        match self {
            Wish::Monitor => "monitor",
            Wish::Changes => "changes",
            Wish::Silence => "silence",
        }
    }

    fn link(self, word: &str) -> String {
        format!("{SCHEME}:{}/{word}", self.code())
    }

    /// Any web page can open such a link, so it counts only with the word that our own notices
    /// carry.
    pub fn from_link(link: &str, word: &str) -> Option<Self> {
        let rest = link.strip_prefix(SCHEME)?.strip_prefix(':')?;
        let (code, given) = rest.trim_end_matches('/').split_once('/')?;
        let is_ours = !word.is_empty() && given == word;
        Self::ALL.into_iter().find(|w| is_ours && w.code() == code)
    }
}

fn xml(notice: &Notice, word: &str, picture: Option<&Path>) -> String {
    let is_outage = notice.topic == super::watch::OUTAGES || notice.look == "summary";
    let see = if is_outage { Wish::Monitor } else { Wish::Changes };
    let button = |label: &str, wish: Wish| {
        format!(
            r#"<action content="{}" activationType="protocol" arguments="{}"/>"#,
            escape(label),
            escape(&wish.link(word))
        )
    };
    let mut buttons = button(tr("Xem", "Show"), see);
    if notice.look == "lost" {
        buttons += &button(tr("Tắt báo 1 giờ", "Silent for 1 hour"), Wish::Silence);
    }
    let picture = picture.map_or_else(String::new, |p| {
        let path = p.to_string_lossy().replace('\\', "/");
        format!(r#"<image placement="appLogoOverride" src="file:///{}"/>"#, escape(&path))
    });
    format!(
        concat!(
            r#"<toast launch="{}" activationType="protocol"><visual>"#,
            r#"<binding template="ToastGeneric"><text>{}</text><text>{}</text>{}</binding>"#,
            r#"</visual><actions>{}</actions></toast>"#
        ),
        escape(&see.link(word)),
        escape(&notice.title),
        escape(&notice.body),
        picture,
        buttons
    )
}

/// The picture for a kind of notice, painted once into `folder`.
fn picture(folder: &Path, look: &str) -> Option<PathBuf> {
    let (icon, back, front) = match look {
        "lost" => (icons::UNPLUG, 0xFFE3E7, 0xC0183A),
        "back" => (icons::CHECK, 0xDCF7E9, 0x0B7A47),
        "slow" => (icons::CLOCK, 0xFFF0D4, 0x8F4E00),
        "new" => (icons::UNKNOWN, 0xFFF0D4, 0x8F4E00),
        _ => (icons::CALENDAR, 0xEEEAFF, 0x3A28C9),
    };
    let rgb = |v: u32| [(v >> 16) as u8, (v >> 8) as u8, v as u8];
    let path = folder.join(format!("notice-{look}.png"));
    if !path.exists() {
        std::fs::create_dir_all(folder).ok()?;
        png::write(&path, 96, 96, &logo::paint_with(96, icon, rgb(back), rgb(front))).ok()?;
    }
    Some(path)
}

/// The picture of the app for the list of notices.
pub fn app_picture(folder: &Path) -> Option<PathBuf> {
    let path = folder.join("notice-app.png");
    if !path.exists() {
        std::fs::create_dir_all(folder).ok()?;
        png::write(&path, 64, 64, &logo::paint(64)).ok()?;
    }
    Some(path)
}

/// Shows it. False when Windows cannot; when the user turned notices off, nothing is wrong.
pub fn show(notice: &Notice, word: &str, folder: &Path) -> bool {
    let Some(runtime) = runtime() else { return false };
    let picture = picture(folder, &notice.look);
    let Ok((notifier, toast)) = make(runtime, &xml(notice, word, picture.as_deref())) else {
        return false;
    };
    // SAFETY: the seventh function of the notifier is `Show`.
    unsafe {
        let show: unsafe extern "system" fn(Object, Object) -> HRESULT = notifier.function(6);
        check(show(notifier.0, toast.0)).is_ok()
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn notice() -> Notice {
        Notice {
            title: "<NAS> & \"co\" \u{1}".into(),
            body: "Văn phòng chính. Không trả lời từ 15:48.".into(),
            topic: super::super::watch::OUTAGES.into(),
            look: "lost".into(),
            ..Notice::default()
        }
    }

    /// Makes the notice but does not show it.
    #[test]
    fn windows_understands_the_notice() {
        crate::i18n::set_english(false);
        let folder = std::env::temp_dir().join(format!("bsip-toast-{}", std::process::id()));
        let picture = picture(&folder, "lost").unwrap();
        let text = xml(&notice(), "abc123", Some(&picture));
        assert!(text.contains("&lt;NAS&gt; &amp; &quot;co&quot;  <"), "{text}");
        assert!(text.contains("bsip-scanner:silence/abc123"));
        let made = make(runtime().unwrap(), &text).map(|_| ());
        let broken = make(runtime().unwrap(), "<toast>").map(|_| ());
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(made, Ok(()));
        assert!(broken.is_err());
    }

    #[test]
    fn links_need_the_word() {
        let of = |link: &str| Wish::from_link(link, "abc123");
        assert_eq!(of("bsip-scanner:silence/abc123"), Some(Wish::Silence));
        assert_eq!(of("bsip-scanner:monitor/abc123/"), Some(Wish::Monitor));
        for bad in ["bsip-scanner:silence", "bsip-scanner:silence/", "bsip-scanner:silence/abc",
            "other:silence/abc123", "bsip-scanner:format/abc123", ""] {
            assert_eq!(of(bad), None, "{bad}");
        }
        assert_eq!(Wish::from_link("bsip-scanner:silence/", ""), None);
    }
}
