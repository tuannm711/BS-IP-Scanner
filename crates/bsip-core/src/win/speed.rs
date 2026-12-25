//! Measures speed: against a server on the internet, and between two computers with this app.
//! Only random bytes are sent, and what comes is counted and forgotten.

use super::crypt::{hash, Hash};
use super::http::{download, upload, WebError};
use super::{adapters, WindowsProber};
use crate::probe::{Echo, Prober};
use crate::profile::vault::random;
use crate::scan::StopFlag;
use crate::speed::{fill, middle, Meter, Partner, Progress, Speed, Stage, Times, Trouble};
use crate::text::clean;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SERVER: &str = "speed.cloudflare.com";
/// The port at which a computer waits for another one.
pub const PORT: u16 = 47_908;
/// How long a code is good for.
pub const VALID: Duration = Duration::from_secs(300);

const WEB_LANES: usize = 6;
const PAIR_LANES: usize = 4;
/// Of one request to the server. It refuses much larger ones.
const REQUEST: u64 = 25_000_000;
/// One direction ends after so many bytes.
const MOST_WEB: u64 = 1_500_000_000;
const MOST_PAIR: u64 = 20_000_000_000;
const PART: usize = 128 * 1024;
const WAIT: Duration = Duration::from_secs(4);
const HELLO: [u8; 8] = *b"BSIPSPD1";
const MOST_WRONG: usize = 3;
const MOST_GUESTS: usize = 12;

fn noise() -> Vec<u8> {
    // The same bytes again and again, but more of them than anything on the way can compress.
    let mut out = vec![0; PART];
    out.chunks_mut(32).for_each(|part| part.copy_from_slice(&random::<32>()[..part.len()]));
    out
}

/// Pings before the line is filled: the delay and the loss.
fn quiet(ping: &(dyn Fn() -> Option<f32> + Sync), stop: &StopFlag) -> (Option<f32>, Option<f32>) {
    const COUNT: usize = 15;
    let mut times = vec![];
    for _ in 0..COUNT {
        if stop.is_set() {
            break;
        }
        times.push(ping());
        std::thread::sleep(Duration::from_millis(60));
        // Nobody answers pings there: that is no loss.
        if times.len() == 3 && times.iter().all(Option::is_none) {
            return (None, None);
        }
    }
    let lost = times.iter().filter(|t| t.is_none()).count();
    let loss = (!times.is_empty()).then(|| lost as f32 / times.len() as f32);
    (middle(times.into_iter().flatten().collect()), loss)
}

/// Fills both directions one after the other, and pings all the time.
#[allow(clippy::too_many_arguments)]
fn both(
    lanes: usize,
    most: u64,
    times: Times,
    stop: &StopFlag,
    ping: &(dyn Fn() -> Option<f32> + Sync),
    down: &(dyn Fn(&Meter) + Sync),
    up: &(dyn Fn(&Meter) + Sync),
    tell: &dyn Fn(Progress),
) -> Option<Speed> {
    tell(Progress { stage: Stage::Delay, mbps: 0.0, done: 0.0 });
    let (delay, loss) = quiet(ping, stop);
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let busy = scope.spawn(|| {
            let mut times = vec![];
            while delay.is_some() && !over.load(Ordering::Relaxed) {
                times.extend(ping());
                std::thread::sleep(Duration::from_millis(200));
            }
            middle(times)
        });
        let run = |stage, lane, from: f32| {
            fill(lanes, times, most, stop, lane, |mbps, share| {
                tell(Progress { stage, mbps, done: from + share / 2.0 });
            })
        };
        let down = run(Stage::Down, down, 0.0);
        let up = down.and_then(|_| run(Stage::Up, up, 0.5));
        over.store(true, Ordering::Relaxed);
        let busy = busy.join().ok().flatten();
        Some(Speed { down: down?, up: up?, delay, busy, loss })
    })
}

