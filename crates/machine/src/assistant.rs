// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The link to ZEI, the voice assistant, when it runs: it shows what it hears and answers on the island and uses the
//! island's timer. ZEI is the server; this side looks for its pipe every few seconds, which is one failed file open
//! while it isn't there. One JSON object to a line, both ways (ZEI's docs/protocol.md).
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::SeqCst}},
    time::Duration,
};

use serde_json::{Map, Value};
use windows::{
    Win32::{
        Foundation::*,
        Security::{Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT}, EqualSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID},
        Storage::FileSystem::*,
        System::{IO::*, Pipes::GetNamedPipeServerProcessId},
    },
    core::{HSTRING, Owned},
};
use zei_core::Sink;

use crate::{elevation::user_sid, os::{self, wait_any}, processes};

const PIPE: &str = r"\\.\pipe\ZEI.Island";
/// 2: "step" (a task's steps, live), "ask" (a question with choices to click) and "choose" back.
const PROTOCOL: u32 = 2;
const RETRY: Duration = Duration::from_secs(3);

/// One line from ZEI; `what` (its "type") says which of the fields matter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    /// "assistant", "heard", "reply", "confirm", "timer", "step" or "ask".
    pub what: String,
    /// assistant: "listening", "thinking" or "idle".
    pub state: Option<String>,
    /// heard, reply, confirm, step, ask: what to show.
    pub text: Option<String>,
    /// reply: "done", "info" or "error".
    pub kind: Option<String>,
    /// timer: "start", "stopwatch" or "stop".
    pub action: Option<String>,
    /// timer: the countdown; reply, confirm, ask: how long to show it.
    pub seconds: Option<i32>,
    /// step: why ZEI takes it, in its own words.
    pub detail: Option<String>,
    /// step: which step of the task, from 1.
    pub number: Option<i32>,
    /// ask: what may be picked, each a button.
    pub choices: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// ZEI came or went.
    Connected(bool),
    Message(Message),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// The user clicked the assistant away.
    Cancel,
    /// Clicked yes.
    Confirm,
    /// Picked one of the choices.
    Choose(String),
}

/// Looks for ZEI until it is dropped.
pub struct Link(Arc<Shared>);

struct Shared {
    /// Lines for ZEI, while it is there. A click only puts one in here and never waits on the pipe: an older ZEI's
    /// pipe had no buffer, and both sides' first writes waited for each other forever.
    outbox: Mutex<Option<VecDeque<String>>>,
    wake: os::Event,
    stop: AtomicBool,
}

impl Link {
    /// `version` is ZeiLand's own, which ZEI is told in the greeting.
    pub fn new(version: &str, sink: Sink<Event>) -> windows::core::Result<Link> { Link::to(PIPE, "ZEI", version, sink) }

    fn to(pipe: &'static str, server: &'static str, version: &str, sink: Sink<Event>) -> windows::core::Result<Link> {
        let shared = Arc::new(Shared { outbox: Mutex::new(None), wake: os::Event::new()?, stop: AtomicBool::new(false) });
        let (own, hello) = (shared.clone(), hello(version));
        os::spawn("assistant", move || {
            while !own.stop.load(SeqCst) {
                if let Some(pipe) = connect(pipe, server) { serve(*pipe, &own, &hello, &sink); }
                // Also after a visit: a server that hangs up at once must not be called without a pause.
                if !own.stop.load(SeqCst) { wait_any(&[own.wake.handle()], Some(RETRY)); }
            }
        });
        Ok(Link(shared))
    }

    pub fn connected(&self) -> bool { self.0.outbox.lock().unwrap().is_some() }

    /// Lost if ZEI isn't there: there is nobody to care.
    pub fn send(&self, reply: Reply) {
        let mut line = Map::new();
        let (what, text) = match reply { Reply::Cancel => ("cancel", None), Reply::Confirm => ("confirm", None), Reply::Choose(c) => ("choose", Some(c)) };
        line.insert("type".into(), what.into());
        if let Some(text) = text { line.insert("text".into(), text.into()); }
        if let Some(outbox) = self.0.outbox.lock().unwrap().as_mut() { outbox.push_back(Value::Object(line).to_string()); }
        self.0.wake.set();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.0.stop.store(true, SeqCst);
        self.0.wake.set();
    }
}

