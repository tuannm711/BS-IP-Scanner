//! One web request through WinHTTP, which brings its own TLS.
//!
//! It never logs in: authentication, cookies and proxies are off, so nothing of the user reaches
//! a device. Certificates are not checked, because the page is only read for its title.

use crate::identify::is_silent;
use crate::identify::web::{Page, Reply, MAX_BODY};
use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::*;

const MAX_HEADERS: u32 = 16 * 1024;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }

    fn set(&self, option: u32, value: u32) -> bool {
        // SAFETY: the options used here take four bytes, which are read during the call.
        unsafe { WinHttpSetOption(self.0, option, (&value as *const u32).cast(), 4) != 0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Reads a page. Redirects are given back, not followed.
pub fn get(ip: Ipv4Addr, page: &Page, timeout: Duration) -> Option<Reply> {
    request(ip, page, None, timeout)
}

/// Sends a question with a body, as IPP needs.
pub fn post(
    ip: Ipv4Addr,
    page: &Page,
    content_type: &str,
    body: &[u8],
    timeout: Duration,
) -> Option<Reply> {
    request(ip, page, Some((content_type, body)), timeout)
}

fn request(
    ip: Ipv4Addr,
    page: &Page,
    body: Option<(&str, &[u8])>,
    timeout: Duration,
) -> Option<Reply> {
    if is_silent(page.port) {
        return None;
    }
    let end = Instant::now() + timeout;
    let ms = timeout.as_millis().clamp(1, 60_000) as i32;
    let (agent, host, path) = (wide("BS IP Scanner"), wide(&ip.to_string()), wide(&page.path));
    let verb = wide(if body.is_some() { "POST" } else { "GET" });
    let kind = body.map(|(kind, _)| wide(&format!("Content-Type: {kind}")));
    let data = body.map_or(&[][..], |(_, data)| data);
    // SAFETY: every text ends with zero and lives until the end of the function, as do the body
    // and the handles, which are dropped in the opposite order.
    unsafe {
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_NO_PROXY, null(), null(), 0);
        let session = Handle::new(session)?;
        if WinHttpSetTimeouts(session.0, ms, ms, ms, ms) == 0 {
            return None;
        }
        session.set(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, ms as u32);
        // Old devices know only old versions of TLS. Without this only new ones are used.
        let old = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_1;
        let all = old | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
        if !session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, all | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3)
        {
            session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, all);
        }
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), page.port, 0))?;
        let flags = if page.secure { WINHTTP_FLAG_SECURE } else { 0 };
        let (verb, path) = (verb.as_ptr(), path.as_ptr());
        let request =
            WinHttpOpenRequest(connection.0, verb, path, null(), null(), null(), flags);
        let request = Handle::new(request)?;
        let off = WINHTTP_DISABLE_AUTHENTICATION
            | WINHTTP_DISABLE_COOKIES
            | WINHTTP_DISABLE_REDIRECTS
            | WINHTTP_DISABLE_KEEP_ALIVE;
        if !request.set(WINHTTP_OPTION_DISABLE_FEATURE, off) {
            return None;
        }
        if page.secure {
            let ignore = SECURITY_FLAG_IGNORE_UNKNOWN_CA
                | SECURITY_FLAG_IGNORE_CERT_WRONG_USAGE
                | SECURITY_FLAG_IGNORE_CERT_CN_INVALID
                | SECURITY_FLAG_IGNORE_CERT_DATE_INVALID;
            request.set(WINHTTP_OPTION_SECURITY_FLAGS, ignore);
            // Never offer a certificate of the user.
            WinHttpSetOption(request.0, WINHTTP_OPTION_CLIENT_CERT_CONTEXT, null(), 0);
        }
        let headers = kind.as_ref().map_or(null(), |k| k.as_ptr());
        let headers_len = kind.as_ref().map_or(0, |k| k.len() as u32 - 1);
        let len = data.len() as u32;
        let sent =
            WinHttpSendRequest(request.0, headers, headers_len, data.as_ptr().cast(), len, len, 0);
        if sent == 0 || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 {
            return None;
        }
        let headers = read_headers(&request)?;
        // The first line is "HTTP/1.1 200 OK".
        let status = headers.split_whitespace().nth(1)?.parse().ok()?;
        let body = read_body(&request, end);
        Some(Reply { status, headers, body })
    }
}

/// The body, up to the most that is ever read.
fn read_body(request: &Handle, end: Instant) -> Vec<u8> {
    let mut body = vec![0u8; MAX_BODY];
    let mut have = 0;
    while have < MAX_BODY && Instant::now() < end {
        let (mut got, room) = (0u32, (MAX_BODY - have) as u32);
        let into = body[have..].as_mut_ptr().cast();
        // SAFETY: there is room for `room` bytes behind `into`.
        if unsafe { WinHttpReadData(request.0, into, room, &mut got) } == 0 || got == 0 {
            break;
        }
        have += got as usize;
    }
    body.truncate(have);
    body
}

