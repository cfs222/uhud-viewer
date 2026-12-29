//! Reading and validating a scene file. The same refusals as `cfs.py scene check`.
use crate::{camera::Camera, json, json::Value, math::*, zip};
use std::collections::{HashMap, HashSet};

pub struct Mesh { pub points: Vec<[f32; 3]>, pub sizes: Vec<u32>, pub indices: Vec<u32> }
/// How one face set is coloured: solid, a linear gradient from `a` to `b`, or radial around `a` (radius in b[0]).
pub struct Fill { pub kind: i32, pub a: V3, pub b: V3, pub stops: Vec<(f32, [f32; 3])> }
/// fills[0] = the base colour; 1..=6 = top, bottom, front, back, left, right (studio/paint.py)
pub struct Paint { pub fills: [Option<Fill>; 7] }
pub const SIDES: [&str; 7] = ["base", "top", "bottom", "front", "back", "left", "right"];
pub const MAX_STOPS: usize = 8;
/// Surface numbers (studio/material.py); colours come from `color` / `paint`.
#[derive(Clone, Copy)]
pub struct Material { pub metallic: f32, pub roughness: f32, pub transmission: f32, pub ior: f32, pub emission: f32, pub coat: f32,
                      pub emission_color: Option<[f32; 3]>, pub reflect: f32 }
pub struct Object { pub material: Option<Material>, pub paint: Option<Box<Paint>>, pub group: Option<String>, pub name: String, pub mesh: usize, pub position: V3, pub color: [f32; 3], pub smooth_angle: f64 }
pub struct Light { pub ambient: f32, pub to_light: [V3; 2], pub strength: [f32; 2], pub background: [f32; 3] }
/// One lamp of the optional "lighting" block; kind 0 sun, 1 point, 2 spot, 3 area. Positions are scene millimetres.
#[derive(Clone, Copy)]
pub struct Lamp { pub kind: f32, pub position: V3, pub direction: V3, pub color: [f32; 3], pub reach: f32, pub radius: f32, pub cone: f32, pub soft: f32 }
/// The viewer's simple version of the lighting: lamps, sky, exposure and tone, without shadows.
pub struct Lighting { pub sky: [f32; 3], pub background: [f32; 3], pub exposure: f32, pub filmic: bool, pub lamps: Vec<Lamp> }
pub const MAX_LAMPS: usize = 32;

pub struct Scene {
    pub lighting: Option<Lighting>,
    pub objects: Vec<Object>,
    pub meshes: Vec<Mesh>,
    pub light: Light,
    pub lo: V3,
    pub hi: V3,
    pub camera: Camera,
}

type R<T> = Result<T, String>;

