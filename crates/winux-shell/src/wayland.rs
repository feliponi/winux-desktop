//! What the interface does with Wayland directly, on the connection it shares with Iced.

use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::Write,
    os::fd::AsFd,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
};

use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_keyboard::{self, WlKeyboard},
        wl_output::{self, WlOutput},
        wl_pointer::{self, WlPointer},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    xdg::activation::v1::client::{
        xdg_activation_token_v1::{self, XdgActivationTokenV1},
        xdg_activation_v1::XdgActivationV1,
    },
};
use wayland_protocols_wlr::{
    foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1 as Handle},
        zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1},
    },
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
        zwlr_layer_surface_v1::{self, Anchor, ZwlrLayerSurfaceV1},
    },
};
use winux_apps::App;
use winux_config::Wallpaper;

use crate::tasks::Window;

/// Delivers all open windows after every change.
pub type WindowUpdates = UnboundedReceiver<Vec<Window>>;

/// Controls windows and starts applications. Can be used from any thread.
#[derive(Clone)]
pub struct Control(Arc<Shared>);

struct Shared {
    connection: Connection,
    qh: QueueHandle<State>,
    seat: WlSeat,
    activation: Option<XdgActivationV1>,
    windows: Mutex<BTreeMap<u64, Handle>>,
    /// The latest key or button press. It proves that the user asked for something.
    serial: Mutex<Option<u32>>,
    /// Sends work to the thread that draws wallpapers.
    painter: mpsc::Sender<Work>,
}

impl Shared {
    fn windows(&self) -> MutexGuard<'_, BTreeMap<u64, Handle>> {
        lock(&self.windows)
    }

    fn serial(&self) -> MutexGuard<'_, Option<u32>> {
        lock(&self.serial)
    }
}

impl Control {
    pub fn activate(&self, window: u64) {
        self.with(window, |handle| handle.activate(&self.0.seat));
    }

    pub fn minimize(&self, window: u64) {
        self.with(window, Handle::set_minimized);
    }

    pub fn close(&self, window: u64) {
        self.with(window, Handle::close);
    }

    pub fn set_wallpaper(&self, wallpaper: Wallpaper) {
        let _ = self.0.painter.send(Work::Change(wallpaper));
    }

    /// Starts an application in front of the current window.
    pub fn launch(&self, app: &App) {
        let app = app.clone();
        self.with_token(move |token| start(&app, token.as_deref()));
    }

    /// Asks for the right to come to the front, for a program that the user has just chosen. `then`
    /// runs on another thread when the answer arrives.
    pub fn with_token(&self, then: impl Fn(Option<String>) + Send + Sync + 'static) {
        let shared = &self.0;
        let serial = *shared.serial();
        let (Some(activation), Some(serial)) = (&shared.activation, serial) else {
            then(None);
            return;
        };
        let token = activation.get_activation_token(&shared.qh, WithToken(Box::new(then)));
        token.set_serial(serial, &shared.seat);
        token.commit();
        self.flush();
    }

    fn with(&self, window: u64, action: impl FnOnce(&Handle)) {
        if let Some(handle) = self.0.windows().get(&window) {
            action(handle);
        }
        self.flush();
    }

    fn flush(&self) {
        if let Err(err) = self.0.connection.flush() {
            tracing::warn!("could not reach the compositor: {err}");
        }
    }
}

/// What to do with a token.
struct WithToken(Box<dyn Fn(Option<String>) + Send + Sync>);

fn start(app: &App, token: Option<&str>) {
    tracing::info!("starting {}", app.id);
    if let Err(err) = winux_apps::launch(app, token) {
        tracing::error!("could not start {}: {err}", app.name);
    }
}

struct State {
    shared: Arc<Shared>,
    /// Receives the list of windows after every change.
    sender: UnboundedSender<Vec<Window>>,
    /// Windows as announced so far, by the same id as in `shared`.
    windows: BTreeMap<u64, Window>,
    next_window: u64,
    compositor: WlCompositor,
    viewporter: WpViewporter,
    layer_shell: ZwlrLayerShellV1,
    /// By registry name.
    screens: HashMap<u32, Screen>,
}

struct Screen {
    output: WlOutput,
    surface: WlSurface,
    layer: ZwlrLayerSurfaceV1,
    viewport: WpViewport,
    /// In pixels.
    mode: (u32, u32),
    rotated: bool,
    /// The size the compositor gave the wallpaper.
    size: Option<(u32, u32)>,
    /// `mode` and `size` of the picture that is shown or being drawn.
    wanted: Wanted,
}

type Wanted = Arc<Mutex<Option<((u32, u32), (u32, u32))>>>;

enum Work {
    /// The size of a screen changed.
    Draw(Picture),
    /// The user chose another wallpaper.
    Change(Wallpaper),
}

/// A wallpaper to draw. Outdated once `wanted` is no longer `(mode, size)`.
struct Picture {
    surface: WlSurface,
    viewport: WpViewport,
    mode: (u32, u32),
    rotated: bool,
    size: (u32, u32),
    wanted: Wanted,
}

