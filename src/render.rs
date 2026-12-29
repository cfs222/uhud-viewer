//! Scene -> picture. Lighting as in the browser trial; the contact shadow is computed on a reduced
//! depth image, so its cost does not grow with the width of the shadow.
use crate::{camera::Camera, geometry, gl::Gl, math::*, scene::{Material, Paint, Scene, MAX_STOPS}};
use std::ffi::{c_char, c_void};

const TEXTURE_2D: u32 = 0x0DE1;
const FRAMEBUFFER: u32 = 0x8D40;
const COLOR0: u32 = 0x8CE0;
const DEPTH_ATT: u32 = 0x8D00;
const TRIANGLES: u32 = 4;
const FLOAT: u32 = 0x1406;
const NEAREST: i32 = 0x2600;
const LINEAR_F: i32 = 0x2601;

/// Blender 3.6 "Filmic", measured (as studio/env.py): screen value for linear 2^-10..2^6 in quarter stops.
const FILMIC: [f32; 65] = [0.0226, 0.0266, 0.0302, 0.0334, 0.0373, 0.0416, 0.0465, 0.0521, 0.0586, 0.066, 0.0745, 0.0838, 0.0939, 0.1054, 0.1184,
    0.1319, 0.1467, 0.1625, 0.1806, 0.2004, 0.2219, 0.244, 0.2664, 0.289, 0.3126, 0.341, 0.3689, 0.3993, 0.4337, 0.4707, 0.5093,
    0.5448, 0.579, 0.6133, 0.6466, 0.6781, 0.7057, 0.7274, 0.7501, 0.7726, 0.793, 0.8184, 0.8413, 0.8615, 0.8799, 0.8971, 0.9131,
    0.9273, 0.9397, 0.9508, 0.9608, 0.9695, 0.977, 0.9834, 0.9888, 0.9932, 0.9968, 0.9996, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];

const VS: &str = "#version 330 core
layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in float side_no; uniform mat4 M; uniform vec3 eye,F;
out vec3 N; out float d; out vec3 P; flat out int S;
void main(){N=n; P=p; S=int(side_no+.5); d=dot(p-eye,F); gl_Position=M*vec4(p,1.0);}";
const FS: &str = "#version 330 core
in vec3 N; in float d; in vec3 P; flat in int S; uniform vec3 color,L1,L2; uniform float amb,s1,s2,near,far; uniform int side; out vec4 o;
uniform int painted; uniform int kind[7], count[7]; uniform vec3 ga[7], gb[7], col[56]; uniform float at[56];
vec3 fill(int k){
 vec3 c=col[k*8]; if(kind[k]==0) return c; float t;
 if(kind[k]==1){vec3 v=gb[k]-ga[k]; t=dot(P-ga[k],v)/max(dot(v,v),1e-12);} else t=length(P-ga[k])/max(gb[k].x,1e-6);
 for(int i=1;i<count[k];i++){float a=at[k*8+i-1], b=at[k*8+i]; c=mix(c,col[k*8+i], b>a? clamp((t-a)/(b-a),0.,1.) : step(a,t));}
 return c;}
// ---- materials: the same studio and the same formulas as studio/env.py
uniform int studio, glass, side_cam; uniform sampler2D Bg; uniform vec4 mA; uniform vec3 mB; uniform int own_glow; uniform vec3 glow_color, eye, F;
const float SH[9]=float[9](1.92046,-0.20372,0.9007,0.01051,0.05655,-0.06831,0.00694,0.01159,0.02144);
vec3 to_linear(vec3 c){return mix(pow((c+0.055)/1.055,vec3(2.4)), c/12.92, vec3(lessThanEqual(c,vec3(0.04045))));}
vec3 to_display(vec3 c){c=clamp(c,0.,1.); return mix(1.055*pow(max(c,1e-12),vec3(1./2.4))-0.055, c*12.92, vec3(lessThanEqual(c,vec3(0.0031308))));}
float studio_gradient(float z){return z>=0.? 0.42+0.38*smoothstep(0.,1.,z) : 0.42-0.32*smoothstep(0.,0.35,-z);}
float box_light(vec3 d, vec3 b, float amp, float width, float blur){float w=width+blur; return amp*(width/w)*exp((clamp(dot(d,normalize(b)),-1.,1.)-1.)/w);}
float radiance(vec3 d, float blur){return studio_gradient(d.z*(1.-0.6*clamp(blur,0.,1.)))
 + box_light(d,vec3(-0.60,-0.65,0.47),2.6,0.060,blur) + box_light(d,vec3(0.78,-0.25,0.57),1.3,0.100,blur) + box_light(d,vec3(0.05,0.82,0.57),0.9,0.035,blur);}