pub fn load(bytes: &[u8]) -> R<Scene> {
    let files = zip::read(bytes).map_err(str::to_string)?;
    let entry = |n: &str| files.get(n).ok_or_else(|| format!("ملف ناقص: {n}"));
    let parse = |n: &str| -> R<Value> { json::parse(entry(n)?).ok_or_else(|| format!("محتوى تالف: {n}")) };
    let bad = || "بيانات المشهد تالفة".to_string();

    let man = parse("manifest.json")?;
    if man.get("format").and_then(Value::str) != Some("cfs-scene") { return Err("هذا ليس ملف مشهد".into()); }
    if man.get("version").and_then(Value::num) != Some(1.0) { return Err("إصدار الملف أحدث من هذا العارض".into()); }
    if man.get("units").and_then(Value::str) != Some("mm") || man.get("up").and_then(Value::str) != Some("Z") { return Err(bad()); }

    let doc = parse("scene.json")?;
    let list = doc.get("objects").and_then(Value::arr).ok_or_else(bad)?;
    if list.is_empty() || man.get("objects").and_then(Value::num) != Some(list.len() as f64) { return Err("عدد الأجسام لا يطابق".into()); }
    let (mut objects, mut meshes, mut known, mut names) = (Vec::new(), Vec::new(), HashMap::new(), HashSet::new());
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for o in list {
        let name = o.get("name").and_then(Value::str).filter(|s| !s.is_empty()).ok_or_else(bad)?;
        if !names.insert(name) { return Err(format!("اسم جسم مكرر: {name}")); }
        let position = o.get("position").and_then(Value::nums::<3>).ok_or_else(bad)?;
        let color = o.get("color").and_then(Value::nums::<3>).filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x))).ok_or_else(bad)?;
        let smooth = o.get("smooth_angle").and_then(Value::num).filter(|a| (0.0..=180.0).contains(a)).ok_or_else(bad)?;
        let file = o.get("mesh").and_then(Value::str).ok_or_else(bad)?;
        let mesh = match known.get(file) {
            Some(&i) => i,
            None => {
                meshes.push(mesh(entry(file)?).map_err(|e| format!("{name}: {e}"))?);
                known.insert(file, meshes.len() - 1);
                meshes.len() - 1
            }
        };
        for p in &meshes[mesh].points {
            for k in 0..3 {
                let x = p[k] as f64 + position[k];
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
        let group = match o.get("group") {
            None => None,
            Some(g) => Some(g.str().filter(|p| valid_path(p)).ok_or_else(|| format!("مجموعة غير صحيحة: {name}"))?.to_string()),
        };
        let paint = match o.get("paint") {
            None => None,
            Some(p) => Some(Box::new(paint(p).ok_or_else(|| format!("ألوان غير صحيحة: {name}"))?)),
        };
        let material = match o.get("material") {
            None | Some(Value::Null) => None,
            Some(m) => Some(surface(m).ok_or_else(|| format!("خامة غير صحيحة: {name}"))?),
        };
        objects.push(Object { material, paint, group, name: name.into(), mesh, position, color: color.map(|x| x as f32), smooth_angle: smooth });
    }
    let l = doc.get("lights").ok_or_else(bad)?;
    let dirs = l.get("directional").and_then(Value::arr).filter(|d| d.len() == 2).ok_or_else(bad)?;
    let mut light = Light {
        ambient: l.get("ambient").and_then(Value::num).ok_or_else(bad)? as f32,
        to_light: [[0.0; 3]; 2],
        strength: [0.0; 2],
        background: l.get("background").and_then(Value::nums::<3>).ok_or_else(bad)?.map(|x| x as f32),
    };
    for (i, d) in dirs.iter().enumerate() {
        light.to_light[i] = unit(d.get("to_light").and_then(Value::nums::<3>).ok_or_else(bad)?);
        light.strength[i] = d.get("strength").and_then(Value::num).ok_or_else(bad)? as f32;
    }
    let cameras = doc.get("cameras").and_then(Value::arr).filter(|c| !c.is_empty()).ok_or("لا توجد كاميرا")?;
    let centre = mul(add(lo, hi), 0.5);
    let mut all = Vec::new();
    for c in cameras { all.push(Camera::from_json(c, centre).ok_or("إعدادات الكاميرا تالفة")?); }
    let lighting = match doc.get("lighting") {
        None => None,
        Some(l) => Some(lighting(l, &mut objects).ok_or("إعدادات الإضاءة تالفة")?),
    };
    Ok(Scene { lighting, objects, meshes, light, lo, hi, camera: all[0] })
}

fn linear(c: f64) -> f32 { (if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }) as f32 }

