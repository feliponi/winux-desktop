//! Runs the compositor inside a window of the host desktop.

use smithay::{
    backend::{
        input::{InputTime, KeyState},
        renderer::{Frame, Renderer, damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    input::pointer::CursorImageStatus,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::EventLoop,
        wayland_server::Display,
        winit::{cursor::Cursor, dpi::LogicalSize, window::WindowAttributes},
    },
    utils::{Physical, Size, Transform},
};

use crate::{backend::Backend, cli::Args, placed::Placed, render::BACKGROUND, state::Winux};

/// Width of each screen if there are several, so that two fit on a common display.
const SCREEN_WIDTH: u32 = 900;

/// The window of the host. All screens are drawn into it in one go.
pub struct HostWindow {
    backend: WinitGraphicsBackend<GlesRenderer>,
    damage_tracker: OutputDamageTracker,
    /// Of screens for which the settings have none.
    scale: f64,
}

impl HostWindow {
    fn new(backend: WinitGraphicsBackend<GlesRenderer>, scale: f64) -> Self {
        Self { backend, damage_tracker: damage_tracker((0, 0).into()), scale }
    }

    pub fn renderer(&mut self) -> &mut GlesRenderer {
        self.backend.renderer()
    }

    pub fn size(&self) -> Size<i32, Physical> {
        self.backend.window_size()
    }

    /// The host answers with `WinitEvent::Redraw` when it wants a frame.
    pub fn request_redraw(&self) {
        self.backend.window().request_redraw();
    }

    /// The host draws the shapes that have a name. Pictures are part of the scene.
    pub fn show_cursor(&self, cursor: &CursorImageStatus) {
        let window = self.backend.window();
        if let CursorImageStatus::Named(icon) = cursor {
            window.set_cursor(Cursor::Icon(*icon));
        }
        window.set_cursor_visible(matches!(cursor, CursorImageStatus::Named(_)));
    }

    /// Draws the damaged parts and returns whether there were any.
    pub fn draw(
        &mut self,
        elements: impl FnOnce(&mut GlesRenderer) -> Vec<Placed>,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        // EGL only reports the buffer age of the current surface, and importing an application's
        // buffer changes which surface that is. Starting a pass makes the window current again.
        let size = self.backend.window_size();
        let (renderer, mut framebuffer) = self.backend.bind()?;
        let _ = renderer.render(&mut framebuffer, size, Transform::Normal)?.finish()?;
        drop(framebuffer);
        let age = self.backend.buffer_age().unwrap_or(0);

        let (renderer, mut framebuffer) = self.backend.bind()?;
        let elements = elements(renderer);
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

    /// Returns whether the new size holds at once. Wayland sends no event then.
    #[cfg(feature = "test-input")]
    pub fn resize(&self, width: u32, height: u32) -> bool {
        let size = smithay::reexports::winit::dpi::PhysicalSize::new(width, height);
        self.backend.window().request_surface_size(size.into()).is_some()
    }
}

/// What is drawn knows the scale of its screen.
fn damage_tracker(size: Size<i32, Physical>) -> OutputDamageTracker {
    OutputDamageTracker::new(size, 1.0, Transform::Flipped180)
}

pub fn init(
    event_loop: &EventLoop<'static, Winux>,
    display: Display<Winux>,
    args: &Args,
) -> Result<Winux, Box<dyn std::error::Error>> {
    let width = if args.outputs == 1 { 1280 } else { SCREEN_WIDTH * args.outputs as u32 };
    let attributes = WindowAttributes::default()
        .with_surface_size(LogicalSize::new(width, 800))
        .with_title("Winux")
        .with_visible(true);
    let (backend, events) = winit::init_from_attributes::<GlesRenderer>(attributes)?;

    let window = HostWindow::new(backend, args.scale.unwrap_or(1.0));
    let mut state = Winux::new(event_loop, display, Backend::Window(Box::new(window)))?;
    state.advertise_dmabuf();
    state.set_screen_count(args.outputs);

    event_loop.handle().insert_source(events, |event, _, state| match event {
        WinitEvent::Resized { .. } => state.divide_window(),
        WinitEvent::Input(event) => state.process_input_event(event),
        WinitEvent::Redraw => state.redraw_window(),
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        // Tests run side by side and take the focus from each other.
        #[cfg(feature = "test-input")]
        WinitEvent::Focus(_) if state.scripted => {}
        WinitEvent::Focus(false) => state.host_focus_lost(),
        WinitEvent::Focus(true) => {}
    })?;
    Ok(state)
}

impl Winux {
    /// Lets go of every key: the host does not tell us when they are released.
    pub fn host_focus_lost(&mut self) {
        self.cancel_switch();
        let pressed = self.seat.get_keyboard().map(|keyboard| keyboard.pressed_keys());
        for key in pressed.into_iter().flatten() {
            self.on_key(key, KeyState::Released, InputTime::now());
        }
    }

    /// Adds or removes screens at the right, sharing the host window among them.
    pub fn set_screen_count(&mut self, count: usize) {
        while self.displays.len() > count.max(1) {
            if let Some(display) = self.displays.pop() {
                self.remove_display(display);
            }
        }
        while self.displays.len() < count {
            self.add_screen();
        }
        self.divide_window();
    }

    fn add_screen(&mut self) {
        let Backend::Window(window) = &self.backend else { return };
        let scale = window.scale;
        let output = Output::new(
            format!("winux-{}", self.next_display_id + 1),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Winux".into(),
                model: "Nested".into(),
                serial_number: "Unknown".into(),
            },
        );
        output.change_current_state(
            None,
            Some(Transform::Flipped180),
            Some(Scale::Fractional(scale)),
            None,
        );
        self.add_display(output.name(), output, scale);
    }

    /// Gives every screen its part of the host window.
    pub fn divide_window(&mut self) {
        let Backend::Window(window) = &mut self.backend else { return };
        let size = window.size();
        let count = self.displays.len() as i32;
        for (index, display) in (0..).zip(&self.displays) {
            let output = &display.output;
            // The last one gets what the division leaves over.
            let (start, end) = (size.w * index / count, size.w * (index + 1) / count);
            let part: Size<i32, Physical> = (end - start, size.h).into();
            let mode = Mode { size: part, refresh: 60_000 };
            for old in output.modes().into_iter().filter(|old| *old != mode) {
                output.delete_mode(old);
            }
            output.change_current_state(Some(mode), None, None, None);
            output.set_preferred(mode);
        }
        window.damage_tracker = damage_tracker(size);
        self.arrange_screens();
    }
}
