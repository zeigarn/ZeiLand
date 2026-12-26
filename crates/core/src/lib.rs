//! What needs no Windows: geometry, colour, motion, texts, settings and the small brains behind search,
//! dates and sums. Everything here can be tested on its own.
pub mod geom;
pub mod motion;
pub mod pixels;
pub mod settings;
pub mod text;

pub use geom::*;
pub use pixels::Pixels;
pub use settings::Settings;

/// Where a service reports what happened. Called on whatever thread noticed it; the program hands it on to its own.
pub type Sink<E> = std::sync::Arc<dyn Fn(E) + Send + Sync>;

pub use serde_json::Value;
/// Reads JSON someone else wrote; None if it is not.
pub fn json(text: &str) -> Option<Value> { serde_json::from_str(text.trim_start_matches('\u{feff}')).ok() }
