//! Compositor state and client connection setup.

use std::{
    collections::{BTreeMap, HashMap},
    ffi::{OsStr, OsString},
    os::unix::net::UnixListener,
    path::Path,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    desktop::{LayerSurface, PopupManager, Space, Window, WindowSurfaceType},
    input::{Seat, SeatState, keyboard::Keycode, pointer::CursorImageStatus},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as KdeMode,
        wayland_server::{
            self, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point},
    wayland::{
        compositor::{CompositorClientState, CompositorState},
        cursor_shape::CursorShapeManagerState,
        dmabuf::DmabufState,
        fractional_scale::FractionalScaleManagerState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::{
            kde::decoration::KdeDecorationState,
            wlr_layer::{Layer, WlrLayerShellState},
            xdg::{XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
        viewporter::ViewporterState,
        xdg_activation::XdgActivationState,
        xwayland_shell::XWaylandShellState,
    },
    xwayland::X11Wm,
};

use winux_wm::{Part, Screen, Switcher, WindowId, WindowStack};

use crate::{
    backend::Backend,
    handlers::xdg_shell::Menu,
    keyboard::Layout,
    screens::Display,
    session_bus::SessionBus,
    taskbar::TaskbarState,
    title_bar::TitleBars,
    windows::{Managed, Unmapped},
};

pub struct Winux {
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, Winux>,
    pub loop_signal: LoopSignal,
    /// Tells the interface about keys that are meant for it.
    pub ipc: Option<winux_ipc::Server>,
    /// For programs in this session. Without it they use the one of the host.
    pub session_bus: Option<SessionBus>,
    /// Set while the user chooses a window with the keyboard.
    pub switcher: Option<Switcher>,

    /// What the screens are drawn on, and all that is particular to it.
    pub backend: Backend,
    /// From left to right. Never empty once the session runs.
    pub displays: Vec<Display>,
    pub next_display_id: u32,
    pub screen_settings: BTreeMap<String, winux_config::Screen>,
    pub redraw_queued: bool,
    /// Frames drawn since start.
    pub frames: u64,

    pub space: Space<Window>,
    /// Decides geometry, stacking and focus. `sync_layout` applies it to `space`.
    pub stack: WindowStack,
    pub windows: HashMap<WindowId, Managed>,
    pub next_window_id: u64,
    pub title_bars: TitleBars,
    pub unmapped: Vec<Unmapped>,
    /// Keys whose press triggered a shortcut; their release is hidden from applications too.
    pub suppressed_keys: Vec<Keycode>,
    pub cursor: CursorImageStatus,
    pub popups: PopupManager,
    /// X11 menus and tooltips. They stay above all windows.
    pub x11_popups: Vec<Window>,
    /// The panel clicked last, if no window was clicked since. It may take the keyboard.
    pub clicked_layer: Option<LayerSurface>,
    /// The open menu that has the pointer and the keyboard.
    pub menu: Option<Menu>,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub _xdg_decoration_state: XdgDecorationState,
    pub kde_decoration_state: KdeDecorationState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    pub xwayland_shell_state: XWaylandShellState,
    /// Kept after Xwayland stops; see `running_xwm`.
    pub xwm: Option<X11Wm>,
    pub x11_display: Option<u32>,
    pub startup_command: Option<String>,
    pub layer_shell_state: WlrLayerShellState,
    pub _cursor_shape_state: CursorShapeManagerState,
    pub taskbars: TaskbarState,
    pub activation_state: XdgActivationState,
    pub _output_manager_state: OutputManagerState,
    pub _fractional_scale_state: FractionalScaleManagerState,
    pub _viewporter_state: ViewporterState,
    pub data_device_state: DataDeviceState,
    pub seat_state: SeatState<Winux>,
    pub seat: Seat<Winux>,

    #[cfg(feature = "test-input")]
    pub script: Option<Vec<crate::input_script::Step>>,
    /// Host input is ignored while a script controls the session.
    #[cfg(feature = "test-input")]
    pub scripted: bool,
    /// When the last click or key happened, until a menu appears.
    #[cfg(feature = "test-input")]
    pub input_at: Option<Instant>,
    #[cfg(feature = "test-input")]
    pub menu_shown: bool,
}

impl Winux {
    pub fn new(
        event_loop: &EventLoop<'static, Self>,
        display: wayland_server::Display<Self>,
        backend: Backend,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let dh = display.handle();
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, "winux");
        let layout = Layout::of_system();
        if let Err(err) = seat.add_keyboard(layout.config(), 400, 30) {
            tracing::warn!(%err, ?layout, "this keyboard layout does not work, using the default");
            seat.add_keyboard(Default::default(), 400, 30)?;
        }
        seat.add_pointer();

        let socket_name = listen(display, event_loop)?;
        let ipc = listen_ipc(&socket_name, event_loop)
            .inspect_err(|err| tracing::warn!(%err, "the interface cannot be told about keys"))
            .ok();

        Ok(Self {
            start_time: Instant::now(),
            socket_name,
            ipc,
            switcher: None,
            loop_handle: event_loop.handle(),
            loop_signal: event_loop.get_signal(),
            backend,
            displays: Vec::new(),
            next_display_id: 0,
            screen_settings: BTreeMap::new(),
            redraw_queued: false,
            frames: 0,
            space: Space::default(),
            stack: WindowStack::new(Screen::default()),
            windows: HashMap::new(),
            next_window_id: 0,
            title_bars: TitleBars::default(),
            unmapped: Vec::new(),
            suppressed_keys: Vec::new(),
            cursor: CursorImageStatus::default_named(),
            popups: PopupManager::default(),
            x11_popups: Vec::new(),
            clicked_layer: None,
            menu: None,
            compositor_state: CompositorState::new::<Self>(&dh),
            xdg_shell_state: XdgShellState::new::<Self>(&dh),
            _xdg_decoration_state: XdgDecorationState::new::<Self>(&dh),
            kde_decoration_state: KdeDecorationState::new::<Self>(&dh, KdeMode::Server),
            shm_state: ShmState::new::<Self>(&dh, vec![]),
            dmabuf_state: DmabufState::new(),
            xwayland_shell_state: XWaylandShellState::new::<Self>(&dh),
            xwm: None,
            x11_display: None,
            startup_command: None,
            session_bus: None,
            _cursor_shape_state: CursorShapeManagerState::new::<Self>(&dh),
            taskbars: TaskbarState::new(&dh),
            activation_state: XdgActivationState::new::<Self>(&dh),
            layer_shell_state: WlrLayerShellState::new::<Self>(&dh),
            _output_manager_state: OutputManagerState::new_with_xdg_output::<Self>(&dh),
            _fractional_scale_state: FractionalScaleManagerState::new::<Self>(&dh),
            _viewporter_state: ViewporterState::new::<Self>(&dh),
            data_device_state: DataDeviceState::new::<Self>(&dh),
            seat_state,
            seat,
            display_handle: dh,
            #[cfg(feature = "test-input")]
            script: None,
            #[cfg(feature = "test-input")]
            scripted: false,
            #[cfg(feature = "test-input")]
            input_at: None,
            #[cfg(feature = "test-input")]
            menu_shown: false,
        })
    }

    /// Starts a program inside this session. Only the child sees our socket: changing the
    /// compositor's own environment would affect its connection to the host desktop.
    pub fn spawn(&self, command: &str) {
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(command);
        self.prepare(&mut shell);
        match shell.spawn() {
            // Collect the exit status so finished programs do not remain as zombies.
            Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
            Err(err) => tracing::error!(%err, command, "could not start program"),
        }
    }

    /// Sets what a program needs to find this session.
    fn prepare(&self, command: &mut Command) {
        command.env("WAYLAND_DISPLAY", &self.socket_name).env("XDG_SESSION_TYPE", "wayland");
        match self.x11_display {
            Some(number) => command.env("DISPLAY", format!(":{number}")),
            None => command.env_remove("DISPLAY"),
        };
        match &self.ipc {
            Some(ipc) => command.env(winux_ipc::SOCKET, ipc.path()),
            None => command.env_remove(winux_ipc::SOCKET),
        };
        command.env_remove(winux_ipc::HOST_BUS);
        if let Some(bus) = &self.session_bus {
            command.env("DBUS_SESSION_BUS_ADDRESS", bus.address());
            if let Some(host) = std::env::var_os("DBUS_SESSION_BUS_ADDRESS") {
                command.env(winux_ipc::HOST_BUS, host);
            }
        }
    }

    pub fn run_startup_command(&mut self) {
        if let Some(command) = self.startup_command.take() {
            // Only now is the display for X11 known, which programs started by the bus need, too.
            match SessionBus::start(|command| self.prepare(command)) {
                Ok(bus) => self.session_bus = Some(bus),
                Err(err) => tracing::warn!("programs use the message bus of the host: {err}"),
            }
            self.spawn(&command);
        }
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let layer = |levels: &[Layer]| {
            self.layer_surface_under(levels, pos).map(|(_, surface, location)| (surface, location))
        };
        let (front, back) = self.layers(self.display_at(pos));
        layer(front).or_else(|| match self.window_at(pos) {
            Some((_, Target::Application(surface, location))) => Some((surface, location)),
            // Nothing behind a title bar may get what happens there.
            Some((_, Target::Frame(_))) => None,
            None => layer(back),
        })
    }

    /// The part of a window's frame at a position, unless a panel covers it.
    pub fn part_under(&self, pos: Point<f64, Logical>) -> Option<(WindowId, Part)> {
        let (front, _) = self.layers(self.display_at(pos));
        if self.layer_surface_under(front, pos).is_some() {
            return None;
        }
        match self.window_at(pos)? {
            (Some(id), Target::Frame(part)) => Some((id, part)),
            _ => None,
        }
    }

    /// The topmost window at a position. X11 menus have no identity.
    pub fn window_at(&self, pos: Point<f64, Logical>) -> Option<(Option<WindowId>, Target)> {
        self.space.elements().rev().find_map(|window| {
            let id = self.id_of(window);
            let origin = self.space.element_location(window)? - window.geometry().loc;
            if let Some((surface, offset)) =
                window.surface_under(pos - origin.to_f64(), WindowSurfaceType::ALL)
            {
                return Some((id, Target::Application(surface, (offset + origin).to_f64())));
            }
            let point = pos.to_i32_floor();
            let part = self.frame_of(id?)?.part_at((point.x, point.y))?;
            Some((id, Target::Frame(part)))
        })
    }
}

/// What there is of a window at a position.
pub enum Target {
    Application(WlSurface, Point<f64, Logical>),
    Frame(Part),
}

/// Opens the client socket and dispatches client requests from the event loop.
fn listen(
    display: wayland_server::Display<Winux>,
    event_loop: &EventLoop<'static, Winux>,
) -> Result<OsString, Box<dyn std::error::Error>> {
    let socket = ListeningSocketSource::new_auto()?;
    let name = socket.socket_name().to_os_string();

    event_loop.handle().insert_source(socket, |stream, _, state| {
        if let Err(err) =
            state.display_handle.insert_client(stream, Arc::new(ClientState::default()))
        {
            tracing::warn!(%err, "could not accept client");
        }
    })?;
    event_loop.handle().insert_source(
        Generic::new(display, Interest::READ, Mode::Level),
        |_, display, state| {
            // SAFETY: the display lives as long as the event source and is never dropped here.
            unsafe { display.get_mut().dispatch_clients(state)? };
            Ok(PostAction::Continue)
        },
    )?;
    Ok(name)
}

/// Opens the socket for the interface. The name of the Wayland socket belongs to this session alone,
/// so a file with that name was left by an earlier one.
fn listen_ipc(
    wayland: &OsStr,
    event_loop: &EventLoop<'static, Winux>,
) -> Result<winux_ipc::Server, Box<dyn std::error::Error>> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let name = format!("winux-{}.sock", wayland.to_string_lossy());
    let server = winux_ipc::Server::bind(Path::new(&dir).join(name))?;
    watch_ipc(&event_loop.handle(), server.listener().try_clone()?)?;
    Ok(server)
}

