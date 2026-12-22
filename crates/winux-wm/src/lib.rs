//! Window management rules, independent of any display protocol.

mod geometry;
mod resize;
mod stack;

pub use geometry::{Edges, Rect, WindowId, restore_under_pointer};
pub use resize::{limit_resize, resize};
pub use stack::{Screen, WindowStack};
