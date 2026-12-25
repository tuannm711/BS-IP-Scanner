//! The file of known weaknesses: fetching it from the page of releases, taking it from a disk,
//! and opening it. What it means is in `bsip_core::security::known`.
//!
//! The file begins with five lines: `data`, its day, the size and the hash of the rest, and the
//! signature of these four. The rest is the compressed text. The same five lines lie beside it as
//! a small file, so that a look at the newest day does not need the big one. Nothing about the
//! network of the user is sent; the whole file is fetched, whatever is in the network.

use crate::update::{small, unhex, Shop, REPOSITORY};
use bsip_core::scan::StopFlag;
use bsip_core::security::known::{Known, TITLE};
use bsip_core::win::crypt::{hash, is_signed, Hash};
use bsip_core::win::WebError;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Next to the database, for the window as well as for the service.
const FILE: &str = "flaws.dat";
const ASSET: &str = "BSIPFlaws.dat";
const ABOUT: &str = "BSIPFlaws.txt";
/// The release with this tag is a "pre-release", so it is never the newest version of the app.
const TAG: &str = "data";
const HOST: &str = "github.com";
const LIMIT: u64 = 64 * 1024 * 1024;
/// Compressed text can grow without end.
const TEXT_LIMIT: usize = 256 * 1024 * 1024;
/// Seconds between two looks for a newer file.
pub const EVERY: i64 = 7 * 86_400;

/// Why there is no newer file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    NoAnswer,
    /// Nobody has published one yet.
    Nothing,
    Stopped,
    /// The signature, the size or the hash is wrong, or it is something else.
    Untrusted,
    /// The one on this computer is newer.
    Older,
    Other(String),
}

impl From<WebError> for Fault {
    fn from(e: WebError) -> Self {
        match e {
            WebError::Stopped => Self::Stopped,
            WebError::TooLong => Self::Untrusted,
            WebError::Status(404) => Self::Nothing,
            WebError::Io(e) => Self::Other(e.to_string()),
            WebError::NoAnswer | WebError::Status(_) => Self::NoAnswer,
        }
    }
}

/// The signed lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// Such as `2026-12-20`; compared as text.
    pub date: String,
    /// Bytes to fetch.
    pub size: u64,
    sha256: [u8; 32],
}

/// What the threads tell the window.
#[derive(Debug)]
pub enum News {
    /// The day of the file on this computer.
    Here(Option<String>),
    Checked(Result<About, Fault>),
    Loaded(u64),
    /// A new file is in place.
    Fetched(Result<(), Fault>),
}

impl About {
    /// Reads the first five lines, and returns what follows them.
    fn read<'a>(key: &[u8; 64], data: &'a [u8]) -> Option<(Self, &'a [u8])> {
        let mut ends = data.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1);
        let signed = ends.nth(3)?;
        let end = ends.next()?;
        // All of it is small, whatever comes later.
        if end > 1_000 {
            return None;
        }
        let signature: [u8; 64] = unhex(std::str::from_utf8(&data[signed..end]).ok()?)?;
        if !is_signed(key, &data[..signed], &signature) {
            return None;
        }
        let mut lines = std::str::from_utf8(&data[..signed]).ok()?.lines();
        if lines.next()? != TITLE {
            return None;
        }
        let date = lines.next().filter(|d| is_date(d))?.to_string();
        let size = lines.next()?.parse().ok().filter(|n| (1..=LIMIT).contains(n))?;
        Some((Self { date, size, sha256: unhex(lines.next()?)? }, &data[end..]))
    }
}

fn is_date(text: &str) -> bool {
    let form = |(i, b): (usize, u8)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() };
    text.len() == 10 && text.bytes().enumerate().all(form)
}

/// `20/12/2026`, as the user writes a day.
pub fn day(date: &str) -> String {
    date.rsplit('-').collect::<Vec<_>>().join("/")
}

/// Opens a file when it can be trusted.
fn open(key: &[u8; 64], data: &[u8]) -> Option<Known> {
    let (about, rest) = About::read(key, data)?;
    let is_whole = rest.len() as u64 == about.size
        && hash(Hash::Sha256, rest).is_some_and(|h| h == about.sha256);
    if !is_whole {
        return None;
    }
    let text = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(rest, TEXT_LIMIT).ok()?;
    Known::read(String::from_utf8(text).ok()?).filter(|k| k.date == about.date)
}

