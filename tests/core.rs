use uhud_viewer::{geometry, scene};

#[test]
fn sample_opens() {
    let s = scene::load(include_bytes!("../samples/room.uhud")).unwrap();
    assert_eq!(s.objects.len(), 51);
}

#[test]
fn refuses_junk() {
    for bytes in [&b""[..], b"hello", &[0u8; 4096]] { assert!(scene::load(bytes).is_err()); }
}

#[test]
fn concave_face_keeps_its_area() {
    let p = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 3.0, 0.0], [0.0, 3.0, 0.0]];
    let area: f64 = geometry::triangulate(&p, geometry::newell(&p)).iter()
        .map(|t| { let [a, b, c] = t.map(|i| p[i]); ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0 })
        .sum();
    assert!((area - 6.0).abs() < 1e-9);
}
