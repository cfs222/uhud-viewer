//! Faces -> triangles with normals (smooth where faces meet below smooth_angle), concave faces included.
use crate::{math::*, scene::Mesh};

pub fn newell(p: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// ear clipping
pub fn triangulate(p: &[V3], n: V3) -> Vec<[usize; 3]> {
    if p.len() == 3 { return vec![[0, 1, 2]]; }
    let a = n.map(f64::abs);
    let k = if a[0] > a[1] && a[0] > a[2] { 0 } else if a[1] > a[2] { 1 } else { 2 };
    let s = if n[k] < 0.0 { -1.0 } else { 1.0 };
    let q: Vec<[f64; 2]> = p.iter().map(|v| [v[(k + 1) % 3], v[(k + 2) % 3] * s]).collect();
    let area = |a: usize, b: usize, c: usize| (q[b][0] - q[a][0]) * (q[c][1] - q[a][1]) - (q[b][1] - q[a][1]) * (q[c][0] - q[a][0]);
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::with_capacity(p.len() - 2);
    while left.len() > 3 {
        let m = left.len();
        let tri = |i: usize| (left[(i + m - 1) % m], left[i], left[(i + 1) % m]);
        let ear = (0..m).find(|&i| {
            let (a, b, c) = tri(i);
            area(a, b, c) > 1e-9
                && !left.iter().any(|&x| x != a && x != b && x != c && area(a, b, x) > 1e-9 && area(b, c, x) > 1e-9 && area(c, a, x) > 1e-9)
        });
        match ear {
            Some(i) => {
                let (a, b, c) = tri(i);
                out.push([a, b, c]);
                left.remove(i);
            }
            None => {
                let flat = (0..m).find(|&i| { let (a, b, c) = tri(i); area(a, b, c).abs() <= 1e-9 });
                left.remove(flat.unwrap_or(0));
            }
        }
    }
    out.push([left[0], left[1], left[2]]);
    out
}

/// side number of a face with unit normal n (studio/paint.py): 1 top 2 bottom 3 front 4 back 5 left 6 right
pub fn side_of(n: V3) -> u8 {
    let [x, y, z] = n.map(f64::abs);
    if z >= x.max(y) - 1e-3 { if n[2] > 0.0 { 1 } else { 2 } }
    else if y >= x - 1e-3 { if n[1] < 0.0 { 3 } else { 4 } }
    else if n[0] < 0.0 { 5 } else { 6 }
}

/// floats per corner of `build`
pub const STRIDE: usize = 7;

/// interleaved position + normal + side number, positions shifted by `offset`
pub fn build(m: &Mesh, offset: V3, smooth_angle: f64) -> Vec<f32> {
    let pts: Vec<V3> = m.points.iter().map(|p| add([p[0] as f64, p[1] as f64, p[2] as f64], offset)).collect();
    let mut faces: Vec<(&[u32], Vec<V3>, V3, V3)> = Vec::with_capacity(m.sizes.len());
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); pts.len()];
    let mut at = 0;
    for &s in &m.sizes {
        let ids = &m.indices[at..at + s as usize];
        at += s as usize;
        let p: Vec<V3> = ids.iter().map(|&i| pts[i as usize]).collect();
        let n = newell(&p);
        for &i in ids { around[i as usize].push(faces.len() as u32); }
        faces.push((ids, p, n, unit(n)));
    }
    let limit = smooth_angle.to_radians().cos() - 1e-6;
    let mut out = Vec::new();
    for (fi, (ids, p, n, u)) in faces.iter().enumerate() {
        let normals: Vec<V3> = ids.iter().map(|&i| {
            let sum = around[i as usize].iter().map(|&g| (g as usize, &faces[g as usize]))
                .filter(|(g, f)| *g == fi || dot(*u, f.3) >= limit)
                .fold([0.0; 3], |s, (_, f)| add(s, f.2));
            unit(sum)
        }).collect();
        for t in triangulate(p, *n) {
            for k in t {
                out.extend(p[k].iter().map(|&x| x as f32));
                out.extend(normals[k].iter().map(|&x| x as f32));
                out.push(side_of(*u) as f32);
            }
        }
    }
    out
}
