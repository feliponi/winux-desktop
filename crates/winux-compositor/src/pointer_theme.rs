//! The pictures of the pointer when no other desktop draws it, from the theme of the system.

use std::{collections::HashMap, fs, process::Command, rc::Rc};

use smithay::{
    backend::renderer::{
        element::{
            Kind,
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
        },
        gles::GlesRenderer,
    },
    input::pointer::CursorIcon,
    utils::{Logical, Point},
};
use xcursor::{CursorTheme, parser::parse_xcursor};

use crate::title_bar::buffer;

/// In pixels of the screen, whatever its scale: on a screen with small pixels, double the size looked huge.
const SIZE: u32 = 24;

pub struct PointerTheme {
    theme: CursorTheme,
    size: u32,
    /// By shape, loaded when first needed. Empty if the theme has no such shape.
    pictures: HashMap<CursorIcon, Option<Rc<Picture>>>,
}

/// One shape. Of those that move, such as the one for waiting, only the first picture is used.
pub struct Picture {
    buffer: MemoryRenderBuffer,
    /// In pixels.
    size: (f64, f64),
    /// The place in the picture that points at something.
    hotspot: (f64, f64),
}

impl PointerTheme {
    /// That of the environment, or else that of GNOME, which programs with a pointer of their own use, too.
    pub fn of_user() -> Self {
        let name = std::env::var("XCURSOR_THEME").ok().or_else(theme_of_gnome);
        let size = std::env::var("XCURSOR_SIZE").ok().and_then(|size| size.parse().ok());
        Self {
            theme: CursorTheme::load(name.as_deref().unwrap_or("default")),
            size: size.filter(|size| (8..=256).contains(size)).unwrap_or(SIZE),
            pictures: HashMap::new(),
        }
    }

    pub fn picture(&mut self, icon: CursorIcon) -> Option<Rc<Picture>> {
        if let Some(picture) = self.pictures.get(&icon) {
            return picture.clone();
        }
        let mut picture = load(&self.theme, icon, self.size).map(Rc::new);
        if picture.is_none() && icon != CursorIcon::Default {
            tracing::debug!("the pointer theme has no {}", icon.name());
            picture = self.picture(CursorIcon::Default);
        }
        self.pictures.insert(icon, picture.clone());
        picture
    }
}

fn theme_of_gnome() -> Option<String> {
    let arguments = ["get", "org.gnome.desktop.interface", "cursor-theme"];
    let output = Command::new("gsettings").args(arguments).output().ok()?;
    let name = String::from_utf8(output.stdout).ok()?.trim().trim_matches('\'').to_string();
    (!name.is_empty()).then_some(name)
}

fn load(theme: &CursorTheme, icon: CursorIcon, height: u32) -> Option<Picture> {
    let mut names = std::iter::once(icon.name()).chain(icon.alt_names().iter().copied());
    let path = names.find_map(|name| theme.load_icon(name))?;
    let images = parse_xcursor(&fs::read(&path).ok()?)?;
    let image = images.into_iter().min_by_key(|image| image.size.abs_diff(height))?;
    Some(Picture {
        buffer: buffer(image.width, image.height, &image.pixels_rgba),
        size: (f64::from(image.width), f64::from(image.height)),
        hotspot: (f64::from(image.xhot), f64::from(image.yhot)),
    })
}

impl Picture {
    pub fn element(
        &self,
        location: Point<f64, Logical>,
        scale: f64,
        renderer: &mut GlesRenderer,
    ) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
        // The size counts in units of the desktop, so it would grow with the scale.
        let units = |pixels: f64| (pixels / scale).round() as i32;
        let size = (units(self.size.0), units(self.size.1));
        let place = location.to_physical(scale) - Point::from(self.hotspot);
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            place.to_i32_round::<i32>().to_f64(),
            &self.buffer,
            None,
            None,
            Some(size.into()),
            Kind::Cursor,
        )
        .inspect_err(|err| tracing::warn!(%err, "could not draw the pointer"))
        .ok()
    }
}
