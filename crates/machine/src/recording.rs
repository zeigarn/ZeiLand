// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Whether another program shows the screen to somebody (a call, a stream, a recording). Windows keeps a note of that for
//! its own page about privacy; only "now or not" is read of it, never who.
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::os::{self, reg};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\graphicsCaptureProgrammatic";

/// A note without an end is one of a program that is at it, if it began since the PC started: one that crashed leaves
/// such a note behind for ever.
fn at_it(name: &str, start: u64, stop: Option<u64>, booted: u64) -> bool {
    stop == Some(0) && start > booted && !name.to_ascii_lowercase().ends_with("zeiland.exe")
}

pub fn now() -> bool {
    let booted = os::now_ticks().saturating_sub(os::up_ms() * 10_000);
    let of = |key: String, name: &str| at_it(name, reg::qword(HKEY_CURRENT_USER, &key, "LastUsedTimeStart").unwrap_or(0), reg::qword(HKEY_CURRENT_USER, &key, "LastUsedTimeStop"), booted);
    let plain = format!(r"{KEY}\NonPackaged");
    reg::subkeys(HKEY_CURRENT_USER, &plain).iter().any(|n| of(format!(r"{plain}\{n}"), n)) || reg::subkeys(HKEY_CURRENT_USER, KEY).iter().any(|n| of(format!(r"{KEY}\{n}"), n))
}

/// Tells when it begins and when it ends, for as long as the program runs.
pub fn watch(tell: impl Fn(bool) + Send + 'static) {
    os::spawn("recording", move || {
        let Some(watched) = reg::Watched::new(HKEY_CURRENT_USER, KEY) else { return };
        let mut last = false;
        loop {
            let on = now();
            if std::mem::replace(&mut last, on) != on { tell(on); }
            if os::wait_any(&[watched.changed.handle()], None).is_none() { return; }
            // Asked for anew before looking, so that nothing in between is missed.
            if !watched.arm() { return; }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_note_without_an_end_of_today_counts() {
        assert!(at_it("C:#Discord#app#Discord.exe", 200, Some(0), 100));
        assert!(!at_it("C:#Discord#app#Discord.exe", 200, Some(300), 100) && !at_it("C:#Discord#app#Discord.exe", 50, Some(0), 100));
        assert!(!at_it("C:#Program Files#ZEIGARN#ZeiLand#ZeiLand.exe", 200, Some(0), 100) && !at_it("a.exe", 200, None, 100));
    }

    #[test]
    fn asking_is_quick() {
        let t = std::time::Instant::now();
        now();
        assert!(t.elapsed().as_millis() < 200);
    }
}