/// Sends a form to a server on the internet. Unlike with devices the certificate has to be right,
/// and the proxy of this computer is used. Gives the status and the body.
pub fn post_form(
    host: &str,
    path: &str,
    form: &str,
    timeout: Duration,
) -> Option<(u16, Vec<u8>)> {
    let end = Instant::now() + timeout;
    let ms = timeout.as_millis().clamp(1, 60_000) as i32;
    let (agent, host, path) = (wide("BS IP Scanner"), wide(host), wide(path));
    let (verb, kind) = (wide("POST"), wide("Content-Type: application/x-www-form-urlencoded"));
    // SAFETY: every text ends with zero and lives until the end of the function, as do the form
    // and the handles, which are dropped in the opposite order.
    unsafe {
        let proxy = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(agent.as_ptr(), proxy, null(), null(), 0))?;
        if WinHttpSetTimeouts(session.0, ms, ms, ms, ms) == 0 {
            return None;
        }
        session.set(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, ms as u32);
        let new = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
        if !session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, new | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3)
            && !session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, new)
        {
            return None;
        }
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let (verb, path, flags) = (verb.as_ptr(), path.as_ptr(), WINHTTP_FLAG_SECURE);
        let request = WinHttpOpenRequest(connection.0, verb, path, null(), null(), null(), flags);
        let request = Handle::new(request)?;
        let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        if !request.set(WINHTTP_OPTION_DISABLE_FEATURE, off) {
            return None;
        }
        let (len, data) = (form.len() as u32, form.as_ptr().cast());
        let kind_len = kind.len() as u32 - 1;
        if WinHttpSendRequest(request.0, kind.as_ptr(), kind_len, data, len, len, 0) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let headers = read_headers(&request)?;
        let status = headers.split_whitespace().nth(1)?.parse().ok()?;
        Some((status, read_body(&request, end)))
    }
}

#[derive(Debug)]
pub enum WebError {
    NoAnswer,
    /// Not 200.
    Status(u16),
    /// More than was allowed.
    TooLong,
    Stopped,
    /// What came could not be kept.
    Io(std::io::Error),
}

/// Reads a file from the internet, over HTTPS with a certificate that is right, and gives it on
/// in pieces. Redirects are followed as long as they stay with HTTPS. `wait` is for one step and
/// not for the whole file.
pub fn download(
    host: &str,
    path: &str,
    most: u64,
    wait: Duration,
    is_stopped: &dyn Fn() -> bool,
    take: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
) -> Result<(), WebError> {
    let ms = wait.as_millis().clamp(1, 60_000) as i32;
    let (agent, host, path, verb) =
        (wide("BS IP Scanner"), wide(host), wide(path), wide("GET"));
    let none = WebError::NoAnswer;
    // SAFETY: every text ends with zero and lives until the end of the function, as do the
    // handles, which are dropped in the opposite order.
    let request = unsafe {
        let proxy = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = WinHttpOpen(agent.as_ptr(), proxy, null(), null(), 0);
        let session = Handle::new(session).ok_or(WebError::NoAnswer)?;
        if WinHttpSetTimeouts(session.0, ms, ms, ms, ms) == 0 {
            return Err(none);
        }
        session.set(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, ms as u32);
        let new = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
        if !session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, new | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3)
            && !session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, new)
        {
            return Err(none);
        }
        let connection = WinHttpConnect(session.0, host.as_ptr(), 443, 0);
        let connection = Handle::new(connection).ok_or(WebError::NoAnswer)?;
        let (verb, path, flags) = (verb.as_ptr(), path.as_ptr(), WINHTTP_FLAG_SECURE);
        let request = WinHttpOpenRequest(connection.0, verb, path, null(), null(), null(), flags);
        let request = Handle::new(request).ok_or(WebError::NoAnswer)?;
        let https = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        if !request.set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES)
            || !request.set(WINHTTP_OPTION_REDIRECT_POLICY, https)
            || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return Err(none);
        }
        (request, connection, session)
    };
    let headers = read_headers(&request.0).ok_or(WebError::NoAnswer)?;
    let status = headers.split_whitespace().nth(1).and_then(|t| t.parse().ok());
    match status {
        Some(200) => {}
        Some(other) => return Err(WebError::Status(other)),
        None => return Err(none),
    }
    let (mut buffer, mut have) = (vec![0u8; 64 * 1024], 0);
    loop {
        if is_stopped() {
            return Err(WebError::Stopped);
        }
        let (mut got, room) = (0u32, buffer.len() as u32);
        // SAFETY: the buffer has room for `room` bytes.
        let ok = unsafe {
            WinHttpReadData(request.0 .0, buffer.as_mut_ptr().cast(), room, &mut got)
        };
        if ok == 0 {
            return Err(WebError::NoAnswer);
        }
        if got == 0 {
            return Ok(());
        }
        have += u64::from(got);
        if have > most {
            return Err(WebError::TooLong);
        }
        take(&buffer[..got as usize]).map_err(WebError::Io)?;
    }
}

fn read_headers(request: &Handle) -> Option<String> {
    let mut buffer = vec![0u16; MAX_HEADERS as usize];
    let mut size = MAX_HEADERS * 2;
    // SAFETY: the buffer has room for `size` bytes, and the call sets `size` to what it wrote.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_RAW_HEADERS_CRLF,
            null(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then(|| String::from_utf16_lossy(&buffer[..(size / 2) as usize]))
}
