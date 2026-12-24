use super::ber::{element, integer, oid, sequence, Reader, OCTETS, OID, SEQUENCE};
use super::packet::RESPONSE;
use super::usm::{key, read, write};
use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;

const USER: &str = "bsip-doc";
const AUTH: &str = "the first password";
const PRIVACY: &str = "the second password";

fn text(s: &str) -> Zeroizing<String> {
    Zeroizing::new(s.into())
}

fn v2(community: &str) -> Login {
    Login::V2c { community: text(community) }
}

fn v3(user: &str, auth: Option<&str>, privacy: Option<&str>) -> Login {
    let auth = auth.map(|p| (Hash::Sha256, text(p)));
    Login::V3 { user: user.into(), auth, privacy: privacy.map(text) }
}

fn quick() -> Limits {
    let (wait, time) = (Duration::from_millis(60), Duration::from_secs(20));
    Limits { wait, tries: 2, time, values: 1_000 }
}

/// A device: 45 rows in one table and one row behind it.
fn answers() -> Answers {
    let mut all = Answers::default();
    all.put(&[1, 3, 6, 1, 2, 1, 1, 5], &[0], Value::Bytes(b"SW-TANG-1".to_vec()));
    for i in 1..=45 {
        all.put(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 5], &[i], Value::Number(i.into()));
    }
    all.put(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 6], &[1], Value::Number(0));
    all
}

fn encode(value: &Value) -> Vec<u8> {
    match value {
        Value::Number(n) => integer(*n),
        Value::Bytes(b) => element(OCTETS, b),
        Value::Oid(o) => oid(o),
        Value::Missing => element(0x82, &[]),
    }
}

/// The other side of the protocol, as a device does it.
struct Device {
    answers: Answers,
    /// At most so many values fit in one answer.
    most: usize,
    engine: Engine,
}

impl Device {
    fn new() -> Self {
        let engine = Engine { id: vec![0x80, 0, 0, 9, 3, 1, 2, 3], boots: 7, time: 90_000 };
        Self { answers: answers(), most: 100, engine }
    }

    fn answer(&self, question: &[u8]) -> Option<Vec<u8>> {
        let (tag, contents) = Reader(question).take()?;
        let mut r = Reader(contents);
        let (id, _, most) = (r.integer()?, r.integer()?, r.integer()?);
        let mut list = r.inside(SEQUENCE)?;
        let mut names = Vec::new();
        while !list.is_empty() {
            names.push(super::ber::read_oid(list.inside(SEQUENCE)?.expect(OID)?)?);
        }
        let mut values = Vec::new();
        for name in &names {
            let after = self.answers.now().range(name.clone()..).filter(|(o, _)| *o != name);
            let after = after.map(|(o, v)| (o.clone(), v.clone()));
            let end = (name.clone(), Value::Missing);
            match tag {
                0xA0 => {
                    let value = self.answers.now().get(name).cloned();
                    values.push((name.clone(), value.unwrap_or(Value::Missing)));
                }
                0xA1 => values.push(after.chain([end]).next()?),
                0xA5 => values.extend(after.chain([end]).take(most as usize)),
                _ => panic!("a request that is not for reading: {tag:02x}"),
            }
        }
        let error = i64::from(values.len() > self.most);
        if error != 0 {
            values.clear();
        }
        let one = |(o, v): &(Oid, Value)| sequence(SEQUENCE, &[oid(o), encode(v)]);
        let list = sequence(SEQUENCE, &values.iter().map(one).collect::<Vec<_>>());
        Some(sequence(RESPONSE, &[integer(id), integer(error), integer(0), list]))
    }

    fn report(&self, id: i64, what: u32, keys: Option<&Keys>) -> Option<Vec<u8>> {
        let name = Oid::new(&[1, 3, 6, 1, 6, 3, 15, 1, 1, what, 0]);
        let list = sequence(SEQUENCE, &[sequence(SEQUENCE, &[oid(&name), integer(1)])]);
        let report = sequence(REPORT, &[integer(0), integer(0), integer(0), list]);
        let user = if keys.is_some() { USER } else { "" };
        write((id as i32, 1), &self.engine, user, keys, "", report)
    }

