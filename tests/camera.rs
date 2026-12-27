// Expected pixels were computed by the tool itself (studio/camera.py).
use uhud_viewer::{camera::Camera, json};

fn pixel(c: &Camera, p: [f64; 3]) -> [f64; 2] {
    let m = c.matrix(1000.0);
    let v = [p[0] as f32, p[1] as f32, p[2] as f32, 1.0];
    let q: Vec<f32> = (0..4).map(|i| (0..4).map(|j| m[4 * j + i] * v[j]).sum()).collect();
    [((q[0] / q[3] + 1.0) / 2.0) as f64 * c.w, ((1.0 - q[1] / q[3]) / 2.0) as f64 * c.h]
}

#[test]
fn projection_matches_the_tool() {
    let points = [[100.0, 200.0, 30.0], [-300.0, 400.0, -120.0], [0.0, 900.0, 500.0], [250.0, 350.0, 0.0]];
    let cases = [
        (r#"{"type": "perspective", "size": [1280, 800], "position": [0, -800, 200], "rotation": [90, -10, 0], "f": 1500}"#, [[787.8812, 390.7857], [276.3157, 529.4239], [640.0, -146.1919], [961.2656, 396.4868]]),
        (r#"{"type": "perspective", "size": [900, 900], "position": [500, -700, 600], "target": [0, 400, 0], "fov": 50, "principal": [400, 500]}"#, [[407.033, 561.6201], [225.8765, 533.3233], [530.1274, 91.0228], [564.2462, 552.5949]]),
        (r#"{"type": "perspective", "size": [1600, 900], "position": [-200, -900, -50], "rotation": [75, 5, 17], "fov": 70}"#, [[810.6052, 467.328], [460.3409, 727.2345], [565.862, 265.9723], [908.3274, 476.0879]]),
    ];
    for (text, expected) in cases {
        let c = Camera::from_json(&json::parse(text.as_bytes()).unwrap(), [0.0; 3]).unwrap();
        for (p, e) in points.iter().zip(expected) {
            let got = pixel(&c, *p);
            assert!((got[0] - e[0]).abs() < 0.02 && (got[1] - e[1]).abs() < 0.02, "{got:?} != {e:?}");
        }
    }
}
