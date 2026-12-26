//! What ZeiLand understands without asking Windows: sums, dates, calendars, weather, codes. Text in, plain data out;
//! nothing here opens a window, a file or a connection.

mod lex;
mod civil;
mod money;
mod units;

pub mod calc;
pub mod codes;
pub mod files;
pub mod github;
pub mod ics;
pub mod kinds;
pub mod limits;
pub mod pages;
pub mod qr;
pub mod sun;
pub mod symbols;
pub mod tasks;
pub mod usage;
pub mod weather;
pub mod when;