fn hello(version: &str) -> String { serde_json::json!({ "type": "hello", "app": "ZeiLand", "version": version, "protocol": PROTOCOL }).to_string() }

fn connect(name: &str, server: &str) -> Option<Owned<HANDLE>> {
    // Identification: the other side may see who we are, but not act as us, which matters when we are elevated.
    let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
    let pipe = unsafe {
        Owned::new(CreateFileW(&HSTRING::from(name), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None).ok()?)
    };
    is_from(*pipe, server).then_some(pipe)
}

/// The pipe belongs to this user and is served by the program of that name. Anyone may make a pipe called anything.
fn is_from(pipe: HANDLE, server: &str) -> bool {
    let Some(mut user) = user_sid() else { return false };
    let (mut owner, mut descriptor, mut id) = (PSID::default(), PSECURITY_DESCRIPTOR::default(), 0);
    unsafe {
        if GetSecurityInfo(pipe, SE_KERNEL_OBJECT, OWNER_SECURITY_INFORMATION, Some(&mut owner), None, None, None, Some(&mut descriptor)).is_err() { return false; }
        let ours = EqualSid(owner, PSID(user.as_mut_ptr().cast())).is_ok();
        LocalFree(Some(HLOCAL(descriptor.0)));
        ours && GetNamedPipeServerProcessId(pipe, &mut id).is_ok()
            && processes::image(id).is_some_and(|p| p.file_stem().is_some_and(|n| n.eq_ignore_ascii_case(server)))
    }
}

/// Talks to ZEI until one of the two goes.
fn serve(pipe: HANDLE, shared: &Shared, hello: &str, sink: &Sink<Event>) {
    *shared.outbox.lock().unwrap() = Some([hello.to_owned()].into());
    sink(Event::Connected(true));
    let _ = talk(pipe, shared, sink);
    *shared.outbox.lock().unwrap() = None;
    if !shared.stop.load(SeqCst) { sink(Event::Connected(false)); }
}

fn talk(pipe: HANDLE, shared: &Shared, sink: &Sink<Event>) -> windows::core::Result<()> {
    let (mut input, mut output) = (Transfer::new(pipe)?, Transfer::new(pipe)?);
    let mut lines = Lines::default();
    loop {
        if !input.busy { input.read()?; }
        if !output.busy && let Some(line) = shared.outbox.lock().unwrap().as_mut().and_then(VecDeque::pop_front) {
            output.write((line + "\n").into_bytes())?;
        }
        match wait_any(&[shared.wake.handle(), input.done.handle(), output.done.handle()], None) {
            Some(0) if shared.stop.load(SeqCst) => return Ok(()),
            Some(1) => {
                let count = input.finish()?;
                lines.add(&input.buffer[..count], |line| if let Some(m) = parse(line) { sink(Event::Message(m)) });
                if count == 0 { return Ok(()); }
            }
            Some(2) => { output.finish()?; }
            _ => {}
        }
    }
}

/// One direction of the pipe. Overlapped, because a waiting read would otherwise hold up every write.
struct Transfer { pipe: HANDLE, done: os::Event, state: Box<OVERLAPPED>, buffer: Vec<u8>, busy: bool }

impl Transfer {
    fn new(pipe: HANDLE) -> windows::core::Result<Transfer> { Ok(Transfer { pipe, done: os::Event::new()?, state: Box::default(), buffer: Vec::new(), busy: false }) }

    fn read(&mut self) -> windows::core::Result<()> {
        self.buffer.resize(16 << 10, 0);
        *self.state = OVERLAPPED { hEvent: self.done.handle(), ..Default::default() };
        let started = unsafe { ReadFile(self.pipe, Some(&mut self.buffer), None, Some(&mut *self.state)) };
        self.started(started)
    }