/// The speed of the internet, with the server of Cloudflare.
pub fn internet(stop: &StopFlag, tell: &dyn Fn(Progress)) -> Result<Speed, Trouble> {
    let found = (SERVER, 443).to_socket_addrs().map_err(|_| Trouble::NoAnswer)?;
    let ip = found.into_iter().find_map(|a| match a.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    });
    let prober = WindowsProber::new().map_err(|_| Trouble::NoAnswer)?;
    let ping = || ping(&prober, ip?);
    let fault = Mutex::new(None);
    // One request after the other, as long as the server wants.
    let ask = |meter: &Meter, one: &dyn Fn() -> Result<(), WebError>| {
        while !meter.is_over() {
            match one() {
                Ok(()) => {}
                Err(WebError::Status(status)) => {
                    // The other connections would go on alone, and the line would look slow.
                    if !meter.end(Times::REAL) {
                        *fault.lock().unwrap_or_else(|e| e.into_inner()) = Some(status);
                    }
                    return;
                }
                Err(_) => return,
            }
        }
    };
    let down = |meter: &Meter| {
        let path = format!("/__down?bytes={REQUEST}");
        ask(meter, &|| {
            download(SERVER, &path, REQUEST, WAIT, &|| meter.is_over(), &mut |part| {
                meter.add(part.len());
                Ok(())
            })
        });
    };
    let data = noise();
    let up = |meter: &Meter| {
        ask(meter, &|| {
            upload(SERVER, "/__up", REQUEST, WAIT, &data, &|sent| meter.add(sent))
        });
    };
    let speed = both(WEB_LANES, MOST_WEB, Times::REAL, stop, &ping, &down, &up, tell);
    let status = *fault.lock().unwrap_or_else(|e| e.into_inner());
    match speed {
        _ if stop.is_set() => Err(Trouble::Stopped),
        Some(speed) if status.is_none() => Ok(speed),
        _ => Err(status.map_or(Trouble::NoAnswer, Trouble::Refused)),
    }
}

fn ping(prober: &dyn Prober, ip: Ipv4Addr) -> Option<f32> {
    match prober.echo(ip, 128, Duration::from_secs(1)) {
        Some((_, ms, Echo::Target)) => Some(ms),
        _ => None,
    }
}

/// What a connection between two computers is for.
const TALK: u8 = b'T';
const TAKE: u8 = b'D';
const GIVE: u8 = b'U';

fn proof(nonce: &[u8], code: &str) -> io::Result<Vec<u8>> {
    let mut text = nonce.to_vec();
    text.extend(code.as_bytes());
    hash(Hash::Sha256, &text).ok_or_else(|| io::ErrorKind::Other.into())
}

fn write_name(stream: &mut TcpStream, name: &str) -> io::Result<()> {
    let short: String = name.chars().take(40).collect();
    stream.write_all(&[short.len() as u8])?;
    stream.write_all(short.as_bytes())
}

/// Nothing came within the time limit of a read.
fn is_late(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}

fn read_name(stream: &mut TcpStream) -> io::Result<String> {
    let mut len = [0];
    stream.read_exact(&mut len)?;
    let mut text = vec![0; usize::from(len[0])];
    stream.read_exact(&mut text)?;
    Ok(clean(&String::from_utf8_lossy(&text)).unwrap_or_default())
}

/// The name of this computer.
pub fn own_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// The address at which another computer in the network reaches this one.
pub fn own_address() -> Option<Ipv4Addr> {
    adapters().ok()?.first().map(|a| a.ip)
}

/// Waits for one other computer.
pub struct Host {
    listener: TcpListener,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HostNews {
    /// Somebody with the right code is here.
    Came(Partner),
}

struct Guests<'a> {
    code: &'a str,
    name: &'a str,
    over: AtomicBool,
    wrong: AtomicUsize,
    /// Only this one may come again.
    guest: Mutex<Option<Ipv4Addr>>,
    result: Mutex<Option<(Partner, Speed)>>,
    tell: &'a (dyn Fn(HostNews) + Sync),
}