float diffuse_light(vec3 n){float x=n.x,y=n.y,z=n.z; return max(SH[0]*0.282095+SH[1]*0.488603*y+SH[2]*0.488603*z+SH[3]*0.488603*x+SH[4]*1.092548*x*y
 +SH[5]*1.092548*y*z+SH[6]*0.315392*(3.*z*z-1.)+SH[7]*1.092548*x*z+SH[8]*0.546274*(x*x-y*y), 0.);}
// ---- a file's own lighting (simple: no shadows; Blender shows the real thing)
uniform int lit_on, n_lamps, filmic; uniform vec4 lpos[32], ldir[32], lcol[32]; uniform vec3 sky; uniform vec2 cone[32]; uniform float expo, film[65];
vec3 shown(vec3 c){ if(lit_on==0) return to_display(c); c*=expo; if(filmic==0) return to_display(c);
 vec3 r; for(int k=0;k<3;k++){ float x=max(c[k],0.), t=(log2(max(x,1./1024.))+10.)*4.; int i=int(min(t,63.));
  r[k]= x<1./1024.? x*1024.*film[0] : mix(film[i],film[i+1],clamp(t-float(i),0.,1.)); } return r;}
vec3 unshown(vec3 c){ if(lit_on==0) return to_linear(c); if(filmic==0) return to_linear(c)/expo;
 vec3 r; for(int k=0;k<3;k++){ float y=clamp(c[k],0.,1.); float x=y/film[0]/1024.;
  if(y>=film[0]) for(int i=0;i<64;i++) if(y<=film[i+1] || i==63){ x=exp2(-10.+.25*(float(i)+clamp((y-film[i])/max(film[i+1]-film[i],1e-6),0.,1.))); break; }
  r[k]=x/expo; } return r;}
void file_light(vec3 albedo, vec3 body, vec3 f0, vec3 Fr, float a, float nv, vec3 N_, vec3 V, out vec3 lit){
 lit=(body+Fr)*sky*(0.75+0.25*N_.z);
 for(int i=0;i<n_lamps;i++){
  int kind=int(lpos[i].w); vec3 L=ldir[i].xyz; float s=1.;
  if(kind>0){ vec3 rel=lpos[i].xyz-P; float r=max(length(rel),1e-6), reach=ldir[i].w, radius=lcol[i].w; L=rel/r;
   float q=reach/max(r,max(radius,reach*0.02)); s=q*q; float along=-dot(L,ldir[i].xyz);
   if(kind==3) s*=clamp(along,0.,1.);
   if(kind==2){ float half_=cone[i].x; s*=smoothstep(0.,1.,clamp((along-half_)/max((1.-half_)*cone[i].y,1e-4),0.,1.)); } }
  float nl=clamp(dot(N_,L),0.,1.); vec3 H=normalize(V+L); float nh=clamp(dot(N_,H),0.,1.), vh=clamp(dot(V,H),0.,1.);
  float den=nh*nh*(a*a-1.)+1.; float D=a*a/(3.14159265*den*den); float k=a/2.; float G=(nl/(nl*(1.-k)+k))*(nv/(nv*(1.-k)+k));
  vec3 spec=(mB.z*(1.-mA.x)+mA.x)*D*G*(f0+(1.-f0)*pow(1.-vh,5.))/max(4.*nl*nv,1e-6);
  lit+=(body+min(spec*3.14159265,vec3(60.)))*nl*s*lcol[i].rgb;}}
