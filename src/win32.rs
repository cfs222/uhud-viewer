//! The window: Win32 + WGL, declared by hand (no libraries).
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CString};
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use uhud_viewer::{camera::Camera, gl::Gl, render::{letterbox, Renderer}, scene::{Group, Scene}, EXT};

type H = *mut c_void;
type WndProc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;

#[repr(C)] struct WNDCLASSEXW { size: u32, style: u32, proc_: Option<WndProc>, cls_extra: i32, wnd_extra: i32, instance: H, icon: H, cursor: H, background: H, menu: *const u16, class: *const u16, icon_small: H }
#[repr(C)] struct MSG { hwnd: H, message: u32, wparam: usize, lparam: isize, time: u32, x: i32, y: i32, private: u32 }
#[repr(C)] struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)] struct PAINTSTRUCT { hdc: H, erase: i32, paint: RECT, restore: i32, inc_update: i32, reserved: [u8; 32] }
#[repr(C)] struct PFD { size: u16, version: u16, flags: u32, kind: u8, color_bits: u8, unused: [u8; 13], depth_bits: u8, stencil_bits: u8, tail: [u8; 15] }
#[repr(C)] struct OPENFILENAMEW { size: u32, owner: H, instance: H, filter: *const u16, custom: *mut u16, max_custom: u32, filter_index: u32, file: *mut u16, max_file: u32, file_title: *mut u16, max_file_title: u32, initial_dir: *const u16, title: *const u16, flags: u32, file_offset: u16, file_extension: u16, def_ext: *const u16, cust_data: isize, hook: H, template: *const u16, reserved: H, reserved2: u32, flags_ex: u32 }

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<WNDCLASSEXW>() == 80 && size_of::<MSG>() == 48 && size_of::<PAINTSTRUCT>() == 72 && size_of::<PFD>() == 40 && size_of::<OPENFILENAMEW>() == 152);

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
    fn LoadLibraryA(name: *const c_char) -> H;
    fn GetProcAddress(module: H, name: *const c_char) -> *const c_void;
}
#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(c: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, instance: H, param: H) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn ShowWindow(h: H, cmd: i32) -> i32;
    fn DestroyWindow(h: H) -> i32;
    fn PostQuitMessage(code: i32);
    fn GetMessageW(m: *mut MSG, h: H, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const MSG) -> i32;
    fn DispatchMessageW(m: *const MSG) -> isize;
    fn GetDC(h: H) -> H;
    fn BeginPaint(h: H, p: *mut PAINTSTRUCT) -> H;
    fn EndPaint(h: H, p: *const PAINTSTRUCT) -> i32;
    fn InvalidateRect(h: H, r: *const RECT, erase: i32) -> i32;
    fn GetClientRect(h: H, r: *mut RECT) -> i32;
    fn MoveWindow(h: H, x: i32, y: i32, w: i32, height: i32, repaint: i32) -> i32;
    fn SetWindowTextW(h: H, text: *const u16) -> i32;
    fn SetCapture(h: H) -> H;
    fn ReleaseCapture() -> i32;
    fn GetKeyState(key: i32) -> i16;
    fn LoadCursorW(instance: H, name: usize) -> H;
    fn CreateMenu() -> H;
    fn CreatePopupMenu() -> H;
    fn AppendMenuW(menu: H, flags: u32, id: usize, text: *const u16) -> i32;
    fn MessageBoxW(h: H, text: *const u16, title: *const u16, flags: u32) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn GetMenuItemCount(menu: H) -> i32;
    fn DeleteMenu(menu: H, position: u32, flags: u32) -> i32;
    fn DrawMenuBar(h: H) -> i32;
    fn SendMessageW(h: H, m: u32, w: usize, l: isize) -> isize;
}
#[link(name = "gdi32")]
extern "system" {
    fn ChoosePixelFormat(dc: H, p: *const PFD) -> i32;
    fn SetPixelFormat(dc: H, format: i32, p: *const PFD) -> i32;
    fn GetStockObject(index: i32) -> H;
    fn SwapBuffers(dc: H) -> i32;
}
#[link(name = "opengl32")]
extern "system" {
    fn wglCreateContext(dc: H) -> H;
    fn wglMakeCurrent(dc: H, ctx: H) -> i32;
    fn wglDeleteContext(ctx: H) -> i32;
    fn wglGetProcAddress(name: *const c_char) -> *const c_void;
}
#[link(name = "shell32")]
extern "system" {
    fn DragAcceptFiles(h: H, accept: i32);
    fn DragQueryFileW(drop: H, index: u32, buffer: *mut u16, size: u32) -> u32;
    fn DragFinish(drop: H);
}
#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(o: *mut OPENFILENAMEW) -> i32;
}

