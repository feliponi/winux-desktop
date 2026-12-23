//! Runs the compositor on the computer's own screens, started from a text console.
//!
//! The login manager (logind, through libseat) opens the devices for us, so no special rights are needed. It
//! also takes them away while another console is in front, and restores the console if we crash.
//!
//! One graphics card draws everything. Adapters such as DisplayLink are cards of their own that can only show a
//! finished picture. They get it in memory that both can read.

use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::{
            Fourcc, Modifier,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmError, DrmEvent,
            compositor::{DrmCompositor, FrameError, FrameFlags, PrimaryPlaneElement},
            exporter::gbm::{GbmFramebufferExporter, NodeFilter},
        },
        egl::{EGLContext, EGLDisplay},
        input::{InputEvent, InputTime, SwitchState, SwitchToggleEvent},
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::gles::GlesRenderer,
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{UdevBackend, all_gpus, primary_gpu},
    },
    input::keyboard::LedState,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::{
            EventLoop, LoopHandle, RegistrationToken,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{Device, ModeTypeFlags, connector, crtc},
        input::{
            AccelProfile, ClickMethod, Device as InputDevice, DeviceCapability, Libinput,
            ScrollMethod, event::switch::Switch,
        },
        rustix::fs::OFlags,
        wayland_server::Display,
    },
    utils::{DeviceFd, Physical, Size, Transform},
};

use crate::{
    backend::Backend,
    cli::Args,
    edid::Edid,
    pointer_theme::PointerTheme,
    render::{BACKGROUND, SceneElement},
    state::Winux,
};

type Error = Box<dyn std::error::Error>;
type Compositor =
    DrmCompositor<GbmAllocator<DrmDeviceFd>, GbmFramebufferExporter<DrmDeviceFd>, (), DrmDeviceFd>;

pub struct Hardware {
    renderer: GlesRenderer,
    /// Of the card that draws. All pictures come from its memory.
    memory: GbmDevice<DrmDeviceFd>,
    /// By their paths, such as `/dev/dri/card1`.
    cards: BTreeMap<PathBuf, Card>,
    drawing_card: PathBuf,
    monitors: Vec<Monitor>,
    session: LibSeatSession,
    lid_closed: bool,
    /// From the command line, for all screens.
    scale: Option<f64>,
    /// For their lights.
    keyboards: Vec<InputDevice>,
    pub pointer_theme: PointerTheme,
}

struct Card {
    device: DrmDevice,
    memory: GbmDevice<DrmDeviceFd>,
    events: RegistrationToken,
}

struct Monitor {
    output: Output,
    name: String,
    card: PathBuf,
    connector: connector::Handle,
    crtc: crtc::Handle,
    compositor: Compositor,
    /// A frame is on its way to the screen. The next one has to wait for it.
    in_flight: bool,
    /// How long one frame is shown, and when the last one appeared.
    interval: Duration,
    shown_at: Instant,
}

/// A connected monitor, whether we use it or not.
struct Found {
    name: String,
    card: PathBuf,
    connector: connector::Info,
    edid: Option<Edid>,
}

