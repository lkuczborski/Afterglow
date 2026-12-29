struct Inst { r0: vec4f, r1: vec4f, r2: vec4f, tint: u32, tint2: u32, glow: f32, flex: f32 }
@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var t_alb: texture_2d_array<f32>;
@group(0) @binding(2) var t_nrm: texture_2d_array<f32>;
@group(0) @binding(3) var t_noise: texture_2d<f32>;
@group(0) @binding(4) var s_rep: sampler;
@group(0) @binding(5) var t_fol: texture_2d_array<f32>;
@group(0) @binding(6) var t_foln: texture_2d_array<f32>;
@group(0) @binding(7) var s_edge: sampler;
@group(0) @binding(8) var t_city: texture_2d_array<f32>;
fn card(id: u32) -> bool { return id == 19u || id == 20u; }
@group(1) @binding(0) var<storage, read> I: array<Inst>;
@group(1) @binding(1) var<storage, read> J: array<Inst>;
@group(1) @binding(2) var<uniform> P: mat4x4f;
struct VI { @location(0) p: vec3f, @location(1) n: vec4f, @location(2) c: vec4f, @location(3) m: vec4f, @location(4) uv: vec2f, @builtin(instance_index) i: u32 }
struct VO { @builtin(position) pos: vec4f, @location(0) p: vec3f, @location(1) n: vec3f, @location(2) c: vec4f, @location(3) m: vec4f, @location(4) uv: vec2f, @location(5) cur: vec3f, @location(6) prv: vec3f, @location(7) @interpolate(flat) id: u32, @location(8) @interpolate(flat) inst: u32, @location(9) ao: f32 }
fn xf(i: Inst, p: vec3f) -> vec3f { let q = vec4f(p, 1.); return vec3f(dot(i.r0, q), dot(i.r1, q), dot(i.r2, q)); }
fn xn(i: Inst, n: vec3f) -> vec3f { return vec3f(dot(i.r0.xyz, n), dot(i.r1.xyz, n), dot(i.r2.xyz, n)); }
// Gusts travel across the landscape; the car's wake bends the verge.
fn wind(p: vec3f, h: f32, flex: f32, t: f32) -> vec3f {
  if (flex <= 0.) { return p; }
  let a = p.xz + F.origin.xz; let g = sin(a.x * .11 + t * 1.3) * .5 + sin(a.y * .17 + t * 1.9 + a.x * .05) * .5; let f = sin(t * 5.3 + a.x * 1.9 + a.y * 2.3) * .3; let k = flex * h * (1. + F.cdrift.w); var o = vec3f(.35 + g + f + F.cdrift.w * .4, -.10 * abs(g), .25 * g + f) * k;
  let d = p - F.car.xyz; let r = length(d.xz); if (flex > .05) { o += vec3f(normalize(d.xz + .001) * k, 0.).xzy * 6. * exp(-r * .42) * F.car_misc.x * .02; }
  return p + o;
}
fn flexy(id: u32, i: Inst) -> f32 { switch id { case 3u, 16u: { return i.flex; } case 19u: { return .011; } case 20u: { return .16; } default: { return 0.; } } }
// Where a vertex really goes. Cards unfold around their base; coarse land ducks under the detailed ground while the camera is near.
// Drivers: two bones to a vertex, kept behind the moving things (tint2 says where); the direction is folded on a square in the bytes that bones leave free.
fn bone_i(v: VI, at: u32) -> vec3f { return mix(xf(I[at + u32(v.c.r * 255. + .5)], v.p), xf(I[at + u32(v.c.g * 255. + .5)], v.p), v.c.b); }
fn bone_j(v: VI, at: u32) -> vec3f { return mix(xf(J[at + u32(v.c.r * 255. + .5)], v.p), xf(J[at + u32(v.c.g * 255. + .5)], v.p), v.c.b); }
fn bone_n(v: VI, at: u32) -> vec3f { let e = (round(v.n.xy * 127.) * 254. + vec2f(round(v.n.z * 127.), round(v.c.a * 255.) - 127.)) / 32000.; let n = oct_dec(e * .5 + .5); return mix(xn(I[at + u32(v.c.r * 255. + .5)], n), xn(I[at + u32(v.c.g * 255. + .5)], n), v.c.b); }
struct Place { p: vec3f, h: f32, uv: vec2f, t: f32, n: vec3f }
fn place(v: VI, i: Inst, id: u32) -> Place {
  var o = Place(xf(i, v.p), max(v.p.y, 0.), vec2f(v.uv.x, v.uv.y), 1., v.n.xyz);
  let to = F.cam.xyz - o.p; let d = length(to);
  switch id {
    case 1u: { if (v.m.x < .3) { o.p.y -= 1.3 * (1. - smoothstep(470., 540., d)); } }
    case 2u: { o.p.y -= v.c.b * v.c.b * 40. * (1. - smoothstep(470., 540., d)); }
    case 3u: { o.uv.y = 1. - v.uv.y; }
    case 19u: { let f = normalize(vec3f(to.x, 0., to.z)); let r = vec3f(f.z, 0., -f.x); let bush = v.m.y > 21.5 / 255.; o.t = smoothstep(select(94., 58., bush), select(122., 74., bush), length(to)); let k = step(.002, o.t); o.p += (r * v.uv.x + vec3f(0., v.uv.y, 0.)) * k; o.h = v.uv.y; let sx = sign(v.uv.x) * select(1., -1., v.m.z > .5); o.uv = vec2f(.5 + .5 * sx, 1. - step(.01, v.uv.y)); o.n = f; }
    case 20u: { let k = 1. - smoothstep(60., 95., d); o.p += (vec3f(v.n.x, 0., v.n.z) * v.uv.x + vec3f(0., v.uv.y, 0.)) * k; o.h = v.uv.y * k; o.t = step(.01, v.uv.y); o.uv = vec2f(.5 + .5 * sign(v.uv.x), 1. - o.t); o.n = vec3f(-v.n.z, 0., v.n.x); }
    case 25u: { o.p = bone_i(v, i.tint2 & 0xffffffu); o.h = 0.; }
    default: {}
  }
  return o;
}
@vertex fn vs(v: VI) -> VO {
  let i = I[v.i]; let j = J[v.i]; var o: VO; let id = u32(v.m.w * 255. + .5); var k = place(v, i, id); let fx = flexy(id, i);
  // A glowing tube is never drawn thinner than about a pixel, only dimmer: thinner lines break into dashes that crawl.
  var near = 1.; if (id == 10u && v.uv.y > 8.) { let w = dot(vec4f(F.vp[0].w, F.vp[1].w, F.vp[2].w, F.vp[3].w), vec4f(k.p, 1.)); let px = 2. * max(w, .1) / (length(vec3f(F.vp[0].y, F.vp[1].y, F.vp[2].y)) * F.res.y); let half_ = v.uv.x * .72 * length(i.r0.xyz); let s = clamp(.68 * px / half_, 1., 8.); k.p += xn(i, v.n.xyz) * v.uv.x * (s - 1.); k.uv.x = 1. / s; near = 1. + (s - 1.) * 2e-5 * dot(v.c.rgb, vec3f(1., 3., 7.)); }
  var old = k.p + (xf(j, v.p) - xf(i, v.p)); if (id == 25u) { old = bone_j(v, i.tint2 & 0xffffffu); }
  o.p = wind(k.p, k.h, fx, F.cam.w); let q = wind(old, k.h, fx, F.cam.w - F.counts.w);
  o.pos = F.vp * vec4f(o.p, 1.); o.pos.z *= near; o.cur = (F.vp_nj * vec4f(o.p, 1.)).xyw; o.prv = (F.prev_vp * vec4f(q, 1.)).xyw; var vn = v.n.xyz; if ((id == 4u || id == 11u) && v.uv.x > 2.) { vn = oct_dec((v.uv - 4.) * .5 + .5); } o.n = select(xn(i, vn), k.n, card(id)); if (id == 25u) { o.n = bone_n(v, i.tint2 & 0xffffffu); } o.ao = v.n.w; o.c = vec4f(v.c.rgb * v.c.rgb, select(v.c.a, k.t, card(id))); o.m = v.m; o.uv = k.uv; o.id = id; o.inst = v.i; return o;
}
fn shadow_pos(v: VI) -> vec4f { let i = I[v.i]; let id = u32(v.m.w * 255. + .5); let k = place(v, i, id); var q = P * vec4f(wind(k.p, k.h, flexy(id, i), F.cam.w), 1.); q.z = min(q.z, 1.); return q; }
@vertex fn vs_shadow(v: VI) -> @builtin(position) vec4f { return shadow_pos(v); }
struct SO { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) @interpolate(flat) l: i32 }
@vertex fn vs_shadow_cut(v: VI) -> SO { let id = u32(v.m.w * 255. + .5); return SO(shadow_pos(v), place(v, I[v.i], id).uv, select(-1, i32(v.m.y * 255. + .5), id == 3u || card(id))); }
// Leaves are looked up at the detail the shadow map itself has: anything finer only costs memory traffic.
@fragment fn fs_shadow(v: SO) { let g = fwidth(v.uv) * vec2f(textureDimensions(t_fol)); let k = max(1., log2(max(max(g.x, g.y), 1e-6))); if (v.l >= 0 && textureSampleLevel(t_fol, s_edge, v.uv, v.l, k).a < .5) { discard; } }

