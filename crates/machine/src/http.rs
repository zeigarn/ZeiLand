// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! A small HTTPS GET over WinHTTP, for the update check, the weather and calendars. It says "ZeiLand" and nothing
//! else about this PC: no cookies, no sign-in, no version.
use std::{
    fmt,
    io::Write,
    path::Path,
    ptr::{null, null_mut},
    sync::OnceLock,
    time::{Duration, Instant},
};

use windows::{
    Win32::Networking::WinHttp::*,
    core::{Error, HRESULT, HSTRING, PCWSTR, h, w},
};

use crate::os;

#[derive(Debug)]
pub enum Failure {
    /// The address isn't an https one (or has a user name in it).
    Address,
    /// No answer: offline, name not found, refused, certificate not trusted.
    Unreachable(Error),
    Timeout,
    /// Longer than the caller was ready for.
    TooLarge,
    /// The server answered, but not with 200.
    Status(u16),
    /// The answer could not be written down.
    File(std::io::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Failure::Address => write!(f, "not an https address"),
            Failure::Unreachable(e) => write!(f, "no connection ({:#010x})", e.code().0),
            Failure::Timeout => write!(f, "no answer in time"),
            Failure::TooLarge => write!(f, "the answer is too long"),
            Failure::Status(code) => write!(f, "the server answered {code}"),
            Failure::File(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for Failure {}

/// What to ask for. `Request::new(url)` allows a megabyte and twenty seconds.
#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    /// The Accept header, when the server gives different answers to the same address.
    pub accept: Option<String>,
    /// In bytes, after unpacking.
    pub limit: u64,
    /// For the whole exchange.
    pub timeout: Duration,
}

impl Request {
    pub fn new(url: impl Into<String>) -> Request {
        Request { url: url.into(), accept: None, limit: 1 << 20, timeout: Duration::from_secs(20) }
    }
}

/// Asks and hands the answer to `done`, on a thread of its own.
pub fn fetch(request: Request, done: impl FnOnce(Result<Vec<u8>, Failure>) + Send + 'static) {
    os::spawn("http", move || done(get(&request)));
}

/// The body of a 200 answer. Blocks: not for the UI thread.
pub fn get(request: &Request) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    read(request, |part| { body.extend_from_slice(part); Ok(()) })?;
    Ok(body)
}

/// Writes the body of a 200 answer to a file; what was written of a broken download is removed. Blocks.
pub fn download(request: &Request, to: &Path) -> Result<(), Failure> {
    let mut file = std::fs::File::create(to).map_err(Failure::File)?;
    let done = read(request, |part| file.write_all(part)).and_then(|()| file.sync_all().map_err(Failure::File));
    drop(file);
    if done.is_err() { let _ = std::fs::remove_file(to); }
    done
}

struct Internet(*mut std::ffi::c_void);
impl Drop for Internet { fn drop(&mut self) { unsafe { let _ = WinHttpCloseHandle(self.0); } } }
// WinHTTP handles may be used from any thread; the session is only ever used to open connections.
unsafe impl Send for Internet {}
unsafe impl Sync for Internet {}

impl Internet {
    fn new(handle: *mut std::ffi::c_void) -> Result<Internet, Failure> {
        if handle.is_null() { Err(failure(Error::from_thread())) } else { Ok(Internet(handle)) }
    }
    fn set(&self, option: u32, value: u32) { unsafe { let _ = WinHttpSetOption(Some(self.0), option, Some(&value.to_ne_bytes())); } }
}

fn failure(e: Error) -> Failure {
    if e.code() == HRESULT::from_win32(ERROR_WINHTTP_TIMEOUT) { Failure::Timeout } else { Failure::Unreachable(e) }
}

/// One session for all: it remembers the proxy and keeps connections open for the next request.
fn session() -> Result<&'static Internet, Failure> {
    static SESSION: OnceLock<Internet> = OnceLock::new();
    if let Some(open) = SESSION.get() { return Ok(open); }
    let open = Internet::new(unsafe { WinHttpOpen(h!("ZeiLand"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0) })?;
    // Only gzip: some servers (Open-Meteo) mean something else by "deflate" than WinHTTP, which then gives up.
    open.set(WINHTTP_OPTION_DECOMPRESSION, WINHTTP_DECOMPRESSION_FLAG_GZIP);
    Ok(SESSION.get_or_init(|| open))
}

/// Host, port and path of an address we are ready to call.
fn crack(url: &str) -> Option<(HSTRING, u16, HSTRING)> {
    let wide: Vec<u16> = url.encode_utf16().collect();
    // WinHTTP takes a length of 0 for "look for the end yourself".
    if wide.is_empty() { return None; }
    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX, dwUserNameLength: u32::MAX, dwUrlPathLength: u32::MAX, dwExtraInfoLength: u32::MAX,
        ..Default::default()
    };
    unsafe { WinHttpCrackUrl(&wide, 0, &mut parts).ok()?; }
    if parts.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS || parts.dwUserNameLength > 0 || parts.dwHostNameLength == 0 { return None; }
    let piece = |at: *mut u16, len: u32| if at.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(at, len as usize) } };
    let mut path = piece(parts.lpszUrlPath.0, parts.dwUrlPathLength).to_vec();
    if path.is_empty() { path.push(b'/' as u16); }
    // What follows a # is for the browser, not for the server.
    path.extend(piece(parts.lpszExtraInfo.0, parts.dwExtraInfoLength).iter().take_while(|c| **c != b'#' as u16));
    Some((HSTRING::from_wide(piece(parts.lpszHostName.0, parts.dwHostNameLength)), parts.nPort, HSTRING::from_wide(&path)))
}

