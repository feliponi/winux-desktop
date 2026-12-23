//! Runs the compositor inside a window of the host desktop.

use std::os::unix::fs::MetadataExt;

use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        egl::EGLDevice,
        input::{InputTime, KeyState},
        renderer::{ImportDma, gles::GlesRenderer},
        winit::{self, WinitEvent},
    },
    reexports::{
        calloop::EventLoop,
        wayland_server::Display,
        winit::{dpi::LogicalSize, window::WindowAttributes},
    },
    wayland::dmabuf::{
        DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
    },
};

use crate::{cli::Args, state::Winux};

/// Width of each screen if there are several, so that two fit on a common display.
const SCREEN_WIDTH: u32 = 900;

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

    let mut state = Winux::new(event_loop, display, backend, args.scale)?;
    state.advertise_dmabuf();
    state.set_screen_count(args.outputs);

    event_loop.handle().insert_source(events, |event, _, state| match event {
        WinitEvent::Resized { .. } => state.arrange_screens(),
        WinitEvent::Input(event) => state.process_input_event(event),
        WinitEvent::Redraw => state.redraw(),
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

    /// Lets GPU applications share buffers with us instead of copying them.
    fn advertise_dmabuf(&mut self) {
        let formats = self.backend.renderer().dmabuf_formats();
        // Smithay's own render node lookup needs its DRM backend, so read the number here.
        let feedback =
            EGLDevice::device_for_display(self.backend.renderer().egl_context().display())
                .and_then(|device| device.render_device_path())
                .ok()
                .and_then(|path| std::fs::metadata(path).ok())
                .and_then(|node| {
                    DmabufFeedbackBuilder::new(node.rdev(), formats.clone()).build().ok()
                });
        let dh = &self.display_handle;
        match feedback {
            Some(feedback) => {
                self.dmabuf_state.create_global_with_default_feedback::<Self>(dh, &feedback);
            }
            None => {
                tracing::warn!("no render node found; using the older dmabuf protocol version");
                self.dmabuf_state.create_global::<Self>(dh, formats);
            }
        }
    }
}

impl DmabufHandler for Winux {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        if self.backend.renderer().import_dmabuf(&dmabuf, None).is_ok() {
            let _ = notifier.successful::<Self>();
        } else {
            notifier.failed();
        }
    }
}