const TITLE: &str = "عارض المشاهد";
const OPEN: usize = 1;
const HOME: usize = 2;
const EXIT: usize = 3;
const ABOUT: usize = 4;
const ALL: usize = 5;
const PICK: usize = 1000; // first id of the entries in the groups menu

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

#[cfg(windows)]
fn from_wide(s: &[u16]) -> PathBuf { PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(s)) }
#[cfg(not(windows))]
fn from_wide(s: &[u16]) -> PathBuf { PathBuf::from(String::from_utf16_lossy(s)) }

struct App {
    dc: H,
    welcome: H,
    renderer: Renderer,
    scene: Option<Scene>,
    camera: Option<Camera>,
    groups: H,
    picks: Vec<(String, Vec<usize>)>,
    title: String,
    drag: Option<(i32, i32, bool)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` on the application state; skipped if it is already in use (nested messages).
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

unsafe fn message(h: H, text: &str) {
    MessageBoxW(h, wide(text).as_ptr(), wide(TITLE).as_ptr(), 0x10 | 0x80000 | 0x100000);
}

unsafe fn create_window(proc_: WndProc, menu: H) -> Result<H, String> {
    let instance = GetModuleHandleW(null());
    let class = wide("UhudViewer");
    let mut wc: WNDCLASSEXW = zeroed();
    wc.size = size_of::<WNDCLASSEXW>() as u32;
    wc.style = 0x20 | 3; // own DC, redraw on resize
    wc.proc_ = Some(proc_);
    wc.instance = instance;
    wc.cursor = LoadCursorW(null_mut(), 32512);
    wc.class = class.as_ptr();
    RegisterClassExW(&wc);
    let h = CreateWindowExW(0, class.as_ptr(), wide(TITLE).as_ptr(), 0x00CF_0000 | 0x0200_0000, i32::MIN, i32::MIN, 1280, 860, null_mut(), menu, instance, null_mut());
    if h.is_null() { Err("تعذر إنشاء النافذة".into()) } else { Ok(h) }
}

/// OpenGL 3.3 core context on the window.
unsafe fn context(window: H) -> Result<(H, Renderer), String> {
    const OLD: &str = "كرت الشاشة أو تعريفه لا يدعم OpenGL 3.3";
    let dc = GetDC(window);
    let mut pfd: PFD = zeroed();
    pfd.size = size_of::<PFD>() as u16;
    pfd.version = 1;
    pfd.flags = 0x04 | 0x20 | 0x01; // window, OpenGL, double buffer
    pfd.color_bits = 32;
    pfd.depth_bits = 24;
    let format = ChoosePixelFormat(dc, &pfd);
    if format == 0 || SetPixelFormat(dc, format, &pfd) == 0 { return Err(OLD.into()); }
    let old = wglCreateContext(dc);
    if old.is_null() || wglMakeCurrent(dc, old) == 0 { return Err(OLD.into()); }
    let create = wglGetProcAddress(c"wglCreateContextAttribsARB".as_ptr());
    if create.is_null() { return Err(OLD.into()); }
    let create: unsafe extern "system" fn(H, H, *const i32) -> H = std::mem::transmute(create);
    let ctx = create(dc, null_mut(), [0x2091, 3, 0x2092, 3, 0x9126, 1, 0].as_ptr());
    if ctx.is_null() || wglMakeCurrent(dc, ctx) == 0 { return Err(OLD.into()); }
    wglDeleteContext(old);
    let library = LoadLibraryA(c"opengl32.dll".as_ptr());
    let gl = Gl::load(|name| {
        let name = CString::new(name).unwrap_or_default();
        let p = wglGetProcAddress(name.as_ptr());
        if matches!(p as isize, -1..=3) { GetProcAddress(library, name.as_ptr()) } else { p }
    })?;
    Ok((dc, Renderer::new(gl)?))
}

/// A renderer on a window that is never shown (for --screenshot).
pub fn offscreen() -> Result<Renderer, String> {
    unsafe {
        let window = create_window(DefWindowProcW, null_mut())?;
        Ok(context(window)?.1)
    }
}

/// menu text: '&' would otherwise underline the next letter
fn label(text: &str) -> Vec<u16> { wide(&text.replace('&', "&&")) }

/// Appends a group's sub-groups and objects to a menu; every entry remembers what it selects.
unsafe fn fill(menu: H, group: &Group, scene: &Scene, picks: &mut Vec<(String, Vec<usize>)>) {
    for sub in &group.sub {
        let popup = CreatePopupMenu();
        let members = sub.members();
        let n = members.len();
        AppendMenuW(popup, 0, PICK + picks.len(), label(&format!("المجموعة كلها ({n})")).as_ptr());
        picks.push((format!("{} ({n})", sub.path), members));
        AppendMenuW(popup, 0x800, 0, null());
        fill(popup, sub, scene, picks);
        AppendMenuW(menu, 0x10, popup as usize, label(&format!("{} ({n})", sub.name)).as_ptr());
    }
    for &i in &group.own {
        let name = &scene.objects[i].name;
        AppendMenuW(menu, 0, PICK + picks.len(), label(name).as_ptr());
        picks.push((name.clone(), vec![i]));
    }
}

unsafe fn group_menu(menu: H, scene: &Scene) -> Vec<(String, Vec<usize>)> {
    while GetMenuItemCount(menu) > 0 {
        if DeleteMenu(menu, 0, 0x400) == 0 { break; }
    }
    let mut picks = Vec::new();
    let root = scene.groups();
    if root.sub.is_empty() {
        AppendMenuW(menu, 1, 0, wide("هذا الملف بلا مجموعات").as_ptr());
    } else {
        AppendMenuW(menu, 0, ALL, wide("إلغاء التمييز\tEsc").as_ptr());
        AppendMenuW(menu, 0x800, 0, null());
    }
    fill(menu, &root, scene, &mut picks);
    picks
}

unsafe fn select(window: H, pick: Option<usize>) {
    let title = with(|a| {
        let count = a.scene.as_ref()?.objects.len();
        let mut marked = vec![false; count];
        let mut title = a.title.clone();
        if let Some((name, members)) = pick.and_then(|p| a.picks.get(p)) {
            for &i in members { marked[i] = true; }
            title = format!("{} · {name}", a.title);
        }
        a.renderer.highlight(marked);
        Some(title)
    });
    if let Some(Some(title)) = title { SetWindowTextW(window, wide(&format!("{title} — {TITLE}")).as_ptr()); }
    InvalidateRect(window, null(), 0);
}

unsafe fn open_file(window: H, path: &Path) {
    let loaded = crate::open(path);
    match loaded {
        Ok(scene) => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let short = format!("{name} · {} جسم", scene.objects.len());
            let title = format!("{short} — {TITLE}");
            let welcome = with(|a| {
                a.renderer.set_scene(&scene);
                a.picks = group_menu(a.groups, &scene);
                a.title = short;
                a.camera = Some(scene.camera);
                a.scene = Some(scene);
                a.welcome
            });
            if let Some(w) = welcome { ShowWindow(w, 0); }
            SetWindowTextW(window, wide(&title).as_ptr());
            DrawMenuBar(window);
            InvalidateRect(window, null(), 0);
        }
        Err(why) => message(window, &format!("تعذر فتح الملف:\n{why}")),
    }
}

unsafe fn ask_file(window: H) {
    let mut file = vec![0u16; 4096];
    let filter: Vec<u16> = format!("ملفات المشاهد (*.{EXT})\0*.{EXT}\0كل الملفات\0*.*\0\0").encode_utf16().collect();
    let mut o: OPENFILENAMEW = zeroed();
    o.size = size_of::<OPENFILENAMEW>() as u32;
    o.owner = window;
    o.filter = filter.as_ptr();
    o.file = file.as_mut_ptr();
    o.max_file = file.len() as u32;
    o.flags = 0x1000 | 0x800 | 0x8; // file must exist, path must exist, keep current folder
    if GetOpenFileNameW(&mut o) != 0 {
        let n = file.iter().position(|&c| c == 0).unwrap_or(0);
        open_file(window, &from_wide(&file[..n]));
    }
}

unsafe fn command(window: H, id: usize) {
    match id {
        OPEN => ask_file(window),
        HOME => {
            with(|a| a.camera = a.scene.as_ref().map(|s| s.camera));
            InvalidateRect(window, null(), 0);
        }
        EXIT => { DestroyWindow(window); }
        ALL => select(window, None),
        PICK.. => select(window, Some(id - PICK)),
        ABOUT => {
            let text = format!("{TITLE} {}\n\nسحب بالزر الأيسر: دوران\nالزر الأيمن أو Shift: تحريك\nالعجلة: تقريب\n0 أو Home: زاوية الملف", env!("CARGO_PKG_VERSION"));
            MessageBoxW(window, wide(&text).as_ptr(), wide(TITLE).as_ptr(), 0x40 | 0x80000 | 0x100000);
        }
        _ => {}
    }
}

unsafe fn client(window: H) -> (i32, i32) {
    let mut r: RECT = zeroed();
    GetClientRect(window, &mut r);
    (r.right - r.left, r.bottom - r.top)
}

unsafe extern "system" fn window_proc(window: H, msg: u32, wparam: usize, lparam: isize) -> isize {
    let point = || ((lparam & 0xFFFF) as i16 as i32, ((lparam >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        0x000F => {
            // WM_PAINT
            let mut ps: PAINTSTRUCT = zeroed();
            BeginPaint(window, &mut ps);
            let (w, h) = client(window);
            if w > 0 && h > 0 {
                with(|a| {
                    a.renderer.clear(0, w, h);
                    if let (Some(scene), Some(cam)) = (&a.scene, &a.camera) {
                        // lighter while the mouse is moving the view, full quality at rest
                        let quality = if a.drag.is_some() { 1.0 } else { 2.0 };
                        a.renderer.draw(scene, cam, 0, letterbox(cam, w, h), quality);
                    }
                    SwapBuffers(a.dc);
                });
            }
            EndPaint(window, &ps);
            0
        }
        0x0014 => 1, // no background erase
        0x0005 => {
            // WM_SIZE
            let (w, h) = client(window);
            if let Some(welcome) = with(|a| a.welcome) { MoveWindow(welcome, 0, h / 2 - 40, w, 80, 1); }
            InvalidateRect(window, null(), 0);
            0
        }
        0x0201 | 0x0204 | 0x0207 => {
            let (x, y) = point();
            let pan = msg != 0x0201 || GetKeyState(0x10) < 0;
            SetCapture(window);
            with(|a| a.drag = a.scene.is_some().then_some((x, y, pan)));
            0
        }
        0x0200 => {
            let (x, y) = point();
            let (w, h) = client(window);
            let moved = with(|a| {
                let (Some((px, py, pan)), Some(cam)) = (a.drag, a.camera.as_mut()) else { return false };
                let (dx, dy) = ((x - px) as f64, (y - py) as f64);
                if pan { cam.pan(dx, dy, letterbox(cam, w, h).2 as f64, a.renderer.radius()); } else { cam.orbit(dx, dy); }
                a.drag = Some((x, y, pan));
                dx != 0.0 || dy != 0.0
            });
            if moved == Some(true) { InvalidateRect(window, null(), 0); }
            0
        }
        0x0202 | 0x0205 | 0x0208 => {
            with(|a| a.drag = None);
            ReleaseCapture();
            InvalidateRect(window, null(), 0);
            0
        }
        0x0215 => {
            // capture lost
            with(|a| a.drag = None);
            0
        }
        0x020A => {
            let steps = ((wparam >> 16) & 0xFFFF) as i16 as f64 / 120.0;
            with(|a| {
                let radius = a.renderer.radius();
                if let Some(c) = a.camera.as_mut() { c.zoom(steps, radius); }
            });
            InvalidateRect(window, null(), 0);
            0
        }
        0x0100 => {
            match wparam {
                0x30 | 0x60 | 0x24 => command(window, HOME),
                0x1B => select(window, None),
                0x4F if GetKeyState(0x11) < 0 => command(window, OPEN),
                _ => {}
            }
            0
        }
        0x0111 => {
            command(window, wparam & 0xFFFF);
            0
        }
        0x0233 => {
            // WM_DROPFILES
            let drop = wparam as H;
            let mut file = vec![0u16; 4096];
            let n = DragQueryFileW(drop, 0, file.as_mut_ptr(), file.len() as u32) as usize;
            DragFinish(drop);
            if n > 0 && !BUSY.replace(true) {
                open_file(window, &from_wide(&file[..n.min(file.len())]));
                BUSY.set(false);
            }
            0
        }
        0x0002 => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(window, msg, wparam, lparam),
    }
}

pub fn run(file: Option<PathBuf>) -> Result<(), String> {
    unsafe {
        SetProcessDPIAware();
        let result = start(file);
        if let Err(why) = &result { message(null_mut(), why); }
        result
    }
}

unsafe fn start(file: Option<PathBuf>) -> Result<(), String> {
    let (menu, files, view) = (CreateMenu(), CreatePopupMenu(), CreatePopupMenu());
    for (m, id, text) in [(files, OPEN, "فتح…\tCtrl+O"), (files, EXIT, "خروج"), (view, HOME, "زاوية الملف\t0"), (view, ABOUT, "التحكم وحول البرنامج")] {
        AppendMenuW(m, 0, id, wide(text).as_ptr());
    }
    AppendMenuW(menu, 0x10, files as usize, wide("ملف").as_ptr());
    AppendMenuW(menu, 0x10, view as usize, wide("عرض").as_ptr());
    let groups = CreatePopupMenu();
    AppendMenuW(groups, 1, 0, wide("افتح ملفًا أولًا").as_ptr());
    AppendMenuW(menu, 0x10, groups as usize, wide("المجموعات").as_ptr());
    let window = create_window(window_proc, menu)?;
    let (dc, renderer) = context(window)?;
    let (w, h) = client(window);
    let text = format!("اسحب ملف المشهد (.{EXT}) إلى هنا\nأو اضغط Ctrl+O");
    // centred text shown until a scene is open
    let welcome = CreateWindowExW(0, wide("STATIC").as_ptr(), wide(&text).as_ptr(), 0x5000_0001, 0, h / 2 - 40, w, 80, window, null_mut(), GetModuleHandleW(null()), null_mut());
    SendMessageW(welcome, 0x30, GetStockObject(17) as usize, 0); // the system's UI font
    APP.with(|a| *a.borrow_mut() = Some(App { dc, welcome, renderer, scene: None, camera: None, groups, picks: Vec::new(), title: String::new(), drag: None }));
    DragAcceptFiles(window, 1);
    ShowWindow(window, 1);
    if let Some(path) = file { open_file(window, &path); }
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    Ok(())
}
