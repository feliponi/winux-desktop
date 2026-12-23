//! Draws the screens, and only when something changed.

use std::time::Duration;

use smithay::{
    backend::renderer::{
        element::{
            AsRenderElements, memory::MemoryRenderBufferRenderElement, render_elements,
            solid::SolidColorRenderElement, surface::WaylandSurfaceRenderElement,
        },
        gles::GlesRenderer,
    },
    desktop::{Space, Window, layer_map_for_output, utils::send_frames_surface_tree},
    output::Output,
    reexports::calloop::timer::{TimeoutAction, Timer},
    utils::{Logical, Physical, Point, Rectangle, Size},
    wayland::shell::wlr_layer::Layer,
};

use crate::{
    backend::Backend, cursor::Pointer, placed::Placed, screens::Display, state::Winux, title_bar,
};

pub const BACKGROUND: [f32; 4] = [0.05, 0.12, 0.22, 1.0];
/// Frame interval used when nothing was drawn, so the host does not pace us.
const IDLE_FRAME: Duration = Duration::from_millis(16);

impl Winux {
    /// Asks for a new frame. Call this after any change that may be visible.
    pub fn queue_redraw(&mut self) {
        for display in &mut self.displays {
            display.outdated = true;
        }
        if !self.redraw_queued {
            self.redraw_queued = true;
            self.backend.request_redraw();
        }
    }

    /// Draws all screens into the window of the host, when it asks for that.
    pub fn redraw_window(&mut self) {
        self.redraw_queued = false;
        let picture = self.picture();
        let Backend::Window(window) = &mut self.backend else { return };
        let bars = title_bar::Drawing {
            windows: &self.windows,
            stack: &self.stack,
            bars: &self.title_bars,
        };
        let drawn = window.draw(|renderer| picture.elements(&self.space, &bars, renderer));
        self.drawn(drawn, None);
    }

    /// Draws the screens of the computer that changed and whose last frame has arrived. Each has its own pace.
    pub fn redraw_screens(&mut self) {
        let Backend::Hardware(hardware) = &self.backend else { return };
        self.redraw_queued = false;
        let ready: Vec<Output> = self
            .displays
            .iter_mut()
            .filter(|display| display.outdated && hardware.ready(&display.output))
            .map(|display| {
                display.outdated = false;
                display.output.clone()
            })
            .collect();
        for output in ready {
            let pointer = self.pointer();
            let Some(display) = self.displays.iter().find(|display| display.output == output)
            else {
                continue;
            };
            let scene = self.scene(display);
            let bars = title_bar::Drawing {
                windows: &self.windows,
                stack: &self.stack,
                bars: &self.title_bars,
            };
            let Backend::Hardware(hardware) = &mut self.backend else { return };
            let drawn = hardware.draw(&output, |renderer| {
                scene.elements(&self.space, &bars, pointer.as_ref(), renderer)
            });
            self.drawn(drawn, Some(output));
        }
    }

    /// Lets applications go on after a frame, on one screen or on all.
    fn drawn(&mut self, result: Result<bool, Box<dyn std::error::Error>>, output: Option<Output>) {
        match result {
            Ok(true) => {
                self.frames += 1;
                #[cfg(feature = "test-input")]
                self.log_menu_latency();
                self.send_frame_callbacks(output.as_ref());
            }
            // Applications may wait for a callback even if their commit changed nothing visible.
            // Answering at once would let them spin, since only a real frame is paced by the screen.
            Ok(false) => {
                let timer = Timer::from_duration(IDLE_FRAME);
                let later = output.clone();
                let result = self.loop_handle.insert_source(timer, move |_, _, state| {
                    state.send_frame_callbacks(later.as_ref());
                    TimeoutAction::Drop
                });
                if result.is_err() {
                    self.send_frame_callbacks(output.as_ref());
                }
            }
            Err(err) => {
                tracing::warn!(%err, "could not draw frame");
                self.send_frame_callbacks(output.as_ref());
            }
        }
    }

