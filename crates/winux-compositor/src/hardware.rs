//! Runs the compositor on the computer's own screen, started from a text console.
//!
//! The login manager (logind, through libseat) opens the devices for us, so no special rights are needed. It
//! also takes them away while another console is in front, and restores the console if we crash.

use std::{io::ErrorKind, path::Path};

use smithay::{
    backend::{
        allocator::{
            Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmError, DrmEvent,
            compositor::{DrmCompositor, FrameError, FrameFlags, PrimaryPlaneElement},
            exporter::gbm::{GbmFramebufferExporter, NodeFilter},
        },
        egl::{EGLContext, EGLDisplay},
        input::{InputEvent, InputTime},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::gles::GlesRenderer,
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::primary_gpu,
    },
    input::keyboard::LedState,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::EventLoop,
        drm::control::{Device, ModeTypeFlags, connector, crtc},
        input::{
            AccelProfile, ClickMethod, Device as InputDevice, DeviceCapability, Libinput,
            ScrollMethod,
        },
        rustix::fs::OFlags,
        wayland_server::Display,
    },
    utils::{DeviceFd, Physical, Size, Transform},
};

use crate::{
    backend::Backend,
    cli::Args,
    pointer_theme::PointerTheme,
    render::{BACKGROUND, SceneElement},
    state::Winux,
};

type Error = Box<dyn std::error::Error>;
type Compositor =
    DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

pub struct Hardware {
    renderer: GlesRenderer,
    compositor: Compositor,
    device: DrmDevice,
    session: LibSeatSession,
    size: Size<i32, Physical>,
    /// A frame is on its way to the screen. The next one has to wait for it.
    in_flight: bool,
    /// For their lights.
    keyboards: Vec<InputDevice>,
    pub pointer_theme: PointerTheme,
}