// mA = metallic, roughness, transmission, ior; mB = emission, coat
void surface(vec3 base, vec3 N_, vec3 V, out vec3 lit, out vec3 behind){
 vec3 albedo=to_linear(base); float metal=mA.x, rough=mA.y, trans=mA.z, ior=mA.w;
 float nv=clamp(dot(N_,V),1e-4,1.); vec3 R=normalize(2.*nv*N_-V);
 vec3 f0=vec3(pow((ior-1.)/(ior+1.),2.)*(1.-metal))+albedo*metal;
 float keep=mB.z*(1.-metal)+metal;
 vec3 Fr=(f0+(max(vec3(1.-rough),f0)-f0)*pow(1.-nv,5.))*keep;
 float clear=trans*(1.-metal)*(1.-0.75*rough);
 vec3 body=albedo*(1.-metal)*(1.-clear)*(1.-Fr);
 float a=max(rough*rough,0.02);
 if(lit_on==1) file_light(albedo,body,f0,Fr,a,nv,N_,V,lit); else {
 lit=body*diffuse_light(N_)+Fr*radiance(R,rough*rough);
 for(int i=0;i<2;i++){
  vec3 L=i==0? L1:L2; float strength=i==0? s1:s2;
  float nl=clamp(dot(N_,L),0.,1.); vec3 H=normalize(V+L); float nh=clamp(dot(N_,H),0.,1.), vh=clamp(dot(V,H),0.,1.);
  float den=nh*nh*(a*a-1.)+1.; float D=a*a/(3.14159265*den*den); float k=a/2.; float G=(nl/(nl*(1.-k)+k))*(nv/(nv*(1.-k)+k));
  vec3 spec=(mB.z*(1.-mA.x)+mA.x)*D*G*(f0+(1.-f0)*pow(1.-vh,5.))/max(4.*nl*nv,1e-6);
  lit+=(body+min(spec*3.14159265,vec3(8.)))*nl*strength;}}
 float coat=mB.y*(0.04+0.96*pow(1.-nv,5.));
 lit=lit*(1.-coat)+(lit_on==1? coat*sky : vec3(coat*radiance(R,0.0009)));
 if(mB.x>0.) lit+=to_linear(own_glow==1? glow_color : base)*mB.x;
 behind=clear*(1.-Fr)*albedo*(1.-coat);}
void main(){vec3 n=normalize(N); if(!gl_FrontFacing) n=-n;
 float I=amb+s1*clamp(dot(n,L1),0.,1.)+s2*clamp(dot(n,L2),0.,1.);
 vec3 base=color; if(painted==1) base=fill(kind[S]<0? 0 : S);
 o=vec4(base*I*1.05,1.);
 if(studio==1){
  vec3 lit, behind; vec3 V=side_cam==1? -F : normalize(eye-P);
  surface(base,n,V,lit,behind);
  if(glass==1){
   // what is behind was copied before this object: tint it and add the surface's own light, in linear light
   if(!gl_FrontFacing) discard;
   lit+=unshown(texelFetch(Bg,ivec2(gl_FragCoord.xy),0).rgb)*behind;
  }
  o=vec4(shown(lit),1.);
 }
 gl_FragDepth=side==1? clamp(.5+d/far,0.,1.) : clamp(log2(max(d,near)/near)/log2(far/near),0.,.999999);}";
const QUAD: &str = "#version 330 core
void main(){vec2 p=vec2((gl_VertexID<<1)&2, gl_VertexID&2); gl_Position=vec4(p*2.-1.,0,1);}";
const DEPTH: &str = "uniform sampler2D Z; uniform float near,far,dmax; uniform int side;
float linear(ivec2 p){float z=texelFetch(Z,p,0).r; return z>=1.? dmax : side==1? (z-.5)*far : near*pow(far/near,z);}";
const DOWN: &str = "uniform int k; out vec4 o;
void main(){ivec2 p=ivec2(gl_FragCoord.xy)*k, m=textureSize(Z,0)-1; float s=0.;
 for(int y=0;y<k;y++) for(int x=0;x<k;x++) s+=linear(min(p+ivec2(x,y),m)); o=vec4(s/float(k*k));}";
const BLUR: &str = "#version 330 core
uniform sampler2D T; uniform ivec2 dir; uniform float half_width; out vec4 o;
void main(){ivec2 p=ivec2(gl_FragCoord.xy), m=textureSize(T,0)-1; int r=int(half_width); float f=half_width-float(r);
 float s=0.; for(int i=-r;i<=r;i++) s+=texelFetch(T,clamp(p+dir*i,ivec2(0),m),0).r;
 s+=f*(texelFetch(T,clamp(p+dir*(r+1),ivec2(0),m),0).r+texelFetch(T,clamp(p-dir*(r+1),ivec2(0),m),0).r);
 o=vec4(s/(2.*half_width+1.));}";
const POST: &str = "uniform sampler2D C,B0,B1,B2; uniform float size; uniform vec2 view_origin,view_size,low_cover; out vec4 o;
void main(){vec2 uv=(gl_FragCoord.xy-view_origin)/view_size; vec3 c=texture(C,uv).rgb;
 ivec2 p=ivec2(uv*vec2(textureSize(Z,0)));
 if(texelFetch(Z,p,0).r>=1.){o=vec4(c,1.); return;}
 float d=linear(p); vec2 q=uv*low_cover;
 float ao=(clamp((d-texture(B0,q).r)/(size*.02),0.,1.)+clamp((d-texture(B1,q).r)/(size*.02),0.,1.)+clamp((d-texture(B2,q).r)/(size*.02),0.,1.))/3.;
 o=vec4(c*(1.-.22*ao),1.);}";

