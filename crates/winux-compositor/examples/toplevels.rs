//! Test client for the taskbar protocol. `toplevels watch` prints every change of every window;
//! `toplevels <action> <app_id>` acts on a window and exits.

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as handle, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self as manager, ZwlrForeignToplevelManagerV1},
};

struct Toplevel {
    handle: ZwlrForeignToplevelHandleV1,
    title: String,
    app_id: String,
    states: String,
}

#[derive(Default)]
struct App {
    toplevels: Vec<Toplevel>,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let action = args.next().unwrap_or_else(|| "watch".into());
    let app_id = args.next().unwrap_or_default();

    let connection = Connection::connect_to_env().expect("no compositor");
    let (globals, mut queue) = registry_queue_init::<App>(&connection).unwrap();
    let qh = queue.handle();
    let _manager: ZwlrForeignToplevelManagerV1 =
        globals.bind(&qh, 1..=3, ()).expect("no taskbar protocol");
    let seat: WlSeat = globals.bind(&qh, 1..=7, ()).unwrap();
    let mut app = App::default();
    queue.roundtrip(&mut app).unwrap();

    if action == "watch" {
        while queue.blocking_dispatch(&mut app).is_ok() {}
        return;
    }
    let toplevel = app.toplevels.iter().find(|toplevel| toplevel.app_id == app_id);
    let handle = &toplevel.expect("no such window").handle;
    match action.as_str() {
        "activate" => handle.activate(&seat),
        "close" => handle.close(),
        "maximize" => handle.set_maximized(),
        "unmaximize" => handle.unset_maximized(),
        "minimize" => handle.set_minimized(),
        "unminimize" => handle.unset_minimized(),
        _ => panic!("unknown action {action}"),
    }
    queue.roundtrip(&mut app).unwrap();
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::Toplevel { toplevel: handle } = event {
            let (title, app_id, states) = Default::default();
            app.toplevels.push(Toplevel { handle, title, app_id, states });
        }
    }

    event_created_child!(App, ZwlrForeignToplevelManagerV1, [
        manager::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for App {
    fn event(
        app: &mut Self,
        proxy: &ZwlrForeignToplevelHandleV1,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(index) = app.toplevels.iter().position(|toplevel| toplevel.handle == *proxy)
        else {
            return;
        };
        let toplevel = &mut app.toplevels[index];
        match event {
            handle::Event::Title { title } => toplevel.title = title,
            handle::Event::AppId { app_id } => toplevel.app_id = app_id,
            handle::Event::State { state } => {
                let names = ["maximized", "minimized", "activated", "fullscreen"];
                let states: Vec<&str> = state
                    .chunks_exact(4)
                    .map(|bytes| names[u32::from_ne_bytes(bytes.try_into().unwrap()) as usize])
                    .collect();
                toplevel.states = states.join("+");
            }
            handle::Event::Done => println!(
                "toplevel {} title=[{}] states=[{}]",
                toplevel.app_id, toplevel.title, toplevel.states
            ),
            handle::Event::Closed => {
                println!("toplevel {} closed", toplevel.app_id);
                proxy.destroy();
                app.toplevels.remove(index);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for App {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(App: ignore WlSeat);