/// Shows the wallpaper and reports windows from a thread of its own.
pub fn start_thread(
    connection: Connection,
    wallpaper: Wallpaper,
) -> Result<(Control, WindowUpdates), Box<dyn std::error::Error>> {
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let qh = queue.handle();
    let seat: WlSeat = globals.bind(&qh, 1..=5, ())?;
    seat.get_pointer(&qh, ());
    seat.get_keyboard(&qh, ());
    let (painter, work) = mpsc::channel();
    let shared = Arc::new(Shared {
        connection,
        qh: qh.clone(),
        seat,
        activation: globals.bind(&qh, 1..=1, ()).ok(),
        windows: Mutex::default(),
        serial: Mutex::default(),
        painter,
    });
    if globals.bind::<ZwlrForeignToplevelManagerV1, _, _>(&qh, 1..=3, ()).is_err() {
        tracing::warn!("this compositor does not tell which windows are open");
    }
    let (sender, receiver) = unbounded();
    let shm = globals.bind(&qh, 1..=1, ())?;
    let mut state = State {
        shared: shared.clone(),
        sender,
        windows: BTreeMap::new(),
        next_window: 0,
        compositor: globals.bind(&qh, 4..=6, ())?,
        viewporter: globals.bind(&qh, 1..=1, ())?,
        layer_shell: globals.bind(&qh, 1..=4, ())?,
        screens: HashMap::new(),
    };
    for global in globals.contents().clone_list() {
        if global.interface == WlOutput::interface().name {
            state.add_screen(globals.registry(), global.name, global.version, &qh);
        }
    }
    // Drawing takes long enough to hold up news about windows, so it has its own thread.
    let connection = shared.connection.clone();
    std::thread::Builder::new().name("wallpaper".into()).spawn(move || {
        let mut wallpaper = wallpaper;
        // The latest picture of each screen.
        let mut shown: Vec<Picture> = Vec::new();
        for work in work {
            match work {
                Work::Draw(picture) => {
                    picture.show(&wallpaper, &shm, &qh);
                    shown.retain(|other| other.surface != picture.surface);
                    shown.push(picture);
                }
                Work::Change(new) => {
                    wallpaper = new;
                    shown.retain(Picture::is_wanted);
                    for picture in &shown {
                        picture.show(&wallpaper, &shm, &qh);
                    }
                }
            }
            if let Err(err) = connection.flush() {
                tracing::warn!("could not reach the compositor: {err}");
            }
        }
    })?;
    std::thread::Builder::new().name("wayland".into()).spawn(move || {
        let err = loop {
            if let Err(err) = queue.blocking_dispatch(&mut state) {
                break err;
            }
        };
        // Without a compositor there is nothing left to do.
        tracing::info!("connection to the compositor ended: {err}");
        std::process::exit(1);
    })?;
    Ok((Control(shared), receiver))
}

impl State {
    fn add_screen(
        &mut self,
        registry: &WlRegistry,
        name: u32,
        version: u32,
        qh: &QueueHandle<Self>,
    ) {
        let output: WlOutput = registry.bind(name, version.min(4), qh, name);
        let surface = self.compositor.create_surface(qh, ());
        let namespace = "winux-wallpaper".to_string();
        let layer = self.layer_shell.get_layer_surface(
            &surface,
            Some(&output),
            Layer::Background,
            namespace,
            qh,
            name,
        );
        layer.set_anchor(Anchor::all());
        // Reach under the taskbar.
        layer.set_exclusive_zone(-1);
        let viewport = self.viewporter.get_viewport(&surface, qh, ());
        surface.commit();
        let screen = Screen {
            output,
            surface,
            layer,
            viewport,
            mode: (0, 0),
            rotated: false,
            size: None,
            wanted: Wanted::default(),
        };
        self.screens.insert(name, screen);
    }

    fn remove_screen(&mut self, name: u32) {
        if let Some(screen) = self.screens.remove(&name) {
            // Held until the end, so that no picture is shown on what is destroyed here.
            let mut wanted = lock(&screen.wanted);
            *wanted = None;
            screen.viewport.destroy();
            screen.layer.destroy();
            screen.surface.destroy();
            if screen.output.version() >= 3 {
                screen.output.release();
            }
        }
    }

    /// Has the wallpaper of a screen drawn if its size changed.
    fn refresh_wallpaper(&mut self, name: u32) {
        let Some(screen) = self.screens.get(&name) else { return };
        let (Some(size), mode @ (1.., 1..)) = (screen.size, screen.mode) else { return };
        if lock(&screen.wanted).replace((mode, size)) == Some((mode, size)) {
            return;
        }
        // Fails only while the program ends.
        let _ = self.shared.painter.send(Work::Draw(Picture {
            surface: screen.surface.clone(),
            viewport: screen.viewport.clone(),
            mode,
            rotated: screen.rotated,
            size,
            wanted: screen.wanted.clone(),
        }));
    }
}

impl Picture {
    fn is_wanted(&self) -> bool {
        *lock(&self.wanted) == Some((self.mode, self.size))
    }