pub fn place(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The file of this computer. None without one, or when it was changed.
pub fn load(shop: &dyn Shop, folder: &Path) -> Option<Arc<Known>> {
    let data = std::fs::read(place(folder)).ok()?;
    open(&shop.key()?, &data).map(Arc::new)
}

/// Which one is the newest on the page of releases?
pub fn ask(shop: &dyn Shop) -> Result<About, Fault> {
    let path = format!("/{REPOSITORY}/releases/download/{TAG}/{ABOUT}");
    let text = small(shop, HOST, &path, &StopFlag::default())?;
    let key = shop.key().ok_or(Fault::Untrusted)?;
    About::read(&key, &text).map(|(about, _)| about).ok_or(Fault::Untrusted)
}

/// Fetches the newest one and puts it in place.
pub fn fetch(
    shop: &dyn Shop,
    folder: &Path,
    stop: &StopFlag,
    tell: impl Fn(u64),
) -> Result<(), Fault> {
    let path = format!("/{REPOSITORY}/releases/download/{TAG}/{ASSET}");
    let mut data = vec![];
    shop.get(HOST, &path, LIMIT + 1_000, stop, &mut |part| {
        data.extend_from_slice(part);
        tell(data.len() as u64);
        Ok(())
    })?;
    keep(shop, folder, &data)
}

/// Takes one that the user brought.
pub fn import(shop: &dyn Shop, folder: &Path, from: &Path) -> Result<(), Fault> {
    let other = |e: std::io::Error| Fault::Other(e.to_string());
    if std::fs::metadata(from).map_err(other)?.len() > LIMIT + 1_000 {
        return Err(Fault::Untrusted);
    }
    keep(shop, folder, &std::fs::read(from).map_err(other)?)
}

fn keep(shop: &dyn Shop, folder: &Path, data: &[u8]) -> Result<(), Fault> {
    let key = shop.key().ok_or(Fault::Untrusted)?;
    let new = open(&key, data).ok_or(Fault::Untrusted)?;
    // Somebody between GitHub and here could offer an old one, without the newest weaknesses.
    if load(shop, folder).is_some_and(|old| old.date > new.date) {
        return Err(Fault::Older);
    }
    let (place, half) = (place(folder), folder.join("flaws.new"));
    let written = std::fs::write(&half, data).and_then(|_| std::fs::rename(&half, place));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&half);
        Fault::Other(e.to_string())
    })
}

/// The database was moved to another folder: the file follows it.
pub fn follow(from: &Path, to: &Path) {
    let (from, to) = (place(from), place(to));
    if from != to && std::fs::copy(&from, to).is_ok() {
        let _ = std::fs::remove_file(from);
    }
}

#[cfg(debug_assertions)]
pub mod made_up {
    //! Files of an owner of their own, for tests and pictures.
    use super::*;
    use bsip_core::win::crypt::Signer;

