//! Draws the output, and only when something changed.

use std::time::Duration;

use smithay::{
    backend::renderer::{
        Frame, Renderer,
        element::{AsRenderElements, surface::WaylandSurfaceRenderElement},
        gles::GlesRenderer,
    },
    desktop::{Space, Window, layer_map_for_output, utils::send_frames_surface_tree},
    output::Output,
    reexports::{
        calloop::timer::{TimeoutAction, Timer},
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Transform},
    wayland::shell::wlr_layer::Layer,
};

use crate::{cursor, state::Winux};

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

        let (layers, cursor) = (self.layers(), self.cursor_picture());
        let (renderer, mut framebuffer) = self.backend.bind()?;
        let elements = scene(&self.space, &self.output, layers, cursor.as_ref(), renderer);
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
        for window in self.space.elements() {
            window.send_frame(&self.output, time, Some(Duration::ZERO), |_, _| {
                Some(self.output.clone())
            });
        }
        if let Some((surface, _)) = self.cursor_picture() {
            send_frames_surface_tree(&surface, &self.output, time, Some(Duration::ZERO), |_, _| {
                Some(self.output.clone())
            });
        }
        for layer in layer_map_for_output(&self.output).layers() {
            layer.send_frame(&self.output, time, Some(Duration::ZERO), |_, _| {
                Some(self.output.clone())
            });
        }
    }
}

type SceneElement = WaylandSurfaceRenderElement<GlesRenderer>;

/// Everything visible, from top to bottom.
///
/// Smithay's own `render_output` draws panels in creation order. The protocol wants them in layer
/// order: an overlay stays above a normal panel that was created later.
fn scene(
    space: &Space<Window>,
    output: &Output,
    (front, back): (&[Layer], &[Layer]),
    cursor: Option<&(WlSurface, Point<i32, Logical>)>,
    renderer: &mut GlesRenderer,
) -> Vec<SceneElement> {
    let scale = output.current_scale().fractional_scale();
    let mut elements =
        cursor.map(|cursor| cursor::elements(cursor, scale, renderer)).unwrap_or_default();
    elements.extend(layer_elements(output, front, renderer));
    if let Some(region) = space.output_geometry(output) {
        elements.extend(space.render_elements_for_region(renderer, &region, scale, 1.0));
    }
    elements.extend(layer_elements(output, back, renderer));
    elements
}

fn layer_elements(
    output: &Output,
    layers: &[Layer],
    renderer: &mut GlesRenderer,
) -> Vec<SceneElement> {
    let scale = output.current_scale().fractional_scale();
    let map = layer_map_for_output(output);
    let mut elements = Vec::new();
    for layer in layers.iter().flat_map(|&level| map.layers_on(level).rev()) {
        if let Some(geometry) = map.layer_geometry(layer) {
            let location = geometry.loc.to_physical_precise_round(scale);
            let drawn: Vec<SceneElement> =
                layer.render_elements(renderer, location, scale.into(), 1.0);
            elements.extend(drawn);
        }
    }
    elements
}

#[cfg(feature = "test-input")]
impl Winux {
    /// Draws the current scene into a PPM image.
    pub fn screenshot(&mut self, path: &str) -> Result<(), Box<dyn std::error::Error>> {
        use smithay::{
            backend::{
                allocator::Fourcc,
                renderer::{
                    Bind, ExportMem, Offscreen, damage::OutputDamageTracker, gles::GlesTexture,
                },
            },
            utils::Rectangle,
        };

        let size = self.backend.window_size();
        let buffer_size = size.to_logical(1).to_buffer(1, Transform::Normal);
        let scale = self.output.current_scale().fractional_scale();
        let mut tracker = OutputDamageTracker::new(size, scale, Transform::Normal);
        let (layers, cursor) = (self.layers(), self.cursor_picture());
        let renderer = self.backend.renderer();
        let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, buffer_size)?;
        let mut framebuffer = renderer.bind(&mut texture)?;
        let elements = scene(&self.space, &self.output, layers, cursor.as_ref(), renderer);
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
