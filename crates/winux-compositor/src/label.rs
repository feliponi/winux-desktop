//! Draws the icon and title of windows on a thread of its own: reading fonts and icons takes long, and
//! must not hold up the session.

use std::{collections::HashMap, io, sync::mpsc, thread, time::Instant};

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Wrap};
use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    reexports::calloop::{LoopHandle, channel},
};
use winux_apps::{App, Picture};
use winux_wm::WindowId;

use crate::{state::Winux, title_bar::buffer};

// In logical pixels.
const HEIGHT: i32 = 32;
const ICON: i32 = 16;
const MARGIN: i32 = 10;
const GAP: i32 = 8;
const FONT_SIZE: f32 = 12.5;
const TEXT: Color = Color::rgb(0x1b, 0x1b, 0x1b);

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub title: String,
    pub app_id: String,
    /// The space there is.
    pub width: i32,
    pub scale: f64,
}

impl Request {
    pub fn same_but_width(&self, other: &Self) -> bool {
        *self == Self { width: self.width, ..other.clone() }
    }
}

pub struct Label {
    pub picture: MemoryRenderBuffer,
    /// In logical pixels, a multiple of four.
    pub width: i32,
    /// The size of the picture.
    pub pixels: (f64, f64),
    /// Whether all of the title fits.
    pub whole: bool,
    pub request: Request,
}

pub struct Painter(mpsc::Sender<(WindowId, Request)>);

impl Painter {
    pub fn start(handle: &LoopHandle<'static, Winux>) -> io::Result<Self> {
        let (ask, requests) = mpsc::channel();
        let (send, drawn) = channel::channel();
        handle
            .insert_source(drawn, |event, _, state: &mut Winux| {
                if let channel::Event::Msg((id, label)) = event {
                    state.title_drawn(id, label);
                }
            })
            .map_err(|err| io::Error::other(err.to_string()))?;
        thread::Builder::new().name("titles".into()).spawn(move || paint(&requests, &send))?;
        Ok(Self(ask))
    }

    pub fn ask(&self, id: WindowId, request: Request) {
        // If the thread is gone, titles stay as they are.
        let _ = self.0.send((id, request));
    }
}

fn paint(
    requests: &mpsc::Receiver<(WindowId, Request)>,
    drawn: &channel::Sender<(WindowId, Label)>,
) {
    let mut brush = Brush::new();
    let mut icons = Icons::default();
    while let Ok((id, request)) = requests.recv() {
        // While a window is resized there are more requests than anyone could see.
        let mut latest = HashMap::from([(id, request)]);
        latest.extend(requests.try_iter());
        for (id, request) in latest {
            let start = Instant::now();
            let icon = icons.get(&request.app_id, (f64::from(ICON) * request.scale) as u32);
            let label = brush.draw(request, icon);
            // Not the title itself: it may be private.
            tracing::debug!(
                "title drawn width={} whole={} icon={} ms={}",
                label.width,
                label.whole,
                icon.is_some(),
                start.elapsed().as_millis()
            );
            if drawn.send((id, label)).is_err() {
                return;
            }
        }
    }
}

/// The icons of applications by the names of their windows.
#[derive(Default)]
struct Icons {
    apps: Vec<App>,
    theme: Option<String>,
    size: u32,
    found: HashMap<String, Option<Picture>>,
}

/// Names come from applications, which could make up new ones forever.
const MOST_ICONS: usize = 200;

impl Icons {
    fn get(&mut self, app_id: &str, size: u32) -> Option<&Picture> {
        if self.size != size || self.found.len() > MOST_ICONS {
            self.found.clear();
            self.size = size;
        }
        if !self.found.contains_key(app_id) {
            if winux_apps::find_for_window(&self.apps, app_id).is_none() {
                // It may have been installed since.
                self.apps = winux_apps::load();
            }
            let theme = self.theme.get_or_insert_with(winux_apps::icon_theme);
            let icon = winux_apps::find_for_window(&self.apps, app_id)
                .and_then(|app| winux_apps::load_icon(app.icon.as_deref()?, size, theme));
            self.found.insert(app_id.into(), icon);
        }
        self.found[app_id].as_ref()
    }
}

struct Brush {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Brush {
    fn new() -> Self {
        Self { fonts: FontSystem::new(), cache: SwashCache::new() }
    }

    fn draw(&mut self, request: Request, icon: Option<&Picture>) -> Label {
        let scale = request.scale as f32;
        let icon_width = if icon.is_some() { ICON + GAP } else { 0 };
        let space = (request.width - MARGIN - icon_width - GAP).max(0) as f32 * scale;
        let (text, text_width, whole) = self.fit(&one_line(&request.title), space, scale);

        let used = (text_width / scale).ceil() as i32 + MARGIN + icon_width + GAP;
        // Rounded up to whole pixels at the usual scales; `request.width` is a multiple, too.
        let width = ((used + 3) / 4 * 4).min(request.width).max(1);
        let mut canvas = Canvas::new(
            (f64::from(width) * request.scale).round() as i32,
            (f64::from(HEIGHT) * request.scale).round() as i32,
        );
        let pixels = |length: i32| (f64::from(length) * request.scale).round() as i32;
        if let Some(icon) = icon {
            let top = (canvas.height - icon.height as i32) / 2;
            canvas.picture(pixels(MARGIN), top, icon);
        }
        let left = pixels(MARGIN + icon_width);
        let height = text.layout_runs().next().map_or(0.0, |run| run.line_height);
        let top = ((canvas.height as f32 - height) / 2.0).round() as i32;
        text.draw(&mut self.fonts, &mut self.cache, TEXT, |x, y, w, h, color| {
            for (x, y) in (0..h as i32).flat_map(|dy| (0..w as i32).map(move |dx| (x + dx, y + dy)))
            {
                canvas.blend(left + x, top + y, color.as_rgba());
            }
        });
        Label {
            picture: buffer(canvas.width as u32, canvas.height as u32, &canvas.pixels),
            width,
            pixels: (canvas.width.into(), canvas.height.into()),
            whole,
            request,
        }
    }