pub fn init(
    event_loop: &EventLoop<'static, Winux>,
    display: Display<Winux>,
    args: &Args,
) -> Result<Winux, Error> {
    let (mut session, session_events) =
        LibSeatSession::new().map_err(|err| format!("no access to the screen: {err}"))?;
    let seat = session.seat();
    let handle = event_loop.handle();
    // Not simply the first card: adapters for external screens may come before the real one.
    let drawing_card = primary_gpu(&seat)?.ok_or("there is no graphics card")?;
    let card = Card::open(&mut session, &drawing_card, &handle)?;
    let memory = card.memory.clone();
    // SAFETY: the device stays open as long as the display, which holds it.
    let egl = unsafe { EGLDisplay::new(memory.clone())? };
    // SAFETY: the context is new and used by this renderer alone, on this thread.
    let renderer = unsafe { GlesRenderer::new(EGLContext::new(&egl)?)? };

    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input.udev_assign_seat(&seat).map_err(|()| "no access to the keyboard")?;
    let hotplug = UdevBackend::new(&seat)?;

    let hardware = Hardware {
        renderer,
        memory,
        cards: [(drawing_card.clone(), card)].into(),
        drawing_card,
        monitors: Vec::new(),
        session,
        lid_closed: lid_is_closed(),
        scale: args.scale,
        keyboards: Vec::new(),
        pointer_theme: PointerTheme::of_user(),
    };
    let mut state = Winux::new(event_loop, display, Backend::Hardware(Box::new(hardware)))?;
    state.advertise_dmabuf();
    state.find_screens();
    if state.displays.is_empty() {
        return Err("no screen could be used".into());
    }
    let screen = state.space.output_geometry(&state.displays[0].output).unwrap_or_default();
    let middle = screen.loc.to_f64() + screen.size.to_f64().downscale(2.0).to_point();
    state.on_pointer_motion(middle, InputTime::now());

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
            (InputEvent::SwitchToggle { event }, Backend::Hardware(hardware)) => {
                let closed = event.state() == SwitchState::On;
                if event.switch() == Some(Switch::Lid) && hardware.lid_closed != closed {
                    tracing::info!("the lid is {}", if closed { "closed" } else { "open" });
                    hardware.lid_closed = closed;
                    state.find_screens();
                }
            }
            (event, _) => state.process_input_event(event),
        }
    })?;
    // Monitors and whole adapters come and go. What exactly happened we see for ourselves.
    handle.insert_source(hotplug, |_, _, state| state.find_screens())?;
    handle.insert_source(session_events, move |event, _, state| match event {
        SessionEvent::PauseSession => {
            tracing::info!("another console is in front");
            input.suspend();
            // The keys that led there are released where we cannot see it.
            state.host_focus_lost();
            if let Backend::Hardware(hardware) = &mut state.backend {
                for card in hardware.cards.values_mut() {
                    card.device.pause();
                }
            }
        }
        SessionEvent::ActivateSession => {
            tracing::info!("back in front");
            if input.resume().is_err() {
                tracing::error!("the keyboard does not come back");
            }
            if let Backend::Hardware(hardware) = &mut state.backend {
                hardware.lid_closed = lid_is_closed();
                hardware.wake();
            }
            // Monitors may have come and gone meanwhile.
            state.find_screens();
            state.queue_redraw();
        }
    })?;
    Ok(state)
}

impl Winux {
    /// Makes the screens match the monitors that are connected.
    fn find_screens(&mut self) {
        let handle = self.loop_handle.clone();
        let Backend::Hardware(hardware) = &mut self.backend else { return };
        // While another console is in front, the cards are not ours.
        if !hardware.is_active() {
            return;
        }
        let Some(found) = hardware.find_monitors(&handle) else { return };
        let before = hardware.monitors.len();
        hardware.monitors.retain(|monitor| {
            let stays = found.iter().any(|it| {
                it.name == monitor.name
                    && it.card == monitor.card
                    && it.connector.handle() == monitor.connector
            });
            if !stays {
                tracing::info!("screen {} is gone", monitor.output.name());
            }
            stays
        });
        let mut changed = hardware.monitors.len() != before;
        let mut new = Vec::new();
        for found in found {
            let known =
                |it: &Monitor| it.card == found.card && it.connector == found.connector.handle();
            if hardware.monitors.iter().any(known) {
                continue;
            }
            match hardware.start(&found) {
                Ok((monitor, scale)) => {
                    new.push((monitor.name.clone(), monitor.output.clone(), scale));
                    hardware.monitors.push(monitor);
                }
                Err(err) => tracing::error!(%err, "the screen {} does not start", found.name),
            }
        }
        changed |= !new.is_empty();
        if !changed {
            return;
        }
        for (name, output, scale) in new {
            self.add_display(name, output, scale);
        }
        // The last one stays even without a monitor: windows need a place until the next one comes.
        while self.displays.len() > 1 {
            let Backend::Hardware(hardware) = &self.backend else { return };
            let shown = |output: &Output| hardware.monitors.iter().any(|it| it.output == *output);
            let gone = self.displays.iter().position(|display| !shown(&display.output));
            let Some(gone) = gone else { break };
            let display = self.displays.remove(gone);
            self.remove_display(display);
        }
        self.arrange_screens();
    }

