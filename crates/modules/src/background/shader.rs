//! Draws the generative background on the GPU, in a `GLArea`.

use super::generative::{self, Params};
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::ffi::{CString, c_char, c_void};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

/// The motion is slow: 30 frames a second look smooth and save power.
const FRAME: Duration = Duration::from_millis(33);

const VERTEX: &str = "#version 330 core
void main() {
    // One triangle that covers the whole area.
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";
const FRAGMENT: &str = concat!("#version 330 core\n", include_str!("generative.frag"));

/// GTK draws with EGL on Wayland, so EGL gives the GL functions. Loaded once.
fn load_gl() -> bool {
    static LOADED: OnceLock<bool> = OnceLock::new();
    *LOADED.get_or_init(|| {
        type GetProc = unsafe extern "C" fn(*const c_char) -> *const c_void;
        // SAFETY: libEGL is a plain C library; it stays loaded for the whole process.
        let Some(get) = (unsafe { libloading::Library::new("libEGL.so.1") })
            .ok()
            .map(|lib| &*Box::leak(Box::new(lib)))
            .and_then(|lib| unsafe { lib.get::<GetProc>(b"eglGetProcAddress\0") }.ok().map(|f| *f))
        else {
            return false;
        };
        gl::load_with(|name| {
            let name = CString::new(name).expect("GL names have no NUL");
            // SAFETY: eglGetProcAddress takes any name and returns null when unknown.
            unsafe { get(name.as_ptr()) }
        });
        true
    })
}

struct Program {
    id: u32,
    vao: u32,
    uniforms: [i32; 8],
}

const UNIFORMS: [&str; 8] = ["u_size", "u_count", "u_colors", "u_top", "u_bottom", "u_swirl", "u_phase", "u_wave"];

impl Program {
    /// SAFETY (all methods): the area's GL context is current.
    unsafe fn new() -> Result<Self, String> {
        unsafe {
            let vs = compile(gl::VERTEX_SHADER, VERTEX)?;
            let fs = compile(gl::FRAGMENT_SHADER, FRAGMENT)?;
            let id = gl::CreateProgram();
            gl::AttachShader(id, vs);
            gl::AttachShader(id, fs);
            gl::LinkProgram(id);
            gl::DeleteShader(vs);
            gl::DeleteShader(fs);
            let mut ok = 0;
            gl::GetProgramiv(id, gl::LINK_STATUS, &mut ok);
            if ok == 0 {
                gl::DeleteProgram(id);
                return Err("cannot link the shader".into());
            }
            let uniforms = UNIFORMS.map(|n| {
                let n = CString::new(n).expect("no NUL");
                gl::GetUniformLocation(id, n.as_ptr())
            });
            // The core profile needs a vertex array, even an empty one.
            let mut vao = 0;
            gl::GenVertexArrays(1, &mut vao);
            Ok(Self { id, vao, uniforms })
        }
    }

    unsafe fn draw(&self, p: &Params, width: i32, height: i32) {
        let f = generative::now(p);
        let n = p.colors.len() as i32;
        let [size, count, colors, top, bottom, swirl, phase, wave] = self.uniforms;
        unsafe {
            gl::Viewport(0, 0, width, height);
            gl::UseProgram(self.id);
            gl::BindVertexArray(self.vao);
            gl::Uniform2f(size, width as f32, height as f32);
            gl::Uniform1i(count, n);
            gl::Uniform3fv(colors, n, p.colors.as_ptr().cast());
            gl::Uniform2fv(top, n, f.top.as_ptr().cast());
            gl::Uniform2fv(bottom, n, f.bottom.as_ptr().cast());
            gl::Uniform1f(swirl, p.swirl);
            gl::Uniform4f(phase, f.phase[0], f.phase[1], f.phase[2], f.phase[3]);
            gl::Uniform1f(wave, f.wave);
            gl::DrawArrays(gl::TRIANGLES, 0, 3);
        }
    }

    unsafe fn delete(&self) {
        unsafe {
            gl::DeleteVertexArrays(1, &self.vao);
            gl::DeleteProgram(self.id);
        }
    }
}

unsafe fn compile(kind: u32, source: &str) -> Result<u32, String> {
    unsafe {
        let s = gl::CreateShader(kind);
        let src = CString::new(source).expect("no NUL");
        gl::ShaderSource(s, 1, &src.as_ptr(), std::ptr::null());
        gl::CompileShader(s);
        let mut ok = 0;
        gl::GetShaderiv(s, gl::COMPILE_STATUS, &mut ok);
        if ok != 0 {
            return Ok(s);
        }
        let (mut log, mut len) = (vec![0u8; 4096], 0);
        gl::GetShaderInfoLog(s, log.len() as i32, &mut len, log.as_mut_ptr().cast());
        gl::DeleteShader(s);
        Err(String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned())
    }
}

/// The area draws `params` while it holds some, and moves while their speed is above 0.
/// Without GL it hides itself, and the background color shows.
pub fn area(params: Rc<RefCell<Option<Params>>>) -> gtk::GLArea {
    let area = gtk::GLArea::builder().hexpand(true).vexpand(true).can_target(false).build();
    area.set_allowed_apis(gdk::GLAPI::GL);
    let program: Rc<RefCell<Option<Program>>> = Rc::default();

    let prog = program.clone();
    area.connect_realize(move |a| {
        a.make_current();
        let result = match a.error() {
            Some(e) => Err(e.to_string()),
            None if !load_gl() => Err("cannot load libEGL".into()),
            // SAFETY: the context was just made current.
            None => unsafe { Program::new() },
        };
        match result {
            Ok(p) => drop(prog.replace(Some(p))),
            Err(e) => {
                eprintln!("background: no GPU drawing: {e}");
                let a = a.downgrade();
                glib::idle_add_local_once(move || a.upgrade().into_iter().for_each(|a| a.set_visible(false)));
            }
        }
    });
    let prog = program.clone();
    area.connect_unrealize(move |a| {
        a.make_current();
        if let Some(p) = prog.take() {
            // SAFETY: the context was just made current.
            unsafe { p.delete() };
        }
    });
    let p = params.clone();
    area.connect_render(move |a, _| {
        if let (Some(prog), Some(params)) = (&*program.borrow(), &*p.borrow()) {
            let scale = a.scale_factor();
            // SAFETY: GTK makes the context current before `render`.
            unsafe { prog.draw(params, a.width() * scale, a.height() * scale) };
        }
        glib::Propagation::Stop
    });

    let weak = area.downgrade();
    glib::timeout_add_local(FRAME, move || {
        let Some(a) = weak.upgrade() else { return glib::ControlFlow::Break };
        if a.is_mapped() && params.borrow().as_ref().is_some_and(|p| p.speed > 0.0) {
            a.queue_render();
        }
        glib::ControlFlow::Continue
    });
    area
}