/// Lets in whoever connects to the socket. If that fails, for example for want of file descriptors,
/// waits a while: the listener would report the same connection again at once, without end.
fn watch_ipc(
    handle: &LoopHandle<'static, Winux>,
    listener: UnixListener,
) -> Result<(), Box<dyn std::error::Error>> {
    const PAUSE: Duration = Duration::from_secs(1);
    let source = Generic::new(listener.try_clone()?, Interest::READ, Mode::Level);
    handle.insert_source(source, move |_, _, state| {
        let Some(Err(err)) = state.ipc.as_mut().map(|ipc| ipc.accept()) else {
            return Ok(PostAction::Continue);
        };
        tracing::warn!(%err, "the interface cannot connect for now");
        let listener = listener.try_clone();
        let retry = move |_, _: &mut (), state: &mut Winux| {
            let result = match &listener {
                Ok(listener) => listener.try_clone().map_err(Into::into),
                Err(err) => Err(err.to_string().into()),
            };
            if let Err(err) = result.and_then(|listener| watch_ipc(&state.loop_handle, listener)) {
                tracing::error!(%err, "the interface cannot connect any more");
            }
            TimeoutAction::Drop
        };
        let timer = Timer::from_duration(PAUSE);
        if let Err(err) = state.loop_handle.insert_source(timer, retry) {
            tracing::error!(%err, "the interface cannot connect any more");
        }
        Ok(PostAction::Remove)
    })?;
    Ok(())
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}