struct Program(u32);
struct Image { tex: u32, fbo: u32 }
struct Targets { w: i32, h: i32, k: i32, color: u32, depth: u32, behind: u32, solid: u32, fbo: u32, low: [Image; 5], lw: i32, lh: i32 }
struct Draw { vao: u32, vbo: u32, count: i32, color: [f32; 3], corners: [V3; 8], paint: Option<Uniforms>, material: Option<Material> }

pub struct Renderer {
    gl: Gl,
    main: Program,
    down: Program,
    blur: Program,
    post: Program,
    empty: u32,
    max_size: i32,
    targets: Option<Targets>,
    draws: Vec<Draw>,
    marked: Vec<bool>,
    radius: f64,
    size: f64,
}

/// A paint as the shader wants it; positions relative to the scene centre like the vertices.
struct Uniforms { kind: [i32; 7], count: [i32; 7], a: [V3; 7], b: [V3; 7], at: [f32; 56], col: [[f32; 3]; 56] }

fn uniforms(p: &Paint, centre: V3) -> Uniforms {
    let mut u = Uniforms { kind: [-1; 7], count: [0; 7], a: [[0.0; 3]; 7], b: [[0.0; 3]; 7], at: [0.0; 56], col: [[0.0; 3]; 56] };
    for (k, f) in p.fills.iter().enumerate() {
        let Some(f) = f else { continue };
        u.kind[k] = f.kind;
        u.count[k] = f.stops.len() as i32;
        u.a[k] = sub(f.a, centre);
        u.b[k] = if f.kind == 1 { sub(f.b, centre) } else { f.b };
        for (i, &(t, c)) in f.stops.iter().enumerate() {
            u.at[k * MAX_STOPS + i] = t;
            u.col[k * MAX_STOPS + i] = c;
        }
    }
    u
}

/// Where the picture of a camera goes inside a window, keeping the camera's aspect: x, y, w, h.
pub fn letterbox(cam: &Camera, w: i32, h: i32) -> (i32, i32, i32, i32) {
    let k = (w as f64 / cam.w).min(h as f64 / cam.h);
    let (vw, vh) = (((cam.w * k).round() as i32).clamp(1, w.max(1)), ((cam.h * k).round() as i32).clamp(1, h.max(1)));
    ((w - vw) / 2, (h - vh) / 2, vw, vh)
}

impl Renderer {
    pub fn new(gl: Gl) -> Result<Renderer, String> {
        unsafe {
            let head = "#version 330 core\n";
            let main = program(&gl, VS, FS)?;
            let down = program(&gl, QUAD, &format!("{head}{DEPTH}\n{DOWN}"))?;
            let blur = program(&gl, QUAD, BLUR)?;
            let post = program(&gl, QUAD, &format!("{head}{DEPTH}\n{POST}"))?;
            let mut empty = 0;
            (gl.GenVertexArrays)(1, &mut empty);
            let mut max_size = 0;
            (gl.GetIntegerv)(0x0D33, &mut max_size);
            Ok(Renderer { gl, main, down, blur, post, empty, max_size, targets: None, draws: Vec::new(), marked: Vec::new(), radius: 1.0, size: 1.0 })
        }
    }

    pub fn set_scene(&mut self, s: &Scene) {
        self.marked.clear();
        let gl = &self.gl;
        let centre = mul(add(s.lo, s.hi), 0.5);
        let ext = sub(s.hi, s.lo);
        self.radius = (len(ext) / 2.0).max(1e-9);
        self.size = ext[0].max(ext[1]).max(ext[2]).max(1e-9);
        unsafe {
            for d in self.draws.drain(..) {
                (gl.DeleteBuffers)(1, &d.vbo);
                (gl.DeleteVertexArrays)(1, &d.vao);
            }
            for o in &s.objects {
                let data = geometry::build(&s.meshes[o.mesh], sub(o.position, centre), o.smooth_angle);
                let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for v in data.chunks_exact(geometry::STRIDE) {
                    for k in 0..3 {
                        lo[k] = lo[k].min(v[k] as f64);
                        hi[k] = hi[k].max(v[k] as f64);
                    }
                }
                let corners = std::array::from_fn(|i| std::array::from_fn(|j| if i >> j & 1 == 1 { hi[j] } else { lo[j] }));
                let (mut vao, mut vbo) = (0, 0);
                (gl.GenVertexArrays)(1, &mut vao);
                (gl.BindVertexArray)(vao);
                (gl.GenBuffers)(1, &mut vbo);
                (gl.BindBuffer)(0x8892, vbo);
                (gl.BufferData)(0x8892, (data.len() * 4) as isize, data.as_ptr() as *const c_void, 0x88E4);
                for (i, size, off) in [(0u32, 3, 0usize), (1, 3, 12), (2, 1, 24)] {
                    (gl.EnableVertexAttribArray)(i);
                    (gl.VertexAttribPointer)(i, size, FLOAT, 0, 4 * geometry::STRIDE as i32, off as *const c_void);
                }
                self.draws.push(Draw { vao, vbo, count: (data.len() / geometry::STRIDE) as i32, color: o.color, corners,
                                        paint: o.paint.as_ref().map(|p| uniforms(p, centre)), material: o.material });
            }
        }
    }

