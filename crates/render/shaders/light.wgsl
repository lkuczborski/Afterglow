@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var t_a: texture_2d<f32>;
@group(0) @binding(2) var t_n: texture_2d<f32>;
@group(0) @binding(3) var t_m: texture_2d<f32>;
@group(0) @binding(4) var t_depth: texture_depth_2d;
@group(0) @binding(5) var t_ao: texture_2d<f32>;
@group(0) @binding(6) var t_ssr: texture_2d<f32>;
@group(0) @binding(7) var t_fog: texture_2d<f32>;
@group(0) @binding(8) var t_shadow: texture_depth_2d_array;
@group(0) @binding(9) var s_cmp: sampler_comparison;
@group(0) @binding(10) var t_sh0: texture_3d<f32>;
@group(0) @binding(11) var t_sh1: texture_3d<f32>;
@group(0) @binding(12) var t_sh2: texture_3d<f32>;
@group(0) @binding(13) var t_pano: texture_2d<f32>;
@group(0) @binding(14) var t_noise: texture_2d<f32>;
@group(0) @binding(15) var s_rep: sampler;
@group(0) @binding(16) var s_lin: sampler;
/// The flame as a surface sees it. A mirror shows its very shape; anything rougher gets the light of every piece of it, each from where it burns.
fn fire_seen(p: vec3f, n_: vec3f, V: vec3f, f0: vec3f, eb: vec3f, a: f32, j: f32) -> vec3f {
  let m = smoothstep(.008, .026, a); var c = vec3f(0.);
  if (m < 1.) { let k = fract(j * 7.31 + .2); let e = a * sqrt(k / max(1. - k, .06)); let t = j * 2. * PI; let h = normalize(basis(n_) * vec3f(cos(t) * e, sin(t) * e, 1.)); c += min(fire_ray(p, reflect(-V, h), 60., 9, k).rgb, vec3f(30.)) * eb * (1. - m); }
  if (m > 0.) { let N = select(7, 14, F.fire[2].w > 0.); for (var n = 0; n < N; n++) { if (SP[n].w == 0u) { continue; } let q = bitcast<vec3f>(SP[n].xyz); let u = unpack4x8unorm(SP[n].w); let d = q - p; let r2 = dot(d, d); let w = fire_wide((f32(n % 7) + .5) / 7. * 1.08); let rl = inverseSqrt(r2); c += u.rgb * u.rgb * (u.a * u.a * 16.) / max(r2, .02) * spec(n_, V, d * rl, f0, min(a + .5 * w * rl, 1.)) * m; } }
  return c;
}
struct Lamp { p: vec4f, c: vec4f }
@group(0) @binding(17) var<storage, read> L: array<Lamp>;
@group(0) @binding(18) var t_cube: texture_cube<f32>;
@group(0) @binding(19) var t_atmo: texture_2d<f32>;
@group(0) @binding(20) var t_cloud: texture_2d_array<f32>;
@group(0) @binding(21) var<storage, read> LT: array<vec2u>; // which lamps reach each tile of the picture
@group(0) @binding(23) var<storage, read> SP: array<vec4u>; // the flame boiled down to glowing spots, see flame.wgsl
struct VL { @builtin(position) pos: vec4f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> VL { return VL(vec4f(f32((i << 1u) & 2u) * 2. - 1., 1. - f32(i & 2u) * 2., 0., 1.)); }
@group(0) @binding(22) var<storage, read> SE: array<u32>; // where shadows have edges
var<private> edge: u32 = 3u;
@group(0) @binding(25) var t_damp: texture_2d<f32>; // reflections on damp road, shared among neighbours
@group(0) @binding(24) var t_half: texture_2d<f32>; // depth of every second pixel
fn wpos(uv: vec2f, z: f32) -> vec3f { let q = F.inv_vp * vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), z, 1.); return q.xyz / q.w; }
// Percentage-closer soft shadows: contact stays crisp, long evening shadows melt with distance.
// `out` is what to assume beyond the last map: open ground is lit, foliage mostly shades itself.
fn shadow(p: vec3f, n: vec3f, j: f32, out: f32) -> f32 {
  let q2 = F.shadow[2] * vec4f(p, 1.); let e2 = abs(q2.xy - vec2f(F.sky_b.w, F.small.w)); let ed = max(max(e2.x, e2.y), abs(q2.z * 2. - 1.)); let lose = smoothstep(.66, .88, ed); /* the map stays put for a while, its soft edge does not */ if (lose >= 1.) { return out; } return mix(shadow_in(p, n, j), out, lose);
}
// Bodywork curves away from a low sun, so a wide kernel would catch the car's own shape: it gets a tight one.
var<private> snug: bool = false;
/// One golden angle further round.
fn turn(d: vec2f) -> vec2f { return vec2f(-.737369 * d.x - .675490 * d.y, .675490 * d.x - .737369 * d.y); }
/// Films are looked at frame by frame on big screens: the soft edge of a shadow takes several times the samples there.
fn unhurried() -> bool { return fract(F.jitter.w) > .1; }
fn shadow_in(p: vec3f, n: vec3f, j: f32) -> f32 {
  if (edge == 1u) { return 1.; } if (edge == 2u) { return 0.; }
  for (var c = 0; c < 3; c++) {
    let ts = array<f32, 3>(.018, .055, .20)[c]; let q = F.shadow[c] * vec4f(p + n * ts * (1.2 + 2.2 * (1. - sat(dot(n, F.light.xyz)))), 1.); let uv = q.xy * vec2f(.5, -.5) + .5; let mar = .02 + .03 * j; if (any(uv < vec2f(mar)) || any(uv > vec2f(1. - mar)) || q.z > .985 || q.z < .01) { continue; }
    let sz = f32(textureDimensions(t_shadow).x); let wr = array<f32, 3>(1., .34, .10)[c]; var blk = 0.; var bn = 0.; var dr = vec2f(cos(j * 2. * PI), sin(j * 2. * PI)); let S = select(4, 20, unhurried()); for (var i = 0; i < S; i++) { let o = dr * sqrt((f32(i) + .5) / f32(S)) * wr * .030; dr = turn(dr); let d = textureLoad(t_shadow, vec2i((uv + o) * sz), c, 0); if (d > q.z + .0006) { blk += d; bn += 1.; } }
    if (bn < .5) { return 1.; } let gap = (blk / bn - q.z); var pr = clamp(gap * F.light.w, 1.1 / sz, .022 * wr + 1.2 / sz); let N = select(select(select(select(8, 14, c == 0), 5, bn > 3.5), 5, F.light_col.w < .5), 40, unhurried()); if (snug) { pr = min(pr, .0022); } let j2 = fract(j * 5.83 + .37); var s = 0.; dr = vec2f(cos(j2 * 2. * PI), sin(j2 * 2. * PI)) * pr / sqrt(f32(N)); for (var i = 0; i < N; i++) { s += textureSampleCompareLevel(t_shadow, s_cmp, uv + dr * sqrt(f32(i) + .5), c, q.z + .0004); dr = turn(dr); } return s / f32(N);
  }
  return 1.;
}
// Drifting cloud shadows on the landscape; the road around the car stays in the light the game is about.
fn cloud_shade(p: vec3f, d: f32) -> f32 { let l = F.light.xyz; let w = (p.xz - F.cam.xz) * .001 + F.cdrift.xy + l.xz / max(l.y, .12) * 1.6; let a = textureSampleLevel(t_noise, s_rep, w / 46., 0.).r * .62 + textureSampleLevel(t_noise, s_rep, w / 17. + .37, 0.).g * .38; let k = .64 - .42 * F.cloudp.x; return 1. - F.cloudp.w * smoothstep(k + .02, k + .16, a) * smoothstep(60., 260., d); }
struct Sh { r: vec4f, g: vec4f, b: vec4f, w: f32 }
fn sh_at(p: vec3f, n: vec3f) -> Sh { let sz = vec3f(F.gi.w, F.gi.w * .8, F.gi.w); let q = (p + F.origin.xyz + n * F.gi.w * .5); let a = q / (sz * GN); let e = (q / sz - F.gi.xyz) / GN; let m = min(e, 1. - e); let w = smoothstep(.02, .09, min(m.x, min(m.y + .05, m.z))); return Sh(textureSampleLevel(t_sh0, s_rep, a, 0.), textureSampleLevel(t_sh1, s_rep, a, 0.), textureSampleLevel(t_sh2, s_rep, a, 0.), w); }
fn sh_irr(s: Sh, n: vec3f) -> vec3f { let a = vec3f(s.r.x, s.g.x, s.b.x) * .886; let b = vec3f(dot(s.r.yzw, n), dot(s.g.yzw, n), dot(s.b.yzw, n)) * 1.023; let q = b / max(a, vec3f(1e-5)); let lo = min(q.x, min(q.y, q.z)); return max(a + b * min(1., .88 / max(-lo, 1e-3)), vec3f(0.)); }
fn sky_irr(n: vec3f) -> vec3f { return PI * textureSampleLevel(t_pano, s_rep, pano_uv(n), 7.).rgb; }
fn ggx(nh: f32, a: f32) -> f32 { let d = nh * nh * (a * a - 1.) + 1.; return a * a / (PI * d * d + 1e-7); }
fn vis(nl: f32, nv: f32, a: f32) -> f32 { let q = a * a; return .5 / (nl * sqrt(nv * nv * (1. - q) + q) + nv * sqrt(nl * nl * (1. - q) + q) + 1e-4); }
fn spec(n: vec3f, v: vec3f, l: vec3f, f0: vec3f, a: f32) -> vec3f { let h = normalize(v + l); let nl = sat(dot(n, l)); return (f0 + (1. - f0) * pow(1. - sat(dot(v, h)), 5.)) * ggx(sat(dot(n, h)), a) * vis(nl, abs(dot(n, v)) + 1e-3, a) * nl; }
/// A lamp the surface already mirrors for real adds no highlight, so none is worked out.
fn lamp_spec(n: vec3f, v: vec3f, l: vec3f, f0: vec3f, a: f32, k: f32) -> vec3f { if (k < .01) { return vec3f(0.); } return spec(n, v, l, f0, a) * k; }
fn burley(nl: f32, nv: f32, lh: f32, r: f32) -> f32 { let e = mix(0., .5, r) + 2. * lh * lh * r; let k = mix(1., .6623, r); return k * (1. + (e - 1.) * pow(1. - nl, 5.)) * (1. + (e - 1.) * pow(1. - nv, 5.)); }
fn env_ab(r: f32, nv: f32) -> vec2f { let q = vec4f(-1., -.0275, -.572, .022) * r + vec4f(1., .0425, 1.04, -.04); let a = min(q.x * q.x, exp2(-9.28 * nv)) * q.x + q.y; return vec2f(-1.04, 1.04) * a + q.zw; }
// Short shadows the maps are too coarse for: march the depth buffer towards the light from every surface.
fn contact(p: vec3f, n: vec3f, dist: f32, nv: f32, j: f32) -> f32 {
  let l = F.light.xyz; let len = clamp(.18 + dist * .022, .18, 1.6); let bi = .010 + dist * .0016 / max(nv, .16); let o = p + n * (.012 + dist * .0018); let a = F.vp * vec4f(o, 1.); let b = F.vp * vec4f(o + l * len, 1.); if (b.w < .05) { return 1.; } let sa = vec3f(a.xy / a.w * vec2f(.5, -.5) + .5, 1. / a.w); let sb = vec3f(b.xy / b.w * vec2f(.5, -.5) + .5, 1. / b.w); let N = 10;
  for (var i = 0; i < N; i++) { let k = (f32(i) + .2 + j * .8) / f32(N); let s = mix(sa, sb, k); if (any(s.xy <= vec2f(0.)) || any(s.xy >= vec2f(1.))) { return 1.; } let z = textureLoad(t_depth, vec2i(s.xy * F.res.xy), 0); let d = 1. / s.z - F.cloud_dark.w / max(z, 1e-6); if (d > bi && d < .10 + dist * .022) { return smoothstep(.55, 1., k); } } return 1.;
}
// Half-resolution buffers read back at full size without bleeding across edges.
struct Half { i: vec2i, w: vec4f, uv: vec2f, flat_: bool }
const STONE = .30; const SPREAD = .07; // how far stones lean, and how far that may carry a reflection (share of the picture height)
fn half_at(uv: vec2f, z: f32) -> Half { let q = (uv * F.res.xy - F.small.z) * F.small.y - .5; let i = vec2i(floor(q)); let f = q - floor(q); let m = vec2i(textureDimensions(t_half)) - 1; var d: vec4f; for (var k = 0; k < 4; k++) { d[k] = textureLoad(t_half, clamp(i + vec2i(k & 1, k >> 1u), vec2i(0), m), 0).r; } d = abs(d / max(z, 1e-7) - 1.);
  // One surface all round, as nearly everywhere: the chip blends the four by itself. Only edges are weighed by hand.
  if (max(max(d.x, d.y), max(d.z, d.w)) < .02) { return Half(i, vec4f(0.), (q + .5) / vec2f(m + 1), true); }
  var w = vec4f((1. - f.x) * (1. - f.y), f.x * (1. - f.y), (1. - f.x) * f.y, f.x * f.y); w = (w + .001) / (.004 + d); return Half(i, w / (w.x + w.y + w.z + w.w), vec2f(0.), false); }
