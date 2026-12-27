// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! ZeiLand: a desktop shell for Windows with a Dynamic Island.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agenda;
mod agents;
mod aod;
mod app;
mod bar;
mod centre;
mod claude;
mod clip_text;
mod clipboard;
mod combos;
mod control;
mod cx;
mod dock;
mod film;
mod find;
mod github;
mod guide;
mod host;
mod icons;
mod island;
mod launcher;
mod cards;
mod keep;
mod look;
mod menu;
mod notify;
mod offer;
mod overview;
mod pick;
mod pin;
mod plans;
mod preview;
mod said;
mod scenes;
mod script;
mod services;
mod settings_ui;
mod shelf;
mod shot;
mod speak;
mod spent;
mod start;
mod switcher;
mod time;
mod tip;
mod ui;
mod usage;
mod walls;
mod welcome;
mod widgets;

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// The text in the language in use.
pub fn tr(turkish: &'static str, english: &'static str) -> &'static str { if ENGLISH.load(Ordering::Relaxed) { english } else { turkish } }

pub fn english() -> bool { ENGLISH.load(Ordering::Relaxed) }
pub fn set_english(on: bool) { ENGLISH.store(on, Ordering::Relaxed); }

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if start::errands(&args) { return; }
    start::note_crashes();
    if let Err(e) = app::run(&args) {
        eprintln!("ZeiLand: {e:?}");
        std::process::exit(1);
    }
}
