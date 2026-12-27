// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is on the PC to be found and used again: what was copied, screenshots, notifications, files, the Recycle Bin.
//!
//! Each is a handle with a thread of its own: calls only leave an order there or read a snapshot, so none of them waits
//! for Windows. What happened comes through the `Sink`, on that thread. Nothing is polled, and nothing that was copied
//! or written to someone is ever printed or logged; `Debug` leaves it out.

mod bin;
mod clip;
mod clipboard;
mod files;
mod markup;
mod notifications;
mod ocr;
mod pdf;
mod people;
mod picture;
mod screenshots;
mod sys;

pub use bin::{Bin, BinState};
pub use clipboard::{Clipboard, ClipboardEvent, Failure, Item, Kind, Limits};
pub use files::{Files, FilesEvent, Hit};
pub use notifications::{Access, Notification, NotificationEvent, Notifications};
pub use ocr::read_text;
pub use pdf::Pdf;
pub use screenshots::{Screenshot, ScreenshotEvent, Screenshots, take};
