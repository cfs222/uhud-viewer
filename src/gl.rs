//! The few OpenGL 3.3 functions the viewer uses, loaded by name (no libraries).
#![allow(non_snake_case, clippy::too_many_arguments)]
use std::ffi::{c_char, c_void};

macro_rules! gl {
    ($($name:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {
        pub struct Gl { $(pub $name: unsafe extern "system" fn($($t),*) $(-> $r)?,)* }
        impl Gl {
            /// `get` returns the address of a function or null.
            pub fn load(get: impl Fn(&str) -> *const c_void) -> Result<Gl, String> {
                Ok(Gl { $($name: {
                    let p = get(concat!("gl", stringify!($name)));
                    if p.is_null() { return Err(format!("OpenGL: gl{}", stringify!($name))); }
                    // SAFETY: the driver returned the entry point of exactly this function
                    unsafe { std::mem::transmute::<*const c_void, unsafe extern "system" fn($($t),*) $(-> $r)?>(p) }
                },)* })
            }
        }
    };
}

gl! {
    ActiveTexture(t: u32);
    AttachShader(p: u32, s: u32);
    BindBuffer(t: u32, b: u32);
    BindFramebuffer(t: u32, f: u32);
    BindTexture(t: u32, x: u32);
    BindVertexArray(a: u32);
    BufferData(t: u32, size: isize, data: *const c_void, usage: u32);
    CheckFramebufferStatus(t: u32) -> u32;
    Clear(m: u32);
    ClearColor(r: f32, g: f32, b: f32, a: f32);
    CompileShader(s: u32);
    CopyTexSubImage2D(t: u32, level: i32, x_to: i32, y_to: i32, x: i32, y: i32, w: i32, h: i32);
    CreateProgram() -> u32;
    CreateShader(t: u32) -> u32;
    DeleteBuffers(n: i32, p: *const u32);
    DeleteFramebuffers(n: i32, p: *const u32);
    DeleteTextures(n: i32, p: *const u32);
    DeleteVertexArrays(n: i32, p: *const u32);
    Disable(c: u32);
    DrawArrays(mode: u32, first: i32, count: i32);
    DrawBuffer(b: u32);
    Enable(c: u32);
    EnableVertexAttribArray(i: u32);
    Finish();
    FramebufferTexture2D(t: u32, a: u32, tt: u32, tex: u32, level: i32);
    GenBuffers(n: i32, p: *mut u32);
    GenFramebuffers(n: i32, p: *mut u32);
    GenTextures(n: i32, p: *mut u32);
    GenVertexArrays(n: i32, p: *mut u32);
    GetIntegerv(n: u32, p: *mut i32);
    GetProgramiv(p: u32, n: u32, v: *mut i32);
    GetProgramInfoLog(p: u32, max: i32, len: *mut i32, log: *mut c_char);
    GetShaderiv(s: u32, n: u32, v: *mut i32);
    GetShaderInfoLog(s: u32, max: i32, len: *mut i32, log: *mut c_char);
    GetUniformLocation(p: u32, name: *const c_char) -> i32;
    LinkProgram(p: u32);
    ReadPixels(x: i32, y: i32, w: i32, h: i32, f: u32, t: u32, p: *mut c_void);
    Scissor(x: i32, y: i32, w: i32, h: i32);
    ShaderSource(s: u32, n: i32, src: *const *const c_char, len: *const i32);
    TexImage2D(t: u32, level: i32, internal: i32, w: i32, h: i32, border: i32, f: u32, ty: u32, p: *const c_void);
    TexParameteri(t: u32, n: u32, v: i32);
    Uniform1f(l: i32, a: f32);
    Uniform1i(l: i32, a: i32);
    Uniform2i(l: i32, a: i32, b: i32);
    Uniform2f(l: i32, a: f32, b: f32);
    Uniform3f(l: i32, a: f32, b: f32, c: f32);
    Uniform4f(l: i32, a: f32, b: f32, c: f32, d: f32);
    UniformMatrix4fv(l: i32, n: i32, transpose: u8, v: *const f32);
    UseProgram(p: u32);
    VertexAttribPointer(i: u32, size: i32, ty: u32, norm: u8, stride: i32, ptr: *const c_void);
    Viewport(x: i32, y: i32, w: i32, h: i32);
}
