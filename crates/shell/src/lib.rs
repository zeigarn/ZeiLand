// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What a shell has to know and do in Windows: screens, windows, programs and their icons, the wallpaper, keys,
//! other programs' tray icons, the clipboard, notifications, files, and the taskbar it stands in for.
pub mod apps;
pub mod carry;
pub mod desktops;
pub mod drag;
pub mod explorer;
pub mod jumps;
pub mod keys;
pub mod places;
pub mod preview;
pub mod remove;
pub mod screens;
pub mod taskbar;
pub mod tray;
pub mod util;
pub mod wallpaper;
pub mod windows;

pub use apps::{App, Apps};
pub use screens::Screen;
pub use windows::{Win, Windows};