fn gather(t: texture_2d<f32>, h: Half) -> vec4f { if (h.flat_) { return textureSampleLevel(t, s_lin, h.uv, 0.); } let m = vec2i(textureDimensions(t)) - 1; var c = vec4f(0.); for (var k = 0; k < 4; k++) { c += textureLoad(t, clamp(h.i + vec2i(k & 1, k >> 1u), vec2i(0), m), 0) * h.w[k]; } return c; }
// Air between the eye and the land: clear air scatters blue out of the view and haze lies low, so every ridge pales in its own colour.
fn aerial(c: vec3f, p: vec3f, dist: f32) -> vec3f { let len = max(dist - 420., 0.); if (len <= 0.) { return c; } let d = (p - F.cam.xyz) / dist; let hy = (p.y - F.cam.y) * .010; let hf = select((1. - exp(-hy)) / hy, 1., abs(hy) < .001); let be = F.weather.z * .30 * clamp(hf, .12, 1.6) * vec3f(.86, 1., 1.16) + vec3f(.9, 2.1, 5.2) * 1.1e-5; let tr = exp(-be * len); let hd = normalize(vec3f(d.x, max(d.y, .035), d.z)); return c * tr + textureSampleLevel(t_pano, s_rep, pano_uv(hd), 3.).rgb * (1. - tr); }
fn env(d: vec3f, r: f32, s: Sh, car: f32) -> vec3f { // sky where probes see sky, bounced light where they do not
  var c = textureSampleLevel(t_pano, s_rep, pano_uv(d), r * 6.5).rgb; let gi = sh_irr(s, d) / PI; let ref_ = max(lum(sky_irr(d)) / PI, .004); let v = mix(1., smoothstep(.12, .75, lum(gi) / ref_), s.w); c = mix(gi, c, v); if (d.y < 0.) { c = mix(c, gi, smoothstep(0., -.35, d.y) * s.w); }
  if (car > 0.) { let q = textureSampleLevel(t_cube, s_lin, d, r * 6. + log2(f32(textureDimensions(t_cube).x) / 128.)); c = mix(c, q.rgb, car); } return c;
}
/// Where nothing stands in front of the sky.
@fragment fn fs_sky(v_: VL) -> @location(0) vec4f { let pos = v_.pos; let uv = pos.xy * F.res.zw;
  //%if (F.jitter.z > .15 && F.jitter.z < .305) { return vec4f(select(select(vec3f(.020, .024, .050), night(1.), F.jitter.z > .205 && F.jitter.z < .215), vec3f(0.), F.jitter.z > .295), 1.); }
  let fog = textureSampleLevel(t_fog, s_lin, uv, 0.); let d = normalize(wpos(uv, .0001) - F.cam.xyz); let jj = ign(pos.xy, F.origin.w); CJ = (vec2f(jj, fract(jj * 7.77 + .3)) - .5) * 2.4 / vec2f(textureDimensions(t_cloud)); var c = sky(d); let m = dot(d, F.sun.xyz); let tq = select(1., cloud_tex(d).z, d.y > 0.); let rim = mix(.999945, .99982, F.glow.w); let q = smoothstep(rim, rim + (1. - rim) * .30, m) * F.sun.w * tq * tq * smoothstep(-.004, .002, d.y); c += F.glow.rgb * q;
  //%if (F.jitter.z > .305 && F.jitter.z < .335) { return vec4f(c, 1.); }
  return vec4f(c * mix(1., fog.a, .35) + fog.rgb * .45, 1.); }
