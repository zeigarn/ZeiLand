// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What is plugged into the PC or in the air around it: wireless mice and headsets, Bluetooth, Wi-Fi and the cable,
//! drives, finished downloads, lock keys, the monitors' brightness. Each module is a handle started with a sink for
//! its events; it works on threads of its own, never keeps the caller waiting, and stops when it is dropped.
//! `drives`, `lock_keys` and `brightness` want the messages of one hidden top-level window (not a message-only one,
//! which gets no broadcasts), forwarded as they come.
pub mod bluetooth;
pub mod brightness;
mod card;
pub mod downloads;
pub mod drives;
mod hid;
pub mod lock_keys;
mod net;
mod radio;
mod sys;
pub mod wifi;
pub mod wireless;

pub use bluetooth::Bluetooth;
pub use brightness::Brightness;
pub use downloads::Downloads;
pub use drives::Drives;
pub use lock_keys::LockKeys;
pub use sys::keep_com;
pub use wifi::Wifi;
pub use wireless::Wireless;