    /// Sets as much of a text as fits, and tells whether that is all of it.
    fn fit(&mut self, text: &str, space: f32, scale: f32) -> (Buffer, f32, bool) {
        let (all, width) = self.set(text, scale);
        if width <= space {
            return (all, width, true);
        }
        let ends: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
        let shortened = |end: usize| format!("{}…", text[..ends[end]].trim_end());
        // The most characters that still fit with the dots after them.
        let (mut fits, mut too_many) = (0, ends.len());
        while too_many - fits > 1 {
            let middle = usize::midpoint(fits, too_many);
            if self.set(&shortened(middle), scale).1 <= space {
                fits = middle;
            } else {
                too_many = middle;
            }
        }
        let (text, width) = self.set(&shortened(fits), scale);
        (text, width.min(space), false)
    }

    fn set(&mut self, text: &str, scale: f32) -> (Buffer, f32) {
        let size = FONT_SIZE * scale;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::relative(size, 1.3));
        buffer.set_wrap(&mut self.fonts, Wrap::None);
        let attributes = Attrs::new().family(Family::SansSerif);
        buffer.set_text(&mut self.fonts, text, &attributes, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = buffer.layout_runs().next().map_or(0.0, |run| run.line_w);
        (buffer, width)
    }
}

/// Titles may contain line breaks and other things that are no text.
fn one_line(title: &str) -> String {
    title.chars().map(|char| if char.is_control() { ' ' } else { char }).collect()
}

/// Pixels of red, green, blue and opacity, already multiplied.
struct Canvas {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(width: i32, height: i32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        Self { width, height, pixels: vec![0; (width * height * 4) as usize] }
    }

    /// Puts a color that is not multiplied over what is there.
    fn blend(&mut self, x: i32, y: i32, [red, green, blue, opacity]: [u8; 4]) {
        if opacity == 0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let start = ((y * self.width + x) * 4) as usize;
        let opacity = u32::from(opacity);
        for (old, new) in self.pixels[start..start + 4].iter_mut().zip([red, green, blue, 255]) {
            let mixed = u32::from(new) * opacity + u32::from(*old) * (255 - opacity);
            *old = ((mixed + 127) / 255) as u8;
        }
    }

    fn picture(&mut self, left: i32, top: i32, picture: &Picture) {
        let places = (0..picture.height as i32)
            .flat_map(|y| (0..picture.width as i32).map(move |x| (left + x, top + y)));
        for ((x, y), pixel) in places.zip(picture.pixels.as_chunks::<4>().0) {
            self.blend(x, y, *pixel);
        }
    }
}

pub fn to_buffer(picture: &Picture) -> MemoryRenderBuffer {
    let mut canvas = Canvas::new(picture.width as i32, picture.height as i32);
    canvas.picture(0, 0, picture);
    buffer(picture.width, picture.height, &canvas.pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(title: &str, width: i32) -> Request {
        Request { title: title.into(), app_id: String::new(), width, scale: 1.5 }
    }

    #[test]
    fn long_titles_are_shortened_to_the_space() {
        let mut brush = Brush::new();
        let short = brush.draw(request("Title", 400), None);
        assert!(short.whole && short.width < 100, "{}", short.width);
        assert_eq!(short.pixels, (f64::from(short.width) * 1.5, 48.0));
        let long = brush.draw(request(&"Many words ".repeat(90), 400), None);
        assert!(!long.whole && (340..=400).contains(&long.width), "{}", long.width);
        for width in [4, 20, 40] {
            assert!(brush.draw(request("Título: 日本語 العربية 🦀\n", width), None).width <= width);
        }
        assert!(brush.draw(request("", 400), None).whole);
    }

    #[test]
    fn colors_are_mixed_by_opacity() {
        let mut canvas = Canvas::new(2, 1);
        canvas.blend(0, 0, [255, 0, 0, 128]);
        assert_eq!(canvas.pixels[..4], [128, 0, 0, 128]);
        canvas.blend(0, 0, [0, 0, 255, 255]);
        assert_eq!(canvas.pixels[..4], [0, 0, 255, 255]);
        canvas.blend(2, 0, [255; 4]);
        canvas.blend(0, -1, [255; 4]);
        assert_eq!(canvas.pixels[4..], [0; 4], "outside");
    }

    #[test]
    fn a_wider_window_needs_no_new_picture() {
        let title = request("Title", 400);
        assert!(title.same_but_width(&request("Title", 300)));
        assert!(!title.same_but_width(&request("Other", 400)));
    }
}
