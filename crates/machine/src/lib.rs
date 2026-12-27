// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! The machine itself: what it is doing, how it is powered, how it looks, what it runs, and keeping ZeiLand current.
//! Nothing here draws, and nothing here makes its caller wait: slow work goes to a thread of its own and reports
//! through a `Sink`. The few functions that do take their time say "blocks".
pub mod appearance;
pub mod assistant;
pub mod autostart;
pub mod cpu_temp;
pub mod elevation;
pub mod games;
pub mod http;
pub mod idle;
mod os;
pub mod power;
pub mod processes;
pub mod recording;
pub mod stats;
pub mod update;
