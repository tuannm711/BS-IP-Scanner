//! Newer versions of this app: asking for them, fetching one, and putting it in place.
//!
//! Nothing here is trusted because of where it came from. The text that names the version, the
//! size and the hash of the exe has to be signed, and the exe has to be the one it names.

use crate::i18n::now;
use crate::json::Json;
use crate::DATA_FILE;
use bsip_core::scan::StopFlag;
use bsip_core::store::{self, Store};
use bsip_core::win::crypt::{hash, is_signed, Hash};
use bsip_core::win::{download, WebError};
use std::fmt;
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

pub const REPOSITORY: &str = "tuannm711/BS-IP-Scanner";
pub const EXE: &str = "BSIPScanner.exe";
const ABOUT: &str = "BSIPScanner.txt";
const SIGNATURE: &str = "BSIPScanner.sig";
const TEXT_LIMIT: u64 = 256 * 1024;
const EXE_LIMIT: u64 = 200 * 1024 * 1024;
const KEEP_BACKUPS: Duration = Duration::from_secs(30 * 86_400);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// The public key of the owner, or only a remark as long as there is none.
const KEY: &str = include_str!("../update-key.txt");

/// Set when the new version is in place. The exe starts it after the window has closed.
pub static RESTART: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn new(parts: [u32; 3]) -> Self {
        Self(parts)
    }

    pub fn own() -> Self {
        Self::read(env!("CARGO_PKG_VERSION")).expect("the version of the app is one")
    }

    /// `0.2.0` or `v0.2.0`.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let is_number = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        let mut parts = text.split('.');
        let mut next = || parts.next().filter(|t| is_number(t)).and_then(|t| t.parse().ok());
        let all = [next()?, next()?, next()?];
        parts.next().is_none().then_some(Self(all))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// What GitHub says about the newest version. Only for reading; nothing of it is trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// `20/01/2027`.
    pub date: String,
    /// The bytes of the exe; 0 when the release does not have all files.
    pub size: u64,
    pub notes: Vec<String>,
}

impl Release {
    pub fn read(text: &str) -> Option<Self> {
        let json = Json::read(text)?;
        let version = Version::read(json.text("tag_name")?)?;
        let day = json.text("published_at").and_then(|t| t.get(..10)).unwrap_or_default();
        let mut parts = day.rsplit('-').map(str::to_string);
        let date = [parts.next(), parts.next(), parts.next()].into_iter().flatten();
        let files = json.list("assets");
        let file = |name: &str| files.iter().find(|f| f.text("name") == Some(name));
        let is_whole = file(ABOUT).is_some() && file(SIGNATURE).is_some();
        let size = file(EXE).filter(|_| is_whole).and_then(|f| f.number("size")).unwrap_or(0);
        let notes = notes(json.text("body").unwrap_or_default());
        Some(Self { version, date: date.collect::<Vec<_>>().join("/"), size, notes })
    }
}

/// The points of the list in the text of a release, without its marks.
fn notes(text: &str) -> Vec<String> {
    let point = |line: &str| {
        let line = line.trim();
        let line = line.strip_prefix("- ").or(line.strip_prefix("* "))?;
        let line = line.replace("**", "").replace('`', "");
        let line: String = line.trim().chars().take(140).collect();
        (!line.is_empty()).then_some(line)
    };
    text.lines().filter_map(point).take(6).collect()
}