    fn reply(&self, packet: &[u8]) -> Option<Vec<u8>> {
        let mut r = Reader(packet).inside(SEQUENCE)?;
        if r.integer()? == 1 {
            if r.expect(OCTETS)? != b"only-read" {
                return None;
            }
            return Some(v2c("only-read", self.answer(r.0)?));
        }
        // The user of this device signs and encrypts.
        let id = r.inside(SEQUENCE)?.integer()?;
        let mut security = Reader(r.expect(OCTETS)?).inside(SEQUENCE)?;
        let (engine, _, time) =
            (security.expect(OCTETS)?, security.integer()?, security.integer()?);
        let user = security.expect(OCTETS)?;
        if engine != self.engine.id {
            return self.report(id, 4, None);
        }
        if user != USER.as_bytes() {
            return self.report(id, 3, None);
        }
        let auth = key(Hash::Sha256, AUTH, &self.engine.id)?;
        let privacy = key(Hash::Sha256, PRIVACY, &self.engine.id)?[..16].try_into().ok()?;
        let keys = Keys { hash: Hash::Sha256, auth, privacy: Some(Zeroizing::new(privacy)) };
        if security.expect(OCTETS)?.is_empty() || security.expect(OCTETS)?.is_empty() {
            return self.report(id, 1, None);
        }
        // `read` only understands answers, so the question is made to look like one.
        let Some(question) = decrypt(packet, &keys) else { return self.report(id, 5, None) };
        if (time - self.engine.time).abs() > 150 {
            let signed = Keys { hash: keys.hash, auth: keys.auth, privacy: None };
            return self.report(id, 2, Some(&signed));
        }
        let answer = match self.answer(&question) {
            Some(answer) => answer,
            None => return self.report(id, 6, None),
        };
        write((id as i32, 2), &self.engine, USER, Some(&keys), "", answer)
    }
}

/// The question inside an encrypted message, when its signature is right.
fn decrypt(packet: &[u8], keys: &Keys) -> Option<Vec<u8>> {
    let mut r = Reader(packet).inside(SEQUENCE)?;
    let _ = (r.integer()?, r.inside(SEQUENCE)?);
    let mut s = Reader(r.expect(OCTETS)?).inside(SEQUENCE)?;
    let (_, boots, time) = (s.expect(OCTETS)?, s.integer()?, s.integer()?);
    let _ = s.expect(OCTETS)?;
    let (signature, salt) = (s.expect(OCTETS)?, s.expect(OCTETS)?);
    let at = signature.as_ptr() as usize - packet.as_ptr() as usize;
    let mut blank = packet.to_vec();
    blank[at..at + signature.len()].fill(0);
    let right = crate::win::crypt::hmac(keys.hash, &keys.auth, &blank)?;
    if right[..24] != *signature {
        return None;
    }
    let mut data = r.expect(OCTETS)?.to_vec();
    let (boots, time) = ((boots as u32).to_be_bytes(), (time as u32).to_be_bytes());
    let iv = [&boots[..], &time[..], salt].concat().try_into().ok()?;
    crate::win::crypt::aes_cfb(keys.privacy.as_ref()?, iv, &mut data, false)?;
    let read = |data: &[u8]| {
        let mut scoped = Reader(data).inside(SEQUENCE)?;
        let _ = (scoped.expect(OCTETS)?, scoped.expect(OCTETS)?);
        Some(scoped.0.to_vec())
    };
    // Nonsense when the key is another one; the device then says so.
    Some(read(&data).unwrap_or_default())
}

/// Gives every packet to a function, and gives back what it says.
struct Line<F: Fn(&[u8]) -> Vec<Vec<u8>>>(F, RefCell<VecDeque<Vec<u8>>>);

impl<F: Fn(&[u8]) -> Vec<Vec<u8>>> Wire for Line<F> {
    fn send(&self, packet: &[u8]) -> io::Result<()> {
        self.1.borrow_mut().extend((self.0)(packet));
        Ok(())
    }

    fn receive(&self, wait: Duration) -> Option<Vec<u8>> {
        let next = self.1.borrow_mut().pop_front();
        if next.is_none() {
            std::thread::sleep(wait);
        }
        next
    }
}

fn session<F: Fn(&[u8]) -> Vec<Vec<u8>>>(login: Login, reply: F) -> Session<Line<F>> {
    Session::new(Line(reply, RefCell::default()), login, quick(), StopFlag::default())
}

fn to(device: Device) -> impl Fn(&[u8]) -> Vec<Vec<u8>> {
    move |p| device.reply(p).into_iter().collect()
}

fn name() -> Oid {
    Oid::new(&[1, 3, 6, 1, 2, 1, 1, 5, 0])
}

fn column() -> Oid {
    Oid::new(&[1, 3, 6, 1, 2, 1, 2, 2, 1, 5])
}

fn all_is_read(agent: &mut dyn Agent) {
    let unknown = Oid::new(&[1, 3, 6, 1, 9]);
    let values = agent.get(&[name(), unknown]).unwrap();
    assert_eq!(values, [Value::Bytes(b"SW-TANG-1".to_vec()), Value::Missing]);
    let rows = agent.table(&column()).unwrap();
    assert_eq!(rows.len(), 45);
    assert_eq!(rows[44], (vec![45], Value::Number(45)));
    assert!(agent.table(&Oid::new(&[1, 3, 6, 1, 9])).unwrap().is_empty());
}

#[test]
fn both_versions_read_values_and_tables() {
    all_is_read(&mut session(v2("only-read"), to(Device::new())));
    all_is_read(&mut session(v3(USER, Some(AUTH), Some(PRIVACY)), to(Device::new())));
    all_is_read(&mut answers());
}

