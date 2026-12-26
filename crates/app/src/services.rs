//! The things ZeiLand listens to: sound, devices, the machine. Filled in as the crates arrive.
use zei_core::Settings;

use crate::{cx::{At, Cx}, find::{Hit, Mode}, ui::Touch};

pub enum News {}

pub struct Services {}

impl Services {
    pub fn start(_: &Settings, _trying: bool, _: impl Fn(News) + Send + Sync + Clone + 'static) -> Services { Services {} }
}

/// One sign on the bar.
pub struct Status { pub key: &'static str, pub glyph: Option<char>, pub text: String }

pub fn status(_: &Cx) -> Vec<Status> { vec![] }
pub fn pressed(_: &mut Cx, _: &str, _: Touch, _: At) {}
pub fn open_settings(_: &mut Cx) {}
pub fn power(_: &str) {}
pub fn command(_: &mut Cx, _: &str) {}
pub fn start_timer(_: &mut Cx, _: u64) {}
pub fn find_more(_: &mut Cx, _: &str, _: Mode, _: &mut Vec<Hit>) {}
pub fn found_more(_: &Cx) -> bool { false }
pub fn search_opened(_: &mut Cx) {}