/// The page with all versions.
pub fn page() -> String {
    format!("https://github.com/{REPOSITORY}/releases")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Latest {
    /// There is no newer one.
    This,
    Newer(Box<Release>),
}

/// What is asked of the world outside. Tests bring their own.
pub trait Shop: Send + Sync {
    /// Reads something from the internet, at most so many bytes, and gives it on in pieces.
    fn get(
        &self,
        host: &str,
        path: &str,
        most: u64,
        stop: &StopFlag,
        take: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), WebError>;
    /// The key that every version is signed with.
    fn key(&self) -> Option<[u8; 64]>;
    /// The exe that runs now and would be replaced.
    fn exe(&self) -> Option<PathBuf>;
    /// Lets the new exe open a copy of the data. Says why it could not.
    fn check(&self, new: &Path, copy: &Path) -> Result<(), String>;
    /// May the app ask without a click?
    fn asks_alone(&self) -> bool;
}

/// The real one.
pub struct GitHub;

impl Shop for GitHub {
    fn get(
        &self,
        host: &str,
        path: &str,
        most: u64,
        stop: &StopFlag,
        take: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), WebError> {
        download(host, path, most, Duration::from_secs(20), &|| stop.is_set(), take)
    }

    fn key(&self) -> Option<[u8; 64]> {
        KEY.lines().find_map(unhex)
    }

    fn exe(&self) -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    fn check(&self, new: &Path, copy: &Path) -> Result<(), String> {
        let mut command = Command::new(new);
        command.arg("--check").arg(copy).creation_flags(CREATE_NO_WINDOW);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    let mut text = String::new();
                    if let Some(from) = child.stderr.take() {
                        let _ = from.take(4_000).read_to_string(&mut text);
                    }
                    return Err(format!("{status}\r\n{}", text.trim()));
                }
                Ok(None) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                other => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(match other {
                        Err(e) => e.to_string(),
                        _ => "no answer after 30 seconds".into(),
                    });
                }
            }
        }
    }

    /// A folder that somebody chose is for trying things out, which needs no questions.
    fn asks_alone(&self) -> bool {
        std::env::var_os("BSIP_DATA_DIR").is_none()
    }
}

/// 64 bytes, written as 128 digits.
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != 2 * N || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// Why there is no update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    NoAnswer,
    Stopped,
    /// The signature, the size or the hash is wrong. Everything that came is deleted.
    Untrusted,
    /// The exe is in a folder that this user cannot change.
    ReadOnly,
    /// It could not open a copy of the data. The file says why.
    DoesNotStart(PathBuf),
    Other(String),
}

impl From<io::Error> for Fault {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}

impl From<WebError> for Fault {
    fn from(e: WebError) -> Self {
        match e {
            WebError::Stopped => Self::Stopped,
            // More than the signed text says.
            WebError::TooLong => Self::Untrusted,
            WebError::Io(e) => e.into(),
            WebError::NoAnswer | WebError::Status(_) => Self::NoAnswer,
        }
    }
}

/// What the threads of an update tell the window.
#[derive(Debug)]
pub enum News {
    Checked(Result<Latest, Fault>),
    /// So many bytes are here.
    Loaded(u64),
    Fetched(Result<(), Fault>),
    Installed(Result<(), Fault>),
}

/// The signed text.
#[derive(Debug, PartialEq, Eq)]
struct Named {
    version: Version,
    size: u64,
    sha256: [u8; 32],
}

impl Named {
    fn read(key: &[u8; 64], text: &[u8], signature: &[u8]) -> Option<Self> {
        let signature: [u8; 64] = unhex(std::str::from_utf8(signature).ok()?)?;
        if !is_signed(key, text, &signature) {
            return None;
        }
        let mut lines = std::str::from_utf8(text).ok()?.lines();
        let version = Version::read(lines.next()?)?;
        let size = lines.next()?.parse().ok().filter(|n| (1..=EXE_LIMIT).contains(n))?;
        Some(Self { version, size, sha256: unhex(lines.next()?)? })
    }

    fn fits(&self, exe: &[u8]) -> bool {
        exe.len() as u64 == self.size
            && hash(Hash::Sha256, exe).is_some_and(|h| h == self.sha256)
    }
}

pub fn small(
    shop: &dyn Shop,
    host: &str,
    path: &str,
    stop: &StopFlag,
) -> Result<Vec<u8>, WebError> {
    let mut all = vec![];
    shop.get(host, path, TEXT_LIMIT, stop, &mut |part| {
        all.extend_from_slice(part);
        Ok(())
    })?;
    Ok(all)
}

