// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Other programs speak through the island: `ZeiLand.exe --say "Title" --text "More" --kind done|ask|error`, and Claude
//! Code by its hooks. They say words, nothing else: neither buttons nor addresses are taken from them, as we may run with
//! more rights than whoever speaks. Clicking brings the window forward that the words came from.
use std::io::{Read, Write};

use windows::Win32::{Foundation::*, System::{DataExchange::COPYDATASTRUCT, Diagnostics::ToolHelp::*, Threading::GetCurrentProcessId}, UI::WindowsAndMessaging::*};
use zei_core::Value;
use zei_gfx::icon;

use crate::{cx::{Action, Cx}, island::{Face, Notice}, tr, widgets::*};

pub const SIGN: usize = 0x5A4C_5341;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said { pub title: String, pub text: String, pub kind: String, /** The programs it came through, the nearest first. */ pub through: Vec<u32> }

fn line(s: &str, most: usize) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect();
    if s.chars().count() > most { s.chars().take(most - 1).chain(['…']).collect() } else { s }
}

impl Said {
    fn pack(&self) -> String { [line(&self.title, 80), line(&self.text, 200), self.kind.clone(), self.through.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")].join("\n") }
    fn unpack(s: &str) -> Option<Said> {
        let l: Vec<&str> = s.split('\n').collect();
        let [title, text, kind, through] = l[..] else { return None };
        Some(Said { title: line(title, 80), text: line(text, 200), kind: line(kind, 12), through: through.split(' ').take(24).filter_map(|p| p.parse().ok()).collect() }).filter(|s| !s.title.is_empty())
    }
}

/// `--say` and what comes after it. True if someone heard it.
pub fn say(args: &[String]) -> bool {
    let after = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    send(Said { title: after("--say"), text: after("--text"), kind: after("--kind"), through: vec![] })
}

fn send(mut s: Said) -> bool {
    s.through = ancestors();
    let Some(h) = crate::start::running() else { return false };
    let bytes = s.pack().into_bytes();
    let data = COPYDATASTRUCT { dwData: SIGN, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as _ };
    let mut answer = 0;
    unsafe { SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut answer)); }
    answer == 1
}

/// Our own process is left out.
fn ancestors() -> Vec<u32> {
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![] };
        let mut parent = std::collections::HashMap::new();
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut e).is_ok();
        while more { parent.insert(e.th32ProcessID, e.th32ParentProcessID); more = Process32NextW(all, &mut e).is_ok(); }
        let _ = CloseHandle(all);
        let mut chain = vec![];
        let mut at = GetCurrentProcessId();
        while let Some(p) = parent.get(&at).copied() && p > 4 && !chain.contains(&p) && chain.len() < 24 { chain.push(p); at = p; }
        chain
    }
}

/// What came with the message, while it is being told.
pub fn read(l: isize) -> Option<Said> {
    unsafe {
        let d = (l as *const COPYDATASTRUCT).as_ref()?;
        if d.dwData != SIGN || d.cbData > 4096 || d.lpData.is_null() { return None; }
        Said::unpack(std::str::from_utf8(std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize)).ok()?)
    }
}

pub fn heard(cx: &mut Cx, s: Said) {
    if std::env::args().any(|a| a == "--trace") { eprintln!("said: {s:?}"); }
    if !cx.settings.programs_speak || cx.services.quiet == Some(true) { return; }
    let from = cx.windows.list.iter().find(|w| zei_shell::windows::process_of(w.hwnd).is_some_and(|p| s.through.contains(&p))).map(|w| (w.hwnd, w.app.clone()));
    // Whoever looks at the window sees that it is done.
    if s.kind == "done" && from.as_ref().is_some_and(|f| f.0 == cx.windows.active) { return; }
    let face = match (s.kind.as_str(), &from) {
        ("ask", _) => Face::Glyph(icon::QUESTION, ORANGE), ("error", _) => Face::Glyph(icon::WARNING_CIRCLE, RED), ("done", _) => Face::Glyph(icon::CHECK_CIRCLE, GREEN),
        (_, Some(f)) => Face::App(f.1.clone()), _ => Face::Glyph(icon::CHAT_CIRCLE_TEXT, accent()),
    };
    let mut n = Notice::long("said", face, s.title).sub(s.text).seconds(if s.kind == "ask" { 12.0 } else { 6.0 });
    if let Some((h, _)) = from { n = n.button(tr("Göster", "Show"), move |cx| cx.act(Action::Activate(h))); }
    if s.kind == "ask" { crate::services::chime(); }
    cx.island.tell(n);
}

