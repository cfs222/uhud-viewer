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

#[test]
fn groups_of_the_sample() {
    let s = scene::load(include_bytes!("../samples/room.uhud")).unwrap();
    let root = s.groups();
    assert!(root.own.is_empty());
    let names: Vec<&str> = root.sub.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["shell", "windows", "sofas", "table", "media", "storage", "lamps"]);
    assert_eq!(root.sub.iter().map(|g| g.members().len()).sum::<usize>(), 51);
    let sofas = s.select("sofas").iter().filter(|&&x| x).count();
    assert_eq!((sofas, s.select("sofas/sofa_front").iter().filter(|&&x| x).count()), (12, 6));
    assert_eq!(s.select("tv_screen").iter().filter(|&&x| x).count(), 1);
    assert!(!s.select("sofa").contains(&true));
}

#[test]
fn group_paths() {
    for good in ["a", "a/b/c", "أثاث/أريكة"] { assert!(scene::valid_path(good), "{good}"); }
    for bad in ["", "/a", "a/", "a//b", "a b", "a\tb", &["x"; 17].join("/")] { assert!(!scene::valid_path(bad), "{bad:?}"); }
}