pub fn init(
    event_loop: &EventLoop<'static, Winux>,
    display: Display<Winux>,
    args: &Args,
) -> Result<Winux, Error> {
    let (mut session, session_events) =
        LibSeatSession::new().map_err(|err| format!("no access to the screen: {err}"))?;
    let seat = session.seat();
    // Not simply the first card: adapters for external screens may come before the real one.
    let card = primary_gpu(&seat)?.ok_or("there is no graphics card")?;
    let (mut device, device_events, fd) = open(&mut session, &card)?;
    let gbm = GbmDevice::new(fd)?;
    // SAFETY: the device stays open as long as the display, which holds it.
    let egl = unsafe { EGLDisplay::new(gbm.clone())? };
    // SAFETY: the context is new and used by this renderer alone, on this thread.
    let renderer = unsafe { GlesRenderer::new(EGLContext::new(&egl)?)? };

    let (connector, crtc) = find_screen(&device)?;
    let mode = *connector
        .modes()
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .or(connector.modes().first())
        .ok_or("the screen offers no resolution")?;
    let millimeters = connector.size().unwrap_or_default();
    let output = Output::new(
        format!("{}-{}", connector.interface().as_str(), connector.interface_id()),
        PhysicalProperties {
            size: (millimeters.0 as i32, millimeters.1 as i32).into(),
            subpixel: Subpixel::Unknown,
            make: "Unknown".into(),
            model: "Unknown".into(),
            serial_number: "Unknown".into(),
        },
    );
    let size: Size<i32, Physical> = Mode::from(mode).size;
    let scale = args.scale.unwrap_or_else(|| default_scale(size.w, millimeters.0));
    output.change_current_state(
        Some(mode.into()),
        Some(Transform::Normal),
        Some(Scale::Fractional(scale)),
        None,
    );
    output.set_preferred(mode.into());
    tracing::info!(
        "screen {} at {} with {}x{}, scale {scale}",
        output.name(),
        card.display(),
        size.w,
        size.h
    );

    let surface = device.create_surface(crtc, mode, &[connector.handle()])?;
    let compositor = Compositor::new(
        &output,
        surface,
        None,
        GbmAllocator::new(gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT),
        GbmFramebufferExporter::new(gbm, NodeFilter::None),
        [Fourcc::Argb8888, Fourcc::Abgr8888],
        renderer.egl_context().dmabuf_render_formats().iter().copied(),
        device.cursor_size(),
        None,
    )?;

    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input.udev_assign_seat(&seat).map_err(|()| "no access to the keyboard")?;

    let hardware = Hardware {
        renderer,
        compositor,
        device,
        session,
        size,
        in_flight: false,
        keyboards: Vec::new(),
        pointer_theme: PointerTheme::of_user(),
    };
    let mut state = Winux::new(event_loop, display, Backend::Hardware(Box::new(hardware)), scale)?;
    state.advertise_dmabuf();
    state.add_display(output);
    state.arrange_screens();
    let middle = state.desktop_geometry().size.to_f64();
    state.on_pointer_motion((middle.w / 2.0, middle.h / 2.0).into(), InputTime::now());

    let handle = event_loop.handle();
    handle.insert_source(LibinputInputBackend::new(input.clone()), |event, _, state| {
        let leds = state.seat.get_keyboard().map(|keyboard| keyboard.led_state());
        match (event, &mut state.backend) {
            (InputEvent::DeviceAdded { mut device }, Backend::Hardware(hardware)) => {
                set_up(&mut device);
                if device.has_capability(DeviceCapability::Keyboard) {
                    device.led_update(leds.unwrap_or_default().into());
                    hardware.keyboards.push(device);
                }
            }
            (InputEvent::DeviceRemoved { device }, Backend::Hardware(hardware)) => {
                hardware.keyboards.retain(|other| *other != device);
            }
            (event, _) => state.process_input_event(event),
        }
    })?;
    handle.insert_source(device_events, |event, _, state| {
        let Backend::Hardware(hardware) = &mut state.backend else { return };
        match event {
            DrmEvent::VBlank(_) => {
                hardware.in_flight = false;
                if let Err(err) = hardware.compositor.frame_submitted() {
                    tracing::warn!(%err, "a frame was lost");
                }
            }
            DrmEvent::Error(err) => tracing::error!(%err, "the screen reports an error"),
        }
    })?;
    handle.insert_source(session_events, move |event, _, state| match event {
        SessionEvent::PauseSession => {
            tracing::info!("another console is in front");
            input.suspend();
            // The keys that led there are released where we cannot see it.
            state.host_focus_lost();
            if let Backend::Hardware(hardware) = &mut state.backend {
                hardware.device.pause();
            }
        }
        SessionEvent::ActivateSession => {
            tracing::info!("back in front");
            if input.resume().is_err() {
                tracing::error!("the keyboard does not come back");
            }
            if let Backend::Hardware(hardware) = &mut state.backend
                && let Err(err) = hardware.wake()
            {
                tracing::error!(%err, "the screen does not come back");
            }
            state.queue_redraw();
        }
    })?;
    Ok(state)
}

impl Hardware {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        &mut self.renderer
    }

    pub fn size(&self) -> Size<i32, Physical> {
        self.size
    }

    /// Whether a new frame can be shown.
    pub fn ready(&self) -> bool {
        !self.in_flight && self.device.is_active()
    }

    /// Brings another console to the front, by its number.
    pub fn switch_console(&mut self, number: i32) {
        if let Err(err) = self.session.change_vt(number) {
            tracing::warn!(%err, number, "could not switch the console");
        }
    }

    /// Takes the screen back. The other console may have left it in any state.
    fn wake(&mut self) -> Result<(), Error> {
        self.device.activate(false)?;
        self.compositor.reset_state()?;
        // Whatever was on its way when we were interrupted never arrives.
        self.in_flight = false;
        Ok(())
    }

    /// Draws the damaged parts and returns whether there were any.
    pub fn draw(
        &mut self,
        elements: impl FnOnce(&mut GlesRenderer) -> Vec<SceneElement>,
    ) -> Result<bool, Error> {
        let elements = elements(&mut self.renderer);
        let frame = self.compositor.render_frame(
            &mut self.renderer,
            &elements,
            BACKGROUND,
            FrameFlags::empty(),
        )?;
        if frame.is_empty {
            return Ok(false);
        }
        if frame.needs_sync()
            && let PrimaryPlaneElement::Swapchain(element) = &frame.primary_element
        {
            element.sync.wait()?;
        }
        drop(frame);
        match self.compositor.queue_frame(()) {
            Ok(()) => {
                self.in_flight = true;
                Ok(true)
            }
            // Another console came to the front, and we are about to hear of it. The screen is drawn again after that.
            Err(FrameError::DrmError(DrmError::Access(err)))
                if err.source.kind() == ErrorKind::PermissionDenied =>
            {
                Ok(false)
            }
            Err(err) => Err(err.into()),
        }
    }

    pub fn show_leds(&mut self, state: LedState) {
        for keyboard in &mut self.keyboards {
            keyboard.led_update(state.into());
        }
    }
}

