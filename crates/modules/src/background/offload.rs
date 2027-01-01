//! The generative background of a screen: drawn with GL into our own dmabufs, and
//! shown through `GtkGraphicsOffload`. GTK then gives each buffer to niri on a
//! subsurface, instead of drawing it again into the window like a `GLArea`.
//! If GTK cannot offload a frame, it draws it itself: slower, still right.

use super::generative::Params;
use super::shader::Program;
use gtk::prelude::*;
use gtk::{gdk, glib};
use std::cell::RefCell;
use std::ffi::c_void;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const FRAME: Duration = Duration::from_millis(66);
/// Buffers in flight: one shown by niri, one on its way, one being drawn.
const BUFFERS: usize = 3;

/// Same contract as `shader::area`: draws `params`, and moves while `moving()` says so.
/// Without dmabuf export, it falls back to a `shader::area`.
pub fn widget(params: Rc<RefCell<Option<Params>>>, moving: impl Fn() -> bool + 'static) -> gtk::Widget {
    let moving: Rc<dyn Fn() -> bool> = Rc::new(moving);
    let picture = gtk::Picture::builder()
        .hexpand(true)
        .vexpand(true)
        .can_target(false)
        .content_fit(gtk::ContentFit::Fill)
        .build();
    // No black background: it needs single-pixel-buffer, which niri lacks.
    let offload = gtk::GraphicsOffload::builder().child(&picture).build();
    let renderer: Rc<RefCell<Option<Renderer>>> = Rc::default();
    picture.connect_map(|_| eprintln!("background: shown"));
    picture.connect_unmap(|_| eprintln!("background: hidden"));

    let (weak, holder) = (picture.downgrade(), offload.downgrade());
    let params_rc = params.clone();
    glib::timeout_add_local(FRAME, move || {
        let Some(picture) = weak.upgrade() else { return glib::ControlFlow::Break };
        let params = params.borrow();
        let (Some(p), true) = (params.as_ref(), picture.is_mapped()) else {
            return glib::ControlFlow::Continue;
        };
        // shortcut: logical size, and niri scales it up: 3× fewer pixels at scale 1.75.
        // Soft gradients look the same; for sharper edges, multiply by the surface scale.
        let size = (picture.width(), picture.height());
        if size.0 <= 0 || size.1 <= 0 {
            return glib::ControlFlow::Continue;
        }
        let mut r = renderer.borrow_mut();
        let fresh = r.as_ref().is_none_or(|r| r.size != size);
        if fresh {
            // shortcut: buffers niri may still show are leaked, not freed; resizes are rare.
            std::mem::forget(r.take());
            match Renderer::new(&picture, size) {
                Ok(new) => {
                    eprintln!("background: new buffers, {}x{}", size.0, size.1);
                    *r = Some(new);
                }
                Err(e) => {
                    eprintln!("background: no dmabuf drawing, GTK draws it: {e}");
                    let m = moving.clone();
                    let area = super::shader::area(params_rc.clone(), move || m());
                    holder.upgrade().inspect(|h| h.set_child(Some(&area)));
                    return glib::ControlFlow::Break;
                }
            }
        }
        let r = r.as_mut().expect("made above");
        let animate = p.speed > 0.0 && (*moving)();
        if (animate || r.drawn.as_ref() != Some(p)) && let Some(texture) = r.frame(p, &picture.display()) {
            picture.set_paintable(Some(&texture));
        }
        glib::ControlFlow::Continue
    });
    offload.upcast()
}

struct Buffer {
    fbo: u32,
    fd: OwnedFd,
    stride: u32,
    offset: u32,
    /// GTK and niri are done with it.
    free: Arc<AtomicBool>,
}

struct Renderer {
    context: gdk::GLContext,
    size: (i32, i32),
    program: Option<Program>,
    /// The shader draws here (GL's rows go up), then a flipped copy goes to a buffer.
    scratch: u32,
    buffers: Vec<Buffer>,
    fourcc: u32,
    modifier: u64,
    drawn: Option<Params>,
    /// No free buffer at the last frame: GTK or niri still hold all of them.
    stuck: bool,
}