    fn write(&mut self, data: Vec<u8>) -> windows::core::Result<()> {
        self.buffer = data;
        *self.state = OVERLAPPED { hEvent: self.done.handle(), ..Default::default() };
        let started = unsafe { WriteFile(self.pipe, Some(&self.buffer), None, Some(&mut *self.state)) };
        self.started(started)
    }

    fn started(&mut self, result: windows::core::Result<()>) -> windows::core::Result<()> {
        match result {
            Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(e),
            _ => { self.busy = true; Ok(()) }
        }
    }

    fn finish(&mut self) -> windows::core::Result<usize> {
        let mut count = 0;
        self.busy = false;
        unsafe { GetOverlappedResult(self.pipe, &*self.state, &mut count, true)?; }
        Ok(count as usize)
    }
}

impl Drop for Transfer {
    /// The kernel writes into our memory until the transfer is over, so it has to be before that is freed.
    fn drop(&mut self) {
        if self.busy {
            unsafe { let _ = CancelIoEx(self.pipe, Some(&*self.state)); }
            let _ = self.finish();
        }
    }
}

/// Puts lines together from the pieces a pipe delivers.
#[derive(Default)]
struct Lines { rest: Vec<u8>, skipping: bool }

impl Lines {
    /// More than any message ever needs; a line without an end must not fill the memory.
    const LONGEST: usize = 1 << 20;

    /// An empty piece is the end: what is left then is a line too.
    fn add(&mut self, piece: &[u8], mut line: impl FnMut(&[u8])) {
        if piece.is_empty() { if !self.rest.is_empty() { line(&std::mem::take(&mut self.rest)); } return; }
        for part in piece.split_inclusive(|b| *b == b'\n') {
            let ends = part.ends_with(b"\n");
            if !self.skipping { self.rest.extend_from_slice(part.strip_suffix(b"\n").unwrap_or(part)); }
            if self.rest.len() > Lines::LONGEST { self.rest.clear(); self.skipping = true; }
            if ends && !std::mem::take(&mut self.skipping) { line(&std::mem::take(&mut self.rest)); }
        }
    }
}

/// None for a line that isn't a message: it is passed over, as are fields nobody knows. Names count in any case and
/// numbers may be written as text, as the .NET version read them.
fn parse(line: &[u8]) -> Option<Message> {
    let Value::Object(fields) = serde_json::from_slice(line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line)).ok()? else { return None };
    let mut m = Message::default();
    for (name, value) in fields {
        if value.is_null() { continue; }
        match name.to_ascii_lowercase().as_str() {
            "type" => m.what = text(value)?,
            "state" => m.state = Some(text(value)?),
            "text" => m.text = Some(text(value)?),
            "kind" => m.kind = Some(text(value)?),
            "action" => m.action = Some(text(value)?),
            "detail" => m.detail = Some(text(value)?),
            "seconds" => m.seconds = Some(whole(value)?),
            "number" => m.number = Some(whole(value)?),
            "choices" => {
                let Value::Array(all) = value else { return None };
                m.choices = Some(all.into_iter().map(text).collect::<Option<_>>()?);
            }
            _ => {}
        }
    }
    (!m.what.is_empty()).then_some(m)
}

fn text(value: Value) -> Option<String> { if let Value::String(s) = value { Some(s) } else { None } }
fn whole(value: Value) -> Option<i32> {
    match value { Value::Number(n) => n.as_i64()?.try_into().ok(), Value::String(s) => s.parse().ok(), _ => None }
}

#[cfg(test)]
mod tests {
    use std::{io::{BufRead, BufReader, Write}, os::windows::io::FromRawHandle, sync::mpsc};

    use windows::Win32::System::Pipes::*;

    use super::*;

