//! Headless OpenGL on Linux, for testing the renderer only.
use std::ffi::{c_char, c_int, c_void, CString};
use uhud_viewer::{gl::Gl, render::Renderer};

extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}
type P = *mut c_void;

pub fn offscreen() -> Result<Renderer, String> {
    unsafe {
        let lib = dlopen(c"libEGL.so.1".as_ptr(), 2);
        if lib.is_null() { return Err("no libEGL".into()); }
        macro_rules! f {
            ($n:literal, $t:ty) => {{
                let p = dlsym(lib, $n.as_ptr());
                if p.is_null() { return Err("EGL symbol".into()); }
                std::mem::transmute::<P, $t>(p)
            }};
        }
        let platform = f!(c"eglGetPlatformDisplay", extern "C" fn(u32, P, *const isize) -> P);
        let init = f!(c"eglInitialize", extern "C" fn(P, *mut i32, *mut i32) -> u32);
        let bind = f!(c"eglBindAPI", extern "C" fn(u32) -> u32);
        let choose = f!(c"eglChooseConfig", extern "C" fn(P, *const i32, *mut P, i32, *mut i32) -> u32);
        let create = f!(c"eglCreateContext", extern "C" fn(P, P, P, *const i32) -> P);
        let current = f!(c"eglMakeCurrent", extern "C" fn(P, P, P, P) -> u32);
        let get = f!(c"eglGetProcAddress", extern "C" fn(*const c_char) -> *const c_void);
        let null = std::ptr::null_mut();
        let display = platform(0x31DD, null, std::ptr::null()); // surfaceless
        if display.is_null() || init(display, &mut 0, &mut 0) == 0 || bind(0x30A2) == 0 { return Err("EGL init".into()); }
        let (mut config, mut n) = (null, 0);
        choose(display, [0x3040, 8, 0x3033, 0, 0x3038].as_ptr(), &mut config, 1, &mut n);
        let context = create(display, config, null, [0x3098, 3, 0x30FB, 3, 0x30FD, 1, 0x3038].as_ptr());
        if context.is_null() || current(display, null, null, context) == 0 { return Err("EGL context".into()); }
        Renderer::new(Gl::load(|name| get(CString::new(name).unwrap_or_default().as_ptr()))?)
    }
}
