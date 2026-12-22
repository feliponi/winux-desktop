//! Test client: a 40 px bar at the top of the screen. A left click opens a popup with a grab, which
//! the key `c` closes. Other buttons only give the bar the keyboard.
//! Prints what happens so that automated tests can check it.
//!
//! With the argument `overlay` or `cover` the bar is red on the overlay layer, or blue on the top
//! layer; both ignore space reserved by others, so that they overlap.

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::protocols::xdg::shell::client::xdg_positioner::Gravity,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            XdgPositioner, XdgShell,
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_keyboard::WlKeyboard, wl_output, wl_pointer::WlPointer, wl_seat::WlSeat, wl_shm,
        wl_surface::WlSurface,
    },
};

const HEIGHT: u32 = 40;
const POPUP: (i32, i32) = (120, 90);

struct Bar {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    compositor: CompositorState,
    xdg_shell: XdgShell,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    color: u32,
    popup: Option<Popup>,
    seat: Option<WlSeat>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    closed: bool,
}

fn main() {
    let connection = Connection::connect_to_env().expect("no compositor");
    let (globals, mut queue) = registry_queue_init(&connection).unwrap();
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("no wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("no layer shell");
    let shm = Shm::bind(&globals, &qh).expect("no wl_shm");

    let surface = compositor.create_surface(&qh);
    let mode = std::env::args().nth(1).unwrap_or_default();
    let (level, color, zone) = match mode.as_str() {
        "overlay" => (Layer::Overlay, 0xffff_0000, -1),
        "cover" => (Layer::Top, 0xff00_00ff, -1),
        _ => (Layer::Top, 0xff20_60c0, HEIGHT as i32),
    };
    let layer = layer_shell.create_layer_surface(&qh, surface, level, Some("test-bar"), None);
    layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
    layer.set_size(0, HEIGHT);
    layer.set_exclusive_zone(zone);
    layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
    layer.commit();

    let mut bar = Bar {
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &qh),
        outputs: OutputState::new(&globals, &qh),
        xdg_shell: XdgShell::bind(&globals, &qh).expect("no xdg shell"),
        pool: SlotPool::new(4096, &shm).unwrap(),
        compositor,
        shm,
        layer,
        color,
        popup: None,
        seat: None,
        keyboard: None,
        pointer: None,
        closed: false,
    };
    while !bar.closed && queue.blocking_dispatch(&mut bar).is_ok() {}
}

impl Bar {
    fn fill(&mut self, surface: &WlSurface, (width, height): (i32, i32), color: u32) {
        let format = wl_shm::Format::Argb8888;
        let (buffer, canvas) = self.pool.create_buffer(width, height, width * 4, format).unwrap();
        canvas.chunks_exact_mut(4).for_each(|pixel| pixel.copy_from_slice(&color.to_le_bytes()));
        surface.damage_buffer(0, 0, width, height);
        buffer.attach_to(surface).unwrap();
        surface.commit();
    }

    fn open_popup(&mut self, qh: &QueueHandle<Self>, x: i32, serial: u32) {
        let positioner = XdgPositioner::new(&self.xdg_shell).unwrap();
        positioner.set_size(POPUP.0, POPUP.1);
        positioner.set_anchor_rect(x, HEIGHT as i32, 1, 1);
        positioner.set_gravity(Gravity::BottomRight);
        let surface = self.compositor.create_surface(qh);
        let popup = Popup::from_surface(None, &positioner, qh, surface, &self.xdg_shell).unwrap();
        self.layer.get_popup(popup.xdg_popup());
        if let Some(seat) = &self.seat {
            popup.xdg_popup().grab(seat, serial);
        }
        popup.wl_surface().commit();
        self.popup = Some(popup);
    }
}

impl LayerShellHandler for Bar {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (width, height) = configure.new_size;
        println!("bar: configured {width}x{height}");
        self.fill(layer.wl_surface(), (width as i32, height as i32), self.color);
    }
}

// Required by the toolkit's xdg shell support; this client has no normal windows.
impl WindowHandler for Bar {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {}
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        _: WindowConfigure,
        _: u32,
    ) {
    }
}

impl PopupHandler for Bar {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        configure: PopupConfigure,
    ) {
        println!("bar: popup shown at {},{}", configure.position.0, configure.position.1);
        self.fill(popup.wl_surface(), (configure.width, configure.height), 0xffc0_6020);
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup) {
        println!("bar: popup done");
        self.popup = None;
    }
}

impl PointerHandler for Bar {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if let PointerEventKind::Press { serial, button: BTN_LEFT, .. } = event.kind
                && event.surface == *self.layer.wl_surface()
                && self.popup.is_none()
            {
                self.open_popup(qh, event.position.0 as i32, serial);
            }
        }
    }
}

impl KeyboardHandler for Bar {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        surface: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        let name = if surface == self.layer.wl_surface() { "bar" } else { "popup" };
        println!("bar: keyboard entered {name}");
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
    ) {
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if event.keysym == Keysym::c && self.popup.take().is_some() {
            println!("bar: popup closed by key");
        }
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

impl SeatHandler for Bar {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Keyboard => {
                self.keyboard = self.seats.get_keyboard(qh, &seat, None).ok();
            }
            Capability::Pointer => self.pointer = self.seats.get_pointer(qh, &seat).ok(),
            _ => {}
        }
        self.seat = Some(seat);
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        _: Capability,
    ) {
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl CompositorHandler for Bar {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Bar {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for Bar {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Bar {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(Bar);
smithay_client_toolkit::delegate_dispatch2!(Bar);
