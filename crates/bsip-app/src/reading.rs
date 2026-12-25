//! Asks the switches of a site over SNMP, for the window as well as for the service, and keeps
//! what they tell. Only devices the user chose are asked, only with what the user typed, and only
//! while the computer is at the site: a community must not travel through a foreign network.

use crate::i18n::tr;
use crate::infra::Infra;
use crate::network::{connections, presence, Connection, Network};
use crate::service::secret::{self, Purpose};
use bsip_core::findings::Finding;
use bsip_core::infra::change::{compare, seats, Side};
use bsip_core::infra::map::Gear;
use bsip_core::infra::Reading;
use bsip_core::scan::StopFlag;
use bsip_core::site::{Presence, Site};
use bsip_core::snmp::{Login, Trouble};
use bsip_core::store::{Access, Saved, Store, StoreError};
use bsip_core::win::crypt::Hash;
use std::net::Ipv4Addr;
use std::sync::mpsc::channel;
use std::sync::Mutex;

/// So many devices are asked at the same time.
const TOGETHER: usize = 16;

/// Why a device was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Snmp(Trouble),
    /// Windows cannot decrypt what was saved: the data comes from another computer.
    Sealed,
}

impl Fault {
    pub fn code(self) -> &'static str {
        match self {
            Fault::Snmp(t) => t.code(),
            Fault::Sealed => "sealed",
        }
    }

    pub fn of(code: &str) -> Option<Self> {
        let known = Trouble::ALL.into_iter().find(|t| t.code() == code).map(Fault::Snmp);
        known.or((code == "sealed").then_some(Fault::Sealed))
    }

    pub fn text(self) -> &'static str {
        match self {
            Fault::Snmp(Trouble::Silent) => tr(
                "Không trả lời. SNMP có thể đang tắt, hoặc sai chuỗi đọc.",
                "No answer. SNMP may be off, or the community is wrong.",
            ),
            Fault::Snmp(Trouble::UnknownUser) => {
                tr("Thiết bị không có người dùng này.", "The device does not know this user.")
            }
            Fault::Snmp(Trouble::WrongPassword) => {
                tr("Sai mật khẩu xác thực.", "The authentication password is wrong.")
            }
            Fault::Snmp(Trouble::WrongKey) => {
                tr("Sai mật khẩu mã hoá.", "The encryption password is wrong.")
            }
            Fault::Snmp(Trouble::OtherSecurity) => tr(
                "Thiết bị đòi cách xác thực hoặc mã hoá khác.",
                "The device wants another kind of security.",
            ),
            Fault::Snmp(Trouble::Broken) => {
                tr("Câu trả lời của thiết bị bị hỏng.", "The answers of the device are damaged.")
            }
            Fault::Snmp(Trouble::TooMuch) => {
                tr("Thiết bị trả lời quá lâu, đã dừng.", "It took too long and was stopped.")
            }
            Fault::Snmp(Trouble::Stopped) => tr("Đã dừng.", "Stopped."),
            Fault::Sealed => tr(
                "Không giải mã được mật khẩu đã lưu. Hãy nhập lại.",
                "The saved password cannot be decrypted. Please enter it again.",
            ),
        }
    }
}

/// Why nobody is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NoNetwork,
    Elsewhere,
    /// The gateway is silent, or the site does not say which one it has.
    Unclear,
}

impl Refusal {
    pub fn text(self) -> &'static str {
        match self {
            Refusal::NoNetwork => {
                tr("Máy này chưa kết nối mạng.", "This computer is not in a network.")
            }
            Refusal::Elsewhere => tr(
                "Máy đang ở nơi khác, nên không gửi chuỗi đọc hay mật khẩu SNMP.",
                "This computer is elsewhere, so no SNMP password is sent.",
            ),
            Refusal::Unclear => tr(
                "Chưa chắc máy đang ở địa điểm này, nên không gửi mật khẩu SNMP. Hãy kiểm tra \
                 gateway của địa điểm.",
                "It is not certain that this computer is at the site, so no SNMP password is \
                 sent. Check the gateway of the site.",
            ),
        }
    }
}

pub struct Job {
    pub device: i64,
    ip: Ipv4Addr,
    access: Access,
}

pub type Answer = Result<Reading, Fault>;

/// Who is to be asked: all that have an access, or only some of them.
pub fn jobs(store: &Store, site: i64, only: Option<&[i64]>) -> Result<Vec<Job>, StoreError> {
    let (accesses, devices) = (store.accesses(site)?, store.devices(site)?);
    let job = |u: bsip_core::store::Use| {
        let access = accesses.iter().find(|a| a.id == u.access)?.clone();
        let ip = devices.iter().find(|d| d.id == u.device)?.ip;
        Some(Job { device: u.device, ip, access })
    };
    let wanted = |u: &bsip_core::store::Use| only.is_none_or(|o| o.contains(&u.device));
    Ok(store.uses(site)?.into_iter().filter(wanted).filter_map(job).collect())
}

/// Asks which network this is.
pub fn may_ask(network: &dyn Network, site: &Site) -> Result<(), Refusal> {
    is_here(site, &connections(network).unwrap_or_default())
}

pub fn is_here(site: &Site, all: &[Connection]) -> Result<(), Refusal> {
    match presence(site, all) {
        _ if all.is_empty() => Err(Refusal::NoNetwork),
        Presence::Here => Ok(()),
        Presence::Elsewhere => Err(Refusal::Elsewhere),
        Presence::Unclear => Err(Refusal::Unclear),
    }
}

