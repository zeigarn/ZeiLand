// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is chosen in the Explorer window in front, asked for as a panel does and from a thread with windows.
use windows::Win32::System::Com::*;
fn main() {
    std::thread::sleep(std::time::Duration::from_millis(2500));
    for (name, how) in [("plain", COINIT_MULTITHREADED), ("with windows", COINIT_APARTMENTTHREADED)] {
        let all = std::thread::spawn(move || { unsafe { let _ = CoInitializeEx(None, how); } zei_shell::explorer::chosen() }).join().unwrap();
        println!("{name}: {} chosen", all.len());
    }
}
