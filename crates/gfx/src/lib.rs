// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Drawing: Direct3D for the glass, Direct2D and DirectWrite for what lies on it, DirectComposition to put it on
//! screen. One `Gpu` per program; a `Surface` per window (or an off-screen one for pictures).
mod backdrop;
mod capture;
mod font;
mod glass;
mod gpu;
mod icons;
mod image;
pub mod mark;
mod paint;
mod surface;

pub mod gif;
pub use backdrop::Backdrop;
pub use capture::ScreenCapture;
pub use font::{Align, Face, OWN_LETTERS, TextStyle};
pub use glass::{Glass, Shape};
pub use gpu::Gpu;
pub use icons::*;
pub use image::{Image, decode, decode_bytes, picture_size, save_jpg, save_png};
pub use zei_core::Pixels;
pub use paint::{Painter, Seg};
pub use surface::{Frame, Surface};

pub use windows::core::{Error, Result};