    fn show(&self, wallpaper: &Wallpaper, shm: &WlShm, qh: &QueueHandle<State>) {
        let current = Some((self.mode, self.size));
        if *lock(&self.wanted) != current {
            return;
        }
        let (width, height) = if self.rotated { (self.mode.1, self.mode.0) } else { self.mode };
        let pixels = crate::wallpaper::draw(wallpaper, width, height);
        let mut wanted = lock(&self.wanted);
        // The screen may have changed or gone in the meantime.
        if *wanted != current {
            return;
        }
        match create_buffer(shm, &pixels, width, height, qh) {
            Ok(buffer) => {
                self.surface.attach(Some(&buffer), 0, 0);
                self.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
                self.viewport.set_destination(self.size.0 as i32, self.size.1 as i32);
                self.surface.commit();
                tracing::debug!("wallpaper {width}x{height}");
            }
            Err(err) => {
                // Try again at the next change.
                *wanted = None;
                tracing::warn!("could not create the wallpaper: {err}");
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn create_buffer(
    shm: &WlShm,
    pixels: &[u8],
    width: u32,
    height: u32,
    qh: &QueueHandle<State>,
) -> std::io::Result<WlBuffer> {
    let memory = rustix::fs::memfd_create("winux-wallpaper", rustix::fs::MemfdFlags::CLOEXEC)?;
    let mut file = File::from(memory);
    file.write_all(pixels)?;
    let (width, height) = (width as i32, height as i32);
    let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
    let buffer = pool.create_buffer(0, width, height, width * 4, wl_shm::Format::Xrgb8888, qh, ());
    pool.destroy();
    Ok(buffer)
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version }
                if interface == WlOutput::interface().name =>
            {
                state.add_screen(registry, name, version, qh);
            }
            wl_registry::Event::GlobalRemove { name } => state.remove_screen(name),
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &WlOutput,
        event: wl_output::Event,
        &name: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(screen) = state.screens.get_mut(&name) else { return };
        match event {
            wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. }
                if flags.contains(wl_output::Mode::Current) =>
            {
                screen.mode = (width.max(0) as u32, height.max(0) as u32);
            }
            wl_output::Event::Geometry { transform: WEnum::Value(transform), .. } => {
                use wl_output::Transform;
                screen.rotated = matches!(
                    transform,
                    Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
                );
            }
            wl_output::Event::Done => state.refresh_wallpaper(name),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, u32> for State {
    fn event(
        state: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        &name: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                if let Some(screen) = state.screens.get_mut(&name) {
                    screen.size = Some((width, height));
                }
                state.refresh_wallpaper(name);
            }
            zwlr_layer_surface_v1::Event::Closed => state.remove_screen(name),
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(
        _: &mut Self,
        buffer: &WlBuffer,
        event: wl_buffer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // The compositor has its own copy now, so ours need not stay in memory.
        if let wl_buffer::Event::Release = event {
            buffer.destroy();
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: manager::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Toplevel { toplevel } = event {
            state.next_window += 1;
            let id = state.next_window;
            state.windows.insert(id, Window { id, ..Window::default() });
            state.shared.windows().insert(id, toplevel);
        }
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [
        manager::EVT_TOPLEVEL_OPCODE => (Handle, ()),
    ]);
}

impl Dispatch<Handle, ()> for State {
    fn event(
        state: &mut Self,
        toplevel: &Handle,
        event: handle::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id =
            state.shared.windows().iter().find(|(_, other)| *other == toplevel).map(|(&id, _)| id);
        let Some(id) = id else { return };
        let Some(window) = state.windows.get_mut(&id) else { return };
        match event {
            handle::Event::Title { title } => window.title = title,
            handle::Event::AppId { app_id } => window.app_id = app_id,
            handle::Event::State { state } => {
                let has = |wanted: handle::State| {
                    state.chunks_exact(4).any(|value| {
                        u32::from_ne_bytes([value[0], value[1], value[2], value[3]])
                            == wanted as u32
                    })
                };
                window.active = has(handle::State::Activated);
                window.minimized = has(handle::State::Minimized);
            }
            handle::Event::Closed => {
                toplevel.destroy();
                state.windows.remove(&id);
                state.shared.windows().remove(&id);
                state.send_windows();
            }
            handle::Event::Done => state.send_windows(),
            _ => {}
        }
    }
}

impl State {
    fn send_windows(&self) {
        // Fails only while the program ends.
        let _ = self.sender.unbounded_send(self.windows.values().cloned().collect());
    }
}

impl Dispatch<XdgActivationTokenV1, WithToken> for State {
    fn event(
        _: &mut Self,
        request: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        WithToken(then): &WithToken,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            request.destroy();
            then(Some(token));
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button { serial, .. } = event {
            *state.shared.serial() = Some(serial);
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Enter { serial, .. } | wl_keyboard::Event::Key { serial, .. } =
            event
        {
            *state.shared.serial() = Some(serial);
        }
    }
}

delegate_noop!(State: XdgActivationV1);
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: WpViewporter);
delegate_noop!(State: WpViewport);
delegate_noop!(State: ZwlrLayerShellV1);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlSurface);