fn lighting(l: &Value, objects: &mut [Object]) -> Option<Lighting> {
    let within = |v: &Value, k: &str, lo: f64, hi: f64| v.get(k).and_then(Value::num).filter(|x| *x >= lo && *x <= hi);
    let rgb = |v: &Value, k: &str| v.get(k).and_then(Value::nums::<3>).filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x)));
    let sky = l.get("sky")?;
    let power = within(sky, "strength", 0.0, 20.0)?;
    let tone = l.get("tone").and_then(Value::str)?;
    if tone != "filmic" && tone != "standard" { return None; }
    let shine = l.get("shine")?;
    for o in objects.iter_mut() {
        let Some(s) = shine.get(&o.name) else { continue };
        let s = s.nums::<4>().filter(|s| s[..3].iter().all(|x| (0.0..=1.0).contains(x)) && (0.0..=100.0).contains(&s[3]))?;
        let mut m = o.material.unwrap_or(Material { metallic: 0.0, roughness: 0.6, transmission: 0.0, ior: 1.45, emission: 0.0, coat: 0.0, emission_color: None, reflect: 1.0 });
        m.emission = s[3] as f32;
        m.emission_color = Some([s[0] as f32, s[1] as f32, s[2] as f32]);
        o.material = Some(m);
    }
    let list = l.get("lights").and_then(Value::arr)?;
    if list.len() > MAX_LAMPS { return None; }
    let mut lamps = Vec::new();
    for d in list {
        let strength = within(d, "strength", 0.0, 100.0)?;
        let color = rgb(d, "color")?.map(|c| linear(c) * strength as f32);
        let kind = match d.get("type").and_then(Value::str)? { "sun" => 0.0, "point" => 1.0, "spot" => 2.0, "area" => 3.0, _ => return None };
        let mut lamp = Lamp { kind, position: [0.0; 3], direction: [0.0, 0.0, 1.0], color, reach: 1.0, radius: 0.0, cone: -1.0, soft: 0.0 };
        if kind == 0.0 {
            lamp.direction = unit(d.get("to_light").and_then(Value::nums::<3>)?);
        } else {
            lamp.position = d.get("position").and_then(Value::nums::<3>)?;
            lamp.direction = unit(d.get("direction").and_then(Value::nums::<3>)?);
            lamp.reach = within(d, "reach", 1e-6, 1e9)? as f32;
            lamp.radius = if kind == 3.0 { let s = d.get("size").and_then(Value::nums::<2>)?; (s[0].max(s[1]) / 4.0) as f32 }
                          else { within(d, "size", 0.0, 1e9)? as f32 };
        }
        if kind == 2.0 {
            lamp.cone = (within(d, "angle", 1.0, 175.0)?.to_radians() / 2.0).cos() as f32;
            lamp.soft = within(d, "soft", 0.0, 1.0)? as f32;
        }
        lamps.push(lamp);
    }
    Some(Lighting { sky: rgb(sky, "color")?.map(|c| linear(c) * power as f32), background: rgb(l, "background")?.map(|x| x as f32),
                    exposure: within(l, "exposure", -10.0, 10.0)? as f32, filmic: tone == "filmic", lamps })
}

fn colour(v: &Value) -> Option<[f32; 3]> {
    v.nums::<3>().filter(|c| c.iter().all(|x| (0.0..=1.0).contains(x))).map(|c| c.map(|x| x as f32))
}

fn fill(f: &Value) -> Option<Fill> {
    let point = |n: &str| f.get(n).and_then(Value::nums::<3>).filter(|p| p.iter().all(|x| x.is_finite()));
    let (kind, a, b) = match f.get("type").and_then(Value::str)? {
        "solid" => return Some(Fill { kind: 0, a: [0.0; 3], b: [0.0; 3], stops: vec![(0.0, colour(f.get("color")?)?)] }),
        "linear" => (1, point("from")?, point("to")?),
        "radial" => (2, point("center")?, [f.get("radius").and_then(Value::num).filter(|r| *r > 0.0 && r.is_finite())?, 0.0, 0.0]),
        _ => return None,
    };
    let list = f.get("stops").and_then(Value::arr).filter(|s| (2..=MAX_STOPS).contains(&s.len()))?;
    let mut stops: Vec<(f32, [f32; 3])> = Vec::with_capacity(list.len());
    for s in list {
        let s = s.arr().filter(|s| s.len() == 2)?;
        let t = s[0].num().filter(|t| (0.0..=1.0).contains(t))? as f32;
        if stops.last().is_some_and(|last| t < last.0) { return None; }
        stops.push((t, colour(&s[1])?));
    }
    Some(Fill { kind, a, b, stops })
}

fn paint(p: &Value) -> Option<Paint> {
    let mut fills: [Option<Fill>; 7] = Default::default();
    let mut known = 0;
    for (i, side) in SIDES.iter().enumerate() {
        if let Some(f) = p.get(side) {
            fills[i] = Some(fill(f)?);
            known += 1;
        }
    }
    (fills[0].is_some() && matches!(p, Value::Obj(o) if o.len() == known)).then_some(Paint { fills })
}

fn surface(m: &Value) -> Option<Material> {
    let n = |key: &str, lo: f64, hi: f64| m.get(key).and_then(Value::num).filter(|x| (lo..=hi).contains(x)).map(|x| x as f32);
    let emission_color = match m.get("emission_color") { None => None, Some(c) => Some(colour(c)?) };
    let reflect = match m.get("reflect") { None => 1.0, Some(_) => n("reflect", 0.0, 1.0)? };
    let out = Material { metallic: n("metallic", 0.0, 1.0)?, roughness: n("roughness", 0.0, 1.0)?, transmission: n("transmission", 0.0, 1.0)?,
                         ior: n("ior", 1.0, 2.5)?, emission: n("emission", 0.0, 10.0)?, coat: n("coat", 0.0, 1.0)?, emission_color, reflect };
    let fields = 6 + emission_color.is_some() as usize + m.get("reflect").is_some() as usize;
    matches!(m, Value::Obj(o) if o.len() == fields).then_some(out)
}

