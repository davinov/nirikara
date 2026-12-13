//! OpenGL for the shaders (background, sound glow): loading the functions,
//! and building a program that draws one full-screen triangle.

use std::ffi::{CString, c_char, c_void};
use std::sync::OnceLock;

const VERTEX: &str = "#version 330 core
void main() {
    // One triangle that covers the whole area.
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";

/// GTK draws with EGL on Wayland, so EGL gives the GL functions. Loaded once.
pub fn load() -> bool {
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

/// The GPU's name, as GL reports it, from a context made on `surface`.
pub fn gpu_name(surface: &gtk::gdk::Surface) -> Option<String> {
    if !load() {
        return None;
    }
    use gtk::prelude::*;
    let context = surface.create_gl_context().ok()?;
    context.realize().ok()?;
    context.make_current();
    // SAFETY: the context is current; GL returns a static string, or null on error.
    let name = unsafe {
        let s = gl::GetString(gl::RENDERER);
        (!s.is_null()).then(|| std::ffi::CStr::from_ptr(s.cast()).to_string_lossy().into_owned())
    };
    gtk::gdk::GLContext::clear_current();
    name
}

/// Builds a program from a fragment shader: (program, vertex array).
/// SAFETY: a GL context is current.
pub unsafe fn program(fragment: &str) -> Result<(u32, u32), String> {
    unsafe {
        let vs = compile(gl::VERTEX_SHADER, VERTEX)?;
        let fs = compile(gl::FRAGMENT_SHADER, fragment)?;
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
        // The core profile needs a vertex array, even an empty one.
        let mut vao = 0;
        gl::GenVertexArrays(1, &mut vao);
        Ok((id, vao))
    }
}

/// SAFETY: a GL context is current.
pub unsafe fn uniforms<const N: usize>(program: u32, names: [&str; N]) -> [i32; N] {
    names.map(|n| {
        let n = CString::new(n).expect("no NUL");
        unsafe { gl::GetUniformLocation(program, n.as_ptr()) }
    })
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