struct G { @location(0) a: vec4f, @location(1) n: vec4f, @location(2) m: vec4f, @location(3) v: vec2f }
fn tint(u: u32) -> vec3f { let c = unpack4x8unorm(u).rgb; return c * c; }
fn enc_e(x: f32) -> f32 { return sqrt(sat(x / EMAX)); }
struct Tx { c: vec3f, h: f32, n: vec2f, r: f32, ao: f32 }
fn tex(uv: vec2f, l: i32, dx: vec2f, dy: vec2f) -> Tx { let a = textureSampleGrad(t_alb, s_rep, uv, l, dx, dy); let b = textureSampleGrad(t_nrm, s_rep, uv, l, dx, dy); return Tx(a.rgb * a.rgb, a.a, b.rg * 2. - 1., b.b, b.a); }
fn bumped(n: vec3f, t: vec3f, b: vec3f, d: vec2f, k: f32) -> vec3f { return normalize(n + (t * d.x + b * d.y) * k); }
fn tri(p: vec3f, n: vec3f, l: i32, sc: f32, dx: vec3f, dy: vec3f, k: f32) -> array<vec4f, 2> { // colour+rough, normal+ao
  let w0 = pow(abs(n), vec3f(5.)); let w = w0 / (w0.x + w0.y + w0.z); let x = tex(p.zy * sc, l, dx.zy * sc, dy.zy * sc); let y = tex(p.xz * sc, l, dx.xz * sc, dy.xz * sc); let z = tex(p.xy * sc, l, dx.xy * sc, dy.xy * sc);
  let d = vec3f(0., x.n.y, x.n.x) * w.x + vec3f(y.n.x, 0., y.n.y) * w.y + vec3f(z.n.x, z.n.y, 0.) * w.z; return array<vec4f, 2>(vec4f(x.c * w.x + y.c * w.y + z.c * w.z, x.r * w.x + y.r * w.y + z.r * w.z), vec4f(normalize(n + d * k), x.ao * w.x + y.ao * w.y + z.ao * w.z));
}
// One projection axis per pixel, chosen by noise; temporal filtering blends them. A third of the cost of true triplanar.
fn one(p: vec3f, n: vec3f, l: i32, sc: f32, dx: vec3f, dy: vec3f, k: f32, h: f32) -> array<vec4f, 2> {
  let w0 = pow(abs(n), vec3f(6.)); let w = w0 / (w0.x + w0.y + w0.z); var d: vec3f; var t: Tx;
  if (h < w.y) { t = tex(p.xz * sc, l, dx.xz * sc, dy.xz * sc); d = vec3f(t.n.x, 0., t.n.y); } else if (h < w.y + w.x) { t = tex(p.zy * sc * vec2f(1., -1.), l, dx.zy * sc * vec2f(1., -1.), dy.zy * sc * vec2f(1., -1.)); d = vec3f(0., -t.n.y, t.n.x); } else { t = tex(p.xy * sc * vec2f(1., -1.), l, dx.xy * sc * vec2f(1., -1.), dy.xy * sc * vec2f(1., -1.)); d = vec3f(t.n.x, -t.n.y, 0.); }
  return array<vec4f, 2>(vec4f(t.c, t.r), vec4f(normalize(n + d * k), t.ao));
}
// Scans carry their own colour; dividing by the average leaves just the detail for surfaces tinted elsewhere.
const MEAN = array<vec3f, 13>(vec3f(.245, .228, .216), vec3f(.236, .146, .082), vec3f(.433, .309, .204), vec3f(.262, .228, .158), vec3f(.139, .087, .051), vec3f(.299, .180, .055), vec3f(.172, .123, .025), vec3f(.073, .058, .026), vec3f(.213, .196, .168), vec3f(.297, .162, .073), vec3f(.175, .122, .050), vec3f(.069, .043, .015), vec3f(.15));
fn mean(l: i32) -> vec3f { var m = MEAN; return m[l]; }
fn detail(c: vec3f, l: i32) -> vec3f { return min(c / mean(l), vec3f(3.)); }
@fragment fn fs(v: VO) -> G { return shade(v); }
//%/// Layer 20: the edges of the triangle a pixel lies in, by how close it is to one of the sides. Tiny triangles fade to an even tone.
//%fn wired(g0: G, b: vec3f) -> G { var g = g0; if (abs(F.jitter.z - .20) > .004) { return g; } let w = max(fwidth(b), vec3f(1e-6)); let e = b / w; let near = min(e.x, min(e.y, e.z)); let big = smoothstep(.55, .12, max(w.x, max(w.y, w.z))); g.a = vec4f(vec3f(mix(.55, smoothstep(1.5, .5, near), big)), 1.); return g; }
@fragment fn fs_cut(v: VO) -> G {
  let h = ign(v.pos.xy, F.origin.w); let i = I[v.inst]; let ux = dpdx(v.uv); let uy = dpdy(v.uv);
  if (v.id == 3u || card(v.id)) {
    let a = textureSampleGrad(t_fol, s_edge, v.uv, i32(v.m.y * 255. + .5), ux, uy).a; if ((a - .5) / max(fwidth(a), .02) + .5 < h) { discard; }
    if (v.id == 19u && h >= v.c.a) { discard; }
  }
  let d = length(F.cam.xyz - v.p);
  if (i.flex < -.5) { let r = select(vec2f(540., 620.), vec2f(2050., 2330.), i.flex < -1.5); if (smoothstep(r.x, r.y, d) > h) { discard; } }
  else { let f = i.tint2 >> 24u; if (f != 255u) { if (f < 128u) { if (h >= f32(f) / 127.) { discard; } } else if (h < f32(f - 128u) / 126.) { discard; } } }
  return shade(v);
}
// Everything made of plain metal, plastic, rubber or painted wood: scanned grain, wear and dust fixed to the object itself.
struct Fine { c: vec3f, r: f32, n: vec3f, ao: f32 }
fn wear(i: Inst, p: vec3f, n: vec3f, c: vec3f, r: f32, me: f32, dx: vec3f, dy: vec3f, dist: f32, wet: f32) -> Fine {
  var o = Fine(c, r, n, 1.); let k = 1. - smoothstep(45., 90., dist); if (k <= 0.) { return o; } let s = inverseSqrt(max(dot(i.r0.xyz, i.r0.xyz), 1e-6)); let R = mat3x3f(i.r0.xyz * s, i.r1.xyz * s, i.r2.xyz * s); let q = R * (p - vec3f(i.r0.w, i.r1.w, i.r2.w)); let m = R * n; let a = abs(m); let ox = R * dx; let oy = R * dy;
  var u = q.xz; var ux = ox.xz; var uy = oy.xz; if (a.x > a.y && a.x > a.z) { u = q.zy; ux = ox.zy; uy = oy.zy; } else if (a.z > a.y) { u = q.xy; ux = ox.xy; uy = oy.xy; }
  let g = tex(u * .9, 3, ux * .9, uy * .9); let w = textureSampleGrad(t_noise, s_rep, u * .45, ux * .45, uy * .45); let f = textureSampleGrad(t_noise, s_rep, u * vec2f(2.6, 1.1), ux * vec2f(2.6, 1.1), uy * vec2f(2.6, 1.1)); let t1 = normalize(select(vec3f(0., n.z, -n.y), vec3f(-n.z, 0., n.x), abs(n.y) < .9) + 1e-5); let t2 = cross(n, t1); let met = step(.5, me);
  let grime = smoothstep(.50, .72, w.r * .6 + f.g * .4) * k; let dirt = grime * mix(.55, .30, met); o.c = mix(c * mix(vec3f(1.), min(detail(g.c, 3), vec3f(1.6)), .22 * k * (1. - met)), c * vec3f(.42, .37, .32), dirt * .55); o.r = clamp(mix(r * mix(1., mix(.72, 1.38, f.r), k * .8), max(r, .72), dirt * .5) * mix(1., .72, wet * sat(n.y)), .04, 1.);
  let bump = mix(.34, .10, met) * smoothstep(.05, .4, r) * k; o.n = normalize(n + (t1 * g.n.x + t2 * g.n.y) * bump + (t1 * (f.r - .5) + t2 * (f.b - .5)) * .05 * k * met); o.ao = mix(1., g.ao, .5 * k * (1. - met)); return o;
}
fn shade(v: VO) -> G {
  let i = I[v.inst]; let dx = dpdx(v.p) * F.fine.x; let dy = dpdy(v.p) * F.fine.x; let ux = dpdx(v.uv) * F.fine.x; let uy = dpdy(v.uv) * F.fine.x; let gx = dpdx(v.n); let gy = dpdy(v.n); let cam = F.cam.xyz - v.p; let dist = length(cam); let V = cam / dist;
  var n = normalize(v.n); var c = v.c.rgb; var r = v.m.x; var me = v.m.y; var e = 0.; var ao = v.ao; let id = v.id; var tr = 0.; var oid = id; var tilt = vec2f(0.);
  let seed = f32(i.tint2 & 0xffffu) / 65535.;
  let ap = v.p + vec3f(F.origin.x, 0., F.origin.z); let wet = F.weather.x; let night = F.weather.w; let up = sat(n.y);
  let hh = fract(ign(v.pos.xy, F.origin.w + 17.) + .5);
  if (id == 3u || card(id)) { // cut-out foliage: two-sided, translucent
    let l = i32(v.m.y * 255. + .5); let t = textureSampleGrad(t_fol, s_edge, v.uv, l, ux, uy).rgb; let q = textureSampleGrad(t_foln, s_edge, v.uv, l, ux, uy).rg * 2. - 1.; let lin = pow(t, vec3f(2.2)); me = 0.;
    if (id == 20u) {
      c = v.c.rgb * lum(lin) * select(13., 4.1, l == 12) * mix(.40, 1.12, 1. - v.uv.y) * mix(vec3f(1.), lin / max(lum(lin), 1e-3), .35); n = normalize(vec3f(0., 1., 0.) * 1.0 + n * (.45 * sign(dot(n, V)) + q.x * .3)); tr = .42; ao *= mix(.62, 1., 1. - v.uv.y); oid = 16u;
    } else if (id == 19u) {
      let r_ = vec3f(n.z, 0., -n.x) * select(1., -1., v.m.z > .5); c = lin * v.c.rgb * 1.35; n = normalize(r_ * q.x + vec3f(0., q.y, 0.) + n * sqrt(max(1. - dot(q, q), .05))); tr = .5; oid = 3u; ao *= mix(.75, 1., sat(1.4 - v.uv.y * 1.4));
    } else {
      if (dot(n, V) < 0.) { n = normalize(n + V * .7); } let e1 = normalize(dx * uy.y - dy * ux.y + 1e-6); let e2 = normalize(dy * ux.x - dx * uy.x + 1e-6); n = normalize(n + (e1 * q.x - e2 * q.y) * .55); c = lin * v.c.rgb * tint(i.tint) * 1.45; tr = .6; ao = mix(ao, 1., .38);
    }
    c *= .82 + .36 * textureSampleLevel(t_noise, s_rep, ap.xz / 64., 2.).g; r = mix(r, .35, wet * .6);
  } else if (dot(n, V) < -.12) { n = -n; }
  switch id {
    case 1u: { // asphalt: markings, wear, patches, puddles
      let hw = v.m.z * 16.; let l = v.uv.x; let s = v.uv.y; let big = textureSampleLevel(t_noise, s_rep, vec2f(l, s) / 32., 1.); let fine = textureSampleGrad(t_noise, s_rep, vec2f(l, s) / 8., ux / 8., uy / 8.); let t = tex(v.uv * .42, 0, ux * .42, uy * .42);
      let rt = normalize(cross(n, vec3f(dpdx(v.uv.x), 0., 0.) + dx)); let track = exp(-sq((abs(abs(l) - 2.6) - .85) * 1.6)); 
      // Close by, crushed stone shows in the bitumen; further off it blends into the even grey of the scan.
      let near_ = smoothstep(70., 25., dist); var st = Tx(vec3f(.15), .5, vec2f(0.), t.r, 1.); if (near_ > 0.) { st = tex(v.uv * .952, 12, ux * .952, uy * .952); }
      c = vec3f(.104, .101, .099) * detail(t.c, 0) * mix(vec3f(1.), detail(st.c, 12), .85 * near_) * mix(.72, 1.25, big.r) * mix(1., .80, track); r = clamp(t.r * mix(.80, .62, track), .3, 1.);
      let mott = textureSampleGrad(t_noise, s_rep, vec2f(l, s) / 2.9 + .13, ux / 2.9, uy / 2.9); let px_ = max(fwidth(l), fwidth(s) * .5);
      let cv = big.g + (mott.g - .5) * .05; let crack = smoothstep(1.6, .4, abs(cv - .5) / max(fwidth(cv), .004)) * min(1., .012 / max(px_, 1e-4)) * smoothstep(.48, .60, big.b) * smoothstep(70., 35., dist); c *= 1. - .75 * crack; 
      // Lanes are laid in strips, and the joints between them, like old cracks, are sealed with a wandering band of tar.
      let wob = (textureSampleLevel(t_noise, s_rep, vec2f(.37, s / 24.), 1.).r - .5) * .34 + (fine.r - .5) * .06; let aj = fwidth(l) * .7; let seam = max(smoothstep(.055 + aj, .055 - aj, abs(abs(l) - hw * .34 + wob)), .8 * smoothstep(.05 + fwidth(s), .05 - fwidth(s) * .5, abs(fract(s / 41. + .2) * 41. - 20.5 + (big.b - .5) * 1.2 + (fine.b - .5) * .2))) * smoothstep(120., 60., dist); c *= 1. - .72 * seam; r = mix(r, .34, seam);
      // Streets get dug up and mended: straight-edged repairs of fresher, closer asphalt with a sealed rim, and now and then an iron cover.
      let city_ = u32(v.c.a * 255. + .5) >= 2u; var mend = 0.; var rim = 0.; var iron = 0.; var relief = 0.;
      if (dist < 110.) { let ci = floor(s / 17.); let h1 = hash21(vec2f(ci, 3.7)); let h2 = hash21(vec2f(ci, 9.1)); let h3 = hash21(vec2f(ci, 21.3));
        if (h1 < select(.22, .62, city_)) { let q = abs(vec2f(l - (h2 - .5) * hw * 1.3, s - (ci + .5) * 17. - (h3 - .5) * 5.) + (fine.rg - .5) * .05) - vec2f(.45 + h3 * .85, 1.1 + h2 * 3.6); let e = max(q.x, q.y); let ea = max(px_, .006); mend = smoothstep(ea, -ea, e); rim = smoothstep(.03 + ea, .03 - ea, abs(e)) * min(1., .05 / ea); }
        if (city_) { let k = floor(s / 31.); let g = hash21(vec2f(k, 5.5)); let q = vec2f(l - select(-1., 1., g > .5) * (1.1 + g * 1.7), s - (k + .3 + .4 * g) * 31.); let d = length(q); let ea = max(px_, .004); if (d < .45) { iron = smoothstep(.33 + ea, .33 - ea, d); rim = max(rim, smoothstep(.035 + ea, .035 - ea, abs(d - .355))); let g2 = abs(fract(q * 14.) - .5); relief = mix(.5, smoothstep(.12, .30, min(g2.x, g2.y)), smoothstep(.03, .010, px_)) * smoothstep(.30, .27, abs(d - .02)); } } }
      c *= mix(1., .74, mend) * (1. - .7 * rim * smoothstep(110., 70., dist));
      let patch_ = smoothstep(.595, .60, textureSampleLevel(t_noise, s_rep, vec2f(l * .5, s) / 64. + .37, 0.).r); c *= mix(1., .62, patch_);
      let aa = max(fwidth(l), .004); let as_ = max(fwidth(s), .01); let edge = smoothstep(.075 + aa, .075 - aa * .2, abs(abs(l) - (hw - .62))); let style = u32(v.c.a * 255. + .5); var dash = 0.; var dc = vec3f(.72, .70, .64);
      if (style < 2u) { let q = abs(fract(s / 10.) - .5) * 10.; dash = smoothstep(.065 + aa, .065 - aa * .2, abs(l)) * smoothstep(2. + as_, 2. - as_, q); dc = vec3f(.72, .36, .05); } else { let q = abs(fract(s / 16.) - .5) * 16.; dash = smoothstep(.075 + aa, .075 - aa * .2, abs(abs(l) - 2.45)) * smoothstep(3. + as_, 3. - as_, q); }
      if (style == 3u) { // crossings and stop lines where side streets meet
        let z = fract(s / 160.) * 160.; let bar = smoothstep(.5 + aa * 1.1, .5 - aa * 1.1, abs(fract(l / .9) - .5) * 2.) * step(abs(l), hw - .5); let zone = smoothstep(.4, .4 + as_, z) * smoothstep(4.2, 4.2 - as_, z); let stop = smoothstep(155.6 - as_, 155.6, z) * smoothstep(156.05 + as_, 156.05, z) * step(abs(l), hw - .6);
        let keep = 1. - max(zone, smoothstep(156.05, 156.1, z)); dash = max(dash * keep, max(bar * zone, stop)); dc = vec3f(.72, .71, .68); }
      let wear = smoothstep(.30, .52, fine.g + t.h * .22); let mk = max(edge, dash) * mix(.35, 1., wear); c = mix(c, select(dc, vec3f(.70, .69, .65), edge > dash), mk * .92); r = mix(r, .55, mk * .7); c = mix(c, vec3f(.085, .080, .076) * (.6 + .9 * relief), iron); r = mix(r, .40, iron);
      let ng = n; n = bumped(n, vec3f(1., 0., 0.), vec3f(0., 0., 1.), t.n + st.n * .7 * near_, .8 * exp(-dist * .03)); ao *= mix(t.ao, 1., .4) * mix(1., st.ao, .6 * near_ * (1. - wet));
      let pool = F.fine.y; let w = sat(wet * 1.55 - .55 * (1. - big.g * .6 - .4 * t.h) - (1. - wet) * .28 * track) * v.m.y; var pud = 0.; if (w > .05 && pool > .01 && dist < 160.) { pud = smoothstep(-.015, .045 + dist * .0012, pool_at(l, s, hw, pool) + (big.g - .5) * .42 + (fine.r - .5) * .22) * smoothstep(0., .18, pool) * smoothstep(.05, .5, w) * smoothstep(160., 110., dist); } 
      // Wet asphalt is not a mirror: water lies between the stones while their tops stand out of it, each tipped its own way. The even surface
      // carries the broad reflection; the lean of every stone travels along separately and breaks that reflection up at full sharpness.
      let hh_ = mix(t.h, st.h, near_); let lean = t.n * .6 + st.n * 1.6 * near_; let pit = t.ao * mix(1., st.ao, near_);
      // Water gathers in blots a hand to a metre across with crisp outlines, and the tops between them drain: that, more than the grain, is what
      // the eye reads as wet asphalt at speed. Wheels press the water out of their tracks.
      let grit = textureSampleGrad(t_noise, s_rep, vec2f(l * .8 + s * .6, s * .8 - l * .6) / .41, vec2f(ux.x * .8 + ux.y * .6, ux.y * .8 - ux.x * .6) / .41, vec2f(uy.x * .8 + uy.y * .6, uy.y * .8 - uy.x * .6) / .41); let coarse = mix(.62, smoothstep(.36, .64, grit.r * .6 + grit.g * .4), mix(.30, 1., smoothstep(.004, .014, px_))); // coarse grit stands in for the stones once they are smaller than a pixel
      let film = big.g * .22 + big.r * .14 + mott.r * .30 + mott.b * .12 + fine.b * .12 + grit.g * .10 - .07 * track + .05 * mend; let damp = smoothstep(.455, .545, film + (hh_ - .5) * -.16);
      let dry_top = smoothstep(.30, .70, hh_) * mix(1., .45, damp);
      { let T = normalize(dx * uy.y - dy * ux.y + 1e-6); let B = normalize(dy * ux.x - dx * uy.x + 1e-6); let q = (T * lean.x + B * lean.y) * sign(ux.x * uy.y - ux.y * uy.x + 1e-9); tilt = q.xz * w * (1. - pud) * (1. - .85 * seam) * mix(.35, 1., dry_top) * smoothstep(90., 20., dist); }
      ao *= mix(1., mix(1., pit, .75) * mix(.86, 1., smoothstep(.15, .5, hh_)) * mix(.70, 1., damp) * mix(mix(.62, .86, damp), 1., coarse) * (1. - .65 * crack) * mix(1., .55 + .6 * relief, iron), w * (1. - pud)); c *= mix(1., mix(.30, .56, dry_top) * mix(1.15, .85, damp), w); r = mix(mix(r, mix(mix(.36, .27, coarse), mix(.17, .11, coarse), damp), w), .035, pud); n = normalize(mix(n, ng, max(pud * .995, w * .97)));
      if (pud > .02 && dist < 60.) { // the wind draws faint ripples across it, and a passing car leaves a wake that dies away behind it
        let ab = ap.xz; let rp = textureSampleLevel(t_noise, s_rep, ab / 5.3 + F.cam.w * vec2f(.031, .023), 0.).rg + textureSampleLevel(t_noise, s_rep, ab / 2.1 - F.cam.w * vec2f(.05, .037), 0.).gr - 1.; var rq = rp * .016;
        let cd = v.p.xz - F.car.xz; let cf = normalize(F.car_fwd.xz + vec2f(1e-5, 0.)); let be = -dot(cd, cf); let la = dot(cd, vec2f(-cf.y, cf.x)); let wk = smoothstep(-2.6, -.8, be) * exp(-max(be, 0.) * .11) * smoothstep(3.6, .7, abs(la)) * sat(F.car_misc.x / 12.);
        if (wk > .01) { rq += (vec2f(-cf.y, cf.x) * sign(la) * sin(abs(la) * 9. - F.cam.w * 17. + be * 1.6) + cf * sin(be * 5.3 + la * 3.1 + F.cam.w * 11.)) * wk * .055 + rp * wk * .14; }
        n = normalize(n + vec3f(rq.x, 0., rq.y) * pud * smoothstep(60., 25., dist)); }
      me = w * mix(.35, 1., pud);
      if (w > .3 && F.weather.y > .05 && dist < 34.) { let g = ap.xz * 2.6; let ci = floor(g); let ph = fract(F.cam.w * 1.4 + hash21(ci)); let dd = fract(g) - .5; let q = length(dd); n = normalize(n + vec3f(dd.x, 0., dd.y) / (q + .01) * sin((q - ph * .5) * 42.) * smoothstep(.09, .0, abs(q - ph * .5)) * (1. - ph) * .30 * max(pud, w * .30)); let hop = smoothstep(.055, .0, q) * smoothstep(.16, .0, ph) * F.weather.y; c += .30 * hop; r = mix(r, .5, hop); }
    }
    case 2u: { // terrain: scanned ground by region and slope, one lookup per layer
      let mac = textureSampleLevel(t_noise, s_rep, ap.xz / 128., 1.); let big = textureSampleLevel(t_noise, s_rep, ap.xz / 900. + .3, 0.); let nz = textureSampleGrad(t_noise, s_rep, ap.xz / 16., dx.xz / 16., dy.xz / 16.); let h2 = fract(hh * 7.13 + .31); let h3 = fract(hh * 3.77 + .73);
      if (me > h3) { let g = one(ap, n, 3, .22, dx, dy, .6, hh); c = detail(g[0].rgb, 3) * vec3f(.052, .054, .060); n = g[1].xyz; r = mix(.7, .12, wet * smoothstep(.4, .55, mac.r)); ao = g[1].w; }
      else {
        let pass_ = v.c.g / max(v.c.r + v.c.g, .01) > h2; let coarse = smoothstep(30., 260., dist) > h3; let cover = nz.r * .5 + mac.g * .5;
        // Grass or leaf litter, breaking up into stony turf in patches.
        let patchy = smoothstep(.46, .56, cover + .25 * (big.r - .5)); var l = 2; var sc = .30; var k = vec3f(.80, .80, .60); if (pass_) { l = 5; sc = .42; k = vec3f(.52, .50, .50); }
        if (patchy > h3 || coarse) { l = 6; sc = .11; k = select(vec3f(1.85, 1.75, 2.7), vec3f(.75, .95, .9), pass_); } if (coarse) { sc = .028; }
        let hue = mix(vec3f(.80, .98, .72), vec3f(1.22, 1.02, .82), smoothstep(.35, .65, mac.g)); let far_ = select(.9, .62, pass_ && v.m.x < .5);
        let g = one(ap, n, l, sc, dx, dy, .9, hh); c = g[0].rgb * k * hue * far_ * mix(.75, 1.25, big.g); r = g[0].w; ao = g[1].w; var nn = g[1].xyz;
        let st = smoothstep(.80, .62, n.y + (nz.r - .5) * .30); let beach = smoothstep(3.6, 1.4, v.p.y + nz.r * 1.5) * (1. - st);
        if (max(st, beach) > h2) { let bl = beach > h2; let rl = select(select(1, 10, coarse), 9, bl); let q = one(ap, n, rl, select(select(.13, .035, coarse), .3, bl), dx, dy, 1.2, hh); let lc = lum(q[0].rgb);
          c = select(mix(q[0].rgb, vec3f(lc), select(.30, .72, pass_)) * vec3f(1.12, 1.10, 1.08), mix(q[0].rgb, vec3f(lc), .45) * 1.15, bl); nn = q[1].xyz; r = q[0].w; ao = q[1].w; if (v.p.y < .9 && bl) { c *= .5; r = .3; } }
        n = nn; c *= mix(1., .55, wet); r = mix(r, max(r * .82, .50), wet); }
      me = 0.; oid = 2u;
    }
    case 4u: { let k = tint(i.tint); let fl = i.flex; let fk = textureSampleGrad(t_noise, s_rep, v.uv + v.p.xz * 0. + vec2f(dot(v.p, vec3f(3.1, 1.7, 2.3)), 0.) * 0., ux, uy).a; c = c * k; me = .78 * fl; r = .36 + .03 * fk; oid = 4u; { let s = inverseSqrt(max(dot(i.r0.xyz, i.r0.xyz), 1e-6)); let q = (mat3x3f(i.r0.xyz, i.r1.xyz, i.r2.xyz) * (v.p - vec3f(i.r0.w, i.r1.w, i.r2.w))) * s; let w = textureSampleLevel(t_noise, s_rep, q.xy * .16 + q.z * .07, 4.5); let film = smoothstep(.62, .16, q.y + (w.r - .5) * .35) * (.35 + .65 * w.g) * .10 * (1. - .7 * wet); c = mix(c, vec3f(.17, .145, .115), film); r = mix(r, .75, film); me *= 1. - film; if (F.weather.y > .02 && dist < 14.) { let M = mat3x3f(i.r0.xyz, i.r1.xyz, i.r2.xyz) * s; let wd = rained(q, M * n, max(length(dx), length(dy)) / F.fine.x); if (wd.w > 0.) { n = normalize(n + (wd.xyz * M) * wd.w * .62); c *= 1. - .22 * wd.w; } } } }
    case 5u: { // facades: four kinds of building, rooms with depth behind the glass
      let kind = u32(seed * 3.999); let uv = v.uv; let T = normalize(cross(vec3f(0., 1., 0.), n)); let s2 = hash11(seed * 311. + 3.);
      var cs = vec2f(1.6, 3.4); var f0 = vec2f(.03, .06); var f1 = vec2f(.03, .30); var group = 5.; var chance_ = .34; var paint = mix(vec3f(.16, .16, .17), vec3f(.30, .28, .25), s2);
      switch kind { case 0u: { group = 3. + floor(s2 * 4.); } case 1u: { cs = vec2f(2.9, 3.1); f0 = vec2f(.22, .14); f1 = vec2f(.22, .26); group = 1.; chance_ = .36; paint = mix(vec3f(.34, .29, .24), vec3f(.22, .20, .20), s2); } case 2u: { cs = vec2f(1.45, 3.7); f0 = vec2f(.022, .015); f1 = vec2f(.022, .20); group = 7.; chance_ = .30; paint = vec3f(.05, .06, .07); } default: { cs = vec2f(3.4, 3.3); f0 = vec2f(.16, .05); f1 = vec2f(.16, .12); group = 2.; paint = mix(vec3f(.40, .38, .35), vec3f(.20, .22, .25), s2); } }
      let g = uv / cs; let ci = floor(g); let f = fract(g); let gw = fwidth(g); let fade = sat(1.25 - max(gw.x, gw.y) * 1.5); let e0 = smoothstep(f0 - gw, f0 + gw, f); let e1 = smoothstep(f1 - gw, f1 + gw, 1. - f); let gl = e0.x * e0.y * e1.x * e1.y; let area = (1. - f0.x - f1.x) * (1. - f0.y - f1.y);
      let room_ = vec2f(floor((ci.x + floor(hash11(ci.y + seed * 53.) * group)) / group), ci.y) + seed * 91.; let sd = hash21(room_); let floor_on = hash21(vec2f(ci.y * 1.7, seed * 57.)); let on = step(1. - chance_ * mix(.35, 1.5, floor_on) * mix(.10, 1., smoothstep(.12, .62, night)), sd); let br = mix(.22, 1.25, sq(hash21(room_ + 5.1)));
      let d = vec3f(dot(-V, T), -V.y, max(dot(V, n), .06)); let ro = vec3f((f - .5) * cs, 0.); let hx = cs.x * mix(.5, .5 * group, .6); let bx = vec3f(hx, cs.y * .5, 5.5); let tx = (sign(d.x) * bx.x - ro.x) / d.x; let ty = (sign(d.y) * bx.y - ro.y) / d.y; let tz = bx.z / d.z; let tt = min(tx, min(ty, tz)); let h = ro + d * tt;
      var room = vec3f(.5); if (ty == tt) { room = vec3f(select(.28, .85, d.y > 0.)); if (d.y > 0. && kind != 1u) { room += 2.2 * smoothstep(.16, .10, abs(fract(h.z * .55) - .5)) * step(abs(h.x), hx * .8); } } else if (tz == tt) { room = vec3f(.55) * (.55 + .45 * step(.45, hash21(floor(h.xy * vec2f(1.1, .9)) + ci))); }
      let blind = kind != 2u && hash21(ci + 77. + seed) > .55; let bl = select(0., smoothstep(-.01, .01, f.y - 1. + f1.y + (1. - f1.y - f0.y) * hash21(ci + 31.)), blind); room = mix(room * (.45 + .75 * exp(-h.z * .22)), vec3f(.62, .58, .52), bl);
      let warm = select(mix(vec3f(1., .90, .74), vec3f(.80, .92, 1.), step(.62, hash21(room_ + 7.))), mix(vec3f(1., .62, .30), vec3f(1., .82, .58), hash21(room_ + 9.)), kind == 1u || kind == 3u); let lit = room * warm * br * on; let far = warm * .50 * br * on; let wn = mix(far * area, lit * gl, fade); let cov = mix(area, gl, fade); let eL = max(max(wn.x, wn.y), wn.z);
      let streak = textureSampleLevel(t_noise, s_rep, vec2f(uv.x / 6., uv.y / 90.) + seed, 1.).r; let cc = tex(uv * .16, 3, ux * .16, uy * .16); let wall = paint * detail(cc.c, 3) * mix(.62, 1.12, streak);
      if (eL * mix(.5, 1., night) > .012 && cov > .1) { c = wn / max(eL, 1e-3); e = eL * i.glow * mix(.35, 1.9, night); r = .07; } else { c = mix(wall, vec3f(.014, .018, .022), cov); r = mix(.72, .045, cov); n = normalize(n + (hash21(ci + seed * 17.) - .5) * .012 * cov * T); }
      if (me > .5) { c = wall * mix(.8, 1.15, s2) * 1.25; e = 0.; r = .78; n = normalize(v.n); } me = 0.;
    }
    case 7u, 8u, 9u: { // concrete, stone, bark. Metal byte on stone picks another scan (walls, gravel).
      let l = select(select(4, select(1, i32(me * 255. + .5), me > 0.), id == 8u), 3, id == 7u); let raw = id == 8u && me <= 0.; let sc = select(select(.9, .5, id == 8u), .28, id == 7u); var g: array<vec4f, 2>;
      if (l == 8) { let t = tex(v.uv.yx * vec2f(.55, -.55), 8, ux.yx * vec2f(.55, -.55), uy.yx * vec2f(.55, -.55)); let T = normalize(cross(vec3f(0., 1., 0.), n) + 1e-4); g = array<vec4f, 2>(vec4f(t.c, t.r), vec4f(normalize(n + T * t.n.x + vec3f(0., t.n.y, 0.)), t.ao)); } else { g = one(ap, n, l, sc, dx, dy, 1., hh); }
      let lc = lum(g[0].rgb); if (raw) { c = mix(g[0].rgb, vec3f(lc), .45) * 1.45 * tint(i.tint) * mix(.8, 1.1, v.c.r); } else { c = c * detail(g[0].rgb, l) * tint(i.tint); } me = 0.;
      var rr = g[0].w; n = g[1].xyz; ao *= g[1].w;
      if (id == 7u && v.m.y > .2) { // glazed wall tiles, or paving slabs when lying flat
        let flat_ = up > .5; let T = normalize(cross(vec3f(0., 1., 0.), normalize(v.n)) + 1e-4); var q = vec2f(dot(ap, T), v.p.y); var sz = vec2f(.235, .078); if (flat_) { q = v.uv; sz = vec2f(.40, .40); }
        var g2 = q / sz; g2.x += .5 * floor(g2.y) * select(1., 0., flat_); let fw = fwidth(g2); let fa = sat(1.4 - max(fw.x, fw.y) * 1.6); let ed = abs(fract(g2) - .5) * 2.; let j = select(vec2f(.94, .84), vec2f(.965), flat_); let gr = max(smoothstep(j.x, j.x + .05 + fw.x, ed.x), smoothstep(j.y, j.y + .10 + fw.y, ed.y)) * fa; let v0 = hash21(floor(g2));
        c *= mix(1., mix(.80, 1.12, v0), fa) * mix(1., .48, gr); rr = mix(select(.24, .62, flat_), .85, max(gr, smoothstep(.45, .7, rr) * .3)); n = normalize(mix(normalize(v.n), n, .35) + T * (v0 - .5) * .02 * fa); }
      r = mix(rr, rr * .5, wet * up); c *= mix(1., .62, wet); if (id == 8u && l == 1) { let moss = smoothstep(.55, .8, n.y) * smoothstep(.45, .6, textureSampleLevel(t_noise, s_rep, ap.xz / 16., 0.).g); c = mix(c, vec3f(.075, .085, .028), moss * .5); } }
    case 10u: { c = c * tint(i.tint); let thin = select(1., v.uv.x, v.uv.y > 8.); e = v.m.z * i.glow * mix(5., 11., night) * thin; let mx = max(max(c.r, c.g), c.b); c = c / max(mx, 1e-3) * .98 + .02; }
    case 12u: { // Running lights glow all the time; brake elements (metal flag) stay dark until the pedal goes down.
      let b = unpack4x8unorm(i.tint).a; let on = smoothstep(.55, .9, b); e = v.m.z * select(mix(4. * b + .4, 9., on), mix(.10, 34., on), me > .5); me = 0.; c = mix(vec3f(.9, .05, .02), vec3f(1., .13, .05), on); }
    case 13u: { e = v.m.z * 26. * i.glow; c = mix(vec3f(.10, .11, .12), c, sat(i.glow * 3.)); r = .05; }
    case 25u: { // the driver: folds, seams and prints from their own pages; helmet and carbon are lacquered, the visor is a mirror
      let kind = u32(v.m.y * 255. + .5); let t = tex(v.uv, 13 + i32(v.m.x * 255. + .5), ux, uy); c = mix(t.c, t.c * 1.25 * tint(i.tint), t.h); r = max(t.r, .04); me = 0.; ao *= t.ao;
      var d = t.n - .004; if (kind == 1u || kind == 2u) { d = sign(d) * max(abs(d) - .035, vec2f(0.)); }
      let s = sign(ux.x * uy.y - ux.y * uy.x); let e1 = (dx * uy.y - dy * ux.y) * s; let e2 = (dy * ux.x - dx * uy.x) * s; let l1 = length(e1); let l2 = length(e2); if (l1 > 0. && l2 > 0.) { n = normalize(n + e1 / l1 * d.x + e2 / l2 * d.y); }
      if (kind == 1u) { oid = 4u; } if (kind == 2u) { oid = 11u; } if (kind == 3u) { me = 1.; } }
    case 14u: { c = tint(i.tint2); let s = inverseSqrt(max(dot(i.r0.xyz, i.r0.xyz), 1e-6)); let q = (mat3x3f(i.r0.xyz, i.r1.xyz, i.r2.xyz) * (v.p - vec3f(i.r0.w, i.r1.w, i.r2.w))) * s; let w = textureSampleGrad(t_noise, s_rep, q.xy * 2.1, dx.xy * 2.1, dy.xy * 2.1); let d = smoothstep(.45, .75, w.g) * .30; c = mix(c, vec3f(.07, .06, .05), d); r = mix(r * mix(.8, 1.3, w.r), .7, d); }
    case 15u: { e = v.m.z * i.glow * mix(.5, 6.5, night); if (i.glow > 1.4) { e *= 2.5; } if (me > .5) { e = v.m.z * 9. * i.glow; } me = 0.; let q = tint(i.tint); c *= max(q, vec3f(.05)); }
    case 17u: { // billboard: abstract animated sunset loop
      let q = floor(v.uv * vec2f(96., 56.)) / vec2f(96., 56.); let t = F.cam.w * .15 + seed * 40.; let s = length((q - vec2f(.5, .45 + .12 * sin(t))) * vec2f(1.7, 1.)); let k = tint(i.tint); var a = mix(k, vec3f(.05, .02, .15), q.y); a += vec3f(1., .5, .2) * smoothstep(.22, .20, s) * step(.12, fract(q.y * 14. + t) + (.5 - q.y)); a += k * smoothstep(.02, .0, abs(q.y - .25 - .1 * sin(q.x * 9. + t * 6.))); let px = fract(v.uv * vec2f(96., 56.)) - .5; a *= mix(1., smoothstep(.5, .3, length(px)) * 1.5, exp(-dist * .05)); let m = max(max(a.r, a.g), max(a.b, 1e-3)); c = a / m; e = m * 5.; }
    case 21u: { // signs, posters, vending machines and screens: one cell of an artwork page, chosen by the spot in the world
      let page = i32(v.m.y * 255. + .5); let sl = floor(v.uv); let f = clamp(v.uv - sl, vec2f(.004), vec2f(.996)); var pick = hash21(sl * vec2f(7.31, 3.7) + seed * vec2f(191.7, 53.3)); var gr = vec2f(8., 2.); var lay = 0; var cnt = 16.; var off = 0.;
      switch page { case 1: { gr = vec2f(2., 8.); lay = 1; } case 2: { gr = vec2f(4.); lay = 2; cnt = 8.; } case 3: { gr = vec2f(4., 2.); lay = 2; cnt = 4.; off = 4.; } case 4: { gr = vec2f(2.); lay = 4; cnt = 4.; let t = F.cam.w / 7. + seed * 9.; pick = hash21(vec2f(floor(t), seed * 77.)); } default: {} }
      let k = min(floor(pick * cnt), cnt - 1.) + off; let at = (vec2f(k % gr.x, floor(k / gr.x)) + vec2f(f.x, 1. - f.y)) / gr; let t = textureSampleGrad(t_city, s_edge, at, lay, ux / gr, uy / gr).rgb; c = pow(t, vec3f(2.2)); me = 0.; r = .22; oid = 0u;
      e = v.m.z * i.glow * mix(1.1, 4.2, night) * mix(1., 2.1, sat(max(c.r, max(c.g, c.b)) * 1.4 - lum(c)));
      if (page == 4) { let px = fract(f * vec2f(150.)) - .5; let nr = exp(-dist * .06); c *= mix(vec3f(1.), vec3f(1.5) * smoothstep(.52, .30, length(px)), nr); e *= 1.15; }
    }
    case 22u: { // glass with a room behind it. Shops are projected from a picture of the interior, so shelves and counters shift with the view.
      let code = i32(v.m.y * 255. + .5); let sl = floor(v.uv); let f = v.uv - sl; let T = normalize(cross(vec3f(0., 1., 0.), n)); let d = vec3f(dot(-V, T), -V.y, max(dot(V, n), .05)); me = 0.; r = .05; oid = 0u;
      let shop = code > 0; let bx = select(vec3f(1.6, 2.6, 3.6), vec3f(2.5, 2.8, 6.), shop); let ro = vec2f((f.x - .5) * 2. * bx.x, f.y * bx.y); let tx = (sign(d.x) * bx.x - ro.x) / d.x; let ty = (select(0., bx.y, d.y > 0.) - ro.y) / d.y; let tz = bx.z / d.z; let tt = min(tx, min(abs(ty), tz)); let h = vec3f(ro, 0.) + d * tt;
      if (shop) {
        var k = f32(code - 1); if (code == 255) { k = floor(hash11(seed * 713. + 3.) * 7.99); } let w = 1. / (h.z + 4.); let uv = clamp(vec2f(.5 + h.x * w / 1.4, .5 - (h.y - 1.4) * w / .7), vec2f(.006), vec2f(.994)); let at = (vec2f(k % 2., floor(k / 2.)) + uv) / vec2f(2., 4.);
        c = pow(textureSampleGrad(t_city, s_edge, at, 3, ux * vec2f(.35, .18), uy * vec2f(.35, .18)).rgb, vec3f(2.2)) + .004; e = v.m.z * i.glow * mix(1.0, 3.4, night);
      } else {
        let hs = hash21(sl + seed * vec2f(311., 97.)); let h2 = hash21(sl * 1.7 + seed * 53. + 4.); let on = step(1. - mix(.34, .62, night), hs); let warm = mix(vec3f(1., .66, .36), vec3f(.84, .93, 1.), step(.72, h2)); let br = mix(.18, 1., sq(hash21(sl + 9.1 + seed)));
        var room = .42; if (tt == abs(ty)) { room = select(.22, .95, d.y > 0.) + select(0., 1.6, d.y > 0.) * smoothstep(.5, .42, length(h.xz - vec2f(0., 1.8))); } else if (tt == tz) { room = .50 * (.6 + .4 * step(.5, hash21(floor(h.xy * 1.3) + sl))); }
        room *= .35 + .75 * exp(-h.z * .25); let cw = .5 - .5 * hash21(sl + 21. + seed); let drape = smoothstep(cw - .01, cw + .01, abs(f.x - .5)) * step(.35, h2); let fold = .55 + .25 * sin(f.x * 70. + h2 * 9.) + .1 * sin(f.x * 171.);
        let lit_ = mix(room, fold * .6, drape) * on * br; if (lit_ > .015) { c = warm; e = lit_ * v.m.z * i.glow * mix(.4, 2.6, night); } else { c = mix(vec3f(.012, .015, .019), vec3f(.10, .095, .085) * fold, drape * .7); r = mix(.045, .3, drape * .5); }
        n = normalize(n + (h2 - .5) * .010 * T);
      }
    }
    case 18u: { // tunnel: precast vault rings, tiled walls. uv = distance along the section (walls: height above the walkway), distance along the road.
      let q = v.uv; let det = sign(ux.x * uy.y - uy.x * ux.y); let Tu = normalize((dx * uy.y - dy * ux.y) * det + vec3f(1e-6, 0., 0.)); let Ts = normalize((dy * ux.x - dx * uy.x) * det + vec3f(0., 0., 1e-6)); let n0 = n;
      let soot = textureSampleLevel(t_noise, s_rep, vec2f(q.x / 14., q.y / 48.), 1.); let run_ = textureSampleLevel(t_noise, s_rep, vec2f(q.y / 9., q.x / 70.), .5); let g = tex(q * .28, 3, ux * .28, uy * .28);
      if (v.m.y > 0.) {
        // Glazed tiles 32 by 10 cm in running bond, a coloured course at hip height, steel-edged panels every eight metres.
        let gq = vec2f(q.y / .32 + .5 * floor(q.x / .10), q.x / .10); let cell = floor(gq); let f = fract(gq); let w = fwidth(vec2f(q.y / .32, q.x / .10)); let near = sat(1.35 - max(w.x, w.y) * 1.8); let h1 = hash21(cell); let h2 = hash21(cell + 71.);
        let d = min(f, 1. - f) * vec2f(.32, .10); let gw = w * vec2f(.32, .10); let j2 = 1. - smoothstep(vec2f(.0022), vec2f(.0022) + max(gw, vec2f(.0022)), d); let joint = max(j2.x, j2.y) * near; let row = cell.y; let band = step(8.5, row) * step(row, 11.5); let thin = step(12.5, row) * step(row, 13.5);
        c = v.c.rgb * mix(1., .86 + .24 * h1, near); c = mix(c, vec3f(.62, .20, .030) * (.8 + .4 * h1), band); c = mix(c, vec3f(.085, .030, .016), thin);
        let pan = abs(fract(q.y / 8.) - .5) * 8.; let pj = smoothstep(3.985 - w.x * .32, 3.985, pan) * min(1., .05 / max(w.x * .32, .001)); let film = smoothstep(.40, .72, run_.r) * .45 + smoothstep(.55, .0, q.x) * .55 + smoothstep(.5, .75, soot.g) * .2;
        c *= mix(1., .40, joint); c = mix(c, c * vec3f(.40, .36, .31) + .004, sat(film) * .8); c = mix(c, vec3f(.05), pj); r = mix(mix(.13, .42, sat(film) + .12 * h2), .85, max(joint, pj)); r = mix(r, mix(r, .32, .7), 1. - near);
        let s2 = sign(f - .5) * j2; n = normalize(n0 + (Tu * ((h1 - .5) * .020 + s2.y * .35) + Ts * ((h2 - .5) * .020 + s2.x * .35)) * near);
        // The line under the ledge grazes the wall: what a glossy strip of light does to tiles right below it.
        let dy_ = max(2.87 - q.x, .0); let wash = .085 * dy_ / (dy_ * dy_ + .012) * smoothstep(2.90, 2.86, q.x) * exp(-dy_ * .55); c = mix(c, c * vec3f(1.12, .92, .66), sat(wash * 1.2)); e = wash * 2.4;
      } else {
        // Segments two metres wide, joints staggered from ring to ring, bolt pockets in the corners, soot thickest at the crown.
        let ring = floor(q.y / 2.); let gq = vec2f(q.x / 2.7 + .5 * (ring - 2. * floor(ring * .5)), q.y / 2.); let cell = floor(gq); let f = fract(gq); let sz = vec2f(2.7, 2.); let w = fwidth(q); let d = min(f, 1. - f) * sz; let near = sat(1.3 - max(w.x, w.y) * 6.); let h1 = hash21(cell + 13.);
        let jw = vec2f(.011, .014); let j2 = 1. - smoothstep(jw, jw + max(w, vec2f(.007)), d); let j2f = j2 * min(vec2f(1.), jw * 2. / max(w, jw)); let joint = max(j2f.x, j2f.y);
        let bp = abs(vec2f(abs(f.x - .5) * 2.7 - .92, d.y - .19)); let pocket = smoothstep(.0, -.012 - w.y, max(bp.x - .085, bp.y - .05)) * near; let pin = smoothstep(.030, .022, length(vec2f(abs(f.x - .5) * 2.7 - .92, d.y - .19))) * pocket;
        c = v.c.rgb * detail(g.c, 3) * (.86 + .26 * h1); let leak = smoothstep(.12, .0, d.y) * smoothstep(.55, .72, run_.g) + smoothstep(.62, .78, run_.b) * .4; let crown = sat(abs(n0.y)); c *= mix(1., .52, crown * smoothstep(.25, .65, soot.r)); c = mix(c, c * vec3f(.45, .40, .34), leak * .6);
        c *= mix(1., .22, joint); c = mix(c, c * .30, pocket); c = mix(c, vec3f(.16), pin); r = mix(clamp(g.r, .55, .95), .4, pin);
        let s2 = sign(f - .5) * j2 * near; n = normalize(n0 + Tu * (g.n.x * .55 + s2.x * .55) + Ts * (g.n.y * .55 + s2.y * .55)); ao *= mix(1., .45, max(joint, pocket * .8)) * mix(1., g.ao, .6);
      }
      me = 0.; oid = 7u; }
    case 24u: { // power-floated concrete under a clear coat: cloudy, sawn into slabs, a painted bay under every car, years of tyres
      let q = v.uv; let big = textureSampleLevel(t_noise, s_rep, q / 13. + .2, 1.); let mid = textureSampleGrad(t_noise, s_rep, q / 3.1, ux / 3.1, uy / 3.1); let fine = textureSampleGrad(t_noise, s_rep, q / .61, ux / .61, uy / .61); let w = fwidth(q);
      let cloud = big.r * .5 + mid.g * .35 + fine.r * .15; c = vec3f(.068, .066, .064) * mix(.55, 1.45, cloud) * mix(.92, 1.08, fine.b); r = mix(.07, .15, smoothstep(.40, .62, mid.g * .6 + big.g * .4));
      let bay = (fract(q.y / 8.5) - .5) * 8.5; let cut = vec2f(abs(fract(q.x / 4.25 + .5) - .5) * 4.25, abs(abs(bay) - 4.25)); let jw = .004; let j2 = smoothstep(jw + w, vec2f(jw), cut) * min(vec2f(1.), 2. * jw / max(w, vec2f(1e-5))); let joint = max(j2.x, j2.y); c *= 1. - .75 * joint; r = mix(r, .7, joint);
      let b = abs(vec2f(q.x, bay)); let e = b - vec2f(2.75, 1.42); let line = smoothstep(.05 + w.x + w.y, .05, abs(max(e.x, e.y))) * step(.9, max(step(1.55, b.x), step(e.x, -1.2) * 0.)); let worn = smoothstep(.30, .46, fine.g + mid.r * .25); c = mix(c, vec3f(.62, .60, .55), line * mix(.45, .95, worn)); r = mix(r, .26, line * .7);
      let tr2 = exp(-sq((b.y - .82) * 7.5)) * smoothstep(-1., 3., q.x) * smoothstep(.35, .6, big.b + mid.g * .3); c *= 1. - .45 * tr2; r = mix(r, .30, tr2 * .6);
      let spill = smoothstep(.60, .66, mid.r) * smoothstep(.52, .60, big.g) * .5; c *= 1. - .5 * spill; oid = 1u; me = .55; }
    default: { if (id == 0u) { c *= tint(i.tint); } if (id == 11u) { r = .03; }
      if (id == 0u && r < .06 && n.y > .8) { // standing water and oil lie on the road and mirror like it
        let water = r < .035; oid = 1u; me = 1.; r = select(.09, .035, water); c = select(vec3f(.006, .005, .006), vec3f(.020, .020, .018), water); n = normalize(mix(n, vec3f(0., 1., 0.), .9)); let b = textureSampleLevel(t_noise, s_rep, ap.xz / 5. + F.cam.w * .02, 1.).rg - .5; n = normalize(n + vec3f(b.x, 0., b.y) * select(.10, .035, water));
        if (!water) { let f = textureSampleLevel(t_noise, s_rep, ap.xz / 3., 1.).b * 9. + dot(n, V) * 5.; c += (.5 + .5 * cos(vec3f(0., 2.1, 4.2) + f)) * .035; }
        else if (F.weather.y > .05 && dist < 40.) { let g = ap.xz * 2.4; let ci = floor(g); let ph = fract(F.cam.w * 1.4 + hash21(ci)); let dd = fract(g) - .5; let q = length(dd); n = normalize(n + vec3f(dd.x, 0., dd.y) / (q + .01) * sin((q - ph * .5) * 42.) * smoothstep(.09, .0, abs(q - ph * .5)) * (1. - ph) * .30); }
      } else if (id == 0u) { let w = wear(i, v.p, n, c, r, me, dx, dy, dist, wet); c = w.c; r = w.r; n = w.n; ao *= w.ao; } }
  }
  if (v.p.y < 1.1 && id != 6u && tr <= 0.) { // the water's edge, and everything below it seen through the water
    let t = F.cam.w; let n1 = textureSampleLevel(t_noise, s_rep, ap.xz / 23. + ap.y * .05, 1.); let sea_ = sat(F.cube_at[0].w); let y = v.p.y + (n1.r - .5) * .5 * sea_; let swash = .16 * sea_ * sin(t * .8 + n1.g * 9.);
    let wetline = smoothstep(.75, .35, y - swash); c *= mix(1., .42, wetline); r = mix(r, .22, wetline * .8);
    let dp = max(-v.p.y, 0.); let mu = sqrt(1. - (1. - sq(sat(V.y))) / 1.77); let urban = 1. - smoothstep(.12, .35, F.cube_at[0].w); let ab = mix(vec3f(.40, .085, .070), vec3f(.95, .62, .80), urban); let far = mix(DEEP, vec3f(.010, .020, .017), urban); let tr_ = exp(-ab * dp * (1. / mu + 1.15)); c = mix(far, c, tr_);
    let lace = textureSampleGrad(t_noise, s_rep, ap.xz / 3.1 + vec2f(t * .02, n1.b * .4), dx.xz / 3.1, dy.xz / 3.1).r * .6 + textureSampleGrad(t_noise, s_rep, ap.zx / 1.3 + ap.y * .3, dx.zx / 1.3, dy.zx / 1.3).g * .4; let q = -y + swash; let ph = fract(q * .62 + t * .085 + n1.g * .8);
    let line = smoothstep(.0, .10, ph) * smoothstep(.62, .10, ph) * smoothstep(2.3, .3, q) * smoothstep(-.12, .05, q); let rim = smoothstep(.55, .0, abs(q - .12)); let fo = sat(rim * 1.15 + line * .75) * smoothstep(.36, .56, lace + rim * .12) * sat(sea_ * 1.6); c = mix(c, vec3f(.66, .69, .68), fo * .9); r = mix(r, .6, fo); e *= tr_.g;
  }
  // Curvature the pixel cannot resolve becomes roughness, so highlights stay put instead of sparkling.
  if (tr <= 0.) { let k = min((dot(gx, gx) + dot(gy, gy)) * .25, .10); let a2 = sq(sq(r)); r = max(r, sqrt(sqrt(min(a2 + k * k * 4. + select(0., k * .12, id == 4u), 1.)))); }
  // Bumps finer than a pixel would each throw their own glint, on in one frame and off in the next. What varies inside a pixel counts as roughness.
  let sx = dpdx(n); let sy = dpdy(n); if (id == 2u || id == 7u || id == 8u || id == 9u) { let a2 = r * r * r * r + min(dot(sx, sx) + dot(sy, sy), .35); r = max(r, sqrt(sqrt(a2))); }
  var o: G; o.a = vec4f(sqrt(sat3(c)), ao); o.n = vec4f(oct_enc(n), tr, 1.); if (oid == 1u) { o.n = vec4f(o.n.xy, (clamp(tilt.x, -1., 1.) * 511. + 512.) / 1023., 0.); } if (oid == 4u || oid == 11u) { let q = o.n.xy * 1023.; let w = floor(q); let f = floor((q - w) * 32.); o.n = vec4f(w / 1023., (f.x * 32. + f.y) / 1023., 1.); } o.m = vec4f(r, me, select(enc_e(e), (clamp(tilt.y, -1., 1.) * 127. + 128.) / 255., oid == 1u), f32(oid) / 255.); o.v = (v.cur.xy / v.cur.z - v.prv.xy / v.prv.z) * vec2f(.5, -.5); return o;
}
// ---- top-down height cache used by the light probes ----
fn land(c: vec3f, urban: f32) -> vec3f { return mix(vec3f(.25, .19, .095) * c.r + vec3f(.11, .085, .035) * c.g, vec3f(.05), urban); }
// Standing water, word for word the game's own `puddle::depth`: tyres splash exactly where water is seen.
fn pool_hash(n: u32) -> u32 { var h = n * 0x9E3779B1u; h ^= h >> 15u; h *= 0x85EBCA6Bu; h ^= h >> 13u; h *= 0xC2B2AE35u; return h ^ (h >> 16u); }
fn pool_bits(h: u32) -> vec4f { return vec4f(vec4u(h, h >> 8u, h >> 16u, h >> 24u) & vec4u(255u)) / 255.; }
fn pool_one(x: f32, z: f32, rx: f32, rz: f32, turn: f32, h: u32) -> f32 {
  let sn = sin(turn); let cs = cos(turn); let a = (x * cs + z * sn) / rx; let b = (z * cs - x * sn) / rz; let q = length(vec2f(a, b)); if (q > 1.5) { return -1.; }
  let t = atan2(a, b); let w = pool_bits(h) * 6.2831853; let rim = 1. + .20 * sin(2. * t + w.x) + .15 * sin(3. * t + w.y) + .08 * sin(5. * t + w.z); return (rim - q) * min(rx, rz) / 1.5;
}
fn pool_at(lat: f32, s: f32, half_: f32, fill: f32) -> f32 {
  var best = -1.; let c = i32(floor(s / 40. - .5)); // of each layer the two nearest stretches: no pool reaches further
  for (var n = 0; n < 6; n++) { let i = c + n / 3;
    let h = pool_hash(u32(((i + 16) % 16) * 3 + n % 3) + 911u); let f = pool_bits(h); if (f.x > .84) { continue; } let h2 = pool_hash(h); let g = pool_bits(h2); let z = s - (f32(i) + f.y) * 40.;
    if (f.z < .42) { best = max(best, pool_one(lat - select(half_, -half_, f.z < .21) * (.78 + .16 * f.w), z, .6 + 1.1 * g.x, 5. + 9. * g.y, .06 * (g.z - .5), h2)); }
    else { let rx = .9 + 2.3 * g.x; best = max(best, pool_one(lat - half_ * .7 * (2. * f.w - 1.), z, rx, min(rx * (1.1 + 2.9 * g.y), 13.9), .9 * (g.z - .5), h2)); }
  }
  let e = i32(floor(s / 10. - .5));
  for (var i = e; i <= e + 1; i++) { let j = (i + 64) % 64; let many = pool_bits(pool_hash(u32(j / 4) + 333u)).x; for (var k = 0; k < 3; k++) {
    let h = pool_hash(u32(j * 3 + k) + 2000u); let f = pool_bits(h); if (f.x > .08 + .88 * many * many) { continue; } let h2 = pool_hash(h); let r = .42 + 1.48 * f.w * f.w * f.w;
    best = max(best, pool_one(lat - half_ * .95 * (2. * f.z - 1.), s - (f32(i) + f.y) * 10., r, r * (1. + .8 * pool_bits(h2).w), 6.2831853 * f.w * 7., h2)); } }
  return min(best, 1.) - .40 * (1. - fill);
}
// Rain on a car body, in the body's own space (metres, y up): beads that sit on the panels, and streams that run down its sides, blown
// back by the wind of driving. Gives the slope of the water surface and how much of the spot it covers.
fn bead(p: vec2f, cell: f32, dens: f32, sd: f32) -> vec3f {
  let q = p / cell; let c = floor(q); let h = hash22(c + sd); let g = hash22(c * 1.7 + sd + 31.); if (g.x > dens) { return vec3f(0.); }
  let r = .13 + .31 * g.y * g.y; let d = (q - c - .5 - (h - .5) * (1. - 2. * r) * .96) / r * vec2f(1., 1. + .25 * (h.x - .5)); let l = length(d); if (l >= 1.) { return vec3f(0.); } return vec3f(d * (.45 + 1.1 * l * l * l), smoothstep(1., .86, l));
}
fn stream(p: vec2f) -> vec3f {
  let w = .052; let x = p.x / w; let c = floor(x); let h = hash22(vec2f(c, 17.)); let t = F.cam.w * (.10 + .22 * h.x) + h.y * 11.; let k = floor(t); let f = fract(t); let g = hash22(vec2f(c * 1.3, k * 2.1 + 5.)); if (g.x > .88) { return vec3f(0.); }
  let y = 1.35 - 1.45 * (f + .045 * sin(f * 31. + h.x * 9.)); let wob = .13 * sin(p.y * 17. + h.y * 20.) + .06 * sin(p.y * 43. + h.x * 9.); let dx = x - c - .5 - (g.y - .5) * .34 - wob; let up = p.y - y;
  let hd = vec2f(dx / .15, up / select(.0075, .013, up > 0.)); let l = length(hd); if (l < 1.) { return vec3f(hd * (.45 + 1.0 * l * l), smoothstep(1., .85, l)); }
  let tw = .115 * smoothstep(.34, .0, up) + .02; let a = dx / tw; if (up > 0. && up < .34 && abs(a) < 1.) { let br = smoothstep(.15, .45, hash21(vec2f(floor(p.y * 130.), c + k))); return vec3f(a * 1.2, 0., (1. - a * a) * br); } return vec3f(0.);
}
fn rained(q: vec3f, N: vec3f, px: f32) -> vec4f {
  let rain = smoothstep(.02, .35, F.weather.y); if (rain <= 0.) { return vec4f(0.); } let near = smoothstep(.0060, .0022, px); if (near <= 0.) { return vec4f(0.); } let a = abs(N);
  if (a.y > .55) { var b = bead(q.xz, .024, .62 * rain, 3.); if (b.z <= 0.) { b = bead(q.xz + .37, .0112, .60 * rain, 11.); } return vec4f(b.x, 0., b.y, b.z) * near; }
  let side = a.z > a.x; let u = select(q.z, q.x + (1.35 - q.y) * min(F.car_misc.x, 60.) * .012, side); let uv = vec2f(u, q.y); var b = stream(uv); if (b.z <= .05) { b = bead(vec2f(select(q.z, q.x, side), q.y), .020, .50 * rain, 5.); } if (b.z <= 0.) { b = bead(vec2f(select(q.z, q.x, side), q.y) + .21, .0100, .52 * rain, 23.); }
  return vec4f(select(vec3f(0., b.y, b.x), vec3f(b.x, b.y, 0.), side), b.z) * near;
}
fn leafy(c: vec3f, m: f32) -> vec3f { let l = u32(m * 255. + .5); return c * select(vec3f(.075, .080, .025), vec3f(.48), l < 2u || l == 15u); }
struct CO { @builtin(position) pos: vec4f, @location(0) y: f32, @location(1) c: vec4f, @location(2) @interpolate(flat) id: u32 }
@vertex fn vs_cache(v: VI) -> CO {
  let i = I[v.i]; let id = u32(v.m.w * 255. + .5); let p = place(v, i, id).p; var c = v.c.rgb * v.c.rgb; var e = 0.; let night = F.weather.w;
  switch id { case 1u: { c = vec3f(.075); } case 2u: { c = land(c, v.m.y); } case 3u: { c = leafy(c, v.m.y) * tint(i.tint); } case 4u, 0u, 16u: { c *= tint(i.tint); } case 5u: { c = vec3f(.8, .6, .4); e = .05 + .5 * night; } case 7u, 8u, 9u: { c *= tint(i.tint) * .8; } case 10u: { c *= tint(i.tint); e = v.m.z * i.glow * mix(5., 11., night); } case 15u: { c *= tint(i.tint); e = v.m.z * i.glow * mix(.5, 6.5, night); if (v.m.y > .5) { e = v.m.z * 9.; } } default: {} }
  if (id == 21u) { let h = hash11(f32(i.tint2 & 0xffffu) * .013 + floor(v.uv.x)); c = .5 + .5 * cos(6.283 * (vec3f(0., .33, .67) + h)); c *= c; e = v.m.z * i.glow * mix(.5, 2.4, night); } if (id == 22u) { c = vec3f(.9, .72, .48); e = v.m.z * i.glow * mix(.2, select(.35, 1.3, v.m.y > 0.), night); }
  var o: CO; o.pos = P * vec4f(p, 1.); o.y = p.y; o.c = vec4f(c, enc_e(e)); o.id = id; return o;
}
struct CG { @location(0) a: vec4f, @location(1) h: vec4f }
@fragment fn fs_ground(v: CO) -> CG { if (v.id == 18u) { discard; } return CG(vec4f(sqrt(sat3(v.c.rgb)), v.c.a), vec4f(v.y, 0., 0., 1.)); }
@fragment fn fs_over(v: CO) -> CG { return CG(vec4f(sqrt(sat3(v.c.rgb)), v.c.a), vec4f(v.y, 0., 0., 1.)); }
@fragment fn fs_over_chunk(v: CO) -> CG { if (v.id != 18u && v.id != 15u) { discard; } return CG(vec4f(sqrt(sat3(v.c.rgb)), v.c.a), vec4f(v.y, 0., 0., 1.)); }
