//! Window management rules, independent of any display protocol.

mod frame;
mod geometry;
mod resize;
mod stack;
mod switcher;

pub use frame::{Button, Frame, Part};
pub use geometry::{Edges, Rect, TITLE_BAR, WindowId, restore_under_pointer};
pub use resize::{limit_resize, resize};
pub use stack::{Screen, WindowStack};
pub use switcher::Switcher;