impl Renderer {
    fn new(widget: &gtk::Picture, (w, h): (i32, i32)) -> Result<Self, String> {
        let surface = widget.native().and_then(|n| n.surface()).ok_or("no surface")?;
        let context = surface.create_gl_context().map_err(|e| e.to_string())?;
        // Any API: GTK picks the one its own drawing uses, and the shaders fit both.
        context.realize().map_err(|e| e.to_string())?;
        crate::gl::check_version(&context)?;
        context.make_current();
        if !crate::gl::load() {
            return Err("cannot load the GL functions".into());
        }
        let ext = Ext::get()?;
        let (mut fourcc, mut modifier) = (0, 0);
        // SAFETY: our context is current; GTK makes it with EGL on Wayland.
        let (scratch, buffers) = unsafe {
            let (display, egl_context) = ((ext.current_display)(), (ext.current_context)());
            let scratch = target(w, h).0;
            let mut buffers = Vec::new();
            for _ in 0..BUFFERS {
                let (fbo, tex) = target(w, h);
                let image = (ext.create_image)(display, egl_context, 0x30B1, tex as usize as *mut c_void, [0x3038isize].as_ptr());
                let (mut n, mut fd, mut stride, mut offset) = (0, -1, 0, 0);
                if image.is_null() {
                    return Err(format!("cannot make an EGL image of the texture: error {:#x}", (ext.error)()));
                }
                if (ext.export_query)(display, image, &mut fourcc, &mut n, &mut modifier) == 0 || n != 1 {
                    return Err(format!("cannot export the texture: {n} planes, modifier {modifier:#x}"));
                }
                // Software Mesa says yes, but gives no fd.
                if (ext.export)(display, image, &mut fd, &mut stride, &mut offset) == 0 || fd < 0 {
                    return Err("cannot export the texture as a dmabuf".into());
                }
                // The dmabuf keeps the memory; the image is not needed anymore.
                (ext.destroy_image)(display, image);
                let fd = OwnedFd::from_raw_fd(fd);
                buffers.push(Buffer { fbo, fd, stride: stride as u32, offset: offset as u32, free: Arc::new(AtomicBool::new(true)) });
            }
            (scratch, buffers)
        };
        gdk::GLContext::clear_current();
        Ok(Self { context, size: (w, h), program: None, scratch, buffers, fourcc: fourcc as u32, modifier, drawn: None, stuck: false })
    }

    /// Draws a frame into a free buffer, as a texture. None when all are in use.
    fn frame(&mut self, p: &Params, display: &gdk::Display) -> Option<gdk::Texture> {
        // Logged once per streak: a stuck wallpaper shows up in the journal.
        let Some(buffer) = self.buffers.iter().find(|b| b.free.load(Ordering::Acquire)) else {
            if !self.stuck {
                eprintln!("background: all {BUFFERS} buffers are still in use, frames wait");
                self.stuck = true;
            }
            return None;
        };
        if std::mem::take(&mut self.stuck) {
            eprintln!("background: a buffer is free again");
        }
        let (w, h) = self.size;
        self.context.make_current();
        // SAFETY: our context is current.
        unsafe {
            if self.program.as_ref().is_none_or(|prog| prog.custom != p.shader) {
                self.program.take().inspect(|prog| prog.delete());
                self.program = Program::new(p.shader.as_deref()).inspect_err(|e| eprintln!("background: {e}")).ok();
            }
            let prog = self.program.as_ref()?;
            gl::BindFramebuffer(gl::FRAMEBUFFER, self.scratch);
            prog.draw(p, w, h);
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, self.scratch);
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, buffer.fbo);
            gl::BlitFramebuffer(0, 0, w, h, 0, h, w, 0, gl::COLOR_BUFFER_BIT, gl::NEAREST);
            gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
            // niri waits on the dmabuf's implicit fence; flushing is enough.
            gl::Flush();
        }
        gdk::GLContext::clear_current();
        self.drawn = Some(p.clone());
        buffer.free.store(false, Ordering::Release);
        let free = buffer.free.clone();
        // SAFETY: the fd lives as long as `self`, and `self` is never freed while a
        // texture is out (see the leak on resize).
        unsafe {
            gdk::DmabufTextureBuilder::new()
                .set_display(display)
                .set_width(w as u32)
                .set_height(h as u32)
                .set_fourcc(self.fourcc)
                .set_modifier(self.modifier)
                .set_n_planes(1)
                .set_fd(0, buffer.fd.as_raw_fd())
                .set_stride(0, buffer.stride)
                .set_offset(0, buffer.offset)
                .build_with_release_func(move || free.store(true, Ordering::Release))
        }
        .inspect_err(|e| eprintln!("background: dmabuf texture: {e}"))
        .ok()
    }
}