    /// A frame has reached a screen.
    fn frame_shown(&mut self, card: &Path, crtc: crtc::Handle) {
        let Backend::Hardware(hardware) = &mut self.backend else { return };
        let Some(monitor) = hardware.monitor(card, crtc) else { return };
        if let Err(err) = monitor.compositor.frame_submitted() {
            tracing::warn!(%err, "a frame was lost");
        }
        // Adapters report this as soon as they have the picture. Without a pause we would draw far more often
        // than the monitor shows it.
        let early = monitor.interval.saturating_sub(monitor.shown_at.elapsed());
        if early > monitor.interval / 5 {
            let (card, output) = (card.to_path_buf(), monitor.output.clone());
            let timer = Timer::from_duration(early);
            let waiting = self.loop_handle.insert_source(timer, move |_, _, state| {
                if let Backend::Hardware(hardware) = &mut state.backend
                    && let Some(monitor) = hardware.monitor(&card, crtc)
                    && monitor.output == output
                {
                    monitor.next_frame();
                }
                TimeoutAction::Drop
            });
            if waiting.is_ok() {
                return;
            }
        }
        monitor.next_frame();
    }
}

impl Monitor {
    fn next_frame(&mut self) {
        self.in_flight = false;
        self.shown_at = Instant::now();
    }
}

impl Card {
    fn open(
        session: &mut LibSeatSession,
        path: &Path,
        handle: &LoopHandle<'static, Winux>,
    ) -> Result<Self, Error> {
        let flags = OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK;
        let fd = session
            .open(path, flags)
            .map_err(|err| format!("cannot open {}: {err}", path.display()))?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (device, events) = DrmDevice::new(fd.clone(), true)?;
        let memory = GbmDevice::new(fd)?;
        let card = path.to_path_buf();
        let events = handle
            .insert_source(events, move |event, _, state| match event {
                DrmEvent::VBlank(crtc) => state.frame_shown(&card, crtc),
                DrmEvent::Error(err) => tracing::error!(%err, "a screen reports an error"),
            })
            .map_err(|err| err.error)?;
        Ok(Self { device, memory, events })
    }
}

impl Hardware {
    pub fn renderer(&mut self) -> &mut GlesRenderer {
        &mut self.renderer
    }

    fn is_active(&self) -> bool {
        self.session.is_active()
    }

    fn monitor(&mut self, card: &Path, crtc: crtc::Handle) -> Option<&mut Monitor> {
        self.monitors.iter_mut().find(|it| it.crtc == crtc && it.card == card)
    }

    /// Whether a screen can take a new frame.
    pub fn ready(&self, output: &Output) -> bool {
        self.monitors.iter().any(|monitor| {
            monitor.output == *output
                && !monitor.in_flight
                && self.cards.get(&monitor.card).is_some_and(|card| card.device.is_active())
        })
    }

    /// Brings another console to the front, by its number.
    pub fn switch_console(&mut self, number: i32) {
        if let Err(err) = self.session.change_vt(number) {
            tracing::warn!(%err, number, "could not switch the console");
        }
    }

