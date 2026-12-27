#![cfg_attr(windows, windows_subsystem = "windows")]
//! uhud-viewer [FILE]                                  open the window
//! uhud-viewer --check FILE                            exit code 0 = sound file
//! uhud-viewer --screenshot FILE OUT.ppm [W H [NAME]]  render one picture (NAME: a group or object to highlight)

#[cfg(not(windows))]
mod egl;
#[cfg(windows)]
mod win32;

use std::{io::Write, path::Path, process::exit};
use uhud_viewer::{render::Renderer, scene};

pub fn open(path: &Path) -> Result<scene::Scene, String> {
    let meta = std::fs::metadata(path).map_err(|_| "تعذر قراءة الملف".to_string())?;
    if meta.len() > uhud_viewer::zip::MAX_TOTAL as u64 { return Err("الملف أكبر من المعقول".into()); }
    let bytes = std::fs::read(path).map_err(|_| "تعذر قراءة الملف".to_string())?;
    scene::load(&bytes)
}

fn screenshot(renderer: &mut Renderer, file: &str, out: &str, size: Option<(i32, i32)>, mark: Option<&str>) -> Result<(), String> {
    let s = open(Path::new(file))?;
    renderer.set_scene(&s);
    if let Some(what) = mark {
        let marked = s.select(what);
        if !marked.contains(&true) { return Err(format!("no group or object named {what}")); }
        renderer.highlight(marked);
    }
    let (w, h) = size.unwrap_or((s.camera.w as i32, s.camera.h as i32));
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) { return Err("size".into()); }
    let started = std::time::Instant::now();
    let pixels = renderer.picture(&s, &s.camera, w, h);
    eprintln!("rendered {w}x{h} in {} ms", started.elapsed().as_millis());
    let mut f = std::fs::File::create(out).map_err(|e| e.to_string())?;
    write!(f, "P6\n{w} {h}\n255\n").and_then(|_| f.write_all(&pixels)).map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let text: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    let result = match text.first().map(String::as_str) {
        Some("--check") if args.len() == 2 => open(Path::new(&args[1])).map(|s| {
            let grouped = s.objects.iter().filter(|o| o.group.is_some()).count();
            eprintln!("SOUND: {} objects, {grouped} in groups", s.objects.len())
        }),
        Some("--screenshot") if matches!(args.len(), 3 | 5 | 6) => {
            let size = text.get(3).zip(text.get(4)).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
            #[cfg(windows)]
            let made = win32::offscreen();
            #[cfg(not(windows))]
            let made = egl::offscreen();
            made.and_then(|mut r| screenshot(&mut r, &text[1], &text[2], size, text.get(5).map(String::as_str)))
        }
        #[cfg(windows)]
        _ => win32::run(args.first().map(std::path::PathBuf::from)),
        #[cfg(not(windows))]
        _ => Err("the window is Windows only; here: --check, --screenshot".into()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        exit(1);
    }
}
