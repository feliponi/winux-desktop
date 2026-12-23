//! The title bars that we draw for applications that leave it to us, and what the pointer does there.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                Id, Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                solid::SolidColorRenderElement,
            },
            gles::GlesRenderer,
            utils::CommitCounter,
        },
    },
    input::pointer::{CursorIcon, GrabStartData},
    reexports::calloop::channel,
    utils::{Logical, Physical, Point, Rectangle, SERIAL_COUNTER, Size, Transform},
};
use winux_config::Config;
use winux_wm::{Button, Frame, Part, Rect, WindowId, WindowStack};

use crate::{
    grabs::resize_icon,
    input::BTN_LEFT,
    label::{self, Label, Painter},
    render::SceneElement,
    state::Winux,
    windows::Managed,
};

// The colors of the interface, see `winux_ui::style`.
const ACTIVE: [f32; 4] = opaque(0xee, 0xf2, 0xf8);
const INACTIVE: [f32; 4] = opaque(0xf7, 0xf8, 0xfa);
const CLOSE_HOVERED: [f32; 4] = opaque(0xc4, 0x2b, 0x1c);
const CLOSE_PRESSED: [f32; 4] = opaque(0xc8, 0x3c, 0x31);
const HOVERED: [f32; 4] = [0.0, 0.0, 0.0, 0.08];
const PRESSED: [f32; 4] = [0.0, 0.0, 0.0, 0.14];

/// How much of a title bar is left when what is behind it shines through.
const OPACITY: f32 = 0.84;

const SYMBOL: i32 = 16;
/// The longest title that is drawn, however wide the window is.
const WIDEST_TITLE: i32 = 800;
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// How far the pointer may move between the two clicks.
const DOUBLE_CLICK_DISTANCE: f64 = 5.0;

const fn opaque(red: u8, green: u8, blue: u8) -> [f32; 4] {
    [red as f32 / 255.0, green as f32 / 255.0, blue as f32 / 255.0, 1.0]
}

/// Colors with transparency are multiplied by it, as the renderer expects.
fn translucent([red, green, blue, _]: [f32; 4]) -> [f32; 4] {
    [red * OPACITY, green * OPACITY, blue * OPACITY, OPACITY]
}

/// The drawing of one title bar.
#[derive(Default)]
pub struct TitleBar {
    id: Option<Id>,
    commit: CommitCounter,
    active: bool,
    /// What we last asked the painter for.
    asked: Option<label::Request>,
    label: Option<Label>,
}

/// What all title bars share.
#[derive(Default)]
pub struct TitleBars {
    painter: Option<Painter>,
    /// One for each scale in use.
    symbols: Vec<Symbols>,
    transparent: bool,
    hovered: Option<(WindowId, Part)>,
    /// The button that was pressed and not yet released.
    pressed: Option<(WindowId, Button)>,
    last_click: Option<(WindowId, Instant, Point<f64, Logical>)>,
    /// For the one button that is lit up.
    highlight: Option<Id>,
    highlight_commit: CommitCounter,
}

struct Symbols {
    scale: f64,
    minimize: MemoryRenderBuffer,
    maximize: MemoryRenderBuffer,
    restore: MemoryRenderBuffer,
    close: MemoryRenderBuffer,
    close_light: MemoryRenderBuffer,
}

impl Symbols {
    fn draw(scale: f64) -> Option<Self> {
        let size = (f64::from(SYMBOL) * scale).round() as u32;
        let symbol = |path: &str, color: &str| {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><path fill="{color}" d="{path}"/></svg>"#
            );
            winux_apps::from_svg(svg.as_bytes(), size).map(|it| label::to_buffer(&it))
        };
        const DARK: &str = "#1b1b1b";
        const CLOSE: &str = "M3.35 2.65 8 7.3l4.65-4.65.7.7L8.7 8l4.65 4.65-.7.7L8 8.7l-4.65 4.65-.7-.7L7.3 8 2.65 3.35z";
        Some(Self {
            scale,
            minimize: symbol("M3 8h10v1h-10z", DARK)?,
            maximize: symbol("M3 3h10v10h-10zM4 4v8h8v-8z", DARK)?,
            restore: symbol("M3 5h8v8h-8zM4 6v6h6v-6zM5 3h8v8h-1v-7h-7z", DARK)?,
            close: symbol(CLOSE, DARK)?,
            close_light: symbol(CLOSE, "#ffffff")?,
        })
    }
}