impl Host {
    pub fn open(ip: Ipv4Addr, port: u16) -> Result<Self, Trouble> {
        let listener = TcpListener::bind((ip, port)).map_err(|_| Trouble::Busy)?;
        listener.set_nonblocking(true).map_err(|_| Trouble::Busy)?;
        let code = format!("{:06}", u64::from_ne_bytes(random()) % 1_000_000);
        Ok(Self { listener, code })
    }

    pub fn address(&self) -> Option<SocketAddrV4> {
        match self.listener.local_addr().ok()? {
            SocketAddr::V4(a) => Some(a),
            SocketAddr::V6(_) => None,
        }
    }

    /// Until one measurement is done, the time is up, or somebody guesses. What the other
    /// computer receives is what this one sends.
    pub fn run(
        self,
        valid: Duration,
        name: &str,
        stop: &StopFlag,
        tell: &(dyn Fn(HostNews) + Sync),
    ) -> Result<(Partner, Speed), Trouble> {
        let guests = Guests {
            code: &self.code,
            name,
            over: AtomicBool::new(false),
            wrong: AtomicUsize::new(0),
            guest: Mutex::new(None),
            result: Mutex::new(None),
            tell,
        };
        let (start, count) = (Instant::now(), AtomicUsize::new(0));
        let (guests, count) = (&guests, &count);
        let end = std::thread::scope(|scope| {
            let end = loop {
                let is_here = guests.guest.lock().is_ok_and(|g| g.is_some());
                // Who came in the last second may still finish.
                let limit = if is_here { valid + Duration::from_secs(60) } else { valid };
                if guests.over.load(Ordering::Relaxed) {
                    break None;
                } else if stop.is_set() {
                    break Some(Trouble::Stopped);
                } else if guests.wrong.load(Ordering::Relaxed) >= MOST_WRONG {
                    break Some(Trouble::WrongCode);
                } else if start.elapsed() > limit {
                    break Some(Trouble::Late);
                }
                let Ok((stream, SocketAddr::V4(from))) = self.listener.accept() else {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                };
                if count.load(Ordering::Relaxed) >= MOST_GUESTS {
                    continue;
                }
                count.fetch_add(1, Ordering::Relaxed);
                scope.spawn(move || {
                    let _ = guests.serve(stream, *from.ip());
                    count.fetch_sub(1, Ordering::Relaxed);
                });
            };
            guests.over.store(true, Ordering::Relaxed);
            end
        });
        let result = guests.result.lock().ok().and_then(|mut r| r.take());
        match end {
            Some(trouble) => Err(trouble),
            None => result.ok_or(Trouble::NoAnswer),
        }
    }
}