    /// Takes the screens back. The other console may have left them in any state.
    fn wake(&mut self) {
        for (path, card) in &mut self.cards {
            if let Err(err) = card.device.activate(false) {
                tracing::error!(%err, "{} does not come back", path.display());
            }
        }
        for monitor in &mut self.monitors {
            if let Err(err) = monitor.compositor.reset_state() {
                tracing::error!(%err, "the screen {} does not come back", monitor.name);
            }
            // Whatever was on its way when we were interrupted never arrives.
            monitor.in_flight = false;
        }
    }

    /// Looks at all cards for monitors to use. Nothing if the system does not tell.
    fn find_monitors(&mut self, handle: &LoopHandle<'static, Winux>) -> Option<Vec<Found>> {
        let paths = all_gpus(self.session.seat())
            .inspect_err(|err| tracing::warn!(%err, "cannot look for screens"))
            .ok()?;
        let monitors = &mut self.monitors;
        self.cards.retain(|path, card| {
            let stays = paths.contains(path) || *path == self.drawing_card;
            if !stays {
                monitors.retain(|monitor| monitor.card != *path);
                handle.remove(card.events);
            }
            stays
        });
        for path in paths {
            if !self.cards.contains_key(&path) {
                match Card::open(&mut self.session, &path, handle) {
                    Ok(card) => drop(self.cards.insert(path, card)),
                    Err(err) => tracing::warn!("{} is not used: {err}", path.display()),
                }
            }
        }
        let mut found = Vec::new();
        for (path, card) in &self.cards {
            let Ok(resources) = card.device.resource_handles() else { continue };
            for &connector in resources.connectors() {
                let Ok(connector) = card.device.get_connector(connector, true) else { continue };
                if connector.state() == connector::State::Connected && !connector.modes().is_empty()
                {
                    found.push(Found::new(path, connector));
                }
            }
        }
        // Nobody sees the screen under a closed lid. If it is the only one, there is no other place.
        if self.lid_closed && found.iter().any(|it| !it.is_built_in()) {
            found.retain(|it| !it.is_built_in());
        }
        found.sort_by_key(|it| !it.is_built_in());
        // Two of the same kind may be impossible to tell apart, except by where they are plugged in.
        for index in 1..found.len() {
            if found[..index].iter().any(|other| other.name == found[index].name) {
                found[index].name = format!("{} {}", found[index].name, found[index].socket());
            }
        }
        Some(found)
    }

    /// Prepares a monitor and returns the scale that suits it.
    fn start(&mut self, found: &Found) -> Result<(Monitor, f64), Error> {
        let Found { connector, edid, .. } = found;
        let mode = *connector
            .modes()
            .iter()
            .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
            .or(connector.modes().first())
            .ok_or("it offers no resolution")?;
        let card = self.cards.get_mut(&found.card).ok_or("its card is gone")?;
        let resources = card.device.resource_handles()?;
        let used: Vec<crtc::Handle> =
            self.monitors.iter().filter(|it| it.card == found.card).map(|it| it.crtc).collect();
        let crtc = connector
            .encoders()
            .iter()
            .filter_map(|&encoder| card.device.get_encoder(encoder).ok())
            .flat_map(|it| resources.filter_crtcs(it.possible_crtcs()))
            .find(|crtc| !used.contains(crtc))
            .ok_or("its card cannot feed another screen")?;

        let millimeters = connector.size().unwrap_or_default();
        let unknown = || "Unknown".to_string();
        let output = Output::new(
            found.socket(),
            PhysicalProperties {
                size: (millimeters.0 as i32, millimeters.1 as i32).into(),
                subpixel: Subpixel::Unknown,
                make: edid.as_ref().map_or_else(unknown, |it| it.maker.clone()),
                model: edid.as_ref().and_then(|it| it.model.clone()).unwrap_or_else(unknown),
                serial_number: edid.as_ref().map_or_else(unknown, |it| it.serial.to_string()),
            },
        );
        let current = Mode::from(mode);
        let size: Size<i32, Physical> = current.size;
        let scale = self.scale.unwrap_or_else(|| default_scale(size.w, millimeters.0));
        output.change_current_state(
            Some(current),
            Some(Transform::Normal),
            Some(Scale::Fractional(scale)),
            None,
        );
        output.set_preferred(current);

        let surface = card.device.create_surface(crtc, mode, &[connector.handle()])?;
        // Other cards only understand pictures whose rows simply follow each other.
        let foreign = found.card != self.drawing_card;
        let formats = self.renderer.egl_context().dmabuf_render_formats().iter().copied();
        let compositor = Compositor::new(
            &output,
            surface,
            None,
            GbmAllocator::new(
                self.memory.clone(),
                GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
            ),
            GbmFramebufferExporter::new(card.memory.clone(), NodeFilter::None),
            [Fourcc::Argb8888, Fourcc::Abgr8888],
            formats.filter(|format| !foreign || format.modifier == Modifier::Linear),
            card.device.cursor_size(),
            None,
        )?;
        tracing::info!(
            "screen {} is \"{}\", at {} with {}x{}, scale {scale}",
            output.name(),
            found.name,
            found.card.display(),
            size.w,
            size.h
        );
        let monitor = Monitor {
            output,
            name: found.name.clone(),
            card: found.card.clone(),
            connector: connector.handle(),
            crtc,
            compositor,
            in_flight: false,
            interval: Duration::from_secs_f64(1000.0 / f64::from(current.refresh.max(1000))),
            shown_at: Instant::now(),
        };
        Ok((monitor, scale))
    }