// Lines that begin with //% are switched on by the recorder only (LAYER=20..34, see shader_text): the picture before it is finished. 20 to 24 show
// one property of the surfaces, 30 to 34 stop adding light at a certain point.
//%fn night(t: f32) -> vec3f { let c = array(vec3f(.98, .93, .80), vec3f(1., .62, .30), vec3f(.86, .24, .42), vec3f(.40, .12, .48), vec3f(.13, .07, .27), vec3f(.035, .025, .085)); let x = sat(t) * 4.999; let i = u32(x); var k = c; return mix(k[i], k[i + 1u], fract(x)); }
//%fn bare(layer: f32, p: vec3f, n: vec3f, V: vec3f, al: vec3f, r: f32, metal: f32, glow: f32, wet: f32, dist: f32, id: u32, line: f32) -> vec3f {
//%  if (layer < .205) { var k = line; if (id == 6u) { let q = (p.xz + F.origin.xz) / 6.; let g = abs(fract(q) - .5) / max(fwidth(q), vec2f(1e-5)); k = smoothstep(1.4, .4, min(g.x, g.y)) * smoothstep(.5, .1, max(fwidth(q).x, fwidth(q).y)); }
//%    let car = id == 4u || id == 11u || id == 14u || length(p - F.car.xyz) < 2.75 && dot(p - F.car.xyz, F.car_up.xyz) > .06; let far = exp(-dist / 260.); let face = .35 + .65 * sat(dot(n, normalize(vec3f(.4, .8, .3)))); let c = select(vec3f(.16, .62, .95), vec3f(1., .56, .26), car); return vec3f(.020, .024, .050) + c * .10 * face * mix(.35, 1., far) + c * k * mix(.18, .95, far) * select(1., .30 + .85 * face * face, car); }
//%  if (layer < .215) { return night(log2(max(dist, 2.) / 2.) / 9.2); }
//%  if (layer < .225) { return n.xzy * .5 + .5; }
//%  if (layer < .235) { return sqrt(al); }
//%  let gloss = 1. - r; var c = mix(vec3f(.050, .060, .105), vec3f(.20, .78, .92), smoothstep(.15, .95, gloss)); c = mix(c, vec3f(1., .70, .25) * (.35 + .65 * gloss), metal); c = mix(c, vec3f(1., .22, .55), sat(glow * 3.)); return c * (.55 + .45 * abs(dot(n, V)));
//%}
@fragment fn fs(v_: VL) -> @location(0) vec4f { let pos = v_.pos; var seen = 0.;
  let t = vec2i(pos.xy); let uv = pos.xy * F.res.zw; let z = textureLoad(t_depth, t, 0); 
  let A = textureLoad(t_a, t, 0); let N4 = textureLoad(t_n, t, 0); let M = textureLoad(t_m, t, 0); let id = u32(M.w * 255. + .5); let fin = id == 4u || id == 11u; var nq = N4.xy; if (fin) { let f = N4.z * 1023. + .5; let h = floor(f / 32.); nq = (floor(nq * 1023. + .5) + (vec2f(h, floor(f - h * 32.)) + .5) / 32.) / 1023.; } let flat_ = oct_dec(nq); var n = flat_; var lean = vec3f(0.); if (id == 1u) { lean = vec3f(round(N4.z * 1023.) - 512., 0., round(M.z * 255.) - 128.) / vec3f(511., 1., 127.); n = normalize(n + lean * STONE); } var al = A.rgb * A.rgb; let r = clamp(M.x, .035, 1.); let me = select(M.y, 0., id == 1u || id == 6u || id == 11u); if (id == 6u) { al = mix(DEEP, al, A.a); } let p = wpos(uv, z); let V0 = F.cam.xyz - p; let dist = length(V0); let V = V0 / dist; let nv = abs(dot(n, V)) + 1e-3; let j = ign(pos.xy, F.origin.w); let tr = select(N4.z, 0., fin || id == 1u);
  //%if (F.jitter.z > .15 && F.jitter.z < .275) { return vec4f(bare(F.jitter.z, p, n, V, al, r, me, select(sq(M.z), 0., id == 1u), 0., dist, id, A.r), 1.); }
  let hv = half_at(uv, z); let fog = gather(t_fog, hv); let aob = gather(t_ao, hv); var ao = min(aob.a, 1.) * select(A.a, 1., id == 6u);
  var tread = 1.; // where a tyre sits on the road no light of any kind gets in
  var under = 1.; // what the car itself keeps of the light from lamps right above it
  if (dist < 40. && F.car_up.w < .5) { var q = p - F.car.xyz; let qh = abs(dot(q, F.car_up.xyz)); if (F.fire_r.w > 0.) { q.z = (fract((p.z + F.origin.z) / F.fire_r.w) - .5) * F.fire_r.w; } // in the garage a car stands in every bay
    let b = abs(vec2f(dot(q.xz, F.car_fwd.xz), dot(q.xz, vec2f(-F.car_fwd.z, F.car_fwd.x)))) - vec2f(1.95, .72); let sd = length(max(b, vec2f(0.))) + min(max(b.x, b.y), 0.); let low_ = smoothstep(.22, .06, qh); under = 1. - .94 * smoothstep(.62, -.42, sd) * low_; ao *= 1. - .88 * smoothstep(.55, -.35, sd) * low_; let w4 = (abs(vec2f(dot(q.xz, F.car_fwd.xz), dot(q.xz, vec2f(-F.car_fwd.z, F.car_fwd.x)))) - vec2f(1.262, .84)) / vec2f(.27, .21); let foot = exp(-dot(w4, w4)) * smoothstep(.12, .04, qh); ao *= 1. - .92 * foot; tread = (1. - .88 * foot) * (1. - .50 * (1. - under)); }
  // A film of water reflects 2 % head on and nearly everything at a grazing angle. Lights whose lamps the road mirrors anyway are not added a second time.
  let mir = select(0., sat(M.y * 1.6), id == 1u && F.counts.y > 0.);
  let f0 = mix(vec3f(select(select(.04, .021, id == 6u), mix(.04, .02, M.y), id == 1u)), al, me); let df = al * (1. - me); let a = r * r; let ab = env_ab(r, nv); let eb = f0 * ab.x + ab.y; let ms_ = 1. + f0 * (1. / max(ab.x + ab.y, .25) - 1.); let kd = 1. - max(eb.x, max(eb.y, eb.z)); let sh = sh_at(p, n); var c = vec3f(0.);
  // key light
  let l = F.light.xyz; let nl = dot(n, l); snug = id == 4u; { let e = vec2u(vec2f(t) * F.small.y) / 4u; edge = SE[e.y * shade_w(textureDimensions(t_half).x) + e.x]; } var s = 0.; if (nl > 0. || tr > 0.) { s = shadow(p, n, j, select(1., .30, tr > 0.)); if (max(abs(dpdxFine(dist)), abs(dpdyFine(dist))) < .02 + dist * .012) { let o = vec2f(vec2u(pos.xy) & vec2u(1u)) - .5; s -= dpdxFine(s) * o.x; s -= dpdyFine(s) * o.y; s = sat(s); } if (s > 0. && F.cloudp.w > 0.) { s *= cloud_shade(p, dist); } if (s > .02 && id != 4u && nl > 0. && dist < 110. && (tr <= 0. || dist < 24.)) { s *= mix(contact(p, n, dist, nv, fract(j * 3.7 + .21)), 1., max(smoothstep(70., 110., dist) + tr * .4, smoothstep(.22, .04, nl))); } }
  // distant clouds and the horizon take the edge off
  c += F.light_col.rgb * s * (df / PI * sat(nl) * (1. - tr * .3) * burley(sat(nl), nv, sat(dot(l, normalize(l + V))), r)); let leaf = select(1., .3, tr > 0.); let sp = spec(n, V, l, f0, max(a, .012)) * ms_ * leaf; { let q = F.light_col.rgb * s * min(sp, vec3f(60.)); c += q; seen = lum(q); }
  if (tr > 0.) { let far = 1. - .88 * smoothstep(50., 170., dist); let bk = pow(sat(dot(-V, l)), 3.); c += F.light_col.rgb * s * df * vec3f(1.15, 1., .55) * tr * (.16 * sat(-nl * .6 + .5) + .85 * bk) * far; }
  //%let step_ = F.jitter.z; let own_glow = al * select(sq(M.z) * EMAX, 0., id == 1u); if (step_ > .295 && step_ < .305) { return vec4f(max(c * tread, vec3f(0.)), 1.); }
  // lightning
  if (F.cloud_lit.w > .004) { let bd = normalize(vec3f(cos(F.fine.z), .60, sin(F.fine.z))); c += vec3f(.58, .70, 1.) * F.cloud_lit.w * 3.2 * (df / PI * (.22 + .78 * sat(dot(n, bd))) * (.4 + .6 * ao) + spec(n, V, bd, f0, max(a, .10)) * .35); }
  // diffuse GI + near-field bounce
  var gi = vec3f(0.); if (sh.w < 1.) { gi = sky_irr(n) * (1. - sh.w); } if (sh.w > 0.) { gi += sh_irr(sh, n) * sh.w; } let ms = vec3f(1.) + (al * .55) * (1. - ao); c += kd * df / PI * gi * pow(vec3f(ao), 1. / ms) + df * aob.rgb * .9; if (tr > 0.) { c += df / PI * (sh_irr(sh, -n) * .55 + sh_irr(sh, vec3f(0., 1., 0.)) * .45) * tr * 1.1 * sqrt(ao) + df / PI * sky_irr(vec3f(n.x, abs(n.y) + .5, n.z)) * tr * .30 * sqrt(ao); }
  //%if (step_ > .305 && step_ < .315) { return vec4f(max(c * tread, vec3f(0.)), 1.); }
  // lamps and neon
  let tl = fine_at(uv); for (var h = 0u; h < 2u; h++) { var bits = LT[tl][h]; while (bits != 0u) { let i = h * 32u + firstTrailingBit(bits); bits &= bits - 1u; let d = L[i].p.xyz - p; let r2 = dot(d, d); let R = L[i].p.w; if (r2 > R * R) { continue; } let q = sqrt(r2); let ld = d / q; let kd_ = L[i].c.w; let at = sq(sat(1. - sq(r2 / (R * R)))) / (r2 + .35) * select(1., smoothstep(-.10, .30, ld.y), kd_ == 1.25); let dn = sat(dot(n, ld)); if (dn <= 0. && tr <= 0.) { continue; } c += L[i].c.rgb * at * select(mix(1., under, smoothstep(.30, .80, ld.y)), under, kd_ == 1.25) * (df / PI * mix(dn, dn * .6 + .3, tr) + lamp_spec(n, V, ld, f0, max(a, .05), .9 * select(1. - mir * min(kd_, 1.), smoothstep(.52, .66, r), kd_ > 1.5))); } }
  let fq = F.fire[0].xyz - p; let fd = dot(fq, fq); if (FIRE && fd < 400. && r < .66 && tr <= 0.) { c += fire_seen(p, n, V, f0, eb, a, j) * smoothstep(.66, .52, r) * smoothstep(400., 200., fd); }
  // headlights: twin beams with a flat cut-off, plus tail-light spill, which leaves the lamps mostly level and so fades in softly on the road
  if (F.car_fwd.w > .01) { let rt = vec3f(-F.car_fwd.z, 0., F.car_fwd.x); for (var k = 0; k < 2; k++) { let o = F.car.xyz + F.car_fwd.xyz * 2.0 + rt * select(-.56, .56, k == 1) + vec3f(0., .72, 0.); let d = o - p; let q = length(d); let ld = d / q; let e = -ld; let fw = dot(e, F.car_fwd.xyz); let si = dot(e, rt); let ve = e.y; let b = smoothstep(.62, .97, fw) * smoothstep(.055, -.015, ve) + .06 * smoothstep(.3, .9, fw); if (b <= 0.) { continue; } c += vec3f(1., .86, .66) * F.car_fwd.w * b * 95. / (q * q * .55 + 7.) * (df / PI * sat(dot(n, ld)) * 1.6 + spec(n, V, ld, f0, max(a, .04))); } }
  for (var k = 0; k < 2 && F.car_up.w < .5; k++) { let o = F.car.xyz - F.car_fwd.xyz * 2.35 + vec3f(-F.car_fwd.z, 0., F.car_fwd.x) * select(-.56, .56, k == 1) + vec3f(0., .74, 0.); let d = o - p; let q2 = dot(d, d); if (q2 < 80. && id != 4u) { let ld = d / sqrt(q2); let co = dot(ld, F.car_fwd.xyz); if (co <= 0.) { continue; } let b = co * co; c += vec3f(.5, .025, .0075) * (.6 + 3.4 * F.car.w) * (.15 + F.weather.w) * b * sq(sat(1. - q2 / 80.)) / (q2 + 1.6) * (df * sat(dot(n, ld)) + spec(n, V, ld, f0, max(a, .06)) * 2. * (1. - mir)); } }
  //%if (step_ > .315 && step_ < .325) { return vec4f(max(c * tread + own_glow, vec3f(0.)), 1.); }
  // reflections
  // where the traced reflection is complete, the surroundings behind it are never looked up
  let R = reflect(-V, n); let isc = f32(id == 4u || id == 11u || id == 14u); var rr: vec4f; var tb = t; var hr = hv;
  // Every stone shows a slightly different part of the street than the flat road around it: look the reflection up where the road would show the same.
  if (id == 1u && dot(lean, lean) > 1e-5) {
    let q1 = wpos(uv + vec2f(0., 1.) * F.res.zw, z); let per = max(length(normalize(q1 - F.cam.xyz) + V), 1e-6); let vh = normalize(V - flat_ * dot(V, flat_) + 1e-6); let sh_ = cross(flat_, vh); let b4 = F.vp * vec4f(p + flat_ * dist * .02, 1.); let up = normalize((b4.xy / b4.w - (uv * vec2f(2., -2.) + vec2f(-1., 1.))) * vec2f(F.res.x, -F.res.y) + vec2f(0., -1e-5)); let sd = vec2f(-up.y, up.x);
    var o = (-up * dot(lean, vh) + sd * dot(lean, sh_) * max(sat(dot(flat_, V)), .12)) * 2. * STONE / per; let L = F.res.y * SPREAD; o *= L / (L + length(o)); let mx = vec2i(F.res.xy) - 1;
    for (var k = 0; k < 3; k++) { let q = clamp(t + vec2i(o), vec2i(0), mx); let m_ = textureLoad(t_m, q, 0); if (u32(m_.w * 255. + .5) == 1u && abs(m_.x - M.x) < .12) { tb = q; break; } o *= .4; }
    let zb = textureLoad(t_depth, tb, 0); hr = half_at((vec2f(tb) + .5) * F.res.zw, zb); rr = gather(t_ssr, hr);
  } else { rr = gather(t_ssr, hv); }
  // Damp asphalt scatters its reflections widely, see damp.wgsl. Puddles stay sharp mirrors.
  if (id == 1u && M.x > .09) { rr = mix(rr, gather(t_damp, hr), smoothstep(.09, .15, M.x)); }
  var ev = rr.rgb; var coat = vec3f(0.); let dRx = dpdx(R); let dRy = dpdy(R);
  if (F.counts.y > 0. && (id == 4u || id == 11u)) { coat = polish(p, R, min(sqrt(max(dot(dRx, dRx), dot(dRy, dRy))), .2)); }
  if (id == 11u && F.counts.y > 0.) { ev = coat; } else if (rr.a < .996) { ev += env(R, r, sh, isc * F.counts.y) * (1. - rr.a); }
  let so = sat(pow(nv + ao, exp2(-16. * r - 1.)) - 1. + ao); { let q = ev * eb * ms_ * so * leaf; c += q; seen += lum(q); }
  if (id == 4u) { // clear lacquer over the paint: 4.5 % straight on, everything at a grazing angle
    let fc = .045 + .955 * pow(1. - nv, 5.); let q = coat * fc * so + F.light_col.rgb * s * min(spec(n, V, l, vec3f(.045), .0035), vec3f(30.)); c = c * (1. - fc) + q; seen = seen * (1. - fc) + lum(q); }
  if (id == 6u) { // light entering the back of a wave comes out green near its crest
    let ss = pow(sat(dot(V, -normalize(l + n * .5))), 4.) * sq(M.y) * smoothstep(-.05, .25, l.y + .12); c += vec3f(.020, .150, .115) * F.light_col.rgb * s * ss * .42; }
  //%if (step_ > .325 && step_ < .335) { return vec4f(max(c * tread + own_glow, vec3f(0.)), 1.); }
  switch u32(F.jitter.z) { case 1u: { return vec4f(vec3f(s), 1.); } case 2u: { return vec4f(gi * .3, 1.); } case 3u: { return vec4f(vec3f(ao), 1.); } case 4u: { return textureSampleLevel(t_ssr, s_lin, uv, 0.); } case 5u: { return vec4f(al, 1.); } case 6u: { return vec4f(n * .5 + .5, 1.); } case 7u: { return vec4f(fog.rgb, 1.); } case 9u: { return vec4f(select(vec3f(0.), rr.rgb, id == 1u && rr.a > .9), 1.); } default: {} }
  let e = select(sq(M.z) * EMAX, 0., id == 1u); c = c * tread + al * e; let own = 1. - sat(seen / max(lum(c), 1e-4)) * select(smoothstep(.60, .30, M.x), 1., u32(M.w * 255. + .5) == 1u); c = aerial(c, p, dist); { let h = smoothstep(260., 1300., dist); c = c * mix(fog.a, mix(1., fog.a, .35), h) + fog.rgb * mix(1., .45, h); } // far land fades into exactly the air its sky is seen through
  return vec4f(max(c, vec3f(0.)), own); // how much of this light belongs to the surface itself; the rest is mirrored and moves differently
}
