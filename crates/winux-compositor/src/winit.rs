//! Runs the compositor inside a window of the host desktop.

use std::{os::unix::fs::MetadataExt, time::Duration};

use smithay::{
    backend::{
        allocator::dmabuf::Dmabuf,
        egl::EGLDevice,
        renderer::{
            ImportDma, damage::OutputDamageTracker, element::surface::WaylandSurfaceRenderElement,
            gles::GlesRenderer,
        },
        winit::{self, WinitEvent},
    },
    desktop::space::render_output,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{calloop::EventLoop, wayland_server::Display},
    utils::{Physical, Rectangle, Size, Transform},
    wayland::dmabuf::{
        DmabufFeedbackBuilder, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier,
    },
};

use crate::{cli::Args, state::Winux};

const BACKGROUND: [f32; 4] = [0.05, 0.12, 0.22, 1.0];

pub fn init(
    event_loop: &EventLoop<'static, Winux>,
    display: Display<Winux>,
    args: &Args,
) -> Result<Winux, Box<dyn std::error::Error>> {
    let (backend, events) = winit::init::<GlesRenderer>()?;
    backend.window().set_title("Winux");

    let output = Output::new(
        "winit".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Winux".into(),
            model: "Nested".into(),
            serial_number: "Unknown".into(),
        },
    );
    let mode = mode(backend.window_size());
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        Some(Scale::Fractional(args.scale)),
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    output.create_global::<Winux>(&display.handle());

    let mut damage_tracker = OutputDamageTracker::from_output(&output);
    let mut state = Winux::new(event_loop, display, backend, output)?;
    state.advertise_dmabuf();
    state.update_work_area();

    event_loop.handle().insert_source(events, move |event, _, state| match event {
        WinitEvent::Resized { size, .. } => {
            state.output.change_current_state(Some(self::mode(size)), None, None, None);
            state.update_work_area();
        }
        WinitEvent::Input(event) => state.process_input_event(event),
        WinitEvent::Redraw => state.redraw(&mut damage_tracker),
        WinitEvent::CloseRequested => state.loop_signal.stop(),
        WinitEvent::Focus(_) => {}
    })?;
    Ok(state)
}

fn mode(size: Size<i32, Physical>) -> Mode {
    Mode { size, refresh: 60_000 }
}

impl Winux {
    fn redraw(&mut self, damage_tracker: &mut OutputDamageTracker) {
        let size = self.backend.window_size();
        let rendered = match self.backend.bind() {
            Ok((renderer, mut framebuffer)) => {
                render_output::<_, WaylandSurfaceRenderElement<GlesRenderer>, _, _>(
                    &self.output,
                    renderer,
                    &mut framebuffer,
                    1.0,
                    0,
                    [&self.space],
                    &[],
                    damage_tracker,
                    BACKGROUND,
                )
                .map(|_| ())
                .map_err(|err| err.to_string())
            }
            Err(err) => Err(err.to_string()),
        };
        let result = rendered.and_then(|()| {
            self.backend.submit(Some(&[Rectangle::from_size(size)])).map_err(|err| err.to_string())
        });
        if let Err(err) = result {
            tracing::warn!(err, "could not draw frame");
        }

        let time = self.start_time.elapsed();
        for window in self.space.elements() {
            window.send_frame(&self.output, time, Some(Duration::ZERO), |_, _| {
                Some(self.output.clone())
            });
        }
        self.backend.window().request_redraw();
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
