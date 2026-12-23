//! Draws the screens, and only when something changed.

use std::time::Duration;

use smithay::{
    backend::renderer::{
        Frame, Renderer,
        damage::OutputDamageTracker,
        element::{
            AsRenderElements, memory::MemoryRenderBufferRenderElement, render_elements,
            solid::SolidColorRenderElement, surface::WaylandSurfaceRenderElement,
        },
        gles::GlesRenderer,
    },
    desktop::{Space, Window, layer_map_for_output, utils::send_frames_surface_tree},
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
    wayland::shell::wlr_layer::Layer,
};

use crate::{cursor, state::Winux, title_bar};

const BACKGROUND: [f32; 4] = [0.05, 0.12, 0.22, 1.0];
/// Frame interval used when nothing was drawn, so the host does not pace us.
const IDLE_FRAME: Duration = Duration::from_millis(16);

impl Winux {
    /// Asks for a new frame. Call this after any change that may be visible.
    pub fn queue_redraw(&mut self) {
        if !self.redraw_queued {
            self.redraw_queued = true;
            self.backend.window().request_redraw();
        }
    }

    pub fn redraw(&mut self) {
        self.redraw_queued = false;
        match self.draw() {
            Ok(true) => {
                self.frames += 1;
                #[cfg(feature = "test-input")]
                self.log_menu_latency();
                self.send_frame_callbacks();
            }
            // Applications may wait for a callback even if their commit changed nothing visible.
            // Answering at once would let them spin, since only a real frame is paced by the host.
            Ok(false) => {
                let timer = Timer::from_duration(IDLE_FRAME);
                let result = self.loop_handle.insert_source(timer, |_, _, state| {
                    state.send_frame_callbacks();
                    TimeoutAction::Drop
                });
                if result.is_err() {
                    self.send_frame_callbacks();
                }
            }
            Err(err) => {
                tracing::warn!(%err, "could not draw frame");
                self.send_frame_callbacks();
            }
        }
    }

    /// Draws the damaged parts and returns whether there were any.
    fn draw(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        // EGL only reports the buffer age of the current surface, and importing an application's
        // buffer changes which surface that is. Starting a pass makes the window current again.
        let size = self.backend.window_size();
        let (renderer, mut framebuffer) = self.backend.bind()?;
        let _ = renderer.render(&mut framebuffer, size, Transform::Normal)?.finish()?;
        drop(framebuffer);
        let age = self.backend.buffer_age().unwrap_or(0);

        let (scene, cursor) = (self.scene(), self.cursor_picture());
        let (renderer, mut framebuffer) = self.backend.bind()?;
        let bars = title_bar::Scene {
            windows: &self.windows,
            stack: &self.stack,
            bars: &self.title_bars,
            scale: self.scale,
            origin: scene.area.loc,
        };
        let elements = scene.elements(&self.space, &bars, cursor.as_ref(), renderer);
        let damage = self
            .damage_tracker
            .render_output(renderer, &mut framebuffer, age, &elements, BACKGROUND)?
            .damage
            .cloned();
        drop(framebuffer);

        let Some(damage) = damage else { return Ok(false) };
        self.backend.submit(Some(&damage))?;
        Ok(true)
    }

