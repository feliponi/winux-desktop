//! Installed applications: finding, searching and starting them.

mod entry;
mod icons;
mod launch;
mod pictures;
mod search;

pub use entry::{App, data_dirs, load};
pub use icons::find_icon;
pub use launch::launch;
pub use pictures::{Picture, from_pixels, from_svg, icon_theme, load_icon};
pub use search::{find_for_window, search};
