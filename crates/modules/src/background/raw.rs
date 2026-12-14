//! Experiment: the generative background on its own layer surface, drawn with
//! EGL in its own thread, on its own Wayland connection. GTK does no work per
//! frame, and niri gets the buffer as is. Ideas from shaderbg, neowall and mpvpaper:
//! draw only after niri's frame callback, never block on swap, skip late frames.

use super::generative::Params;
use super::shader::Program;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, delegate_noop};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1,
};

/// The motion is slow: 15 frames a second look smooth and save power.
const FRAME: Duration = Duration::from_millis(66);
/// While still, the thread wakes this often to see new params or the stop flag.
const IDLE: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Wanted {
    params: Option<Params>,
    generation: u64,
}

/// The running surface. Dropping it removes the surface (within `IDLE`).
pub struct Handle {
    wanted: Arc<Mutex<Wanted>>,
    moving: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Handle {
    /// A background surface on the screen named `connector`.
    pub fn start(connector: String, namespace: &'static str) -> Self {
        let this = Self { wanted: Arc::default(), moving: Arc::new(AtomicBool::new(true)), stop: Arc::default() };
        let (wanted, moving, stop) = (this.wanted.clone(), this.moving.clone(), this.stop.clone());
        std::thread::spawn(move || {
            if let Err(e) = run(&connector, namespace, &wanted, &moving, &stop) {
                eprintln!("background: raw surface on {connector}: {e}");
            }
        });
        this
    }

    pub fn set(&self, params: Option<Params>) {
        let mut w = self.wanted.lock().expect("not poisoned");
        w.params = params;
        w.generation += 1;
    }

    pub fn set_moving(&self, moving: bool) {
        self.moving.store(moving, Ordering::Relaxed);
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct State {
    outputs: Vec<(WlOutput, Option<String>)>,
    layer: Option<ZwlrLayerSurfaceV1>,
    /// Logical size, from the last configure.
    size: Option<(i32, i32)>,
    resized: bool,
    /// A frame callback is pending: niri has not shown the last frame yet.
    waiting: bool,
    closed: bool,
}

fn run(
    connector: &str,
    namespace: &str,
    wanted: &Mutex<Wanted>,
    moving: &AtomicBool,
    stop: &AtomicBool,
) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let conn = Connection::connect_to_env().map_err(|e| err(&e))?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| err(&e))?;
    let qh = queue.handle();
    let compositor: WlCompositor = globals.bind(&qh, 4..=6, ()).map_err(|e| err(&e))?;
    let shell: ZwlrLayerShellV1 = globals.bind(&qh, 1..=4, ()).map_err(|e| err(&e))?;
    let mut state = State::default();
    for g in globals.contents().clone_list().into_iter().filter(|g| g.interface == "wl_output" && g.version >= 4) {
        let output = globals.registry().bind::<WlOutput, _, _>(g.name, 4, &qh, ());
        state.outputs.push((output, None));
    }
    queue.roundtrip(&mut state).map_err(|e| err(&e))?;
    let output = state
        .outputs
        .iter()
        .find(|(_, name)| name.as_deref() == Some(connector))
        .map(|(o, _)| o.clone())
        .ok_or("no such screen")?;

    let surface = compositor.create_surface(&qh, ());
    let layer = shell.get_layer_surface(&surface, Some(&output), Layer::Background, namespace.into(), &qh, ());
    layer.set_anchor(Anchor::all());
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    // Clicks go through; the whole surface is opaque.
    let region = compositor.create_region(&qh, ());
    surface.set_input_region(Some(&region));
    region.add(0, 0, i32::MAX, i32::MAX);
    surface.set_opaque_region(Some(&region));
    region.destroy();
    surface.commit();
    state.layer = Some(layer.clone());
    while state.size.is_none() && !state.closed {
        queue.blocking_dispatch(&mut state).map_err(|e| err(&e))?;
    }
    let (mut w, mut h) = state.size.unwrap_or((1, 1));
    state.resized = false;

    // shortcut: draws at the logical size, and niri scales it up. Fine for soft gradients;
    // for sharp edges, use the preferred buffer scale (or wp_viewporter for a fraction).
    let egl = Egl::load()?;
    // SAFETY: the display and surface pointers stay valid while `conn` and `surface` live,
    // which is longer than the EGL objects made from them.
    let gpu = unsafe { Gpu::new(&egl, conn.backend().display_ptr().cast(), surface.id().as_ptr().cast(), w, h)? };
    if !crate::gl::load() {
        return Err("cannot load the GL functions".into());
    }

    let (mut generation, mut params, mut program) = (u64::MAX, None::<Params>, None::<Program>);
    let (mut next, mut dirty) = (Instant::now(), true);
    while !stop.load(Ordering::Relaxed) && !state.closed {
        {
            let wanted = wanted.lock().expect("not poisoned");
            if wanted.generation != generation {
                (generation, params, dirty) = (wanted.generation, wanted.params.clone(), true);
            }
        }
        if state.resized {
            state.resized = false;
            (w, h) = state.size.unwrap_or((w, h));
            // SAFETY: the window is alive.
            unsafe { (egl.wl_egl_window_resize)(gpu.window, w, h, 0, 0) };
            dirty = true;
        }
        let now = Instant::now();
        let animate = moving.load(Ordering::Relaxed) && params.as_ref().is_some_and(|p| p.speed > 0.0);
        if (dirty || (animate && now >= next)) && !state.waiting
            && let Some(p) = &params
        {
            // SAFETY: the context is current on this thread, made by `Gpu::new`.
            unsafe {
                if program.as_ref().is_none_or(|prog| prog.custom != p.shader) {
                    program.take().inspect(|prog| prog.delete());
                    program = Program::new(p.shader.as_deref()).inspect_err(|e| eprintln!("background: {e}")).ok();
                }
                if let Some(prog) = &program {
                    surface.frame(&qh, ());
                    state.waiting = true;
                    prog.draw(p, w, h);
                    // Commits the surface, with the frame request.
                    (egl.swap_buffers)(gpu.display, gpu.surface);
                }
            }
            dirty = false;
            // A late frame is skipped, not caught up.
            next = (next + FRAME).max(now + FRAME / 2);
        }

        conn.flush().map_err(|e| err(&e))?;
        let timeout = if animate && !state.waiting { next.saturating_duration_since(Instant::now()) } else { IDLE };
        if let Some(guard) = queue.prepare_read() {
            let mut fd = libc::pollfd { fd: std::os::fd::AsRawFd::as_raw_fd(&guard.connection_fd()), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            let ready = unsafe { libc::poll(&mut fd, 1, timeout.as_millis() as i32) };
            if ready > 0 {
                guard.read().map_err(|e| err(&e))?;
            }
        }
        queue.dispatch_pending(&mut state).map_err(|e| err(&e))?;
    }

    // SAFETY: the context is current; nothing draws after this.
    unsafe {
        program.inspect(|p| p.delete());
        gpu.destroy(&egl);
    }
    layer.destroy();
    surface.destroy();
    let _ = conn.flush();
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlOutput, ()> for State {
    fn event(state: &mut Self, output: &WlOutput, event: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Name { name } = event
            && let Some(o) = state.outputs.iter_mut().find(|(o, _)| o == output)
        {
            o.1 = Some(name);
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(state: &mut Self, layer: &ZwlrLayerSurfaceV1, event: zwlr_layer_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                let size = (width.max(1) as i32, height.max(1) as i32);
                state.resized = state.size != Some(size);
                state.size = Some(size);
            }
            zwlr_layer_surface_v1::Event::Closed => state.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(state: &mut Self, _: &WlCallback, event: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_callback::Event::Done { .. } = event {
            state.waiting = false;
        }
    }
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: WlRegion);
delegate_noop!(State: ZwlrLayerShellV1);

type Ptr = *mut c_void;

/// The EGL and wayland-egl functions this needs, loaded at run time like `crate::gl`.
struct Egl {
    get_platform_display: unsafe extern "C" fn(u32, Ptr, *const isize) -> Ptr,
    initialize: unsafe extern "C" fn(Ptr, *mut i32, *mut i32) -> u32,
    bind_api: unsafe extern "C" fn(u32) -> u32,
    choose_config: unsafe extern "C" fn(Ptr, *const i32, *mut Ptr, i32, *mut i32) -> u32,
    create_context: unsafe extern "C" fn(Ptr, Ptr, Ptr, *const i32) -> Ptr,
    create_window_surface: unsafe extern "C" fn(Ptr, Ptr, Ptr, *const i32) -> Ptr,
    make_current: unsafe extern "C" fn(Ptr, Ptr, Ptr, Ptr) -> u32,
    swap_interval: unsafe extern "C" fn(Ptr, i32) -> u32,
    swap_buffers: unsafe extern "C" fn(Ptr, Ptr) -> u32,
    destroy_surface: unsafe extern "C" fn(Ptr, Ptr) -> u32,
    destroy_context: unsafe extern "C" fn(Ptr, Ptr) -> u32,
    wl_egl_window_create: unsafe extern "C" fn(Ptr, i32, i32) -> Ptr,
    wl_egl_window_resize: unsafe extern "C" fn(Ptr, i32, i32, i32, i32),
    wl_egl_window_destroy: unsafe extern "C" fn(Ptr),
}

impl Egl {
    fn load() -> Result<Self, String> {
        // SAFETY: plain C libraries; leaked, so they stay loaded for the whole process.
        let open = |name: &str| unsafe { libloading::Library::new(name) }.map(|l| &*Box::leak(Box::new(l))).map_err(|e| e.to_string());
        let (egl, wl) = (open("libEGL.so.1")?, open("libwayland-egl.so.1")?);
        macro_rules! sym {
            ($lib:expr, $name:literal) => {
                // SAFETY: the field types match the C prototypes.
                *unsafe { $lib.get(concat!($name, "\0").as_bytes()) }.map_err(|e: libloading::Error| e.to_string())?
            };
        }
        Ok(Self {
            get_platform_display: sym!(egl, "eglGetPlatformDisplay"),
            initialize: sym!(egl, "eglInitialize"),
            bind_api: sym!(egl, "eglBindAPI"),
            choose_config: sym!(egl, "eglChooseConfig"),
            create_context: sym!(egl, "eglCreateContext"),
            create_window_surface: sym!(egl, "eglCreateWindowSurface"),
            make_current: sym!(egl, "eglMakeCurrent"),
            swap_interval: sym!(egl, "eglSwapInterval"),
            swap_buffers: sym!(egl, "eglSwapBuffers"),
            destroy_surface: sym!(egl, "eglDestroySurface"),
            destroy_context: sym!(egl, "eglDestroyContext"),
            wl_egl_window_create: sym!(wl, "wl_egl_window_create"),
            wl_egl_window_resize: sym!(wl, "wl_egl_window_resize"),
            wl_egl_window_destroy: sym!(wl, "wl_egl_window_destroy"),
        })
    }
}

/// An OpenGL 3.3 core context drawing into the surface. It stays current on this thread.
struct Gpu {
    display: Ptr,
    context: Ptr,
    surface: Ptr,
    window: Ptr,
}

impl Gpu {
    /// SAFETY: `wl_display` and `wl_surface` are live Wayland objects.
    unsafe fn new(egl: &Egl, wl_display: Ptr, wl_surface: Ptr, w: i32, h: i32) -> Result<Self, String> {
        const PLATFORM_WAYLAND: u32 = 0x31D8;
        const OPENGL_API: u32 = 0x30A2;
        const NONE: i32 = 0x3038;
        let config_attrs = [
            0x3033, 0x0004, // SURFACE_TYPE: WINDOW_BIT
            0x3040, 0x0008, // RENDERABLE_TYPE: OPENGL_BIT
            0x3024, 8, 0x3023, 8, 0x3022, 8, // RED, GREEN, BLUE
            0x3021, 0, // ALPHA: none, the background is opaque
            NONE,
        ];
        let context_attrs = [
            0x3098, 3, 0x30FB, 3, // version 3.3
            0x30FD, 0x1, // core profile
            NONE,
        ];
        unsafe {
            let display = (egl.get_platform_display)(PLATFORM_WAYLAND, wl_display, std::ptr::null());
            if display.is_null() || (egl.initialize)(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return Err("no EGL display".into());
            }
            let (mut config, mut n) = (std::ptr::null_mut(), 0);
            if (egl.bind_api)(OPENGL_API) == 0
                || (egl.choose_config)(display, config_attrs.as_ptr(), &mut config, 1, &mut n) == 0
                || n < 1
            {
                return Err("no EGL config".into());
            }
            let context = (egl.create_context)(display, config, std::ptr::null_mut(), context_attrs.as_ptr());
            if context.is_null() {
                return Err("no OpenGL 3.3 context".into());
            }
            let window = (egl.wl_egl_window_create)(wl_surface, w, h);
            let surface = (egl.create_window_surface)(display, config, window, std::ptr::null());
            if window.is_null() || surface.is_null() || (egl.make_current)(display, surface, surface, context) == 0 {
                return Err("no EGL surface".into());
            }
            // Never block in swap: the frame callback paces the drawing.
            (egl.swap_interval)(display, 0);
            Ok(Self { display, context, surface, window })
        }
    }

    unsafe fn destroy(&self, egl: &Egl) {
        let none = std::ptr::null_mut();
        unsafe {
            (egl.make_current)(self.display, none, none, none);
            (egl.destroy_surface)(self.display, self.surface);
            (egl.destroy_context)(self.display, self.context);
            (egl.wl_egl_window_destroy)(self.window);
        }
    }
}
