//! ZeiLand: a desktop shell for Windows with a Dynamic Island.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cx;
mod dock;
mod host;
mod icons;
mod script;
mod ui;

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// The text in the language in use.
pub fn tr(turkish: &'static str, english: &'static str) -> &'static str { if ENGLISH.load(Ordering::Relaxed) { english } else { turkish } }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = app::run(&args) {
        eprintln!("ZeiLand: {e:?}");
        std::process::exit(1);
    }
}