    /// Objects to show in the highlight colour (same order as the scene); empty = none.
    pub fn highlight(&mut self, marked: Vec<bool>) { self.marked = marked; }

    pub fn radius(&self) -> f64 { self.radius }

    /// Draws into framebuffer `target`, viewport = `view`. `quality` = supersampling (1 while moving, 2 at rest).
    pub fn draw(&mut self, s: &Scene, cam: &Camera, target: u32, view: (i32, i32, i32, i32), quality: f64) {
        let (vx, vy, vw, vh) = view;
        let ss = quality.min(self.max_size as f64 / vw.max(vh).max(1) as f64);
        let (w, h) = (((vw as f64 * ss).round() as i32).max(1), ((vh as f64 * ss).round() as i32).max(1));
        // the tool's renderer filters 9, 25 and 61 pixels at `tool` times the camera resolution (studio/render.py)
        let tool = (3200.0 / cam.w.max(cam.h)).min(4.0);
        let widths = [9.0, 25.0, 61.0].map(|k| (k * w as f64 / (cam.w * tool)).max(1.0));
        let k = ((widths[0] / 3.0).floor() as i32).clamp(1, 8);
        self.ensure(w, h, k);
        let Some(t) = self.targets.as_ref() else { return };
        let gl = &self.gl;
        let (far, depth_size) = (cam.far(self.radius), cam.depth_size(self.radius));
        let linear_far = if cam.side { depth_size } else { far };
        let dmax = self.draws.iter().flat_map(|d| d.corners.iter()).map(|&q| dot(sub(q, cam.eye), cam.fw)).fold(f64::MIN, f64::max);
        let v3 = |p: &Program, n: &str, v: V3| unsafe { (gl.Uniform3f)(loc(gl, p, n), v[0] as f32, v[1] as f32, v[2] as f32) };
        let f1 = |p: &Program, n: &str, v: f64| unsafe { (gl.Uniform1f)(loc(gl, p, n), v as f32) };
        let i1 = |p: &Program, n: &str, v: i32| unsafe { (gl.Uniform1i)(loc(gl, p, n), v) };
        let bind = |p: &Program, unit: u32, name: &str, tex: u32| unsafe {
            (gl.ActiveTexture)(0x84C0 + unit);
            (gl.BindTexture)(TEXTURE_2D, tex);
            (gl.Uniform1i)(loc(gl, p, name), unit as i32);
        };
        let depth_uniforms = |p: &Program, z: u32| {
            f1(p, "near", cam.near);
            f1(p, "far", linear_far);
            f1(p, "dmax", dmax);
            i1(p, "side", cam.side as i32);
            bind(p, 0, "Z", z);
        };
        unsafe {
            // 1. colour and depth
            let l = &s.light;
            (gl.BindFramebuffer)(FRAMEBUFFER, t.fbo);
            (gl.Viewport)(0, 0, w, h);
            (gl.Disable)(0x0C11);
            let bg = s.lighting.as_ref().map_or(l.background, |x| x.background);
            (gl.ClearColor)(bg[0], bg[1], bg[2], 1.0);
            (gl.Clear)(0x4100);
            (gl.Enable)(0x0B71);
            let p = &self.main;
            (gl.UseProgram)(p.0);
            (gl.UniformMatrix4fv)(loc(gl, p, "M"), 1, 0, cam.matrix(self.radius).as_ptr());
            v3(p, "eye", cam.eye);
            v3(p, "F", cam.fw);
            v3(p, "L1", l.to_light[0]);
            v3(p, "L2", l.to_light[1]);
            f1(p, "s1", l.strength[0] as f64);
            f1(p, "s2", l.strength[1] as f64);
            f1(p, "amb", l.ambient as f64);
            f1(p, "near", cam.near);
            f1(p, "far", linear_far);
            i1(p, "side", cam.side as i32);
            // materials: the studio lights the whole scene; glass is drawn after the solids, farthest object first
            let studio = s.lighting.is_some() || self.draws.iter().any(|d| d.material.is_some());
            i1(p, "lit_on", s.lighting.is_some() as i32);
            if let Some(x) = &s.lighting {
                let centre = mul(add(s.lo, s.hi), 0.5);
                i1(p, "n_lamps", x.lamps.len() as i32);
                i1(p, "filmic", x.filmic as i32);
                f1(p, "expo", 2f64.powf(x.exposure as f64));
                (gl.Uniform3f)(loc(gl, p, "sky"), x.sky[0], x.sky[1], x.sky[2]);
                for (i, v) in FILMIC.iter().enumerate() { f1(p, &format!("film[{i}]"), *v as f64); }
                for (i, l) in x.lamps.iter().enumerate() {
                    let at = sub(l.position, centre);
                    let d = l.direction;
                    (gl.Uniform4f)(loc(gl, p, &format!("lpos[{i}]")), at[0] as f32, at[1] as f32, at[2] as f32, l.kind);
                    (gl.Uniform4f)(loc(gl, p, &format!("ldir[{i}]")), d[0] as f32, d[1] as f32, d[2] as f32, l.reach);
                    (gl.Uniform4f)(loc(gl, p, &format!("lcol[{i}]")), l.color[0], l.color[1], l.color[2], l.radius);
                    (gl.Uniform2f)(loc(gl, p, &format!("cone[{i}]")), l.cone, l.soft);
                }
            }
            i1(p, "studio", studio as i32);
            i1(p, "side_cam", cam.side as i32);
            let matte = Material { metallic: 0.0, roughness: 0.6, transmission: 0.0, ior: 1.45, emission: 0.0, coat: 0.0, emission_color: None, reflect: 1.0 };
            let is_glass = |i: usize, d: &Draw| self.marked.get(i) != Some(&true)
                && d.material.is_some_and(|m| m.transmission > 0.0 && m.metallic < 1.0);
            let draw = |i: usize, d: &Draw| {
                let marked = self.marked.get(i) == Some(&true);
                let c = if marked { [1.0, 0.55, 0.1] } else { d.color };
                (gl.Uniform3f)(loc(gl, p, "color"), c[0], c[1], c[2]);
                let paint = d.paint.as_ref().filter(|_| !marked);        // a highlighted object is flat orange
                i1(p, "painted", paint.is_some() as i32);
                if let Some(u) = paint {
                    for k in 0..7 {
                        i1(p, &format!("kind[{k}]"), u.kind[k]);
                        if u.kind[k] < 0 { continue; }
                        i1(p, &format!("count[{k}]"), u.count[k]);
                        v3(p, &format!("ga[{k}]"), u.a[k]);
                        v3(p, &format!("gb[{k}]"), u.b[k]);
                        for i in k * MAX_STOPS..k * MAX_STOPS + u.count[k] as usize {
                            f1(p, &format!("at[{i}]"), u.at[i] as f64);
                            let c = u.col[i];
                            (gl.Uniform3f)(loc(gl, p, &format!("col[{i}]")), c[0], c[1], c[2]);
                        }
                    }
                }
                i1(p, "studio", (studio && !marked) as i32);
                let m = d.material.unwrap_or(matte);
                (gl.Uniform4f)(loc(gl, p, "mA"), m.metallic, m.roughness, m.transmission, m.ior);
                (gl.Uniform3f)(loc(gl, p, "mB"), m.emission, m.coat, m.reflect);
                i1(p, "own_glow", m.emission_color.is_some() as i32);
                let g = m.emission_color.unwrap_or_default();
                (gl.Uniform3f)(loc(gl, p, "glow_color"), g[0], g[1], g[2]);
                (gl.BindVertexArray)(d.vao);
                (gl.DrawArrays)(TRIANGLES, 0, d.count);
            };
            bind(p, 6, "Bg", t.behind);
            i1(p, "glass", 0);
            for (i, d) in self.draws.iter().enumerate().filter(|(i, d)| !is_glass(*i, d)) { draw(i, d); }
            let far_first = {
                let depth = |d: &Draw| dot(sub(mul(add(d.corners[0], d.corners[7]), 0.5), cam.eye), cam.fw);
                let mut v: Vec<(usize, &Draw)> = self.draws.iter().enumerate().filter(|(i, d)| is_glass(*i, d)).collect();
                v.sort_by(|a, b| depth(b.1).total_cmp(&depth(a.1)));
                v
            };
            // the contact shadow looks at the solids only, so their depth is kept before glass writes its own
            let solid_depth = if far_first.is_empty() { t.depth } else { t.solid };
            if !far_first.is_empty() {
                let keep = |unit: u32, tex: u32| {
                    (gl.ActiveTexture)(0x84C0 + unit);
                    (gl.BindTexture)(TEXTURE_2D, tex);
                    (gl.CopyTexSubImage2D)(TEXTURE_2D, 0, 0, 0, 0, 0, w, h);
                };
                keep(7, t.solid);
                i1(p, "glass", 1);
                for (i, d) in far_first {
                    keep(6, t.behind);
                    draw(i, d);
                }
            }
            (gl.Disable)(0x0B71);
            (gl.BindVertexArray)(self.empty);
            // 2. reduced linear depth, 3. three box blurs (separable)
            (gl.Viewport)(0, 0, t.lw, t.lh);
            (gl.BindFramebuffer)(FRAMEBUFFER, t.low[0].fbo);
            (gl.UseProgram)(self.down.0);
            depth_uniforms(&self.down, solid_depth);
            i1(&self.down, "k", t.k);
            (gl.DrawArrays)(TRIANGLES, 0, 3);
            (gl.UseProgram)(self.blur.0);
            for (i, width) in widths.iter().enumerate() {
                let half = ((width / t.k as f64 - 1.0) / 2.0).max(0.0);
                f1(&self.blur, "half_width", half);
                for (dest, src, dir) in [(1, 0, (1, 0)), (2 + i, 1, (0, 1))] {
                    (gl.BindFramebuffer)(FRAMEBUFFER, t.low[dest].fbo);
                    bind(&self.blur, 0, "T", t.low[src].tex);
                    (gl.Uniform2i)(loc(gl, &self.blur, "dir"), dir.0, dir.1);
                    (gl.DrawArrays)(TRIANGLES, 0, 3);
                }
            }
            // 4. composite into the window
            (gl.BindFramebuffer)(FRAMEBUFFER, target);
            (gl.Viewport)(vx, vy, vw, vh);
            let p = &self.post;
            (gl.UseProgram)(p.0);
            depth_uniforms(p, solid_depth);
            bind(p, 1, "C", t.color);
            for (i, name) in ["B0", "B1", "B2"].iter().enumerate() { bind(p, 2 + i as u32, name, t.low[2 + i].tex); }
            f1(p, "size", self.size);
            (gl.Uniform2f)(loc(gl, p, "view_origin"), vx as f32, vy as f32);
            (gl.Uniform2f)(loc(gl, p, "view_size"), vw as f32, vh as f32);
            (gl.Uniform2f)(loc(gl, p, "low_cover"), w as f32 / (t.lw * t.k) as f32, h as f32 / (t.lh * t.k) as f32);
            (gl.DrawArrays)(TRIANGLES, 0, 3);
            (gl.ActiveTexture)(0x84C0);
        }
    }