/// The frame of a window that we decorate.
fn frame_of(stack: &WindowStack, id: WindowId, managed: &Managed) -> Option<Frame> {
    let rect = stack.geometry(id).filter(|_| stack.shows_title_bar(id))?;
    Some(Frame { rect, resizable: !stack.is_maximized(id) && !managed.has_one_size() })
}

/// What is needed to draw title bars.
pub struct Drawing<'a> {
    pub windows: &'a HashMap<WindowId, Managed>,
    pub stack: &'a WindowStack,
    pub bars: &'a TitleBars,
}

/// The title bars on one screen.
pub struct Scene<'a> {
    pub drawing: &'a Drawing<'a>,
    pub scale: f64,
    /// Where the screen begins.
    pub origin: Point<i32, Logical>,
}

impl Scene<'_> {
    /// The title bar of a window from top to bottom, or nothing if it has none.
    pub fn elements(&self, id: WindowId, renderer: &mut GlesRenderer) -> Vec<SceneElement> {
        self.try_elements(id, renderer).unwrap_or_default()
    }

    fn try_elements(&self, id: WindowId, renderer: &mut GlesRenderer) -> Option<Vec<SceneElement>> {
        let Drawing { windows, stack, bars } = self.drawing;
        let managed = windows.get(&id)?;
        let frame = frame_of(stack, id, managed)?;
        let bar = &managed.title_bar;
        let symbols = bars.symbols.iter().find(|symbols| symbols.scale == self.scale)?;
        let mut elements = Vec::new();
        for (button, rect) in frame.buttons() {
            let color = self.highlight(id, button);
            let symbol = match button {
                Button::Minimize => &symbols.minimize,
                Button::Maximize if stack.is_maximized(id) => &symbols.restore,
                Button::Maximize => &symbols.maximize,
                Button::Close if color.is_some() => &symbols.close_light,
                Button::Close => &symbols.close,
            };
            let alpha = match button {
                Button::Maximize if managed.has_one_size() => 0.3,
                _ if bar.active || color.is_some() => 1.0,
                _ => 0.5,
            };
            let place = Rect {
                x: rect.x + (rect.w - SYMBOL) / 2,
                y: rect.y + (rect.h - SYMBOL) / 2,
                w: SYMBOL,
                h: SYMBOL,
            };
            let pixels = f64::from(SYMBOL) * symbols.scale;
            let size = (pixels.round(), pixels.round());
            elements.extend(self.picture(symbol, size, place, alpha, renderer));
            if let (Some(color), Some(id)) = (color, &bars.highlight) {
                elements.push(self.fill(id, bars.highlight_commit, rect, color));
            }
        }
        if let Some(label) = &bar.label {
            let width = label.width.min(frame.title_width());
            let place = Rect { w: width, ..frame.title_bar() };
            let size = (label.pixels.0 * f64::from(width) / f64::from(label.width), label.pixels.1);
            let alpha = if bar.active { 1.0 } else { 0.55 };
            if width > 0 {
                elements.extend(self.picture(&label.picture, size, place, alpha, renderer));
            }
        }
        let color = if bar.active { ACTIVE } else { INACTIVE };
        let color = if bars.transparent { translucent(color) } else { color };
        elements.push(self.fill(bar.id.as_ref()?, bar.commit, frame.title_bar(), color));
        Some(elements)
    }

    /// The color behind a button that the pointer is on.
    fn highlight(&self, id: WindowId, button: Button) -> Option<[f32; 4]> {
        if self.drawing.bars.hovered != Some((id, Part::Button(button))) {
            return None;
        }
        match self.drawing.bars.pressed {
            Some(pressed) if pressed != (id, button) => None,
            Some((_, Button::Close)) => Some(CLOSE_PRESSED),
            Some(_) => Some(PRESSED),
            None if button == Button::Close => Some(CLOSE_HOVERED),
            None => Some(HOVERED),
        }
    }

    /// Rounded like the windows, so that nothing shows through between them.
    fn physical(&self, rect: Rect) -> Rectangle<i32, Physical> {
        let start = Point::<i32, Logical>::from((rect.x, rect.y)) - self.origin;
        let end = start + Point::from((rect.w, rect.h));
        Rectangle::from_extremities(
            start.to_physical_precise_round::<_, i32>(self.scale),
            end.to_physical_precise_round::<_, i32>(self.scale),
        )
    }

    fn fill(&self, id: &Id, commit: CommitCounter, rect: Rect, color: [f32; 4]) -> SceneElement {
        let place = self.physical(rect);
        SolidColorRenderElement::new(id.clone(), place, commit, color, Kind::Unspecified).into()
    }

    /// Shows the top left part of a picture, `size` in its pixels, at a place.
    fn picture(
        &self,
        picture: &MemoryRenderBuffer,
        size: (f64, f64),
        place: Rect,
        alpha: f32,
        renderer: &mut GlesRenderer,
    ) -> Option<SceneElement> {
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            self.physical(place).loc.to_f64(),
            picture,
            Some(alpha),
            Some(Rectangle::from_size(Size::from(size))),
            Some(Size::from((place.w, place.h))),
            Kind::Unspecified,
        )
        .inspect_err(|err| tracing::warn!(%err, "could not draw a part of a title bar"))
        .ok()
        .map(Into::into)
    }
}