fn read(ask: &Request, mut take: impl FnMut(&[u8]) -> std::io::Result<()>) -> Result<(), Failure> {
    let (host, port, path) = crack(&ask.url).ok_or(Failure::Address)?;
    let end = Instant::now() + ask.timeout;
    unsafe {
        let connection = Internet::new(WinHttpConnect(session()?.0, &host, port, 0))?;
        let request = Internet::new(WinHttpOpenRequest(connection.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), null(), WINHTTP_FLAG_SECURE))?;
        request.set(WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION);
        request.set(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP);
        // WinHTTP counts the time of each step on its own, so before each one it is told what is left of the whole.
        let hurry = || {
            let left = end.checked_duration_since(Instant::now()).ok_or(Failure::Timeout)?.as_millis().clamp(1, i32::MAX as u128) as i32;
            WinHttpSetTimeouts(request.0, left, left, left, left).map_err(failure)
        };
        hurry()?;

        let headers: Option<Vec<u16>> = ask.accept.as_ref().map(|a| format!("Accept: {a}\r\n").encode_utf16().collect());
        WinHttpSendRequest(request.0, headers.as_deref(), None, 0, 0, 0).map_err(failure)?;
        hurry()?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(failure)?;
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some((&raw mut status).cast()), &mut size, null_mut())
            .map_err(failure)?;
        if status != 200 { return Err(Failure::Status(status as u16)); }

        let mut part = vec![0u8; 64 << 10];
        let mut total = 0u64;
        loop {
            hurry()?;
            let mut got = 0u32;
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut got).map_err(failure)?;
            if got == 0 { return Ok(()); }
            total += got as u64;
            if total > ask.limit { return Err(Failure::TooLarge); }
            take(&part[..got as usize]).map_err(Failure::File)?;
        }
    }
}

/// A piece of text as part of a query ("São Paulo" -> "S%C3%A3o%20Paulo").
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { out.push(b as char); } else { out.push_str(&format!("%{b:02X}")); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let (host, port, path) = crack("https://api.example.org/v1/now?lat=1&lon=2#top").unwrap();
        assert_eq!((host.to_string().as_str(), port, path.to_string().as_str()), ("api.example.org", 443, "/v1/now?lat=1&lon=2"));
        assert_eq!(crack("https://example.org:8443").unwrap().1, 8443);
        assert_eq!(crack("https://example.org").unwrap().2.to_string(), "/");
        for bad in ["http://example.org/", "https://user:secret@example.org/", "ftp://example.org", "example.org", "", "https://"] {
            assert!(crack(bad).is_none(), "{bad}");
        }
        assert!(matches!(get(&Request::new("http://example.org/")), Err(Failure::Address)));
    }

    #[test]
    fn escaping() { assert_eq!(escape("São Paulo&x=1"), "S%C3%A3o%20Paulo%26x%3D1"); }
}
