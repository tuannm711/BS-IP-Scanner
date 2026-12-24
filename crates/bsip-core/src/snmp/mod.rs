//! Asks a device over SNMP, version 2c or 3. It can only read: there is no request that changes
//! something. Only the access that the user gave is used.

pub mod ber;
pub mod packet;
mod usm;

pub use crate::win::crypt::Hash;
pub use ber::{Oid, Value};

use crate::scan::StopFlag;
use packet::{question, read_v2c, v2c, Answer, Ask, REPORT};
use std::collections::BTreeMap;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};
use std::time::{Duration, Instant};
use usm::{Engine, Keys};
use zeroize::Zeroizing;

pub const PORT: u16 = 161;
/// Values in one answer.
const BULK: u8 = 20;

/// The algorithm and the password for signatures.
type Auth = Option<(Hash, Zeroizing<String>)>;
/// The password for the encryption.
type Privacy = Option<Zeroizing<String>>;

/// How the user may ask a device.
#[derive(Clone, PartialEq, Eq)]
pub enum Login {
    V2c { community: Zeroizing<String> },
    V3 {
        user: String,
        /// Without a password nothing is signed.
        auth: Auth,
        /// AES-128. Only together with `auth`.
        privacy: Privacy,
    },
}

/// Why a device cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// No answer. With version 2c this is also the answer to a wrong community.
    Silent,
    UnknownUser,
    WrongPassword,
    /// The password for the encryption is wrong.
    WrongKey,
    /// The user of this device has less or more security than was set here.
    OtherSecurity,
    /// It answers, but not with what it was asked for.
    Broken,
    /// It took too long, or there was too much.
    TooMuch,
    Stopped,
}

impl Trouble {
    pub const ALL: [Trouble; 8] = [
        Trouble::Silent,
        Trouble::UnknownUser,
        Trouble::WrongPassword,
        Trouble::WrongKey,
        Trouble::OtherSecurity,
        Trouble::Broken,
        Trouble::TooMuch,
        Trouble::Stopped,
    ];

    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            Trouble::Silent => "silent",
            Trouble::UnknownUser => "user",
            Trouble::WrongPassword => "password",
            Trouble::WrongKey => "key",
            Trouble::OtherSecurity => "security",
            Trouble::Broken => "broken",
            Trouble::TooMuch => "much",
            Trouble::Stopped => "stopped",
        }
    }
}

/// Sends and receives whole packets of one device.
pub trait Wire {
    fn send(&self, packet: &[u8]) -> io::Result<()>;
    /// None when nothing came in this time.
    fn receive(&self, wait: Duration) -> Option<Vec<u8>>;
}

pub struct Udp(UdpSocket);

impl Udp {
    pub fn new(ip: Ipv4Addr, port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        // Packets of others never arrive.
        socket.connect((ip, port))?;
        Ok(Self(socket))
    }
}

impl Wire for Udp {
    fn send(&self, packet: &[u8]) -> io::Result<()> {
        self.0.send(packet).map(|_| ())
    }

    fn receive(&self, wait: Duration) -> Option<Vec<u8>> {
        self.0.set_read_timeout(Some(wait.max(Duration::from_millis(1)))).ok()?;
        let mut buffer = vec![0; 65_536];
        let len = self.0.recv(&mut buffer).ok()?;
        buffer.truncate(len);
        Some(buffer)
    }
}

/// A row of a table: the numbers behind the name of the column, and the value.
pub type Cells = Vec<(Vec<u32>, Value)>;

/// Something that can be asked: a device, or a list of answers in tests.
pub trait Agent {
    /// One value for every object, in this order.
    fn get(&mut self, objects: &[Oid]) -> Result<Vec<Value>, Trouble>;
    /// Everything below this object.
    fn table(&mut self, column: &Oid) -> Result<Cells, Trouble>;
    /// Cisco IOS keeps some tables per VLAN. From now on those of this one are read.
    fn choose_vlan(&mut self, vlan: Option<u16>);
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// How long to wait for one answer, and how often to ask.
    pub wait: Duration,
    pub tries: u32,
    /// For everything together.
    pub time: Duration,
    pub values: usize,
}

impl Default for Limits {
    fn default() -> Self {
        let (wait, time) = (Duration::from_secs(2), Duration::from_secs(90));
        Self { wait, tries: 3, time, values: 50_000 }
    }
}

struct Known {
    engine: Engine,
    /// When `engine.time` was true.
    at: Instant,
    keys: Option<Keys>,
}

pub struct Session<W: Wire> {
    wire: W,
    login: Login,
    limits: Limits,
    end: Instant,
    left: usize,
    stop: StopFlag,
    id: i32,
    salt: u64,
    known: Option<Known>,
    vlan: Option<u16>,
    bulk: u8,
}

/// What an answer of version 3 means.
enum Reply {
    Answer(Answer),
    /// The device told its clock; ask again.
    Again,
    Bad(Trouble),
}