impl Winux {
    /// Uses the settings of the user, now and after each change.
    pub fn follow_settings(&mut self, path: PathBuf) {
        let config = Config::load_or_default(&path);
        self.use_settings(&config);
        let (sender, receiver) = channel::channel();
        let watching = winux_config::watch(path, config, move |config| {
            let _ = sender.send(config.clone());
        });
        if let Err(err) = watching {
            tracing::warn!("changes of the settings need a restart: {err}");
            return;
        }
        let source = self.loop_handle.insert_source(receiver, |event, _, state| {
            if let channel::Event::Msg(config) = event {
                state.use_settings(&config);
            }
        });
        if let Err(err) = source {
            tracing::warn!("changes of the settings need a restart: {err}");
        }
    }

    fn use_settings(&mut self, config: &Config) {
        self.set_transparency(config.appearance.transparency);
        if self.screen_settings != config.screens {
            self.screen_settings = config.screens.clone();
            self.arrange_screens();
        }
    }

    fn set_transparency(&mut self, on: bool) {
        if self.title_bars.transparent == on {
            return;
        }
        self.title_bars.transparent = on;
        for managed in self.windows.values_mut() {
            managed.title_bar.commit.increment();
        }
        self.queue_redraw();
    }

    /// Prepares the title bars for drawing. Titles follow a little later from the painter.
    pub fn sync_title_bars(&mut self) {
        let focused = self.stack.focused();
        let scales: Vec<(u32, f64)> =
            self.displays.iter().map(|display| (display.id, display.scale())).collect();
        let symbols = &mut self.title_bars.symbols;
        symbols.retain(|it| scales.iter().any(|(_, scale)| it.scale == *scale));
        for &(_, scale) in &scales {
            if symbols.iter().all(|it| it.scale != scale) {
                symbols.extend(Symbols::draw(scale));
            }
        }
        for (&id, managed) in &mut self.windows {
            let Some(frame) = frame_of(&self.stack, id, managed) else { continue };
            let bars = &mut self.title_bars;
            let screen = self.stack.screen_of(id).map(|screen| screen.id);
            let scale = scales.iter().find(|(id, _)| Some(*id) == screen).map_or(1.0, |it| it.1);
            let title = managed.title();
            let bar = &mut managed.title_bar;
            bar.id.get_or_insert_with(Id::new);
            let active = focused == Some(id);
            if bar.active != active {
                bar.active = active;
                bar.commit.increment();
            }
            // Widths that are whole pixels at the usual scales.
            let width = frame.title_width().min(WIDEST_TITLE) / 4 * 4;
            let app_id = managed.app_id.clone();
            let request = label::Request { title, app_id, width, scale };
            if width <= 0 || bar.asked.as_ref() == Some(&request) {
                continue;
            }
            // All of the title is there and still fits.
            if bar.label.as_ref().is_some_and(|label| label.still_right_for(&request)) {
                continue;
            }
            bar.asked = Some(request.clone());
            let painter = &mut bars.painter;
            if painter.is_none() {
                *painter = Painter::start(&self.loop_handle)
                    .inspect_err(|err| tracing::warn!("title bars stay without titles: {err}"))
                    .ok();
            }
            if let Some(painter) = painter {
                painter.ask(id, request);
            }
        }
    }