    /// Clears framebuffer `target` (the area around the picture).
    pub fn clear(&self, target: u32, w: i32, h: i32) {
        let gl = &self.gl;
        unsafe {
            (gl.BindFramebuffer)(FRAMEBUFFER, target);
            (gl.Viewport)(0, 0, w, h);
            (gl.ClearColor)(0.114, 0.114, 0.122, 1.0);
            (gl.Clear)(0x4000);
        }
    }

    /// Renders one picture off screen; returns rows top to bottom, 3 bytes per pixel.
    pub fn picture(&mut self, s: &Scene, cam: &Camera, w: i32, h: i32) -> Vec<u8> {
        let out = unsafe { image(&self.gl, w, h, 0x8058, 0x1908, 0x1401, NEAREST) };
        self.draw(s, cam, out.fbo, (0, 0, w, h), 2.0);
        let mut raw = vec![0u8; w as usize * h as usize * 4];
        unsafe {
            (self.gl.BindFramebuffer)(FRAMEBUFFER, out.fbo);
            (self.gl.ReadPixels)(0, 0, w, h, 0x1908, 0x1401, raw.as_mut_ptr() as *mut c_void);
            (self.gl.DeleteFramebuffers)(1, &out.fbo);
            (self.gl.DeleteTextures)(1, &out.tex);
        }
        raw.chunks_exact(w as usize * 4).rev().flat_map(|row| row.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]])).collect()
    }

    fn ensure(&mut self, w: i32, h: i32, k: i32) {
        if self.targets.as_ref().is_some_and(|t| (t.w, t.h, t.k) == (w, h, k)) { return; }
        let gl = &self.gl;
        unsafe {
            if let Some(t) = self.targets.take() {
                (gl.DeleteFramebuffers)(1, &t.fbo);
                for tex in [t.color, t.depth, t.behind, t.solid] { (gl.DeleteTextures)(1, &tex); }
                for i in t.low {
                    (gl.DeleteFramebuffers)(1, &i.fbo);
                    (gl.DeleteTextures)(1, &i.tex);
                }
            }
            let color = image(gl, w, h, 0x8058, 0x1908, 0x1401, LINEAR_F);
            let depth = texture(gl, w, h, 0x81A6, 0x1902, 0x1405, NEAREST);
            (gl.BindFramebuffer)(FRAMEBUFFER, color.fbo);
            (gl.FramebufferTexture2D)(FRAMEBUFFER, DEPTH_ATT, TEXTURE_2D, depth, 0);
            let behind = texture(gl, w, h, 0x8058, 0x1908, 0x1401, NEAREST);
            let solid = texture(gl, w, h, 0x81A6, 0x1902, 0x1405, NEAREST);
            (gl.BindFramebuffer)(FRAMEBUFFER, color.fbo);
            let (lw, lh) = ((w + k - 1) / k, (h + k - 1) / k);
            let low = std::array::from_fn(|_| image(gl, lw, lh, 0x822E, 0x1903, FLOAT, LINEAR_F));
            self.targets = Some(Targets { w, h, k, color: color.tex, depth, behind, solid, fbo: color.fbo, low, lw, lh });
        }
    }
}