    #[test]
    fn messages() {
        let m = parse(r#"{"type":"ask","Text":"Hangisi?","choices":["Bir","İki"],"seconds":"20","new":{}}"#.as_bytes()).unwrap();
        assert_eq!((m.what.as_str(), m.text.as_deref(), m.seconds), ("ask", Some("Hangisi?"), Some(20)));
        assert_eq!(m.choices.unwrap(), ["Bir", "İki"]);
        assert_eq!(parse(br#"{"type":"timer","action":"start","seconds":300}"#).unwrap().seconds, Some(300));
        for bad in [&b"nonsense"[..], b"[]", b"{}", br#"{"text":"no type"}"#, br#"{"type":"reply","text":5}"#, br#"{"type":"timer","seconds":1.5}"#] {
            assert_eq!(parse(bad), None);
        }
    }

    #[test]
    fn lines_from_pieces() {
        let (mut lines, mut got) = (Lines::default(), Vec::new());
        for piece in [&b"on"[..], b"e\ntwo\r\n\nth", b"ree", b""] { lines.add(piece, |l| got.push(String::from_utf8_lossy(l).into_owned())); }
        assert_eq!(got, ["one", "two\r", "", "three"]);
        got.clear();
        for _ in 0..80 { lines.add(&[b'x'; 16 << 10], |_| panic!("too long to be a line")); }
        lines.add(b"end\nnext\n", |l| got.push(String::from_utf8_lossy(l).into_owned()));
        assert_eq!(got, ["next"]);
    }

    /// Both ends, over a pipe of the test's own: ZEI's is never touched.
    #[test]
    fn conversation() {
        if crate::elevation::is_elevated() { return; } // an administrator's pipe belongs to the group, not to the user
        let name: &'static str = format!(r"\\.\pipe\zei-machine-test-{}", std::process::id()).leak();
        let server = unsafe { CreateNamedPipeW(&HSTRING::from(name), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0, 0, 0, None) };
        assert!(!server.is_invalid());
        let own: &'static str = std::env::current_exe().unwrap().file_stem().unwrap().to_str().unwrap().to_owned().leak();

        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let link = Link::to(name, own, "1.2.3", Arc::new(move |e| { let _ = tx.lock().unwrap().send(e); })).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
        // Already connected is as good as connecting now.
        if let Err(e) = unsafe { ConnectNamedPipe(server, None) } { assert_eq!(e.code(), ERROR_PIPE_CONNECTED.to_hresult()); }
        let mut pipe = unsafe { std::fs::File::from_raw_handle(server.0) };
        let mut lines = BufReader::new(pipe.try_clone().unwrap()).lines();
        assert_eq!(next(), Event::Connected(true));
        let hello: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        assert_eq!(hello, serde_json::json!({ "type": "hello", "app": "ZeiLand", "version": "1.2.3", "protocol": 2 }));

        pipe.write_all("{\"type\":\"heard\",\"text\":\"merhaba dünya\"}\nrubbish\n{\"type\":\"assistant\",\"state\":\"idle\"}\n".as_bytes()).unwrap();
        let (Event::Message(a), Event::Message(b)) = (next(), next()) else { panic!() };
        assert_eq!((a.text.as_deref(), b.state.as_deref()), (Some("merhaba dünya"), Some("idle")));

        link.send(Reply::Choose("İki".into()));
        link.send(Reply::Cancel);
        assert_eq!(serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap(), serde_json::json!({ "type": "choose", "text": "İki" }));
        assert_eq!(lines.next().unwrap().unwrap(), r#"{"type":"cancel"}"#);

        assert!(link.connected());
        drop((pipe, lines));
        assert_eq!(next(), Event::Connected(false));
        assert!(!link.connected());
    }

    #[test]
    fn a_stranger_is_refused() {
        let name = format!(r"\\.\pipe\zei-machine-stranger-{}", std::process::id());
        let server = unsafe { Owned::new(CreateNamedPipeW(&HSTRING::from(&name), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 1, 0, 0, 0, None)) };
        assert!(!server.is_invalid());
        assert!(connect(&name, "ZEI").is_none());
    }
}
