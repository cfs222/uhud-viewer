//! The same camera numbers and formulas as the tool (studio/camera.py).
use crate::json::Value;
use crate::math::*;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub side: bool,
    pub w: f64,
    pub h: f64,
    pub f: f64,
    pub cx: f64,
    pub cy: f64,
    pub near: f64,
    /// relative to the scene centre
    pub eye: V3,
    pub r: V3,
    pub u: V3,
    pub fw: V3,
    pub ppm: f64,
    pub ox: f64,
    pub oy: f64,
}

/// yaw, pitch, roll in radians -> right, up, forward
pub fn axes(yaw: f64, pitch: f64, roll: f64) -> (V3, V3, V3) {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let (sr, cr) = roll.sin_cos();
    let f = [cp * cy, cp * sy, sp];
    let r0 = [sy, -cy, 0.0];
    let u0 = cross(r0, f);
    (sub(mul(r0, cr), mul(u0, sr)), add(mul(u0, cr), mul(r0, sr)), f)
}

impl Camera {
    pub fn from_json(c: &Value, centre: V3) -> Option<Camera> {
        let num = |k: &str| c.get(k).and_then(Value::num);
        let [w, h] = c.get("size")?.nums::<2>()?;
        if !(w > 0.0 && h > 0.0 && w <= 100_000.0 && h <= 100_000.0) { return None; }
        let mut cam = Camera { side: false, w, h, f: 1.0, cx: w / 2.0, cy: h / 2.0, near: 0.5, eye: [0.0; 3],
            r: [1.0, 0.0, 0.0], u: [0.0, 0.0, 1.0], fw: [0.0, 1.0, 0.0], ppm: 1.0, ox: 0.0, oy: 0.0 };
        match c.get("type")?.str()? {
            "side" => {
                let ppm = num("px_per_mm")?;
                let [ox, oy] = c.get("origin")?.nums::<2>()?;
                if ppm <= 0.0 { return None; }
                cam.side = true;
                cam.ppm = ppm;
                cam.ox = ox + centre[0] * ppm;
                cam.oy = oy - centre[2] * ppm;
            }
            "perspective" => {
                if c.get("position").is_none() {
                    // older level cameras, yaw in radians
                    let (r, u, fw) = axes(num("yaw")?, 0.0, 0.0);
                    cam.f = num("f")?;
                    cam.cx = num("cx")?;
                    cam.cy = num("horizon")?;
                    cam.eye = sub([0.0, 0.0, num("height")?], centre);
                    (cam.r, cam.u, cam.fw) = (r, u, fw);
                } else {
                    let pos = c.get("position")?.nums::<3>()?;
                    let rot = match (c.get("rotation"), c.get("target")) {
                        (Some(v), None) => v.nums::<3>()?,
                        (None, Some(t)) => {
                            let d = sub(t.nums::<3>()?, pos);
                            [d[1].atan2(d[0]).to_degrees(), d[2].atan2(d[0].hypot(d[1])).to_degrees(), num("roll").unwrap_or(0.0)]
                        }
                        _ => return None,
                    };
                    cam.f = match (c.get("f"), c.get("fov")) {
                        (Some(v), None) => v.num()?,
                        (None, Some(v)) => {
                            let fov = v.num()?;
                            if !(fov > 0.0 && fov < 179.0) { return None; }
                            w / 2.0 / (fov.to_radians() / 2.0).tan()
                        }
                        _ => return None,
                    };
                    if let Some(p) = c.get("principal") { [cam.cx, cam.cy] = p.nums::<2>()?; }
                    if let Some(n) = c.get("near") { cam.near = n.num()?; }
                    let (r, u, fw) = axes(rot[0].to_radians(), rot[1].to_radians(), rot[2].to_radians());
                    cam.eye = sub(pos, centre);
                    (cam.r, cam.u, cam.fw) = (r, u, fw);
                }
                if !(cam.f > 0.0 && cam.near > 0.0) { return None; }
            }
            _ => return None,
        }
        Some(cam)
    }

    /// radius = half diagonal of the scene
    pub fn far(&self, radius: f64) -> f64 {
        if self.side { 4.0 * radius + 1.0 } else { (len(self.eye) + radius * 1.5).max(self.near * 10.0) }
    }
    pub fn depth_size(&self, radius: f64) -> f64 { 4.0 * radius + len(self.eye) + 1.0 }

    /// column-major, world (relative to the scene centre) -> clip
    pub fn matrix(&self, radius: f64) -> [f32; 16] {
        let row = |a: V3, t: f64| [a[0], a[1], a[2], t];
        let (r, u, f) = (self.r, self.u, self.fw);
        let rows = if self.side {
            [row(mul(r, 2.0 * self.ppm / self.w), 2.0 * self.ox / self.w - 1.0),
             row(mul(u, 2.0 * self.ppm / self.h), 1.0 - 2.0 * self.oy / self.h),
             row(mul(f, 1.0 / self.depth_size(radius)), 0.0),
             [0.0, 0.0, 0.0, 1.0]]
        } else {
            let (sx, kx) = (2.0 * self.f / self.w, 2.0 * self.cx / self.w - 1.0);
            let (sy, ky) = (2.0 * self.f / self.h, 1.0 - 2.0 * self.cy / self.h);
            let t = |v: V3| -dot(v, self.eye);
            [row(add(mul(r, sx), mul(f, kx)), sx * t(r) + kx * t(f)),
             row(add(mul(u, sy), mul(f, ky)), sy * t(u) + ky * t(f)),
             row(f, t(f) - 2.0 * self.near),
             row(f, t(f))]
        };
        std::array::from_fn(|i| rows[i % 4][i / 4] as f32)
    }

    pub fn orbit(&mut self, dx: f64, dy: f64) {
        if self.side {
            // flat view -> long lens, same framing
            let f = self.w * 4.0;
            let d = f / self.ppm;
            let x = (self.w / 2.0 - self.ox) / self.ppm;
            let z = (self.oy - self.h / 2.0) / self.ppm;
            (self.side, self.f, self.cx, self.cy, self.eye) = (false, f, self.w / 2.0, self.h / 2.0, [x, -d, z]);
        }
        let turn = |c: &mut Camera, k: V3, a: f64| {
            (c.eye, c.r, c.u, c.fw) = (rotate(c.eye, k, a), rotate(c.r, k, a), rotate(c.u, k, a), rotate(c.fw, k, a));
        };
        turn(self, [0.0, 0.0, 1.0], -dx * 0.006);
        let before = *self;
        turn(self, unit(self.r), -dy * 0.006);
        if self.u[2] < 0.0 && before.u[2] >= 0.0 { *self = before; } // never upside down
    }
    /// dx, dy in window pixels; shown = width of the picture on screen
    pub fn pan(&mut self, dx: f64, dy: f64, shown: f64, radius: f64) {
        let k = self.w / shown.max(1.0);
        if self.side { self.ox += dx * k; self.oy += dy * k; return; }
        let d = dot(self.eye, self.fw).abs().max(radius * 0.2) / self.f * k;
        self.eye = sub(self.eye, sub(mul(self.r, dx * d), mul(self.u, dy * d)));
    }
    pub fn zoom(&mut self, steps: f64, radius: f64) {
        if self.side {
            let z = 1.1f64.powf(steps);
            self.ppm *= z;
            self.ox = self.w / 2.0 + (self.ox - self.w / 2.0) * z;
            self.oy = self.h / 2.0 + (self.oy - self.h / 2.0) * z;
            return;
        }
        self.eye = add(self.eye, mul(self.fw, steps * len(self.eye).max(radius * 0.3) * 0.08));
    }
}