#[test]
fn small_answers_are_enough() {
    let device = Device { most: 3, ..Device::new() };
    all_is_read(&mut session(v2("only-read"), to(device)));
}

#[test]
fn it_works_over_a_real_socket() {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let device = std::thread::spawn(move || {
        let (device, mut buffer) = (Device::new(), [0; 4096]);
        socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        while let Ok((len, from)) = socket.recv_from(&mut buffer) {
            if len == 1 {
                break;
            }
            if let Some(reply) = device.reply(&buffer[..len]) {
                socket.send_to(&reply, from).unwrap();
            }
        }
    });
    let wire = Udp::new(Ipv4Addr::LOCALHOST, port).unwrap();
    let limits = Limits { wait: Duration::from_secs(1), ..quick() };
    let login = v3(USER, Some(AUTH), Some(PRIVACY));
    let mut session = Session::new(wire, login, limits, StopFlag::default());
    all_is_read(&mut session);
    session.wire.send(&[0]).unwrap();
    device.join().unwrap();
}

#[test]
fn every_trouble_has_its_name() {
    let trouble = |login| session(login, to(Device::new())).get(&[name()]).unwrap_err();
    assert_eq!(trouble(v2("public")), Trouble::Silent);
    assert_eq!(trouble(v3("admin", Some(AUTH), Some(PRIVACY))), Trouble::UnknownUser);
    assert_eq!(trouble(v3(USER, Some("wrong"), Some(PRIVACY))), Trouble::WrongPassword);
    assert_eq!(trouble(v3(USER, Some(AUTH), Some("wrong"))), Trouble::WrongKey);
    assert_eq!(trouble(v3(USER, Some(AUTH), None)), Trouble::OtherSecurity);
    assert_eq!(trouble(v3(USER, None, None)), Trouble::OtherSecurity);
    for t in Trouble::ALL {
        assert_eq!(Trouble::ALL.iter().filter(|o| o.code() == t.code()).count(), 1);
    }
}

#[test]
fn an_answer_that_is_not_signed_is_not_believed() {
    let device = Device::new();
    let mut s = session(v3(USER, Some(AUTH), Some(PRIVACY)), move |p| {
        let reply = device.reply(p);
        // Somebody else answers first, without a signature, to every question.
        let id = Reader(p).inside(SEQUENCE).and_then(|mut r| {
            r.integer()?;
            r.inside(SEQUENCE)?.integer()
        });
        let list = sequence(SEQUENCE, &[]);
        let lie = sequence(RESPONSE, &[integer(1), integer(0), integer(0), list]);
        let lie = write((id.unwrap() as i32, 0), &device.engine, USER, None, "", lie);
        lie.into_iter().chain(reply).collect()
    });
    // The question for the engine id is not signed by anybody; the lie has the right one.
    assert_eq!(s.get(&[name()]).unwrap(), [Value::Bytes(b"SW-TANG-1".to_vec())]);
}

#[test]
fn damaged_and_endless_answers_end() {
    // The same row for ever.
    let mut s = session(v2("only-read"), |p| {
        let mut r = Reader(p).inside(SEQUENCE).unwrap();
        let _ = (r.integer(), r.expect(OCTETS));
        let id = Reader(r.take().unwrap().1).integer().unwrap();
        let one = sequence(SEQUENCE, &[oid(&column().with(&[1])), integer(1)]);
        let list = sequence(SEQUENCE, &[one]);
        let answer = sequence(RESPONSE, &[integer(id), integer(0), integer(0), list]);
        vec![v2c("only-read", answer)]
    });
    assert_eq!(s.table(&column()).unwrap().len(), 1);
    // Every length of a cut packet, and random ones.
    let device = Device::new();
    for cut in [1, 5, 20, 40] {
        let reply = |p: &[u8]| {
            let mut reply = device.reply(p).unwrap();
            reply.truncate(cut);
            vec![reply]
        };
        assert_eq!(session(v2("only-read"), reply).get(&[name()]), Err(Trouble::Silent));
    }
    let mut n = 1u32;
    for _ in 0..20_000 {
        let mut noise = [0u8; 48];
        for b in &mut noise {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *b = (n >> 24) as u8;
        }
        noise[..2].copy_from_slice(&[SEQUENCE, 46]);
        let _ = (read_v2c(&noise, "x"), read(&noise, "x", None));
    }
}

#[test]
fn too_much_and_stop_end_it() {
    let mut s = session(v2("only-read"), to(Device::new()));
    s.left = 30;
    assert_eq!(s.table(&column()), Err(Trouble::TooMuch));
    let mut s = session(v2("nobody"), to(Device::new()));
    s.stop.stop();
    assert_eq!(s.get(&[name()]), Err(Trouble::Stopped));
}