    fn send_frame_callbacks(&self, only: Option<&Output>) {
        let time = self.start_time.elapsed();
        let concerned = |output: &Output| only.is_none_or(|only| only == output);
        for window in self.space.elements() {
            let output = self.output_of(window);
            if concerned(output) {
                window.send_frame(output, time, Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
        }
        if let Some((surface, location)) = self.cursor_picture() {
            let output = &self.display_at(location.to_f64()).output;
            if concerned(output) {
                send_frames_surface_tree(&surface, output, time, Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            }
        }
        for output in self.displays.iter().map(|display| &display.output) {
            if concerned(output) {
                for layer in layer_map_for_output(output).layers() {
                    layer.send_frame(output, time, Some(Duration::ZERO), |_, _| {
                        Some(output.clone())
                    });
                }
            }
        }
    }

    fn scene(&self, display: &Display) -> Scene {
        let (front, back) = self.layers(display);
        let output = display.output.clone();
        let area = self.space.output_geometry(&output).unwrap_or_default();
        Scene { scale: display.scale(), output, area, front, back }
    }

    /// All screens side by side in one picture, whatever their places on the desktop.
    fn picture(&mut self) -> Picture {
        let pointer = self.pointer();
        let mut size = Size::default();
        let mut screens = Vec::new();
        for display in &self.displays {
            let part = display.pixels();
            screens.push((self.scene(display), Rectangle::new((size.w, 0).into(), part)));
            size = (size.w + part.w, size.h.max(part.h)).into();
        }
        Picture { size, screens, pointer }
    }

    /// The place on the desktop that is shown at a place of the picture with all screens.
    pub fn shown_at(&self, point: Point<f64, Physical>) -> Point<f64, Logical> {
        let mut left = 0.0;
        for (index, display) in self.displays.iter().enumerate() {
            let width = f64::from(display.pixels().w);
            if point.x < left + width || index + 1 == self.displays.len() {
                let area = self.space.output_geometry(&display.output).unwrap_or_default();
                let inside = Point::<f64, Physical>::from((point.x - left, point.y));
                return area.loc.to_f64() + inside.to_logical(display.scale());
            }
            left += width;
        }
        (0.0, 0.0).into()
    }

    pub fn picture_size(&self) -> Size<i32, Physical> {
        self.displays
            .iter()
            .map(Display::pixels)
            .fold(Size::default(), |all, part| (all.w + part.w, all.h.max(part.h)).into())
    }
}

render_elements! {
    pub SceneElement<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Picture=MemoryRenderBufferRenderElement<GlesRenderer>,
    Color=SolidColorRenderElement,
}

struct Picture {
    size: Size<i32, Physical>,
    screens: Vec<(Scene, Rectangle<i32, Physical>)>,
    pointer: Option<Pointer>,
}

impl Picture {
    fn elements(
        &self,
        space: &Space<Window>,
        bars: &title_bar::Drawing<'_>,
        renderer: &mut GlesRenderer,
    ) -> Vec<Placed> {
        let mut placed = Vec::new();
        for (scene, part) in &self.screens {
            let elements = scene.elements(space, bars, self.pointer.as_ref(), renderer);
            placed
                .extend(elements.into_iter().filter_map(|it| Placed::new(it, scene.scale, *part)));
        }
        placed
    }
}

/// What to draw on one screen.
struct Scene {
    output: Output,
    area: Rectangle<i32, Logical>,
    scale: f64,
    front: &'static [Layer],
    back: &'static [Layer],
}

impl Scene {
    /// Everything visible, from top to bottom, and more that reaches beyond the screen.
    ///
    /// Smithay's own `render_output` draws panels in creation order. The protocol wants them in
    /// layer order: an overlay stays above a normal panel that was created later.
    fn elements(
        &self,
        space: &Space<Window>,
        bars: &title_bar::Drawing<'_>,
        pointer: Option<&Pointer>,
        renderer: &mut GlesRenderer,
    ) -> Vec<SceneElement> {
        let (scale, origin) = (self.scale, self.area.loc);
        let bars = title_bar::Scene { drawing: bars, scale, origin };
        let mut elements =
            pointer.map(|pointer| pointer.elements(origin, scale, renderer)).unwrap_or_default();
        self.add_layers(self.front, &mut elements, renderer);
        for window in space.elements().rev() {
            let Some(location) = space.element_location(window) else { continue };
            let start = location - window.geometry().loc - origin;
            let drawn: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = window.render_elements(
                renderer,
                start.to_physical_precise_round(scale),
                scale.into(),
                1.0,
            );
            elements.extend(drawn.into_iter().map(SceneElement::from));
            let id = bars.drawing.windows.iter().find(|(_, managed)| managed.window == *window);
            if let Some((&id, _)) = id {
                elements.extend(bars.elements(id, renderer));
            }
        }
        self.add_layers(self.back, &mut elements, renderer);
        elements
    }

    fn add_layers(
        &self,
        layers: &[Layer],
        elements: &mut Vec<SceneElement>,
        renderer: &mut GlesRenderer,
    ) {
        let map = layer_map_for_output(&self.output);
        for layer in layers.iter().flat_map(|&level| map.layers_on(level).rev()) {
            if let Some(geometry) = map.layer_geometry(layer) {
                let location = geometry.loc.to_physical_precise_round(self.scale);
                let drawn: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                    layer.render_elements(renderer, location, self.scale.into(), 1.0);
                elements.extend(drawn.into_iter().map(SceneElement::from));
            }
        }
    }
}

#[cfg(feature = "test-input")]
impl Winux {
    /// Draws the current scene into a PPM image.
    pub fn screenshot(&mut self, path: &str) -> Result<(), Box<dyn std::error::Error>> {
        use smithay::backend::{
            allocator::Fourcc,
            renderer::{
                Bind, ExportMem, Offscreen, damage::OutputDamageTracker, gles::GlesTexture,
            },
        };
        use smithay::utils::Transform;

        let picture = self.picture();
        let size = picture.size;
        let buffer_size = size.to_logical(1).to_buffer(1, Transform::Normal);
        let mut tracker = OutputDamageTracker::new(size, 1.0, Transform::Normal);
        let bars = title_bar::Drawing {
            windows: &self.windows,
            stack: &self.stack,
            bars: &self.title_bars,
        };
        let renderer = self.backend.renderer();
        let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, buffer_size)?;
        let mut framebuffer = renderer.bind(&mut texture)?;
        let elements = picture.elements(&self.space, &bars, renderer);
        tracker.render_output(renderer, &mut framebuffer, 0, &elements, BACKGROUND)?;
        let region = Rectangle::from_size(buffer_size);
        let mapping = renderer.copy_framebuffer(&framebuffer, region, Fourcc::Abgr8888)?;
        let pixels = renderer.map_texture(&mapping)?;
        let mut image = format!("P6 {} {} 255\n", size.w, size.h).into_bytes();
        image.extend(pixels.chunks_exact(4).flat_map(|pixel| &pixel[..3]));
        std::fs::write(path, image)?;
        Ok(())
    }
}