impl Guests<'_> {
    fn is_over(&self) -> bool {
        self.over.load(Ordering::Relaxed)
    }

    fn serve(&self, mut stream: TcpStream, from: Ipv4Addr) -> io::Result<()> {
        // Sockets of a listener that does not wait do not wait either.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(WAIT))?;
        stream.set_write_timeout(Some(WAIT))?;
        let nonce: [u8; 16] = random();
        stream.write_all(&HELLO)?;
        stream.write_all(&nonce)?;
        let mut answer = [0; 33];
        stream.read_exact(&mut answer)?;
        let (told, kind) = (&answer[..32], answer[32]);
        let is_known = {
            let mut guest = self.guest.lock().unwrap_or_else(|e| e.into_inner());
            let is_right = told == proof(&nonce, self.code)?;
            if !is_right {
                self.wrong.fetch_add(1, Ordering::Relaxed);
            }
            // The code is good for one computer and one measurement.
            let may = is_right && match (*guest, kind) {
                (None, TALK) => true,
                (Some(ip), TAKE | GIVE) => ip == from,
                _ => false,
            };
            if may {
                *guest = Some(from);
            }
            may
        };
        stream.write_all(&[u8::from(is_known)])?;
        if !is_known {
            return Ok(());
        }
        match kind {
            TAKE => {
                let data = noise();
                while !self.is_over() {
                    stream.write_all(&data)?;
                }
                Ok(())
            }
            GIVE => {
                let mut data = vec![0; PART];
                while !self.is_over() && stream.read(&mut data)? > 0 {}
                Ok(())
            }
            _ => {
                let done = self.talk(&mut stream, from);
                // Without the guest there is nothing to wait for.
                self.over.store(true, Ordering::Relaxed);
                done
            }
        }
    }

    fn talk(&self, stream: &mut TcpStream, from: Ipv4Addr) -> io::Result<()> {
        write_name(stream, self.name)?;
        let partner = Partner { ip: from, name: read_name(stream)? };
        (self.tell)(HostNews::Came(partner.clone()));
        stream.set_read_timeout(Some(Duration::from_millis(200)))?;
        let (mut numbers, mut have, start) = ([0; 12], 0, Instant::now());
        // In small steps, so that a stop is heard also when the other computer is gone.
        while have < numbers.len() {
            match stream.read(&mut numbers[have..]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => have += n,
                Err(e) if is_late(&e) => {
                    if self.is_over() || start.elapsed() > Duration::from_secs(60) {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        let number = |at: usize| {
            let bytes = [numbers[at], numbers[at + 1], numbers[at + 2], numbers[at + 3]];
            Some(f32::from_be_bytes(bytes)).filter(|n| n.is_finite() && *n >= 0.0)
        };
        if let (Some(down), Some(up)) = (number(0), number(4)) {
            // What the other one received was sent from here.
            let speed = Speed { down: up, up: down, delay: number(8), busy: None, loss: None };
            *self.result.lock().unwrap_or_else(|e| e.into_inner()) = Some((partner, speed));
        }
        Ok(())
    }
}

fn enter(to: SocketAddrV4, code: &str, kind: u8) -> Result<TcpStream, Trouble> {
    let open = || -> io::Result<(TcpStream, bool)> {
        let mut stream = TcpStream::connect_timeout(&to.into(), WAIT)?;
        stream.set_read_timeout(Some(WAIT))?;
        stream.set_write_timeout(Some(WAIT))?;
        let mut hello = [0; 24];
        stream.read_exact(&mut hello)?;
        if hello[..8] != HELLO {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut answer = proof(&hello[8..], code)?;
        answer.push(kind);
        stream.write_all(&answer)?;
        let mut is_right = [0];
        stream.read_exact(&mut is_right)?;
        Ok((stream, is_right[0] == 1))
    };
    match open() {
        Ok((stream, true)) => Ok(stream),
        Ok(_) => Err(Trouble::WrongCode),
        Err(_) => Err(Trouble::NoAnswer),
    }
}

/// Measures with the computer that waits at `to`.
pub fn guest(
    to: SocketAddrV4,
    code: &str,
    name: &str,
    times: Times,
    stop: &StopFlag,
    ask: &(dyn Fn() -> Option<f32> + Sync),
    tell: &dyn Fn(Progress),
) -> Result<(Partner, Speed), Trouble> {
    let mut talk = enter(to, code, TALK)?;
    let their_name = read_name(&mut talk).map_err(|_| Trouble::NoAnswer)?;
    write_name(&mut talk, name).map_err(|_| Trouble::NoAnswer)?;
    let down = |meter: &Meter| {
        let Ok(mut stream) = enter(to, code, TAKE) else { return };
        let mut data = vec![0; PART];
        while !meter.is_over() {
            match stream.read(&mut data) {
                Ok(n) if n > 0 => meter.add(n),
                _ => return,
            };
        }
    };
    let data = noise();
    let up = |meter: &Meter| {
        let Ok(mut stream) = enter(to, code, GIVE) else { return };
        while !meter.is_over() {
            match stream.write(&data) {
                Ok(n) if n > 0 => meter.add(n),
                _ => return,
            };
        }
    };
    let speed = both(PAIR_LANES, MOST_PAIR, times, stop, ask, &down, &up, tell);
    if stop.is_set() {
        return Err(Trouble::Stopped);
    }
    let speed = speed.ok_or(Trouble::NoAnswer)?;
    let mut numbers = vec![];
    for n in [speed.down, speed.up, speed.delay.unwrap_or(f32::NAN)] {
        numbers.extend(n.to_be_bytes());
    }
    // It is measured, also when the other one does not hear the result any more.
    let _ = talk.write_all(&numbers);
    Ok((Partner { ip: *to.ip(), name: their_name }, speed))
}

/// The same with pings through Windows.
pub fn measure_with(
    ip: Ipv4Addr,
    code: &str,
    stop: &StopFlag,
    tell: &dyn Fn(Progress),
) -> Result<(Partner, Speed), Trouble> {
    let prober = WindowsProber::new().map_err(|_| Trouble::NoAnswer)?;
    let ask = || ping(&prober, ip);
    guest(SocketAddrV4::new(ip, PORT), code, &own_name(), Times::REAL, stop, &ask, tell)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Times =
        Times { warm: Duration::from_millis(100), all: Duration::from_millis(400) };

    fn host() -> (Host, SocketAddrV4, String) {
        let host = Host::open(Ipv4Addr::LOCALHOST, 0).unwrap();
        let (to, code) = (host.address().unwrap(), host.code.clone());
        (host, to, code)
    }

    #[test]
    fn two_computers_measure_the_same() {
        let (host, to, code) = host();
        assert_eq!(code.len(), 6);
        let thread = std::thread::spawn(move || {
            let came = Mutex::new(vec![]);
            let stop = StopFlag::default();
            let tell = |news| came.lock().unwrap().push(news);
            let got = host.run(Duration::from_secs(20), "HOST", &stop, &tell);
            (got, came.into_inner().unwrap())
        });
        let stop = StopFlag::default();
        let (partner, speed) =
            guest(to, &code, "GUEST", SHORT, &stop, &|| Some(0.5), &|_| {}).unwrap();
        assert_eq!(partner, Partner { ip: Ipv4Addr::LOCALHOST, name: "HOST".into() });
        assert!(speed.down > 1.0 && speed.up > 1.0, "{speed:?}");
        assert_eq!((speed.delay, speed.busy, speed.loss), (Some(0.5), Some(0.5), Some(0.0)));
        let (got, came) = thread.join().unwrap();
        let (their, theirs) = got.unwrap();
        assert_eq!(their.name, "GUEST");
        assert_eq!((theirs.down, theirs.up), (speed.up, speed.down));
        assert_eq!(came, [HostNews::Came(their)]);
        // The code was for one time.
        assert!(matches!(enter(to, &code, TALK), Err(Trouble::NoAnswer)));
    }

    #[test]
    fn a_wrong_code_is_tried_three_times() {
        let (host, to, code) = host();
        let thread = std::thread::spawn(move || {
            host.run(Duration::from_secs(20), "HOST", &StopFlag::default(), &|_| {})
        });
        // Data without having talked is not given either, but is no guess.
        assert!(matches!(enter(to, &code, TAKE), Err(Trouble::WrongCode)));
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..3 {
            assert!(enter(to, wrong, TALK).is_err());
        }
        assert_eq!(thread.join().unwrap().unwrap_err(), Trouble::WrongCode);
        assert!(matches!(enter(to, &code, TALK), Err(Trouble::NoAnswer)));
    }

    #[test]
    fn a_stop_is_heard_while_the_other_one_is_silent() {
        let (host, to, code) = host();
        let stop = StopFlag::default();
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            host.run(Duration::from_secs(60), "HOST", &stopped, &|_| {})
        });
        let mut talk = enter(to, &code, TALK).unwrap();
        read_name(&mut talk).unwrap();
        write_name(&mut talk, "GUEST").unwrap();
        // It stays connected and says nothing more.
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        stop.stop();
        assert_eq!(thread.join().unwrap().unwrap_err(), Trouble::Stopped);
        assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
    }

    #[test]
    fn nobody_comes() {
        let run = |host: Host, stop: &StopFlag| {
            host.run(Duration::from_millis(80), "HOST", stop, &|_| {}).unwrap_err()
        };
        assert_eq!(run(host().0, &StopFlag::default()), Trouble::Late);
        let stop = StopFlag::default();
        stop.stop();
        assert_eq!(run(host().0, &stop), Trouble::Stopped);
    }
}