/// Touchpads behave as in GNOME on Ubuntu: a touch clicks, two fingers scroll and click right, what is under them
/// follows the fingers. Mice stay as they are.
fn set_up(device: &mut InputDevice) {
    let is_touchpad = device.config_tap_finger_count() > 0;
    tracing::info!("input device {}, touchpad: {is_touchpad}", device.name());
    if !is_touchpad {
        return;
    }
    // What a device cannot do, it refuses, and nothing is lost.
    let _ = device.config_tap_set_enabled(true);
    let _ = device.config_scroll_set_method(ScrollMethod::TwoFinger);
    let _ = device.config_scroll_set_natural_scroll_enabled(true);
    let _ = device.config_click_set_method(ClickMethod::Clickfinger);
    let _ = device.config_dwt_set_enabled(true);
    let _ = device.config_accel_set_profile(AccelProfile::Adaptive);
}

fn open(
    session: &mut LibSeatSession,
    card: &Path,
) -> Result<(DrmDevice, smithay::backend::drm::DrmDeviceNotifier, DrmDeviceFd), Error> {
    let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
    let fd = session
        .open(card, flags)
        .map_err(|err| format!("cannot open {}: {err}", card.display()))?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (device, events) = DrmDevice::new(fd.clone(), true)?;
    Ok((device, events, fd))
}

/// The built-in screen, or else the first one that is connected, and the part of the card that can feed it.
fn find_screen(device: &DrmDevice) -> Result<(connector::Info, crtc::Handle), Error> {
    use connector::Interface::{DSI, EmbeddedDisplayPort, LVDS};
    let resources = device.resource_handles()?;
    let mut found: Vec<connector::Info> = resources
        .connectors()
        .iter()
        .filter_map(|&handle| device.get_connector(handle, true).ok())
        .filter(|connector| connector.state() == connector::State::Connected)
        .collect();
    found.sort_by_key(|it| !matches!(it.interface(), EmbeddedDisplayPort | LVDS | DSI));
    let connector = found.into_iter().next().ok_or("no screen is connected")?;
    let crtc = connector
        .encoders()
        .iter()
        .filter_map(|&encoder| device.get_encoder(encoder).ok())
        .find_map(|it| resources.filter_crtcs(it.possible_crtcs()).first().copied())
        .ok_or("the card cannot feed the screen")?;
    Ok((connector, crtc))
}

/// From how close the pixels are. Screens that do not tell their size, such as projectors, get 1.
fn default_scale(pixels: i32, millimeters: u32) -> f64 {
    if millimeters == 0 {
        return 1.0;
    }
    match f64::from(pixels) * 25.4 / f64::from(millimeters) {
        192.0.. => 2.0,
        144.0.. => 1.5,
        _ => 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_fits_the_screen() {
        // The MacBook Air, a small full HD laptop, a desk monitor, and one that does not tell.
        for (pixels, millimeters, scale) in
            [(2560, 286, 2.0), (1920, 294, 1.5), (1920, 527, 1.0), (3840, 0, 1.0)]
        {
            assert_eq!(default_scale(pixels, millimeters), scale, "{pixels} on {millimeters} mm");
        }
    }
}
