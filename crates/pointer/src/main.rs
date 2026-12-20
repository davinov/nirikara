//! Moves and clicks the pointer in a nested niri session, for scripts/headless.sh.
//! It talks the virtual pointer protocol, as wtype does for keys.
//! Usage: nirikara-pointer move X Y | click [left|right|middle] | scroll STEPS
use std::{thread::sleep, time::Duration};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_output,
        wl_pointer::{Axis, AxisSource, ButtonState},
        wl_registry, wl_seat,
    },
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1 as OutputManager,
    zxdg_output_v1::{self, ZxdgOutputV1 as XdgOutput},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Manager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};

/// Each output's place in the layout, in logical pixels: x, y, width, height.
struct State(Vec<[i32; 4]>);

impl Dispatch<XdgOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &XdgOutput,
        event: zxdg_output_v1::Event,
        &i: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => state.0[i][..2].copy_from_slice(&[x, y]),
            zxdg_output_v1::Event::LogicalSize { width, height } => state.0[i][2..].copy_from_slice(&[width, height]),
            _ => {}
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
wayland_client::delegate_noop!(State: ignore wl_seat::WlSeat);
wayland_client::delegate_noop!(State: ignore wl_output::WlOutput);
wayland_client::delegate_noop!(State: OutputManager);
wayland_client::delegate_noop!(State: ignore Manager);
wayland_client::delegate_noop!(State: ignore Pointer);

fn usage() -> ! {
    eprintln!("usage: nirikara-pointer move X Y | click [left|right|middle] | scroll STEPS");
    std::process::exit(2);
}

/// The size of the whole layout, all outputs together, in logical pixels.
/// Absolute motion spans it when the pointer is bound to no output.
fn screen(globals: &wayland_client::globals::GlobalList, queue: &mut wayland_client::EventQueue<State>) -> (i32, i32) {
    let qh = queue.handle();
    let manager: OutputManager = globals.bind(&qh, 1..=3, ()).expect("the compositor has no xdg-output");
    let outputs: Vec<wl_output::WlOutput> = globals
        .contents()
        .clone_list()
        .iter()
        .filter(|g| g.interface == wl_output::WlOutput::interface().name)
        .map(|g| globals.registry().bind(g.name, 1, &qh, ()))
        .collect();
    for (i, output) in outputs.iter().enumerate() {
        manager.get_xdg_output(output, &qh, i);
    }
    let mut state = State(vec![[0; 4]; outputs.len()]);
    queue.roundtrip(&mut state).expect("the compositor went away");
    let right = state.0.iter().map(|o| o[0] + o[2]).max().expect("no output");
    let bottom = state.0.iter().map(|o| o[1] + o[3]).max().expect("no output");
    (right, bottom)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let num = |s: &str| s.parse::<i32>().unwrap_or_else(|_| usage());

    let conn = Connection::connect_to_env().expect("no Wayland display");
    let (globals, mut queue) = registry_queue_init::<State>(&conn).expect("no registry");
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).expect("no seat");
    let manager: Manager = globals.bind(&qh, 1..=2, ()).expect("the compositor has no virtual pointer");
    let pointer = manager.create_virtual_pointer(Some(&seat), &qh, ());
    let (w, h) = screen(&globals, &mut queue);
    let mut state = State(Vec::new());
    let mut send = || {
        pointer.frame();
        queue.roundtrip(&mut state).expect("the compositor went away");
        sleep(Duration::from_millis(50));
    };

    match args.as_slice() {
        ["move", x, y] => {
            let (x, y) = (num(x).clamp(0, w - 1) as u32, num(y).clamp(0, h - 1) as u32);
            // Two motions: the first one only makes the surface under the pointer see it enter.
            for (x, y) in [(x + 1, y + 1), (x, y)] {
                pointer.motion_absolute(0, x, y, w as u32, h as u32);
                send();
            }
        }
        ["click", rest @ ..] => {
            // Linux input codes: BTN_LEFT, BTN_RIGHT, BTN_MIDDLE.
            let button = match rest {
                [] | ["left"] => 0x110,
                ["right"] => 0x111,
                ["middle"] => 0x112,
                _ => usage(),
            };
            for state in [ButtonState::Pressed, ButtonState::Released] {
                pointer.button(0, button, state);
                send();
            }
        }
        ["scroll", steps] => {
            let steps = num(steps);
            pointer.axis_source(AxisSource::Wheel);
            if manager.version() >= 2 {
                pointer.axis_discrete(0, Axis::VerticalScroll, 15.0 * steps as f64, steps);
            } else {
                pointer.axis(0, Axis::VerticalScroll, 15.0 * steps as f64);
            }
            send();
        }
        _ => usage(),
    }
    pointer.destroy();
    conn.flush().ok();
}