/// "sofa/cushions": 1..16 names, no spaces or control characters (studio/groups.py)
pub fn valid_path(p: &str) -> bool {
    p.split('/').count() <= 16 && p.split('/').all(|s| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control()))
}

/// One group with the objects directly in it and its sub-groups, in order of first appearance.
#[derive(Default)]
pub struct Group { pub name: String, pub path: String, pub own: Vec<usize>, pub sub: Vec<Group> }

impl Group {
    /// every object in this group and below
    pub fn members(&self) -> Vec<usize> {
        let mut out = self.own.clone();
        for s in &self.sub { out.extend(s.members()); }
        out
    }
}

impl Scene {
    /// the root has an empty name; its `own` are the objects outside any group
    pub fn groups(&self) -> Group {
        let mut root = Group::default();
        for (i, o) in self.objects.iter().enumerate() {
            let mut node = &mut root;
            for part in o.group.iter().flat_map(|g| g.split('/')) {
                let at = node.sub.iter().position(|s| s.name == part).unwrap_or_else(|| {
                    let path = if node.path.is_empty() { part.to_string() } else { format!("{}/{part}", node.path) };
                    node.sub.push(Group { name: part.into(), path, ..Group::default() });
                    node.sub.len() - 1
                });
                node = &mut node.sub[at];
            }
            node.own.push(i);
        }
        root
    }

    /// which objects a name means: a group path, or else an object name
    pub fn select(&self, what: &str) -> Vec<bool> {
        let inside = |g: &str| g == what || g.strip_prefix(what).is_some_and(|r| r.starts_with('/'));
        let group = self.objects.iter().any(|o| o.group.as_deref().is_some_and(inside));
        self.objects.iter().map(|o| if group { o.group.as_deref().is_some_and(inside) } else { o.name == what }).collect()
    }
}

fn mesh(b: &[u8]) -> R<Mesh> {
    let word = |p: usize| u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]);
    if b.len() < 20 || b[..4] != *b"CFSM" || word(4) != 1 { return Err("شكل تالف".into()); }
    let (nv, nf, nc) = (word(8) as u64, word(12) as u64, word(16) as u64);
    if b.len() as u64 != 20 + 12 * nv + 4 * nf + 4 * nc || nv == 0 || nf == 0 { return Err("حجم شكل غير صحيح".into()); }
    let (nv, nf, nc) = (nv as usize, nf as usize, nc as usize);
    let points: Vec<[f32; 3]> = (0..nv).map(|i| std::array::from_fn(|k| f32::from_bits(word(20 + 12 * i + 4 * k)))).collect();
    let sizes: Vec<u32> = (0..nf).map(|i| word(20 + 12 * nv + 4 * i)).collect();
    let indices: Vec<u32> = (0..nc).map(|i| word(20 + 12 * nv + 4 * nf + 4 * i)).collect();
    if points.iter().flatten().any(|x| !x.is_finite()) { return Err("نقطة غير صحيحة".into()); }
    if sizes.iter().any(|&s| s < 3) || sizes.iter().map(|&s| s as u64).sum::<u64>() != nc as u64 { return Err("وجه غير صحيح".into()); }
    if indices.iter().any(|&i| i as usize >= nv) { return Err("وجه يشير إلى نقطة غير موجودة".into()); }
    // closed surface: the multiset of edges equals the multiset of reversed edges
    let (mut edges, mut back, mut at) = (Vec::with_capacity(nc), Vec::with_capacity(nc), 0);
    for &s in &sizes {
        let face = &indices[at..at + s as usize];
        for (k, &a) in face.iter().enumerate() {
            let z = face[(k + 1) % face.len()];
            edges.push((a, z));
            back.push((z, a));
        }
        at += s as usize;
    }
    edges.sort_unstable();
    back.sort_unstable();
    if edges != back { return Err("سطح مفتوح".into()); }
    Ok(Mesh { points, sizes, indices })
}