impl<W: Wire> Session<W> {
    pub fn new(wire: W, login: Login, limits: Limits, stop: StopFlag) -> Self {
        let mut random = [0; 12];
        // Without random numbers the time still makes them different.
        if getrandom::fill(&mut random).is_err() {
            let time = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos();
            random.copy_from_slice(&time.to_be_bytes()[4..]);
        }
        let (id, salt) = random.split_at(4);
        Self {
            wire,
            login,
            limits,
            end: Instant::now() + limits.time,
            left: limits.values,
            stop,
            id: i32::from_be_bytes(id.try_into().unwrap_or_default()) & 0x3FFF_FFFF,
            salt: u64::from_be_bytes(salt.try_into().unwrap_or_default()),
            known: None,
            vlan: None,
            bulk: BULK,
        }
    }

    fn next_id(&mut self) -> i32 {
        self.id = (self.id + 1) & 0x3FFF_FFFF;
        self.id
    }

    /// Sends until `read` finds an answer in what comes back.
    fn exchange<T>(
        &self,
        packet: &[u8],
        mut read: impl FnMut(&[u8]) -> Option<T>,
    ) -> Result<T, Trouble> {
        for _ in 0..self.limits.tries {
            // The socket can report that an earlier packet was refused. The next one tells more.
            let _ = self.wire.send(packet);
            let until = Instant::now() + self.limits.wait;
            loop {
                let now = Instant::now();
                if self.stop.is_set() {
                    return Err(Trouble::Stopped);
                }
                if now >= self.end {
                    return Err(Trouble::TooMuch);
                }
                if now >= until {
                    break;
                }
                // Short, so that the user can stop it.
                let wait = (until - now).min(Duration::from_millis(200));
                if let Some(answer) = self.wire.receive(wait).and_then(|p| read(&p)) {
                    return Ok(answer);
                }
            }
        }
        Err(Trouble::Silent)
    }

    fn ask(&mut self, ask: Ask, objects: &[Oid]) -> Result<Answer, Trouble> {
        let id = self.next_id();
        let answer = match self.login.clone() {
            Login::V2c { community } => {
                let community = match self.vlan {
                    Some(vlan) => Zeroizing::new(format!("{}@{vlan}", *community)),
                    None => community,
                };
                let packet = Zeroizing::new(v2c(&community, question(ask, id, objects)));
                self.exchange(&packet, |p| {
                    read_v2c(p, &community).filter(|a| a.id == i64::from(id))
                })?
            }
            Login::V3 { user, auth, privacy } => {
                self.ask_v3(&user, (&auth, &privacy), question(ask, id, objects), id)?
            }
        };
        if answer.tag == REPORT {
            return Err(Trouble::Broken);
        }
        self.left = self.left.checked_sub(answer.values.len()).ok_or(Trouble::TooMuch)?;
        Ok(answer)
    }

    /// Asks the device for its engine id, which is part of every key.
    fn meet(&mut self, (auth, privacy): (&Auth, &Privacy)) -> Result<(), Trouble> {
        let id = self.next_id();
        let nobody = Engine::default();
        let packet = usm::write((id, 0), &nobody, "", None, "", question(Ask::Get, id, &[]));
        let packet = packet.ok_or(Trouble::Broken)?;
        let mut engine = self.exchange(&packet, |p| {
            let m = usm::read(p, "", None).filter(|m| m.id == i64::from(id))?;
            (5..=32).contains(&m.engine.id.len()).then_some(m.engine)
        })?;
        let keys = match auth {
            None => None,
            Some((hash, password)) => {
                let make = |password: &str| usm::key(*hash, password, &engine.id);
                let privacy = match privacy {
                    None => None,
                    Some(password) => {
                        let key = make(password).ok_or(Trouble::WrongKey)?;
                        Some(Zeroizing::new(key[..16].try_into().map_err(|_| Trouble::Broken)?))
                    }
                };
                let auth = make(password).ok_or(Trouble::WrongPassword)?;
                Some(Keys { hash: *hash, auth, privacy })
            }
        };
        // Nobody signed this clock; the device corrects it in a signed message.
        (engine.boots, engine.time) = (0, 0);
        self.known = Some(Known { engine, at: Instant::now(), keys });
        Ok(())
    }