/// An RGBA texture and a framebuffer drawing into it: (framebuffer, texture).
/// SAFETY: a context is current.
unsafe fn target(w: i32, h: i32) -> (u32, u32) {
    let (mut fbo, mut tex) = (0, 0);
    unsafe {
        gl::GenTextures(1, &mut tex);
        gl::BindTexture(gl::TEXTURE_2D, tex);
        gl::TexStorage2D(gl::TEXTURE_2D, 1, gl::RGBA8, w, h);
        // Without mipmaps: else EGL finds the texture incomplete.
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::NEAREST as i32);
        gl::TexParameteri(gl::TEXTURE_2D, gl::TEXTURE_MAG_FILTER, gl::NEAREST as i32);
        gl::GenFramebuffers(1, &mut fbo);
        gl::BindFramebuffer(gl::FRAMEBUFFER, fbo);
        gl::FramebufferTexture2D(gl::FRAMEBUFFER, gl::COLOR_ATTACHMENT0, gl::TEXTURE_2D, tex, 0);
        gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
    }
    (fbo, tex)
}

type Ptr = *mut c_void;

/// The EGL calls GTK does not expose: the current display and context, and
/// MESA_image_dma_buf_export.
struct Ext {
    current_display: unsafe extern "C" fn() -> Ptr,
    current_context: unsafe extern "C" fn() -> Ptr,
    error: unsafe extern "C" fn() -> i32,
    create_image: unsafe extern "C" fn(Ptr, Ptr, u32, Ptr, *const isize) -> Ptr,
    destroy_image: unsafe extern "C" fn(Ptr, Ptr) -> u32,
    export_query: unsafe extern "C" fn(Ptr, Ptr, *mut i32, *mut i32, *mut u64) -> u32,
    export: unsafe extern "C" fn(Ptr, Ptr, *mut i32, *mut i32, *mut i32) -> u32,
}

impl Ext {
    fn get() -> Result<&'static Self, String> {
        static EXT: std::sync::OnceLock<Result<Ext, String>> = std::sync::OnceLock::new();
        EXT.get_or_init(Self::load).as_ref().map_err(Clone::clone)
    }

    fn load() -> Result<Self, String> {
        type GetProc = unsafe extern "C" fn(*const std::ffi::c_char) -> Ptr;
        // SAFETY: a plain C library, leaked so it stays loaded.
        let lib = &*Box::leak(Box::new(unsafe { libloading::Library::new("libEGL.so.1") }.map_err(|e| e.to_string())?));
        // SAFETY: eglGetProcAddress takes any name and returns null when unknown.
        let get: GetProc = *unsafe { lib.get::<GetProc>(b"eglGetProcAddress\0") }.map_err(|e| e.to_string())?;
        macro_rules! sym {
            ($name:literal) => {{
                let f = unsafe { get(concat!($name, "\0").as_ptr().cast()) };
                if f.is_null() {
                    return Err(concat!("no ", $name).into());
                }
                // SAFETY: the field types match the C prototypes; all are pointer sized.
                unsafe { std::mem::transmute_copy(&f) }
            }};
        }
        Ok(Self {
            current_display: sym!("eglGetCurrentDisplay"),
            current_context: sym!("eglGetCurrentContext"),
            error: sym!("eglGetError"),
            create_image: sym!("eglCreateImage"),
            destroy_image: sym!("eglDestroyImage"),
            export_query: sym!("eglExportDMABUFImageQueryMESA"),
            export: sym!("eglExportDMABUFImageMESA"),
        })
    }
}