    pub fn pack(signer: &Signer, text: &str) -> Vec<u8> {
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let rest = miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 9);
        let digest = hex(&hash(Hash::Sha256, &rest).unwrap());
        let date = text.lines().nth(1).unwrap();
        let about = format!("{TITLE}\n{date}\n{}\n{digest}\n", rest.len());
        let signature = hex(&signer.sign(about.as_bytes()).unwrap());
        [format!("{about}{signature}\n").into_bytes(), rest].concat()
    }

    /// The paths of both files on the page of releases, and what is in them.
    pub fn shelve(packed: &[u8]) -> [(String, Vec<u8>); 2] {
        let mut ends = packed.iter().enumerate().filter(|(_, b)| **b == b'\n');
        let end = ends.nth(4).unwrap().0 + 1;
        let path = |file| format!("/{REPOSITORY}/releases/download/{TAG}/{file}");
        [(path(ABOUT), packed[..end].to_vec()), (path(ASSET), packed.to_vec())]
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::made_up::{pack, shelve};
    use super::*;
    use crate::update::made_up::Shelf;

    const OLD: &str = "data\n2026-12-20\ndropbear|<2016.74|CVE-2016-7406|98|-|run|open|Text\n";

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("bsip-flaws-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn offer(shelf: &Shelf, text: &str) -> Vec<u8> {
        let packed = pack(&shelf.signer.lock().unwrap(), text);
        shelve(&packed).into_iter().for_each(|(path, data)| shelf.put(&path, data));
        packed
    }

    /// `BSIP_FLAWS` is a folder with the files of `scripts/make-flaws.ps1` and the public key.
    #[test]
    #[ignore = "needs a file made by the script"]
    fn a_file_of_the_script_is_accepted() {
        let folder = PathBuf::from(std::env::var_os("BSIP_FLAWS").unwrap());
        let key = std::fs::read_to_string(folder.join("update-key.txt")).unwrap();
        let key = unhex(key.lines().find(|l| !l.starts_with('#')).unwrap()).unwrap();
        let data = std::fs::read(folder.join(ASSET)).unwrap();
        let (about, rest) = About::read(&key, &std::fs::read(folder.join(ABOUT)).unwrap())
            .map(|(about, rest)| (about, rest.len()))
            .unwrap();
        assert!(rest == 0 && open(&key, &data).is_some_and(|k| k.date == about.date));
        let known = open(&key, &data).unwrap();
        assert!(known.has("openssh") && known.has("hikvision"));
    }

    #[test]
    #[ignore = "needs the internet"]
    fn the_real_file_is_fetched() {
        let folder = Folder::new("real");
        let shop = crate::update::GitHub;
        let about = ask(&shop).unwrap();
        fetch(&shop, &folder.0, &StopFlag::default(), |_| {}).unwrap();
        let known = load(&shop, &folder.0).unwrap();
        assert_eq!(known.date, about.date);
        assert!(known.has("openssh") && known.has("hikvision"));
    }

    #[test]
    fn the_newest_file_is_fetched_and_an_older_one_refused() {
        let folder = Folder::new("fetch");
        let shelf = Shelf::new(&folder.0);
        let get = || fetch(&shelf, &folder.0, &StopFlag::default(), |_| {});
        assert_eq!(ask(&shelf), Err(Fault::Nothing));
        assert_eq!(get(), Err(Fault::Nothing));
        assert!(load(&shelf, &folder.0).is_none());
        offer(&shelf, OLD);
        assert_eq!(ask(&shelf).unwrap().date, "2026-12-20");
        get().unwrap();
        assert!(load(&shelf, &folder.0).unwrap().has("dropbear"));
        let new = offer(&shelf, &OLD.replace("12-20", "12-25"));
        get().unwrap();
        offer(&shelf, OLD);
        assert_eq!(get(), Err(Fault::Older));
        assert_eq!(load(&shelf, &folder.0).unwrap().date, "2026-12-25");
        // The same day once more does no harm.
        let brought = folder.0.join("brought.dat");
        std::fs::write(&brought, new).unwrap();
        import(&shelf, &folder.0, &brought).unwrap();
        assert_eq!(day("2026-12-25"), "25/12/2026");
        let own = folder.0.join("own");
        std::fs::create_dir_all(&own).unwrap();
        follow(&folder.0, &own);
        assert!(load(&shelf, &folder.0).is_none() && load(&shelf, &own).is_some());
    }

    #[test]
    fn what_is_not_signed_does_not_get_in() {
        let folder = Folder::new("untrusted");
        let shelf = Shelf::new(&folder.0);
        let good = pack(&shelf.signer.lock().unwrap(), OLD);
        let brought = folder.0.join("brought.dat");
        let bring = |data: &[u8]| {
            std::fs::write(&brought, data).unwrap();
            import(&shelf, &folder.0, &brought)
        };
        let mut changed = good.clone();
        *changed.last_mut().unwrap() ^= 1;
        let mut redated = good.clone();
        redated[10] = b'9';
        let stranger = pack(&Shelf::new(&folder.0).signer.lock().unwrap(), OLD);
        // Rightly signed, but it is a version of the app.
        let app = "9.2.0\n9\n00\n00\n";
        let sign = shelf.signer.lock().unwrap().sign(app.as_bytes()).unwrap();
        let sign: String = sign.iter().map(|b| format!("{b:02x}")).collect();
        let app = format!("{app}{sign}\n");
        let longer = [&good[..], b"x"].concat();
        let empty = b"\n\n\n\n\n";
        for bad in [&changed[..], &redated, &stranger, app.as_bytes(), &longer, b"", empty] {
            assert_eq!(bring(bad), Err(Fault::Untrusted));
        }
        assert!(load(&shelf, &folder.0).is_none());
        bring(&good).unwrap();
        std::fs::write(place(&folder.0), &changed).unwrap();
        assert!(load(&shelf, &folder.0).is_none(), "changed on the disk");
        let stop = StopFlag::default();
        stop.stop();
        assert_eq!(fetch(&shelf, &folder.0, &stop, |_| {}), Err(Fault::Stopped));
        assert_eq!(ask(&Shelf::empty()), Err(Fault::NoAnswer));
    }
}
