//! Window management rules, independent of any display protocol.

mod geometry;
mod resize;
mod stack;

pub use geometry::{Edges, Rect, WindowId};
pub use resize::resize;
pub use stack::WindowStack;
