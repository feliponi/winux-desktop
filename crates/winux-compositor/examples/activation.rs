//! Test client for focus requests. Opens the windows `first` and then `second`. The key `c` asks to
//! activate `first` because of that key press; `v` asks without naming any user input. With the
//! argument `dialog`, `second` is a dialog of `first`.

use std::os::fd::AsFd;

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_keyboard::{self, WlKeyboard},
        wl_registry::WlRegistry,
        wl_seat::WlSeat,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::{
    activation::v1::client::{
        xdg_activation_token_v1::{self, XdgActivationTokenV1},
        xdg_activation_v1::XdgActivationV1,
    },
    shell::client::{
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
        xdg_wm_base::{self, XdgWmBase},
    },
};

const FIRST_SIZE: i32 = 400;
const SECOND_SIZE: i32 = 200;
const KEY_C: u32 = 46;
const KEY_V: u32 = 47;

struct App {
    activation: XdgActivationV1,
    seat: WlSeat,
    buffers: Vec<WlBuffer>,
    surfaces: Vec<WlSurface>,
    toplevels: Vec<XdgToplevel>,
    closed: bool,
}

fn main() {
    let connection = Connection::connect_to_env().expect("no compositor");
    let (globals, mut queue) = registry_queue_init::<App>(&connection).unwrap();
    let qh = queue.handle();
    let shm: WlShm = globals.bind(&qh, 1..=1, ()).unwrap();
    let file = tempfile(FIRST_SIZE as u64 * FIRST_SIZE as u64 * 4);
    let pool = shm.create_pool(file.as_fd(), FIRST_SIZE * FIRST_SIZE * 4, &qh, ());
    let seat: WlSeat = globals.bind(&qh, 1..=7, ()).unwrap();
    seat.get_keyboard(&qh, ());
    let mut app = App {
        activation: globals.bind(&qh, 1..=1, ()).expect("no activation protocol"),
        seat,
        buffers: [FIRST_SIZE, SECOND_SIZE]
            .map(|size| pool.create_buffer(0, size, size, size * 4, Format::Xrgb8888, &qh, ()))
            .into(),
        surfaces: Vec::new(),
        toplevels: Vec::new(),
        closed: false,
    };
    for name in ["first", "second"] {
        open(&mut app, &globals, &qh, name);
        queue.roundtrip(&mut app).unwrap();
        queue.roundtrip(&mut app).unwrap();
    }
    while !app.closed && queue.blocking_dispatch(&mut app).is_ok() {}
}

fn tempfile(size: u64) -> std::fs::File {
    let path = std::env::temp_dir().join(format!("winux-test-{}", std::process::id()));
    let file =
        std::fs::File::options().read(true).write(true).create_new(true).open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    file.set_len(size).unwrap();
    file
}

fn open(app: &mut App, globals: &GlobalList, qh: &QueueHandle<App>, name: &str) {
    let compositor: WlCompositor = globals.bind(qh, 1..=5, ()).unwrap();
    let shell: XdgWmBase = globals.bind(qh, 1..=2, ()).unwrap();
    let surface = compositor.create_surface(qh, ());
    let toplevel = shell.get_xdg_surface(&surface, qh, surface.clone()).get_toplevel(qh, ());
    toplevel.set_app_id(name.into());
    toplevel.set_title(name.into());
    if let Some(first) = app.toplevels.first()
        && std::env::args().nth(1).as_deref() == Some("dialog")
    {
        toplevel.set_parent(Some(first));
    }
    surface.commit();
    app.surfaces.push(surface);
    app.toplevels.push(toplevel);
}

impl Dispatch<XdgSurface, WlSurface> for App {
    fn event(
        app: &mut Self,
        xdg_surface: &XdgSurface,
        event: xdg_surface::Event,
        surface: &WlSurface,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surface.ack_configure(serial);
            let index = app.surfaces.iter().position(|other| other == surface).unwrap();
            surface.attach(Some(&app.buffers[index]), 0, 0);
            surface.commit();
        }
    }
}

impl Dispatch<WlKeyboard, ()> for App {
    fn event(
        app: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            serial,
            key: key @ (KEY_C | KEY_V),
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
        {
            let token = app.activation.get_activation_token(qh, ());
            if key == KEY_C {
                token.set_serial(serial, &app.seat);
            }
            token.commit();
        }
    }
}

impl Dispatch<XdgActivationTokenV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token } = event {
            app.activation.activate(token, &app.surfaces[0]);
        }
    }
}

impl Dispatch<XdgWmBase, ()> for App {
    fn event(
        _: &mut Self,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<XdgToplevel, ()> for App {
    fn event(
        app: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        app.closed |= matches!(event, xdg_toplevel::Event::Close);
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for App {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(App: WlCompositor);
delegate_noop!(App: WlShmPool);
delegate_noop!(App: XdgActivationV1);
delegate_noop!(App: ignore WlShm);
delegate_noop!(App: ignore WlSeat);
delegate_noop!(App: ignore WlBuffer);
delegate_noop!(App: ignore WlSurface);
