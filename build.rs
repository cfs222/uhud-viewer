// The scene file extension lives in format.json only.
fn main() {
    println!("cargo:rerun-if-changed=format.json");
    let text = std::fs::read_to_string("format.json").expect("format.json");
    let ext = text.split('"').nth(3).expect("format.json: {\"extension\": \"...\"}");
    assert!(!ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric()), "bad extension");
    println!("cargo:rustc-env=SCENE_EXT={ext}");
}
