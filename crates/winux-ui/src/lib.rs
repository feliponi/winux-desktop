//! What the interface and our own applications have in common: how things look, and the controls
//! for the network and for sound.

pub mod network;
pub mod sound;
pub mod style;
mod symbols;
mod widgets;

pub use symbols::{CROSS, SIZE, from_svg, handle, symbol};
pub use widgets::{ROW, action, entry, hint, switch};
