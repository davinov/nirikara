//! OpenGL for the shaders (background, sound glow): loading the functions,
//! and building a program that draws one full-screen triangle.

use gtk::prelude::*;
use std::ffi::{CString, c_char, c_void};
use std::sync::OnceLock;

const VERTEX: &str = "void main() {
    // One triangle that covers the whole area.
    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}";

/// The `#version` line for the current context. GTK may pick desktop GL or GLES:
/// on NVIDIA, a GL context fails when GTK draws with GLES. GLES also needs a precision.
fn header() -> &'static str {
    let es = gtk::gdk::GLContext::current().is_some_and(|c| c.api() == gtk::gdk::GLAPI::GLES);
    if es { "#version 300 es\nprecision highp float;\nprecision highp int;\n" } else { "#version 330 core\n" }
}

/// Adds the `#version` line for the current context, if the source has none.
fn versioned(source: &str) -> String {
    if source.trim_start().starts_with("#version") { source.to_string() } else { format!("{}{source}", header()) }
}

/// Checks that a realized context can run the shaders: GL 3.3, or GLES 3.0.
pub fn check_version(context: &gtk::gdk::GLContext) -> Result<(), String> {
    let (es, version) = (context.api() == gtk::gdk::GLAPI::GLES, context.version());
    let (name, needed) = if es { ("GLES", (3, 0)) } else { ("GL", (3, 3)) };
    if version < needed {
        return Err(format!("{name} {}.{} is too old, {}.{} is needed", version.0, version.1, needed.0, needed.1));
    }
    Ok(())
}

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
/// Without a `#version` line, the shader gets the one that fits the context.
/// SAFETY: a GL context is current.
pub unsafe fn program(fragment: &str) -> Result<(u32, u32), String> {
    unsafe {
        let vs = compile(gl::VERTEX_SHADER, &versioned(VERTEX))?;
        let fs = compile(gl::FRAGMENT_SHADER, &versioned(fragment))?;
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
        // The core profile and GLES need a vertex array, even an empty one.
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_version_line_is_kept() {
        assert_eq!(super::versioned("#version 300 es\nvoid main() {}"), "#version 300 es\nvoid main() {}");
        // No context is current in tests: desktop GL.
        assert_eq!(super::versioned("void main() {}"), "#version 330 core\nvoid main() {}");
    }
}