    fn send_frame_callbacks(&self) {
        let time = self.start_time.elapsed();
        // They are all drawn in one go, so it does not matter which screen a window is on.
        let Some(first) = self.displays.first().map(|display| &display.output) else { return };
        for window in self.space.elements() {
            window.send_frame(first, time, Some(Duration::ZERO), |_, _| Some(first.clone()));
        }
        if let Some((surface, _)) = self.cursor_picture() {
            send_frames_surface_tree(&surface, first, time, Some(Duration::ZERO), |_, _| {
                Some(first.clone())
            });
        }
        for output in self.displays.iter().map(|display| &display.output) {
            for layer in layer_map_for_output(output).layers() {
                layer.send_frame(output, time, Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
        }
    }

    pub fn new_damage_tracker(size: Size<i32, Physical>, scale: f64) -> OutputDamageTracker {
        OutputDamageTracker::new(size, scale, Transform::Flipped180)
    }

    fn scene(&self) -> Scene {
        let screens = self.displays.iter().map(|display| {
            let (front, back) = self.layers(display);
            let location = self.space.output_geometry(&display.output).unwrap_or_default().loc;
            ScreenLayers { output: display.output.clone(), location, front, back }
        });
        Scene { area: self.desktop_geometry(), scale: self.scale, screens: screens.collect() }
    }
}

render_elements! {
    pub SceneElement<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Picture=MemoryRenderBufferRenderElement<GlesRenderer>,
    Color=SolidColorRenderElement,
}

/// What to draw, for all screens together.
struct Scene {
    area: Rectangle<i32, Logical>,
    scale: f64,
    screens: Vec<ScreenLayers>,
}

struct ScreenLayers {
    output: Output,
    location: Point<i32, Logical>,
    front: &'static [Layer],
    back: &'static [Layer],
}

impl Scene {
    /// Everything visible, from top to bottom.
    ///
    /// Smithay's own `render_output` draws panels in creation order. The protocol wants them in
    /// layer order: an overlay stays above a normal panel that was created later.
    fn elements(
        &self,
        space: &Space<Window>,
        bars: &title_bar::Scene<'_>,
        cursor: Option<&(WlSurface, Point<i32, Logical>)>,
        renderer: &mut GlesRenderer,
    ) -> Vec<SceneElement> {
        let scale = self.scale;
        let mut elements: Vec<SceneElement> = cursor
            .map(|cursor| cursor::elements(cursor, scale, renderer))
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect();
        for screen in &self.screens {
            elements.extend(screen.elements(screen.front, scale, renderer));
        }
        for window in space.elements().rev() {
            let Some(location) = space.element_location(window) else { continue };
            let origin = location - window.geometry().loc - self.area.loc;
            let drawn: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = window.render_elements(
                renderer,
                origin.to_physical_precise_round(scale),
                scale.into(),
                1.0,
            );
            elements.extend(drawn.into_iter().map(SceneElement::from));
            let id = bars.windows.iter().find(|(_, managed)| managed.window == *window);
            if let Some((&id, _)) = id {
                elements.extend(bars.elements(id, renderer));
            }
        }
        for screen in &self.screens {
            elements.extend(screen.elements(screen.back, scale, renderer));
        }
        elements
    }
}

impl ScreenLayers {
    fn elements(
        &self,
        layers: &[Layer],
        scale: f64,
        renderer: &mut GlesRenderer,
    ) -> Vec<SceneElement> {
        let map = layer_map_for_output(&self.output);
        let mut elements = Vec::new();
        for layer in layers.iter().flat_map(|&level| map.layers_on(level).rev()) {
            if let Some(geometry) = map.layer_geometry(layer) {
                let location = (self.location + geometry.loc).to_physical_precise_round(scale);
                let drawn: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                    layer.render_elements(renderer, location, scale.into(), 1.0);
                elements.extend(drawn.into_iter().map(SceneElement::from));
            }
        }
        elements
    }
}

#[cfg(feature = "test-input")]
impl Winux {
    /// Draws the current scene into a PPM image.
    pub fn screenshot(&mut self, path: &str) -> Result<(), Box<dyn std::error::Error>> {
        use smithay::backend::{
            allocator::Fourcc,
            renderer::{Bind, ExportMem, Offscreen, gles::GlesTexture},
        };

        let size = self.backend.window_size();
        let buffer_size = size.to_logical(1).to_buffer(1, Transform::Normal);
        let mut tracker = OutputDamageTracker::new(size, self.scale, Transform::Normal);
        let (scene, cursor) = (self.scene(), self.cursor_picture());
        let renderer = self.backend.renderer();
        let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, buffer_size)?;
        let mut framebuffer = renderer.bind(&mut texture)?;
        let bars = title_bar::Scene {
            windows: &self.windows,
            stack: &self.stack,
            bars: &self.title_bars,
            scale: self.scale,
            origin: scene.area.loc,
        };
        let elements = scene.elements(&self.space, &bars, cursor.as_ref(), renderer);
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