    fn ask_v3(
        &mut self,
        user: &str,
        passwords: (&Auth, &Privacy),
        question: Vec<u8>,
        id: i32,
    ) -> Result<Answer, Trouble> {
        let context = self.vlan.map(|v| format!("vlan-{v}")).unwrap_or_default();
        for _ in 0..3 {
            if self.known.is_none() {
                self.meet(passwords)?;
            }
            self.salt = self.salt.wrapping_add(1);
            let number = self.next_id();
            let salt = self.salt;
            let Some(known) = &self.known else { return Err(Trouble::Broken) };
            let mut engine = known.engine.clone();
            engine.time += known.at.elapsed().as_secs() as i64;
            let keys = known.keys.as_ref();
            let packet =
                usm::write((number, salt), &engine, user, keys, &context, question.clone())
                    .ok_or(Trouble::Broken)?;
            let mut clock = None;
            let reply = self.exchange(&packet, |p| {
                let m = usm::read(p, user, keys).filter(|m| m.id == i64::from(number))?;
                let strange = m.engine.id != known.engine.id;
                if m.answer.tag == REPORT {
                    // The last but one number of the counter that went up says why.
                    let what = m.answer.values.first()?.0 .0.iter().rev().nth(1).copied();
                    return Some(match what {
                        Some(1) => Reply::Bad(Trouble::OtherSecurity),
                        // Only a signed clock is believed.
                        Some(2) if m.signed && !strange => {
                            clock = Some(m.engine);
                            Reply::Again
                        }
                        Some(3) => Reply::Bad(Trouble::UnknownUser),
                        Some(5) => Reply::Bad(Trouble::WrongPassword),
                        Some(6) => Reply::Bad(Trouble::WrongKey),
                        _ => Reply::Bad(Trouble::Broken),
                    });
                }
                let safe = m.signed == keys.is_some()
                    && m.encrypted == keys.is_some_and(|k| k.privacy.is_some());
                if strange || !safe || m.answer.id != i64::from(id) {
                    return None;
                }
                if m.signed {
                    clock = Some(m.engine);
                }
                Some(Reply::Answer(m.answer))
            })?;
            if let (Some(engine), Some(known)) = (clock, &mut self.known) {
                (known.engine, known.at) = (engine, Instant::now());
            }
            match reply {
                Reply::Answer(answer) => return Ok(answer),
                Reply::Again => {}
                Reply::Bad(trouble) => return Err(trouble),
            }
        }
        Err(Trouble::Broken)
    }
}

impl<W: Wire> Agent for Session<W> {
    fn get(&mut self, objects: &[Oid]) -> Result<Vec<Value>, Trouble> {
        let mut out = Vec::with_capacity(objects.len());
        for part in objects.chunks(8) {
            let answer = self.ask(Ask::Get, part)?;
            if answer.error == 0 && answer.values.len() == part.len() {
                out.extend(answer.values.into_iter().map(|(_, v)| v));
                continue;
            }
            // Old devices refuse all when they do not know one.
            for object in part {
                let answer = self.ask(Ask::Get, std::slice::from_ref(object))?;
                let value = answer.values.into_iter().next().filter(|_| answer.error == 0);
                out.push(value.map_or(Value::Missing, |(_, v)| v));
            }
        }
        Ok(out)
    }

    fn table(&mut self, column: &Oid) -> Result<Cells, Trouble> {
        let mut out = Vec::new();
        let mut at = column.clone();
        loop {
            let ask = if self.bulk > 1 { Ask::Bulk(self.bulk) } else { Ask::Next };
            let answer = self.ask(ask, std::slice::from_ref(&at))?;
            if answer.error != 0 {
                if self.bulk > 1 {
                    // Too much for one answer, or a device that cannot do this at all.
                    self.bulk = if answer.error == 1 { self.bulk / 2 } else { 1 };
                    continue;
                }
                return Ok(out);
            }
            if answer.values.is_empty() {
                return Ok(out);
            }
            for (oid, value) in answer.values {
                let Some(index) = oid.below(column).filter(|_| value != Value::Missing) else {
                    return Ok(out);
                };
                if oid <= at {
                    // It goes in circles.
                    return Ok(out);
                }
                out.push((index.to_vec(), value));
                at = oid;
            }
        }
    }

    fn choose_vlan(&mut self, vlan: Option<u16>) {
        self.vlan = vlan;
    }
}

/// Answers from a list instead of from a device, for tests and for the demonstration.
#[derive(Debug, Clone, Default)]
pub struct Answers {
    pub all: BTreeMap<Oid, Value>,
    /// Tables that depend on the VLAN.
    pub of_vlan: BTreeMap<u16, BTreeMap<Oid, Value>>,
    pub vlan: Option<u16>,
}

impl Answers {
    fn now(&self) -> &BTreeMap<Oid, Value> {
        self.vlan.and_then(|v| self.of_vlan.get(&v)).unwrap_or(&self.all)
    }

    pub fn put(&mut self, column: &[u32], index: &[u32], value: Value) {
        self.all.insert(Oid::new(column).with(index), value);
    }
}

impl Agent for Answers {
    fn get(&mut self, objects: &[Oid]) -> Result<Vec<Value>, Trouble> {
        let one = |o| self.now().get(o).cloned().unwrap_or(Value::Missing);
        Ok(objects.iter().map(one).collect())
    }

    fn table(&mut self, column: &Oid) -> Result<Cells, Trouble> {
        let from = self.now().range(column.clone()..);
        let below = from.map_while(|(o, v)| Some((o.below(column)?.to_vec(), v.clone())));
        Ok(below.filter(|(index, _)| !index.is_empty()).collect())
    }

    fn choose_vlan(&mut self, vlan: Option<u16>) {
        self.vlan = vlan;
    }
}

#[cfg(test)]
mod tests;