// ---- Claude Code ----

fn stdin() -> String { let mut t = vec![]; let _ = std::io::stdin().take(4 << 20).read_to_end(&mut t); String::from_utf8_lossy(&t).into_owned() }

/// One of its hooks: done, or a question.
pub fn claude() { if let Some(s) = of_hook(&stdin()) { send(s); } }

fn of_hook(text: &str) -> Option<Said> {
    let v: Value = text.parse().ok()?;
    let place = v["cwd"].as_str().and_then(|c| c.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next()).unwrap_or_default();
    let with = |t: &str| if place.is_empty() { t.to_owned() } else { format!("{t} · {place}") };
    match v["hook_event_name"].as_str()? {
        // Something of it still runs in the background: it will go on by itself.
        "Stop" if v["background_tasks"].as_array().is_none_or(|b| b.is_empty()) => {
            let words = v["last_assistant_message"].as_str().unwrap_or_default();
            let first = words.lines().map(|l| l.trim_matches(['#', '*', '-', ' ', '`', '>'])).find(|l| !l.is_empty()).unwrap_or_default().replace("**", "").replace('`', "");
            Some(Said { title: with(tr("Claude bitirdi", "Claude is done")), text: line(&first, 200), kind: "done".into(), through: vec![] })
        }
        // That it has been waiting for a minute is no news after "done".
        "Notification" if v["notification_type"].as_str() != Some("idle_prompt") => Some(Said { title: with(tr("Claude soruyor", "Claude asks")), text: line(v["message"].as_str().unwrap_or_default(), 200), kind: "ask".into(), through: vec![] }),
        _ => None,
    }
}

/// Its status line: keeps what is left of the plan for us, and says a word for the line itself or hands all of it on.
pub fn status_line(args: &[String], folder: &std::path::Path) {
    let text = stdin();
    let now = unix();
    if let Some(p) = zei_brain::limits::of_claude(&text, now) { let _ = zei_core::write_own(&folder.join("claude.json"), &p.text()); }
    let out = if args.iter().any(|a| a == "--pass") { text } else { words(&text, now) };
    let _ = std::io::stdout().write_all(out.as_bytes());
}
fn words(text: &str, now: i64) -> String {
    let v: Value = text.parse().unwrap_or_default();
    let model = v["model"]["display_name"].as_str().unwrap_or("Claude").to_owned();
    let p = zei_brain::limits::of_claude(text, now);
    let limits = p.iter().flat_map(|p| &p.limits).map(|l| format!("{} %{:.0}", match l.minutes { Some(300) => "5h", Some(10_080) => "7d", _ => "$" }, l.used * 100.0));
    [model].into_iter().chain(limits).collect::<Vec<_>>().join(" · ")
}
pub fn unix() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_arrive() {
        let s = Said { title: "Bitti\nmi".into(), text: "çok ".repeat(100), kind: "done".into(), through: vec![4, 12] };
        let got = Said::unpack(&s.pack()).unwrap();
        assert_eq!((got.title.as_str(), got.text.chars().count(), got.through), ("Bitti mi", 200, vec![4, 12]));
        assert!(Said::unpack("").is_none() && Said::unpack("\n\n\n").is_none());
        let own = ancestors();
        assert!(!own.is_empty() && !own.contains(&std::process::id()), "{own:?}");
    }

    #[test]
    fn what_claude_says() {
        let done = of_hook(r###"{"hook_event_name":"Stop","cwd":"C:\\Work\\Shop\\","last_assistant_message":"## **All** `tests` pass\n\nMore","background_tasks":[]}"###).unwrap();
        assert!(done.title.ends_with("· Shop") && done.text == "All tests pass" && done.kind == "done", "{done:?}");
        let ask = of_hook(r#"{"hook_event_name":"Notification","cwd":"/a/b","message":"Claude needs your permission","notification_type":"permission_prompt"}"#).unwrap();
        assert!(ask.title.ends_with("· b") && ask.kind == "ask");
        for quiet in [r#"{"hook_event_name":"Notification","notification_type":"idle_prompt"}"#, r#"{"hook_event_name":"Stop","background_tasks":[{"id":"1"}]}"#, "", "{}"] { assert!(of_hook(quiet).is_none(), "{quiet}"); }
        assert_eq!(words(r#"{"model":{"display_name":"Opus"},"rate_limits":{"five_hour":{"used_percentage":8.4,"resets_at":1}}}"#, 0), "Opus · 5h %8");
    }
}