/// Asks for the newest version.
pub fn ask(shop: &dyn Shop) -> Result<Latest, Fault> {
    let path = format!("/repos/{REPOSITORY}/releases/latest");
    let answer = match small(shop, "api.github.com", &path, &StopFlag::default()) {
        // Nothing was released yet.
        Err(WebError::Status(404)) => return Ok(Latest::This),
        answer => answer?,
    };
    let release = String::from_utf8(answer).ok().and_then(|text| Release::read(&text));
    let release = release.ok_or(Fault::NoAnswer)?;
    let is_newer = release.version > Version::own();
    Ok(if is_newer { Latest::Newer(Box::new(release)) } else { Latest::This })
}

/// Where the files of a new version wait, next to the data.
pub fn waiting(folder: &Path) -> PathBuf {
    folder.join("update")
}

fn backups(folder: &Path) -> PathBuf {
    folder.join("backup")
}

/// Fetches a version and keeps it when it can be trusted.
pub fn fetch(
    shop: &dyn Shop,
    folder: &Path,
    version: Version,
    stop: &StopFlag,
    tell: impl Fn(u64),
) -> Result<(), Fault> {
    let key = shop.key().ok_or(Fault::Untrusted)?;
    // It would be a pity to find that out at the end.
    let exe = shop.exe().ok_or(Fault::ReadOnly)?;
    let trial = exe.with_extension("new");
    std::fs::write(&trial, b"").map_err(|_| Fault::ReadOnly)?;
    let _ = std::fs::remove_file(&trial);

    let place = waiting(folder);
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place)?;
    let done = fetch_into(shop, &place, &key, version, stop, tell);
    if done.is_err() {
        let _ = std::fs::remove_dir_all(&place);
    }
    done
}

fn fetch_into(
    shop: &dyn Shop,
    place: &Path,
    key: &[u8; 64],
    version: Version,
    stop: &StopFlag,
    tell: impl Fn(u64),
) -> Result<(), Fault> {
    let host = "github.com";
    let path = |file: &str| format!("/{REPOSITORY}/releases/download/v{version}/{file}");
    let about = small(shop, host, &path(ABOUT), stop)?;
    let signature = small(shop, host, &path(SIGNATURE), stop)?;
    let named = Named::read(key, &about, &signature).filter(|n| n.version == version);
    let named = named.ok_or(Fault::Untrusted)?;
    let (mut file, mut have) = (std::fs::File::create(place.join(EXE))?, 0);
    shop.get(host, &path(EXE), named.size, stop, &mut |part| {
        have += part.len() as u64;
        tell(have);
        file.write_all(part)
    })?;
    file.sync_all()?;
    drop(file);
    if !named.fits(&std::fs::read(place.join(EXE))?) {
        return Err(Fault::Untrusted);
    }
    std::fs::write(place.join(ABOUT), about)?;
    std::fs::write(place.join(SIGNATURE), signature)?;
    Ok(())
}

/// Puts the version that waits in the place of this one: copies the data, lets the new exe open
/// the copy, and changes the two files. Everything is checked again, because it may have waited
/// for days.
pub fn install(shop: &dyn Shop, folder: &Path) -> Result<(), Fault> {
    let place = waiting(folder);
    let done = install_from(shop, folder, &place);
    // A folder that cannot be written may be another one the next time.
    if done != Err(Fault::ReadOnly) {
        let _ = std::fs::remove_dir_all(&place);
    }
    done
}

fn install_from(shop: &dyn Shop, folder: &Path, place: &Path) -> Result<(), Fault> {
    let read = |file: &str| std::fs::read(place.join(file)).map_err(|_| Fault::Untrusted);
    let key = shop.key().ok_or(Fault::Untrusted)?;
    let named = Named::read(&key, &read(ABOUT)?, &read(SIGNATURE)?);
    let named = named.filter(|n| n.version > Version::own()).ok_or(Fault::Untrusted)?;
    let bytes = read(EXE)?;
    if !named.fits(&bytes) {
        return Err(Fault::Untrusted);
    }
    let exe = shop.exe().ok_or(Fault::ReadOnly)?;
    // What is checked above is what is written there, whatever happens to the first file.
    put_over(shop, folder, &exe, &bytes, (Version::own(), named.version))
}