fn login(a: &Access) -> Option<Login> {
    let open = |sealed: &str| secret::reveal(Purpose::Snmp, sealed);
    if a.version != 3 {
        return Some(Login::V2c { community: open(&a.secret)? });
    }
    let hash = match a.hash.as_str() {
        "md5" => Some(Hash::Md5),
        "sha1" => Some(Hash::Sha1),
        "sha256" => Some(Hash::Sha256),
        "sha512" => Some(Hash::Sha512),
        _ => None,
    };
    let auth = match hash {
        Some(hash) => Some((hash, open(&a.secret)?)),
        None => None,
    };
    let privacy = match a.privacy_secret.as_str() {
        "" => None,
        sealed => Some(open(sealed)?),
    };
    Some(Login::V3 { user: a.user.clone(), auth, privacy })
}

/// Asks all of them and tells each answer as it comes. Those that were stopped are left out.
pub fn ask(
    network: &dyn Network,
    jobs: Vec<Job>,
    stop: &StopFlag,
    mut tell: impl FnMut(i64, &Answer),
) -> Vec<(i64, Answer)> {
    let count = jobs.len().min(TOGETHER);
    let queue = Mutex::new(jobs.into_iter());
    let (tx, rx) = channel();
    std::thread::scope(|scope| {
        for _ in 0..count {
            let (tx, queue) = (tx.clone(), &queue);
            scope.spawn(move || loop {
                let job = queue.lock().ok().and_then(|mut q| q.next());
                let Some(job) = job.filter(|_| !stop.is_set()) else { break };
                let answer = match login(&job.access) {
                    Some(login) => network.read(job.ip, login, stop).map_err(Fault::Snmp),
                    None => Err(Fault::Sealed),
                };
                let _ = tx.send((job.device, answer));
            });
        }
        drop(tx);
        let mut all = Vec::new();
        for (device, answer) in rx {
            if !matches!(answer, Err(Fault::Snmp(Trouble::Stopped))) {
                tell(device, &answer);
                all.push((device, answer));
            }
        }
        all
    })
}

fn gears(saved: &[Saved]) -> Vec<Gear<'_>> {
    saved.iter().map(|s| Gear { device: s.device, reading: &s.reading }).collect()
}

/// Saves the answers and finds out what is different from before. Returns the new findings.
pub fn keep(
    store: &mut Store,
    site: i64,
    answers: &[(i64, Answer)],
    now: i64,
) -> Result<Vec<Finding>, StoreError> {
    let before = Infra::load(store, site, now)?;
    let mut read = Vec::new();
    for (device, answer) in answers {
        match answer {
            Ok(reading) => {
                if store.save_reading(*device, reading, now)? {
                    read.push(*device);
                }
            }
            Err(fault) => store.reading_failed(*device, fault.code(), now)?,
        }
    }
    if read.is_empty() {
        return Ok(vec![]);
    }
    let after = Infra::load(store, site, now)?;
    let (old, new) = (gears(&before.saved), gears(&after.saved));
    let old = Side { gears: &old, map: &before.map };
    let new = Side { gears: &new, map: &after.map };
    let changes = compare(old, new, &read, &after.known, &before.seats, &after.errors);
    let findings: Vec<Finding> = changes.iter().filter_map(|c| after.finding(c)).collect();
    let seats = seats(&after.map, &after.known, &before.seats, now);
    store.save_changes(&seats, &findings, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::net::Adapter;
    use bsip_core::probe::Prober;
    use std::io;

    #[test]
    fn faults_keep_their_codes() {
        for trouble in Trouble::ALL {
            let fault = Fault::Snmp(trouble);
            assert_eq!(Fault::of(fault.code()), Some(fault));
            assert!(fault.text().len() > 5);
        }
        assert_eq!(Fault::of(Fault::Sealed.code()), Some(Fault::Sealed));
        assert_eq!(Fault::of(""), None);
    }

    /// Answers only to the right community.
    struct One;

    impl Network for One {
        fn adapters(&self) -> io::Result<Vec<Adapter>> {
            Ok(vec![])
        }
        fn prober(&self) -> io::Result<Box<dyn Prober + Send>> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn read(&self, _: Ipv4Addr, login: Login, _: &StopFlag) -> Result<Reading, Trouble> {
            let is_right = matches!(login, Login::V2c { community } if *community == "mau-doc");
            if is_right { Ok(Reading::default()) } else { Err(Trouble::Silent) }
        }
    }

    #[test]
    fn everybody_is_asked_with_their_own_access() {
        let job = |device, secret: String| Job {
            device,
            ip: [127, 0, 0, 1].into(),
            access: Access { version: 2, secret, ..Access::default() },
        };
        let seal = |text| secret::seal(Purpose::Snmp, text).unwrap();
        let jobs = || vec![job(1, seal("mau-doc")), job(2, seal("khac")), job(3, "00".into())];
        let mut told = Vec::new();
        let mut all = ask(&One, jobs(), &StopFlag::default(), |d, _| told.push(d));
        all.sort_by_key(|(d, _)| *d);
        told.sort_unstable();
        assert_eq!(told, [1, 2, 3]);
        assert!(all[0].1.is_ok());
        assert_eq!(all[1].1, Err(Fault::Snmp(Trouble::Silent)));
        assert_eq!(all[2].1, Err(Fault::Sealed));
        let stop = StopFlag::default();
        stop.stop();
        assert!(ask(&One, jobs(), &stop, |_, _| {}).is_empty());
        assert_eq!(may_ask(&One, &Site::default()), Err(Refusal::NoNetwork));
    }
}