    pub fn title_drawn(&mut self, id: WindowId, label: Label) {
        if let Some(managed) = self.windows.get_mut(&id) {
            managed.title_bar.label = Some(label);
            self.queue_redraw();
        }
    }

    pub fn frame_of(&self, id: WindowId) -> Option<Frame> {
        frame_of(&self.stack, id, self.windows.get(&id)?)
    }

    /// Follows the pointer over title bars and borders, which are not part of any application.
    pub fn update_hovered(&mut self, location: Point<f64, Logical>) {
        let grabbed = self.seat.get_pointer().is_some_and(|pointer| pointer.is_grabbed());
        // Pressing a button counts as a grab, too.
        let follow = !grabbed || self.title_bars.pressed.is_some();
        let hovered = if follow { self.part_under(location) } else { None };
        if self.title_bars.hovered != hovered {
            self.title_bars.hovered = hovered;
            self.highlight_changed();
        }
        if !grabbed && self.surface_under(location).is_none() {
            self.set_cursor_icon(match hovered {
                Some((_, Part::Border(edges))) => resize_icon(edges),
                _ => CursorIcon::Default,
            });
        }
    }

    fn highlight_changed(&mut self) {
        self.title_bars.highlight.get_or_insert_with(Id::new);
        self.title_bars.highlight_commit.increment();
        self.queue_redraw();
    }

    /// Reacts to a press on a title bar or border.
    pub fn frame_pressed(&mut self, id: WindowId, part: Part, location: Point<f64, Logical>) {
        let start = GrabStartData { focus: None, button: BTN_LEFT, location };
        let serial = SERIAL_COUNTER.next_serial();
        let last_click = self.title_bars.last_click.take();
        match part {
            Part::Button(button) => {
                self.title_bars.pressed = Some((id, button));
                self.highlight_changed();
            }
            Part::Border(edges) => self.start_resize(id, edges, start, serial),
            Part::Title => {
                let double = last_click.is_some_and(|(window, at, place)| {
                    let distance = location - place;
                    window == id
                        && at.elapsed() < DOUBLE_CLICK
                        && distance.x.hypot(distance.y) < DOUBLE_CLICK_DISTANCE
                });
                if double {
                    self.maximize_clicked(id);
                } else {
                    self.title_bars.last_click = Some((id, Instant::now(), location));
                    self.start_move(id, start, serial);
                }
            }
        }
    }

    /// A button works when it is released, so that one can still think better of it.
    pub fn frame_released(&mut self) {
        let Some((id, button)) = self.title_bars.pressed.take() else { return };
        self.highlight_changed();
        if self.title_bars.hovered != Some((id, Part::Button(button))) {
            return;
        }
        match button {
            Button::Minimize => {
                self.stack.minimize(id);
                self.sync_layout();
            }
            Button::Maximize => self.maximize_clicked(id),
            Button::Close => {
                if let Some(managed) = self.windows.get(&id) {
                    managed.close();
                }
            }
        }
    }

    fn maximize_clicked(&mut self, id: WindowId) {
        // A window with one size cannot fill the screen.
        let possible = |managed: &Managed| self.stack.is_maximized(id) || !managed.has_one_size();
        if self.windows.get(&id).is_some_and(possible) {
            self.toggle_maximize(id);
        }
    }
}

impl Label {
    fn still_right_for(&self, request: &label::Request) -> bool {
        self.whole && self.width <= request.width && self.request.same_but_width(request)
    }
}

/// For pictures whose pixels are red, green, blue and opacity, already multiplied.
pub fn buffer(width: u32, height: u32, pixels: &[u8]) -> MemoryRenderBuffer {
    let size = (width as i32, height as i32);
    MemoryRenderBuffer::from_slice(pixels, Fourcc::Abgr8888, size, 1, Transform::Normal, None)
}