/// Puts a newer exe in the place of `exe`, once it could open a copy of the data.
pub fn put_over(
    shop: &dyn Shop,
    folder: &Path,
    exe: &Path,
    bytes: &[u8],
    versions: (Version, Version),
) -> Result<(), Fault> {
    let new = exe.with_extension("new");
    std::fs::write(&new, bytes).map_err(|_| Fault::ReadOnly)?;
    let done = try_and_change(shop, folder, exe, &new, versions);
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

fn try_and_change(
    shop: &dyn Shop,
    folder: &Path,
    exe: &Path,
    new: &Path,
    versions: (Version, Version),
) -> Result<(), Fault> {
    let data = folder.join(DATA_FILE);
    if data.exists() {
        try_with(shop, folder, &data, new, versions)?;
    }
    let old = exe.with_extension("old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    if let Err(e) = std::fs::rename(new, exe) {
        std::fs::rename(&old, exe)?;
        return Err(e.into());
    }
    Ok(())
}

/// Copies the data and lets the new exe open the copy.
fn try_with(
    shop: &dyn Shop,
    folder: &Path,
    data: &Path,
    new: &Path,
    (own, version): (Version, Version),
) -> Result<(), Fault> {
    let (backups, waiting) = (backups(folder), waiting(folder));
    std::fs::create_dir_all(&backups)?;
    std::fs::create_dir_all(&waiting)?;
    let copy = backups.join(format!("bs-ip-scanner-{own}-{}.db", now()));
    let other = |e: store::StoreError| Fault::Other(e.to_string());
    store::copy(data, &copy).map_err(other)?;
    // Windows starts only what ends with .exe without asking.
    let trial = waiting.join("trial.exe");
    std::fs::copy(new, &trial)?;
    let checked = shop.check(&trial, &copy);
    let _ = std::fs::remove_file(&trial);
    // Only when no version waits in it.
    let _ = std::fs::remove_dir(&waiting);
    let Err(reason) = checked else { return Ok(()) };
    let _ = std::fs::remove_file(&copy);
    let file = backups.join(format!("{version}.txt"));
    std::fs::write(&file, format!("BS IP Scanner {version}\r\n{reason}\r\n"))?;
    Err(Fault::DoesNotStart(file))
}

/// The work of `--check`: can this version read the data? It tries that with a copy of the copy,
/// because opening brings a file to the newest form.
pub fn try_copy(copy: &Path) -> i32 {
    let trial = copy.with_extension("trial");
    let done = std::fs::copy(copy, &trial).map_err(store::StoreError::from).and_then(|_| {
        let store = Store::open(&trial)?;
        crate::settings::Settings::load(|key| store.setting(key).ok().flatten());
        store.sites().map(|_| ())
    });
    let name = trial.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for file in std::fs::read_dir(copy.parent().unwrap_or(copy)).into_iter().flatten().flatten() {
        // SQLite may leave two more files beside it.
        if file.file_name().to_string_lossy().starts_with(&name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Deletes the exe from before and copies of the data that are too old.
pub fn clean_up(exe: Option<PathBuf>, folders: &[PathBuf]) {
    for folder in folders {
        for file in std::fs::read_dir(backups(folder)).into_iter().flatten().flatten() {
            let written = file.metadata().and_then(|m| m.modified()).ok();
            let age = written.and_then(|time| time.elapsed().ok());
            if age.is_some_and(|age| age > KEEP_BACKUPS) {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
    let Some(old) = exe.map(|exe| exe.with_extension("old")) else { return };
    // The one from before may need a moment to end.
    for _ in 0..20 {
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Monitoring is turned off and the shared folder goes: the copies follow the data.
pub fn move_backups(from: &Path, to: &Path) {
    let _ = std::fs::remove_dir_all(waiting(from));
    let (from, to) = (backups(from), backups(to));
    for file in std::fs::read_dir(&from).into_iter().flatten().flatten() {
        let _ = std::fs::create_dir_all(&to);
        if std::fs::copy(file.path(), to.join(file.file_name())).is_ok() {
            let _ = std::fs::remove_file(file.path());
        }
    }
    let _ = std::fs::remove_dir(from);
}

/// Starts the version that is in place now.
pub fn start_again() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).spawn();
    }
}

#[cfg(debug_assertions)]
pub mod made_up {
    //! A GitHub of its own, for tests and pictures.
    use super::*;
    use bsip_core::win::crypt::Signer;
    use std::collections::HashMap;
    use std::sync::Mutex;

    pub struct Shelf {
        pub files: Mutex<HashMap<String, Vec<u8>>>,
        /// The owner of this page.
        pub signer: Mutex<Signer>,
        key: [u8; 64],
        exe: PathBuf,
        /// What the new version says when it is tried.
        pub says: Mutex<Result<(), String>>,
        /// The exe that is tried has to be this one.
        new: Mutex<Vec<u8>>,
    }

    pub const NEW: &[u8] = b"a new exe";

    impl Shelf {
        /// Has version 9.2.0. The exe that it would replace is a small file in this folder.
        pub fn new(folder: &Path) -> Self {
            let signer = Signer::new().expect("Windows makes keys");
            let exe = folder.join("app").join(EXE);
            let _ = std::fs::create_dir_all(folder.join("app"));
            let _ = std::fs::write(&exe, b"the old exe");
            let shelf = Self {
                files: Mutex::default(),
                key: signer.public().expect("a key has a public part"),
                exe,
                says: Mutex::new(Ok(())),
                new: Mutex::new(NEW.into()),
                signer: Mutex::new(signer),
            };
            shelf.fill("9.2.0");
            shelf
        }

        pub fn put(&self, path: &str, data: impl Into<Vec<u8>>) {
            self.files.lock().unwrap().insert(path.into(), data.into());
        }

        /// Is not connected to the internet.
        #[cfg(test)]
        pub fn empty() -> Self {
            let signer = Signer::new().expect("Windows makes keys");
            let (key, exe, says) = ([0; 64], PathBuf::new(), Mutex::new(Ok(())));
            let (files, new) = (Mutex::default(), Mutex::default());
            Self { files, signer: Mutex::new(signer), key, exe, says, new }
        }

        #[cfg(test)]
        pub fn takes(&self, exe: &str) {
            *self.new.lock().unwrap() = exe.into();
        }

        fn fill(&self, version: &str) {
            let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
            let digest = hex(&hash(Hash::Sha256, NEW).unwrap());
            let text = format!("{version}\n{}\n{digest}\n", NEW.len());
            let signature = hex(&self.signer.lock().unwrap().sign(text.as_bytes()).unwrap());
            let file = |name: &str| format!("/{REPOSITORY}/releases/download/v{version}/{name}");
            self.put(&file(EXE), NEW);
            self.put(&file(ABOUT), text);
            self.put(&file(SIGNATURE), signature);
            let body = "## Mới\\n- **Xem switch**, cổng và VLAN qua SNMP\\n- Sơ đồ mạng tự vẽ\\n\
                        * Sửa lỗi bảng thiết bị khi có hơn 1.000 dòng\\n";
            let assets: Vec<_> = [(EXE, 12_000_000), (ABOUT, 90), (SIGNATURE, 128)]
                .map(|(name, size)| format!("{{\"name\":\"{name}\",\"size\":{size}}}"))
                .into();
            let json = format!(
                "{{\"tag_name\":\"v{version}\",\"published_at\":\"2027-01-20T08:00:00Z\",\
                 \"body\":\"{body}\",\"assets\":[{}]}}",
                assets.join(",")
            );
            self.put(&format!("/repos/{REPOSITORY}/releases/latest"), json);
        }
    }

    impl Shop for Shelf {
        fn get(
            &self,
            _: &str,
            path: &str,
            most: u64,
            stop: &StopFlag,
            take: &mut dyn FnMut(&[u8]) -> io::Result<()>,
        ) -> Result<(), WebError> {
            if stop.is_set() {
                return Err(WebError::Stopped);
            }
            let all = self.files.lock().unwrap();
            if all.is_empty() {
                return Err(WebError::NoAnswer);
            }
            let data = all.get(path).ok_or(WebError::Status(404))?;
            if data.len() as u64 > most {
                return Err(WebError::TooLong);
            }
            data.chunks(4).try_for_each(|part| take(part).map_err(WebError::Io))
        }
        fn key(&self) -> Option<[u8; 64]> {
            Some(self.key)
        }
        fn exe(&self) -> Option<PathBuf> {
            Some(self.exe.clone())
        }
        fn check(&self, new: &Path, copy: &Path) -> Result<(), String> {
            assert_eq!(std::fs::read(new).unwrap(), *self.new.lock().unwrap());
            assert_eq!(try_copy(copy), 0);
            self.says.lock().unwrap().clone()
        }
        fn asks_alone(&self) -> bool {
            false
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::made_up::{Shelf, NEW};
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("bsip-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn exe(&self) -> Vec<u8> {
            std::fs::read(self.0.join("app").join(EXE)).unwrap()
        }
        fn backups(&self) -> usize {
            std::fs::read_dir(self.0.join("backup")).map_or(0, |d| d.count())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const NINE: Version = Version([9, 2, 0]);

    fn file(name: &str) -> String {
        format!("/{REPOSITORY}/releases/download/v9.2.0/{name}")
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        let read = |text| Version::read(text);
        assert!(read("v0.10.0") > read("0.9.9") && read("1.0.0") > read("0.99.0"));
        assert_eq!(read("v0.2.0").unwrap().to_string(), "0.2.0");
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta", "../1.2.3", "+1.2.3"] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert!(NINE > Version::own());
    }

    #[test]
    fn the_newest_release_is_read() {
        let folder = Folder::new("release");
        let shelf = Shelf::new(&folder.0);
        let Ok(Latest::Newer(release)) = ask(&shelf) else { panic!("there is a newer one") };
        assert_eq!((release.version, release.size), (NINE, 12_000_000));
        assert_eq!(release.date, "20/01/2027");
        assert_eq!(release.notes[0], "Xem switch, cổng và VLAN qua SNMP");
        assert_eq!(release.notes.len(), 3);
        let latest = format!("/repos/{REPOSITORY}/releases/latest");
        // Without all three files it can only be looked at.
        let half = r#"{"tag_name":"v9.2.0","assets":[{"name":"BSIPScanner.exe","size":5}]}"#;
        shelf.put(&latest, half);
        assert!(matches!(ask(&shelf), Ok(Latest::Newer(r)) if r.size == 0));
        shelf.put(&latest, format!(r#"{{"tag_name":"v{}"}}"#, Version::own()));
        assert_eq!(ask(&shelf), Ok(Latest::This));
        shelf.put(&latest, "<html>");
        assert_eq!(ask(&shelf), Err(Fault::NoAnswer));
        shelf.files.lock().unwrap().remove(&latest);
        assert_eq!(ask(&shelf), Ok(Latest::This), "nothing was released yet");
        assert_eq!(ask(&Shelf::empty()), Err(Fault::NoAnswer));
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_old_one() {
        let folder = Folder::new("install");
        let shelf = Shelf::new(&folder.0);
        drop(Store::open(&folder.0.join(DATA_FILE)).unwrap());
        let loaded = std::cell::Cell::new(0);
        fetch(&shelf, &folder.0, NINE, &StopFlag::default(), |n| loaded.set(n)).unwrap();
        assert_eq!(loaded.get(), NEW.len() as u64);
        assert_eq!(folder.exe(), b"the old exe");
        install(&shelf, &folder.0).unwrap();
        assert_eq!(folder.exe(), NEW);
        assert_eq!(folder.backups(), 1);
        assert!(!waiting(&folder.0).exists());
        let old = folder.0.join("app").join("BSIPScanner.old");
        assert!(old.exists());
        clean_up(shelf.exe(), std::slice::from_ref(&folder.0));
        assert!(!old.exists() && folder.backups() == 1, "copies stay for 30 days");
        move_backups(&folder.0, &folder.0.join("own"));
        assert_eq!(folder.backups(), 0);
        assert_eq!(std::fs::read_dir(folder.0.join("own/backup")).unwrap().count(), 1);
    }

    #[test]
    fn what_is_not_signed_is_deleted() {
        let folder = Folder::new("untrusted");
        let get = |shelf: &Shelf| fetch(shelf, &folder.0, NINE, &StopFlag::default(), |_| {});
        let other = |name: &str, data: &[u8]| {
            let shelf = Shelf::new(&folder.0);
            shelf.put(&file(name), data);
            assert_eq!(get(&shelf), Err(Fault::Untrusted), "{name}");
            assert!(!waiting(&folder.0).exists());
        };
        other(EXE, b"a bad exe");
        other(EXE, b"a longer exe than the text says");
        other(ABOUT, b"9.2.0\n9\n00\n");
        other(SIGNATURE, &[b'0'; 128]);
        // The files of another version, rightly signed, under the name of this one.
        let shelf = Shelf::new(&folder.0);
        let eight = Version([9, 1, 0]);
        for name in [EXE, ABOUT, SIGNATURE] {
            let data = shelf.files.lock().unwrap()[&file(name)].clone();
            shelf.put(&file(name).replace("9.2.0", "9.1.0"), data);
        }
        let done = fetch(&shelf, &folder.0, eight, &StopFlag::default(), |_| {});
        assert_eq!(done, Err(Fault::Untrusted));
        // Changed while it waited.
        get(&shelf).unwrap();
        std::fs::write(waiting(&folder.0).join(EXE), b"a bad exe").unwrap();
        assert_eq!(install(&shelf, &folder.0), Err(Fault::Untrusted));
        assert_eq!(folder.exe(), b"the old exe");
        // Nothing waits any more.
        assert_eq!(install(&shelf, &folder.0), Err(Fault::Untrusted));
    }

    #[test]
    fn a_version_that_does_not_start_changes_nothing() {
        let folder = Folder::new("broken");
        let shelf = Shelf::new(&folder.0);
        drop(Store::open(&folder.0.join(DATA_FILE)).unwrap());
        *shelf.says.lock().unwrap() = Err("no such function".into());
        fetch(&shelf, &folder.0, NINE, &StopFlag::default(), |_| {}).unwrap();
        let Err(Fault::DoesNotStart(why)) = install(&shelf, &folder.0) else { panic!("it starts") };
        assert!(std::fs::read_to_string(why).unwrap().contains("no such function"));
        assert_eq!(folder.exe(), b"the old exe");
        assert_eq!(std::fs::read_dir(folder.0.join("app")).unwrap().count(), 1);
        assert_eq!(folder.backups(), 1, "only the reason");
    }

    #[test]
    fn a_closed_folder_and_a_stop_are_said() {
        let folder = Folder::new("closed");
        let shelf = Shelf::new(&folder.0);
        let stop = StopFlag::default();
        stop.stop();
        assert_eq!(fetch(&shelf, &folder.0, NINE, &stop, |_| {}), Err(Fault::Stopped));
        std::fs::remove_dir_all(folder.0.join("app")).unwrap();
        let done = fetch(&shelf, &folder.0, NINE, &StopFlag::default(), |_| {});
        assert_eq!(done, Err(Fault::ReadOnly));
    }

    #[test]
    fn a_damaged_copy_is_found() {
        let folder = Folder::new("check");
        let copy = folder.0.join("copy.db");
        let text = "this is no database, but long enough to be one".repeat(100);
        std::fs::write(&copy, text).unwrap();
        assert_eq!(try_copy(&copy), 1);
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    /// Made once with a throwaway key by `new-update-key.ps1` and `release.ps1`.
    #[test]
    fn what_the_scripts_sign_is_understood() {
        let key = "0e90ea4a195dcfac914abe2a53175f32a0bb05213e8971e0accb86a8ea7dd408\
                   3ecad2711e55de23727684c84d6642df4cd37259d76bca89bbf53766fd4bc0d7";
        let about = "0.1.0\n9\n78af1ab1d7e660c9162e9c455be0f0682d7a24f344b755746e2764c98d101525\n";
        let signature = "f22142e512fa86470e870fb6008e6c8fd7b3b72817fe547c125f510a84fd8d98\
                         f56b494fc2d0dd611b2d24cc358017b95ccaf1bbb4a15b339d0651d0c9d294af";
        let read = |about: &str| {
            Named::read(&unhex(key).unwrap(), about.as_bytes(), signature.as_bytes())
        };
        let named = read(about).unwrap();
        assert!(named.version == Version([0, 1, 0]) && named.fits(NEW));
        assert_eq!(read(&about.replace("0.1.0", "0.3.0")), None);
    }

    /// By hand only: it asks the real GitHub.
    #[test]
    #[ignore = "needs the internet"]
    fn the_real_one_answers() {
        assert!(ask(&GitHub).is_ok());
        let mut all = vec![];
        // GitHub sends this on to another host.
        let path = format!("/{REPOSITORY}/raw/develop/CLAUDE.md");
        let mut get = |most| {
            GitHub.get("github.com", &path, most, &StopFlag::default(), &mut |part| {
                all.extend_from_slice(part);
                Ok(())
            })
        };
        assert!(matches!(get(10), Err(WebError::TooLong)));
        get(100_000).unwrap();
        assert!(all.starts_with(b"# Project rules"));
        let wrong = GitHub.get("github.com", "/x/y/z", 9, &StopFlag::default(), &mut |_| Ok(()));
        assert!(matches!(wrong, Err(WebError::Status(404))));
    }

    /// GitHub, for an exe in another folder.
    struct Near {
        exe: PathBuf,
        /// One byte of the new exe changes on the way.
        spoils: bool,
    }

    impl Shop for Near {
        fn get(
            &self,
            host: &str,
            path: &str,
            most: u64,
            stop: &StopFlag,
            take: &mut dyn FnMut(&[u8]) -> io::Result<()>,
        ) -> Result<(), WebError> {
            let mut spoils = self.spoils && path.ends_with(EXE);
            GitHub.get(host, path, most, stop, &mut |part| {
                let mut part = part.to_vec();
                if std::mem::take(&mut spoils) {
                    part[0] ^= 1;
                }
                take(&part)
            })
        }
        fn key(&self) -> Option<[u8; 64]> {
            GitHub.key()
        }
        fn exe(&self) -> Option<PathBuf> {
            Some(self.exe.clone())
        }
        fn check(&self, new: &Path, copy: &Path) -> Result<(), String> {
            GitHub.check(new, copy)
        }
        fn asks_alone(&self) -> bool {
            false
        }
    }

    /// By hand only, in a copy of the repository with a smaller version in `Cargo.toml`. The
    /// folder `BSIP_OLD` has a database, and in `app` the exe of that version. `BSIP_NEW` is the
    /// version that is published.
    #[test]
    #[ignore = "needs the internet and an older exe"]
    fn the_published_version_replaces_an_older_one() {
        let folder = PathBuf::from(std::env::var_os("BSIP_OLD").unwrap());
        let new = Version::read(&std::env::var("BSIP_NEW").unwrap()).unwrap();
        let exe = folder.join("app").join(EXE);
        let before = std::fs::read(&exe).unwrap();
        let get = |spoils| {
            let shop = Near { exe: exe.clone(), spoils };
            fetch(&shop, &folder, new, &StopFlag::default(), |_| {}).map(|_| shop)
        };
        assert!(matches!(get(true), Err(Fault::Untrusted)));
        assert!(!waiting(&folder).exists());
        assert!(std::fs::read(&exe).unwrap() == before);

        let shop = get(false).ok().unwrap();
        install(&shop, &folder).unwrap();
        assert!(std::fs::read(&exe).unwrap() != before);
        assert!(std::fs::read(exe.with_extension("old")).unwrap() == before);
        assert_eq!(std::fs::read_dir(backups(&folder)).unwrap().count(), 1);
    }

    #[test]
    fn the_key_in_the_repository_is_a_key_or_a_remark() {
        let lines: Vec<_> = KEY.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        assert!(lines.len() <= 1 && lines.iter().all(|l| unhex::<64>(l).is_some()));
    }
}
