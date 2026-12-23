//! Installed applications: finding, searching and starting them.

mod entry;
mod icons;
mod launch;
mod search;

pub use entry::{App, data_dirs, load};
pub use icons::find_icon;
pub use launch::launch;
pub use search::{find_for_window, search};