unsafe fn texture(gl: &Gl, w: i32, h: i32, internal: i32, format: u32, ty: u32, filter: i32) -> u32 {
    let mut t = 0;
    (gl.GenTextures)(1, &mut t);
    (gl.BindTexture)(TEXTURE_2D, t);
    (gl.TexImage2D)(TEXTURE_2D, 0, internal, w, h, 0, format, ty, std::ptr::null());
    for (n, v) in [(0x2801, filter), (0x2800, filter), (0x2802, 0x812F), (0x2803, 0x812F)] { (gl.TexParameteri)(TEXTURE_2D, n, v); }
    t
}

unsafe fn image(gl: &Gl, w: i32, h: i32, internal: i32, format: u32, ty: u32, filter: i32) -> Image {
    let tex = texture(gl, w, h, internal, format, ty, filter);
    let mut fbo = 0;
    (gl.GenFramebuffers)(1, &mut fbo);
    (gl.BindFramebuffer)(FRAMEBUFFER, fbo);
    (gl.FramebufferTexture2D)(FRAMEBUFFER, COLOR0, TEXTURE_2D, tex, 0);
    Image { tex, fbo }
}

fn loc(gl: &Gl, p: &Program, name: &str) -> i32 {
    let mut n = [0u8; 32];
    n[..name.len()].copy_from_slice(name.as_bytes());
    unsafe { (gl.GetUniformLocation)(p.0, n.as_ptr() as *const c_char) }
}

unsafe fn program(gl: &Gl, vs: &str, fs: &str) -> Result<Program, String> {
    let p = (gl.CreateProgram)();
    for (kind, src) in [(0x8B31u32, vs), (0x8B30, fs)] {
        let s = (gl.CreateShader)(kind);
        let (ptr, n) = (src.as_ptr() as *const c_char, src.len() as i32);
        (gl.ShaderSource)(s, 1, &ptr, &n);
        (gl.CompileShader)(s);
        let mut ok = 0;
        (gl.GetShaderiv)(s, 0x8B81, &mut ok);
        if ok == 0 {
            let mut log = vec![0u8; 2048];
            let mut got = 0;
            (gl.GetShaderInfoLog)(s, 2048, &mut got, log.as_mut_ptr() as *mut c_char);
            return Err(format!("shader: {}", String::from_utf8_lossy(&log[..got.max(0) as usize])));
        }
        (gl.AttachShader)(p, s);
    }
    (gl.LinkProgram)(p);
    let mut ok = 0;
    (gl.GetProgramiv)(p, 0x8B82, &mut ok);
    if ok == 0 { return Err("shader link".into()); }
    Ok(Program(p))
}