    /// Draws the damaged parts of a screen and returns whether there were any.
    pub fn draw(
        &mut self,
        output: &Output,
        elements: impl FnOnce(&mut GlesRenderer) -> Vec<SceneElement>,
    ) -> Result<bool, Error> {
        let monitor = self.monitors.iter_mut().find(|monitor| monitor.output == *output);
        let Some(monitor) = monitor else { return Ok(false) };
        let elements = elements(&mut self.renderer);
        let frame = monitor.compositor.render_frame(
            &mut self.renderer,
            &elements,
            BACKGROUND,
            FrameFlags::empty(),
        )?;
        if frame.is_empty {
            return Ok(false);
        }
        // Another card does not know when this one has finished drawing.
        let foreign = monitor.card != self.drawing_card;
        if (foreign || frame.needs_sync())
            && let PrimaryPlaneElement::Swapchain(element) = &frame.primary_element
        {
            element.sync.wait()?;
        }
        drop(frame);
        match monitor.compositor.queue_frame(()) {
            Ok(()) => {
                monitor.in_flight = true;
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

impl Found {
    fn new(card: &Path, connector: connector::Info) -> Self {
        let mut found =
            Self { name: String::new(), card: card.to_path_buf(), connector, edid: None };
        let card = card.file_name().unwrap_or_default().to_string_lossy();
        let file = format!("/sys/class/drm/{card}-{}/edid", found.socket());
        found.edid = fs::read(file).ok().and_then(|data| Edid::parse(&data));
        found.name = found.edid.as_ref().map_or_else(|| found.socket(), Edid::name);
        found
    }

    /// Where it is plugged in, such as `HDMI-A-1`.
    fn socket(&self) -> String {
        format!("{}-{}", self.connector.interface().as_str(), self.connector.interface_id())
    }

    fn is_built_in(&self) -> bool {
        use connector::Interface::{DSI, EmbeddedDisplayPort, LVDS};
        matches!(self.connector.interface(), EmbeddedDisplayPort | LVDS | DSI)
    }
}

/// Later changes come as events. Computers without a lid have no such file.
fn lid_is_closed() -> bool {
    let lids = fs::read_dir("/proc/acpi/button/lid").into_iter().flatten().flatten();
    lids.filter_map(|lid| fs::read_to_string(lid.path().join("state")).ok())
        .any(|state| state.contains("closed"))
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
