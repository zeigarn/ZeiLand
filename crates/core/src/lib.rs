//! What needs no Windows: geometry, colour, motion, texts, settings and the small brains behind search,
//! dates and sums. Everything here can be tested on its own.
pub mod geom;
pub mod motion;

pub use geom::*;

/// Where a service reports what happened. Called on whatever thread noticed it; the program hands it on to its own.
pub type Sink<E> = std::sync::Arc<dyn Fn(E) + Send + Sync>;
