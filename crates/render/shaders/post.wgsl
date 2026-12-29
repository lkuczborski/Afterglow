@group(0) @binding(0) var<uniform> F: Frame;
@group(0) @binding(1) var t0: texture_2d<f32>;
@group(0) @binding(2) var t1: texture_2d<f32>;
@group(0) @binding(3) var t2: texture_2d<f32>;
@group(0) @binding(4) var t_depth: texture_depth_2d;
@group(0) @binding(5) var s_lin: sampler;
@group(0) @binding(6) var<storage, read_write> X: array<f32, 4>;
@group(0) @binding(7) var<storage, read> Xr: array<f32, 4>;
// vignette, grain | tint, saturation | lift, exposure | wet glass, jolt, focus, rush. The rest belongs to photo mode: distance in focus, how far
// a point spreads per 1/metre out of it, blades of the aperture, shutter seconds | contrast, strength of the film, widest blur, on | three rows
// that mix the colours, with the shadows' tint behind them | tint of the highlights, contrast of the film | speed of the car, fade | lettering,
// its distance, frame, car in the picture | wheels: hub and how far it turns, axle.
struct Look { a: vec4f, b: vec4f, c: vec4f, d: vec4f, e: vec4f, f: vec4f, g: vec4f, h: array<vec4f, 3>, l: vec4f, m: vec4f, n: vec4f, hub: array<vec4f, 4>, axle: array<vec4f, 4> }
@group(0) @binding(8) var<uniform> K: Look;
@group(0) @binding(9) var t3: texture_2d<f32>;
@group(0) @binding(10) var t4: texture_2d<f32>;
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V { let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u)); return V(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv); }
fn ycc(c: vec3f) -> vec3f { return vec3f(dot(c, vec3f(.25, .5, .25)), dot(c, vec3f(.5, 0., -.5)), dot(c, vec3f(-.25, .5, -.25))); }
fn rgb(c: vec3f) -> vec3f { return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z); }
fn tm(c: vec3f) -> vec3f { return c / (1. + lum(c)); }
fn itm(c: vec3f) -> vec3f { return c / max(1. - lum(c), 1e-3); }
var<private> HR: array<f32, 5>; // brightness of the five looks at the past: middle, right, left, below, above
fn hist(uv: vec2f) -> vec3f { // 5-tap Catmull-Rom keeps the history sharp
  let sz = F.out.xy; let p = uv * sz; let c = floor(p - .5) + .5; let f = p - c; let w0 = f * (-.5 + f * (1. - .5 * f)); let w1 = 1. + f * f * (-2.5 + 1.5 * f); let w2 = f * (.5 + f * (2. - 1.5 * f)); let w3 = f * f * (-.5 + .5 * f); let w12 = w1 + w2; let a = (c - 1.) / sz; let d = (c + 2.) / sz; let b = (c + w2 / w12) / sz;
  let h0 = textureSampleLevel(t1, s_lin, b, 0.).rgb; let h1 = textureSampleLevel(t1, s_lin, vec2f(d.x, b.y), 0.).rgb; let h2 = textureSampleLevel(t1, s_lin, vec2f(a.x, b.y), 0.).rgb; let h3 = textureSampleLevel(t1, s_lin, vec2f(b.x, d.y), 0.).rgb; let h4 = textureSampleLevel(t1, s_lin, vec2f(b.x, a.y), 0.).rgb;
  let l = vec4f(lum(h1), lum(h2), lum(h3), lum(h4)); let q = l / (1. + l); let l0 = lum(h0); HR = array<f32, 5>(l0 / (1. + l0), q.x, q.y, q.z, q.w);
  let r = h4 * w12.x * w0.y + h2 * w0.x * w12.y + h0 * w12.x * w12.y + h1 * w3.x * w12.y + h3 * w12.x * w3.y; let w = w12.x * w0.y + w0.x * w12.y + w12.x * w12.y + w3.x * w12.y + w12.x * w3.y; return max(r / w, vec3f(0.));
}
// Motion of whatever is on screen; the sky only moves with the camera.
// Fire is not in the motion buffer, only the road behind it is, so it and its reflection bring their own.
// Smoke is not in the motion buffer either: where it covers the picture, its own drift counts and not the road rushing by underneath.
fn motion(uv: vec2f, q: vec2i, z: f32) -> vec2f { var v = motion_(uv, q, z); let s = textureSampleLevel(t3, s_lin, uv, 0.); if (s.a > .03) { v = mix(v, s.gb / s.a, smoothstep(.10, .60, s.a)); } if (F.fire_r.z <= 0.) { return v; } let o = fire_over(uv); return mix(mix(v, F.fire_v.zw, o.y * .9), F.fire_v.xy, o.x); }
fn motion_(uv: vec2f, q: vec2i, z: f32) -> vec2f { if (z > 0.) { return textureLoad(t2, q, 0).xy; } let a = F.inv_vp * vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), .0001, 1.); let d = normalize(a.xyz / a.w - F.cam.xyz); let o = F.prev_vp * vec4f(d, 0.); let c = F.vp_nj * vec4f(d, 0.); return (c.xy / c.w - o.xy / o.w) * vec2f(.5, -.5); }
// Temporal anti-aliasing and upscaling in one: every frame samples the scene at slightly different points, and the full-size
// picture is rebuilt from the ones that landed near each output pixel.
// It also notes how fast each pixel moved across the open shutter and how far away it was, which is all the lens effects ask for.
/// How far off a surface was a frame ago, as a power of two.
fn away(q: vec2i, z: f32) -> f32 { if (z <= 0.) { return 16.; } let a = F.inv_vp * vec4f((vec2f(q) + .5) * F.res.zw * vec2f(2., -2.) + vec2f(-1., 1.), z, 1.); return log2(max((F.prev_vp * vec4f(a.xyz / a.w, 1.)).w, .05)); }
struct TO { @location(0) c: vec4f, @location(1) m: vec4f }
@fragment fn taa(v: V) -> TO {
  // The picture was drawn shifted by the jitter, so each of its pixels shows the scene that much further back.
  let m = vec2i(F.res.xy) - 1; let J = -F.jitter.xy * F.res.xy; let P = v.uv * F.res.xy; let t = vec2i(floor(P - J)); let up = F.out.x * F.res.z; let kk = 1.9 * pow(up, 1.6); var bz = 0.; var bt = clamp(t, vec2i(0), m); var m1 = vec3f(0.); var m2 = vec3f(0.); var cur = vec3f(0.); var ws = 0.; var own = 1.; var zn = 0.; var dn = 9.; var bn = bt; var zf = 0.; var bf = bt;
  let q0 = clamp(vec2i(P), vec2i(0), m); let z0 = textureLoad(t_depth, q0, 0);
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let q = clamp(t + vec2i(x, y), vec2i(0), m); let z = textureLoad(t_depth, q, 0); if (z > bz) { bz = z; bt = q; } let f = textureLoad(t0, q, 0); own = min(own, f.a); let c = ycc(tm(f.rgb)); m1 += c; m2 += c * c; let d = vec2f(t + vec2i(x, y)) + .5 + J - P; let w = exp(-kk * dot(d, d)); cur += c * w; ws += w; let dd = dot(d, d); if (dd < dn) { dn = dd; zn = z; bn = q; } if (z > zf) { zf = z; bf = q; } } }
  // Edges move with whatever is in front, but only the edges: a thin wire must not drag along the sign behind it. A pixel belongs to the
  // front if a sample nearby hit it, or if it already belonged to it a frame ago.
  bz = zn; bt = bn; if (zf > zn * 1.03) { let vf = motion(v.uv, bf, zf); let pf = v.uv - vf; let wf = away(bf, zf); let gf = textureGather(3, t1, s_lin, pf); let ff = fract(pf * F.out.xy - .5); let bw = vec4f((1. - ff.x) * ff.y, ff.x * ff.y, ff.x * (1. - ff.y), (1. - ff.x) * (1. - ff.y)); if (dot(bw, step(abs(gf - wf), vec4f(.04))) > .5) { bz = zf; bt = bf; } }
  let conf = sat(ws * .85); cur /= max(ws, 1e-5); m1 /= 9.; let sg = sqrt(max(m2 / 9. - m1 * m1, vec3f(0.))); let vel = motion(v.uv, bt, bz); let pu = v.uv - vel;
  var own_v = vel; if (any(bt != q0)) { own_v = motion(v.uv, q0, z0); } let note = vec4f(length(select(shut(own_v), pan(v.uv, z0), K.g.w > .5)), 1. / max(z0, 1.7e-5), 0., 1.);
  // How far off this surface is now (kept with the picture, as a power of two), and how far off it was a frame ago.
  let far = 16.; let ld = select(log2(F.cloud_dark.w / max(bz, 1e-9)), far, bz <= 0.); if (any(pu < vec2f(0.)) || any(pu > vec2f(1.)) || F.origin.w < 1. || F.jitter.z > 7.5) { return TO(vec4f(itm(rgb(mix(m1, cur, conf))), ld), note); }
  let was = away(bt, bz);
  // The same surface as last frame? Then its history is worth keeping even where fine detail comes and goes between samples. What has only
  // just come into view, or lies under smoke or flames, has to stay close to what is seen right now.
  let g = abs(textureGather(3, t1, s_lin, pu) - was); let off = min(min(g.x, g.y), min(g.z, g.w)); var trust = smoothstep(.16, .05, off) * (1. - smoothstep(.03, .25, textureSampleLevel(t3, s_lin, v.uv, 0.).a));
  var h = ycc(tm(hist(pu))); let sp = length(vel * F.out.xy); var a = clamp(.075 + sp * .0008, .075, .13) * mix(.30, 1., conf);
  if (F.fire_r.z > 0.) { let o = fire_over(v.uv); let f = max(o.x, o.y * .6); a = mix(a, .72, f); trust *= 1. - f; }
  
  // A line thinner than a pixel is missed by many frames. Where the past shows such a line on the same surface, it is allowed to stay.
  let still_ = trust * smoothstep(.35, .85, own) * step(zf, zn * 1.03); let r0 = HR[0]; let r1 = HR[1]; let r2 = HR[2]; let r3 = HR[3]; let r4 = HR[4];
  let ridge = max(min(abs(r0 - r1), abs(r0 - r2)) * step(0., (r0 - r1) * (r0 - r2)), min(abs(r0 - r3), abs(r0 - r4)) * step(0., (r0 - r3) * (r0 - r4)));
  let e = sg * mix(1.1, mix(1.5, 4., smoothstep(.35, .85, own)), trust) + 1e-4 + 2. * ridge * still_; let d = h - m1; let k = max(max(abs(d.x / e.x), abs(d.y / e.y)), abs(d.z / e.z)); if (k > 1.) { h = m1 + d / k; }
  a = mix(max(a, .16 * conf), a, trust); return TO(vec4f(itm(rgb(mix(h, cur, a))), ld), note);
}
// Velocity motion blur, reconstructed the way a shutter works: the fastest motion of each neighbourhood is found first, then
// every pixel gathers along it, letting fast things smear over still ones but never the other way round.
const SHUTTER = .24; const MAXB = 14.;
// In a photo the world stands still, so the blur is worked out instead: a camera that goes along with the car while the shutter is open sees
// everything but the car slide past.
fn spot(uv: vec2f, z: f32) -> vec3f { let q = F.inv_vp * vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), z, 1.); return q.xyz / q.w; }
fn pan(uv: vec2f, z: f32) -> vec2f {
  if (z <= 0. || K.f.w <= 0.) { return vec2f(0.); } let p = spot(uv, z); let r = p - F.car.xyz; let h = dot(r, F.car_up.xyz); let x = dot(r, F.car_fwd.xyz); let s = dot(r.xz, vec2f(-F.car_fwd.z, F.car_fwd.x));
  if (K.n.w > .5 && h > .03 && h < 1.6 && abs(x) < 2.4 && abs(s) < 1.02) { return vec2f(0.); }
  let b = F.vp_nj * vec4f(p, 1.); var a = F.vp_nj * vec4f(p + K.m.xyz * K.f.w, 1.); a.w = max(a.w, .35 * b.w); let v = (b.xy / b.w - a.xy / a.w) * vec2f(.5, -.5) * F.out.xy; return v * min(1., .055 * F.out.y / max(length(v), 1e-3));
}
fn shut_(uv: vec2f, q: vec2i, z: f32) -> vec2f { if (K.g.w > .5) { return pan(uv, z); } return shut(motion(uv, q, z)); }
fn shut(v: vec2f) -> vec2f { let p = v * F.out.xy * SHUTTER; return p * min(1., MAXB / max(length(p), 1e-4)); }
@fragment fn tile(v: V) -> @location(0) vec4f { let ts = F.out.xy / 16.; let o = floor(v.p.xy) / ceil(ts); let st = F.res.xy / ceil(ts) / 3.; var b = vec2f(0.); var l = -1.; for (var y = 0; y < 3; y++) { for (var x = 0; x < 3; x++) { let q = min(vec2i(o * F.res.xy + (vec2f(f32(x), f32(y)) + .5) * st), vec2i(F.res.xy) - 1); let w = shut_((vec2f(q) + .5) * F.res.zw, q, textureLoad(t_depth, q, 0)); let k = dot(w, w); if (k > l) { l = k; b = w; } } } return vec4f(b, 0., 1.); }
@fragment fn tile_max(v: V) -> @location(0) vec4f { let m = vec2i(textureDimensions(t0)) - 1; let t = vec2i(v.p.xy); var b = vec2f(0.); var l = -1.; for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let w = textureLoad(t0, clamp(t + vec2i(x, y), vec2i(0), m), 0).xy; let k = dot(w, w); if (k > l) { l = k; b = w; } } } return vec4f(b, 0., 1.); }
fn cone(d: f32, l: f32) -> f32 { return sat(1. - d / max(l, .5)); }
fn cylinder(d: f32, l: f32) -> f32 { return 1. - smoothstep(.95 * l, 1.05 * l + .01, d); }
fn blurred(uv: vec2f, px: vec2f) -> vec3f {
  let m = vec2i(F.out.xy) - 1; let j = ign(px, select(F.origin.w, K.n.z * 7., K.g.w > .5)) - .5; let vn = textureSampleLevel(t3, s_lin, uv + (vec2f(j, fract(j * 7.13 + .5) - .5)) * 14. * F.out.zw, 0.).xy; let ln = length(vn); let mid = max(textureSampleLevel(t0, s_lin, uv, 0.).rgb, vec3f(0.)); if (ln < .75) { return mid; }
  let mc = textureLoad(t2, clamp(vec2i(uv * F.out.xy), vec2i(0), m), 0); let vc = mc.x; let lc = mc.y; let N = select(select(clamp(i32(ln * .45), 9, 28), 40, F.jitter.w > .5 || K.g.w > .5), 140, F.jitter.w > 1.5); let fr = .26 * smoothstep(.02, .30, dot(uv - .5, uv - .5)); var w = 1. / max(vc, .7); var c = mid * w;
  for (var i = 0; i < N; i++) { let k = ((f32(i) + j + .5) / f32(N)) * 2. - 1.; let u = uv + vn * k * F.out.zw; let ms = textureLoad(t2, clamp(vec2i(u * F.out.xy), vec2i(0), m), 0); let vs = ms.x; let ls = ms.y; let T = abs(k) * ln; let f = sat(1. - (ls - lc) / (.06 * min(ls, lc))); let b = sat(1. - (lc - ls) / (.06 * min(ls, lc))); let a = f * cone(T, vs) + b * cone(T, vc) + cylinder(T, vs) * cylinder(T, vc) * 2.; w += a; let e = k * fr; let tint = vec3f(1. + e, 1., 1. - e); c += min(textureSampleLevel(t0, s_lin, u, 0.).rgb, vec3f(60.)) * tint * a; } return c / w;
}
// The fourth channel carries the share of light from things that outshine the picture (neon, lamps, fire, the sun): it glows on its own terms.
@fragment fn down(v: V) -> @location(0) vec4f { let o = 1. / vec2f(textureDimensions(t0)); var c = vec4f(0.); var w = 0.; for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { let s = min(textureSampleLevel(t0, s_lin, v.uv + vec2f(f32(x), f32(y)) * o * 1.3, 0.), vec4f(90.)); let k = f32(2 - abs(x)) * f32(2 - abs(y)); c += s * k; w += k; } } return c / w; }
@fragment fn down0(v: V) -> @location(0) vec4f { let o = 1. / vec2f(textureDimensions(t0)); let E = Xr[0] * exp2(K.c.w); var c = vec4f(0.); var w = 0.; for (var y = -1; y <= 1; y += 2) { for (var x = -1; x <= 1; x += 2) { let s = min(textureSampleLevel(t0, s_lin, v.uv + vec2f(f32(x), f32(y)) * o, 0.).rgb, vec3f(140.)); let l = lum(s); let k = 1. / (1. + l * .25); c += vec4f(s, min(max(l, .55 * max(s.r, max(s.g, s.b))) * E, 7.) / E * smoothstep(1.3, 3.2, max(s.r, max(s.g, s.b)) * E)) * k; w += k; } } return c / w; }
@fragment fn up(v: V) -> @location(0) vec4f { let o = 1. / vec2f(textureDimensions(t0)); var c = vec4f(0.); for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) { c += textureSampleLevel(t0, s_lin, v.uv + vec2f(f32(x), f32(y)) * o, 0.) * f32(2 - abs(x)) * f32(2 - abs(y)) / 16.; } } return c * vec4f(1., 1., 1., 1.05); }
// Lens flare, made from the picture itself, so it dies the moment something covers the light. An anamorphic lens draws every fierce light
// out into a level streak: three passes of nine taps, each reaching five times further. The last one adds the lights' reflections off the
// inner faces of the glass: upside down, out of focus, each coating with its own colour.
fn fierce(c: vec3f) -> vec3f { let l = lum(c) * Xr[0] * exp2(K.c.w); let day = 1. - F.weather.w; return c * smoothstep(2.5 + 9. * day, 9. + 16. * day, l) * min(1., (14. + 14. * day) / max(l, 1e-4)); }
fn streak(uv: vec2f, step_: f32) -> vec3f { let o = step_ / f32(textureDimensions(t0).x); var c = vec3f(0.); var w = 0.; for (var i = -4; i <= 4; i++) { let k = (exp(-abs(f32(i)) * step_ / 9.) + .22 * exp(-abs(f32(i)) * step_ / 42.)); c += textureSampleLevel(t0, s_lin, uv + vec2f(f32(i) * o, 0.), 0.).rgb * k; w += k; } return c / w; }
@fragment fn flare0(v: V) -> @location(0) vec4f { let o = 1. / vec2f(textureDimensions(t0)); var c = vec3f(0.); var w = 0.; for (var i = -4; i <= 4; i++) { let k = exp(-abs(f32(i)) / 34.); c += fierce(textureSampleLevel(t0, s_lin, v.uv + vec2f(f32(i) * o.x, 0.), 0.).rgb) * k; w += k; } return vec4f(min(c / w, vec3f(60.)), 1.); }
@fragment fn flare1(v: V) -> @location(0) vec4f { return vec4f(streak(v.uv, 5.), 1.); }
@fragment fn flare2(v: V) -> @location(0) vec4f {
  var c = streak(v.uv, 25.); let l = lum(c); let warm = sat(F.light_col.w * (1. - F.weather.w)); c = mix(c, l * mix(vec3f(.42, .72, 1.75), vec3f(1.30, .95, .66), warm), .62) * 1.6;
  let p = v.uv - .5; var g = vec3f(0.); let G = array(vec4f(-1.55, 1., .62, .36), vec4f(-.72, .50, .62, 1.), vec4f(.42, 1., .55, .42), vec4f(-2.6, .55, .75, .95)); let W = array(.55, .30, .40, .35);
  for (var i = 0; i < 4; i++) { let u = p * G[i].x + .5; let e = length((u - .5) * vec2f(1., .8)); let f = smoothstep(.52, .20, e); if (f <= 0.) { continue; } g += vec3f(fierce(textureSampleLevel(t1, s_lin, u + p * .012, 0.).rgb).r, fierce(textureSampleLevel(t1, s_lin, u, 0.).rgb).g, fierce(textureSampleLevel(t1, s_lin, u - p * .012, 0.).rgb).b) * G[i].yzw * W[i] * f; }
  return vec4f(c + g * .09 * warm, 1.);
}
// Eye adaptation from a small bloom level, weighted to the middle of the frame.
@compute @workgroup_size(1) fn expose() { let n = vec2i(textureDimensions(t0)); var s = 0.; var w = 0.; for (var y = 0; y < n.y; y++) { for (var x = 0; x < n.x; x++) { let u = (vec2f(f32(x), f32(y)) + .5) / vec2f(n) - vec2f(.5, .55); let k = exp(-dot(u, u) * 5.); s += log2(max(lum(textureLoad(t0, vec2i(x, y), 0).rgb), 1e-4)) * k; w += k; } } let l = s / w; let tgt = clamp(exp2(-l * .74 - 2.05), .10, 5.5); let old = X[0]; let k = 1. - exp(-F.counts.w * select(1.4, 3.2, tgt < old)); X[0] = select(mix(old, tgt, k), tgt, old <= 0. || F.origin.w < 2.); }
fn agx(c0: vec3f) -> vec3f { let m = mat3x3f(.842479, .0423283, .0423757, .0784336, .878469, .0784336, .0792238, .0791661, .879143); var c = m * c0; c = clamp(log2(max(c, vec3f(1e-10))), vec3f(-12.47393), vec3f(4.026069)); c = (c + 12.47393) / 16.5; let c2 = c * c; let c4 = c2 * c2; return 15.5 * c4 * c2 - 40.14 * c4 * c + 31.96 * c4 - 6.868 * c2 * c + .4298 * c2 + .1191 * c - .00232; }
fn agx_out(c: vec3f) -> vec3f { let m = mat3x3f(1.19688, -.0528968, -.0529716, -.0980209, 1.1519, -.0980434, -.0990297, -.0989612, 1.15107); return max(m * c, vec3f(0.)); }
// Rain hanging in the air beyond the near drops: three depths of fine falling threads, lit by whatever is behind them.
fn veil(uv: vec2f) -> f32 {
  let q = F.inv_vp * vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), .05, 1.); let d = normalize(q.xyz / q.w - F.cam.xyz); let az = atan2(d.z, d.x); var s = 0.; let t = F.cam.w;
  for (var i = 0.; i < 3.; i += 1.) {
    let x = az * (46. + 34. * i) + d.y * (3. + F.cdrift.w * 5.) + i * 17.3; let c = floor(x); let h = hash21(vec2f(c, i * 7. + 3.)); let side = smoothstep(.13 + .05 * i, .0, abs(x - c - .3 - .4 * h)); if (side <= 0.) { continue; } let y = d.y * (2.4 + 1.3 * i) + t * (3.4 + 1.6 * h - .5 * i) + h * 31.; let r = floor(y); let f = y - r; let k = hash21(vec2f(c * 1.7 + r * 3.1, i + 11.));
    s += step(.42, k) * smoothstep(.0, .10, f) * smoothstep(.55, .12, f) * side * (1. - .22 * i);
  }
  return s * smoothstep(.95, .4, abs(d.y));
}
// Water on the glass. Beads sit still and slowly dry, heavier ones run down in fits and starts leaving a trail. Each one is a
// small lens showing the scene upside down. Returns where to look instead (in drop radii), the coverage and the distance out.
fn beads(p: vec2f, cells: f32, wet: f32, seed: f32) -> vec4f {
  let q = p * cells; let c = floor(q); let h = hash22(c + seed); let t = F.cam.w * (.05 + .06 * h.x) + h.y * 7.; let life = fract(t); let g = hash22(c + seed + floor(t) * 3.7); if (g.x > wet) { return vec4f(0.); }
  let d0 = (fract(q) - .5 - (g - .5) * .40) * vec2f(1., .84 + .1 * h.x); let most = (.08 + .25 * g.y * g.y * g.y) * 1.21; if (dot(d0, d0) > most * most) { return vec4f(0.); } let an = atan2(d0.y, d0.x); let r = (.08 + .25 * g.y * g.y * g.y) * smoothstep(0., .04, life) * smoothstep(1., .55, life) * (1. + .13 * sin(an * 2. + h.x * 20.) + .08 * sin(an * 3. + h.y * 20.)); let d = d0 / max(r, 1e-3); let l = length(d); return vec4f(d, smoothstep(1., .74, l), l);
}
fn runs(p: vec2f, wet: f32) -> vec4f {
  let n = 9.; let x = p.x * n; let c = floor(x); let h = hash22(vec2f(c, 41.)); let t = F.cam.w * (.10 + .09 * h.x) + h.y * 13.; let k = floor(t); let f = fract(t); let g = hash22(vec2f(c * 1.3, k * 2.1 + 5.)); if (g.x > wet * .6) { return vec4f(0.); }
  let y = -.1 + 1.3 * (f + .055 * sin(f * 37. + h.x * 9.)); let wob = .045 * sin(p.y * 13. + h.y * 20.) + .02 * sin(p.y * 31. + h.x * 9.); let dx = fract(x) - .5 - (g.y - .5) * .4 - wob; let dy = (p.y - y) * n; let d = vec2f(dx, dy * select(.60, 1., dy > 0.)) / .125; let l = length(d); let head = smoothstep(1., .72, l);
  let up = -dy; let beadsy = .55 + .45 * smoothstep(.25, .6, hash21(vec2f(floor(p.y * 90.), c + k))); let trail = smoothstep(.1, .6, up) * smoothstep(4.5, .0, up) * smoothstep(.052, .018, abs(dx)) * .42 * beadsy; return select(vec4f(dx / .052, 0., trail, .4), vec4f(d, head, l), head > trail);
}
// The glow the sun leaves in the lens. It fades as anything passes in front of it.
fn flare(uv: vec2f) -> vec3f {
  let q = F.vp_nj * vec4f(F.light.xyz, 0.); if (q.w <= .05 || F.light_col.w < .5) { return vec3f(0.); } let su = q.xy / q.w * vec2f(.5, -.5) + .5; if (any(su < vec2f(-.05)) || any(su > vec2f(1.05))) { return vec3f(0.); }
  let z = textureSampleLevel(t1, s_lin, clamp(su, vec2f(.002), vec2f(.998)), 0.).rgb / 5.; let b = min(z, vec3f(9.)) * smoothstep(1.2, 5., lum(z) * Xr[0]) * smoothstep(-.05, .06, min(min(su.x, su.y), min(1. - su.x, 1. - su.y))); if (lum(b) <= 0.) { return vec3f(0.); }
  let asp = vec2f(F.out.x * F.out.w, 1.); let gl = length((uv - su) * asp); return b * vec3f(1., .72, .44) * (exp(-gl * 26.) * .55 + exp(-gl * 7.) * .10);
}
// A wide aperture for the menus: the car stays sharp while everything behind it melts into discs of light.
fn bokeh(uv: vec2f, px: vec2f, amt: f32) -> vec3f {
  let m = vec2i(F.res.xy) - 1; let fz = max(length(F.car.xyz - F.cam.xyz), 2.); let zc = textureLoad(t_depth, clamp(vec2i(uv * F.res.xy), vec2i(0), m), 0); let coc = lens_c(zc, fz) * amt; let R = 15. * F.out.y / 1080. * amt; var c = textureSampleLevel(t0, s_lin, uv, 0.).rgb; var w = 1.;
  // Stills are drawn far larger than any screen: 72 points would lie so far apart that every bright edge repeats as thin outlines.
  let big = F.jitter.w > 1.5 && R > 30.; let N = select(72, 400, big); let j = select(0., ign(px, 0.) * 6.283, big);
  if (big) { c = min(c, vec3f(40.)) * .05; w = .05; } // or a bright letter keeps a sharp ghost of itself
  let far = .12 + max(coc, .30 * amt); // nothing further out than this can reach the point: things in front of the car are never blurrier than that
  for (var i = 1; i < N; i++) { let r = sqrt(f32(i) / f32(N - 1)); if (r > far) { break; } let a = f32(i) * 2.39996 + j; let u = uv + vec2f(cos(a), sin(a)) * r * R * F.out.zw; let zs = textureLoad(t_depth, clamp(vec2i(u * F.res.xy), vec2i(0), m), 0); let cs = lens_c(zs, fz) * amt; let near = select(min(cs, coc), cs, zs > zc); let k = smoothstep(r - .12, r + .02, near); let s = min(textureSampleLevel(t0, s_lin, u, 0.).rgb, vec3f(40.)); let b = k * (1. + min(lum(s), 8.) * .5); c += s * b; w += b; } return c / w;
}
// The blur is worked out for every second pixel only: it is wide and soft. How far out of focus each one is goes along, so that the full picture
// can pick what belongs to it: whatever is sharp stays exactly as it was drawn.
@group(0) @binding(11) var t5: texture_2d<f32>;
@fragment fn defocus(v: V) -> @location(0) vec4f { let fz = max(length(F.car.xyz - F.cam.xyz), 2.); let z = textureLoad(t_depth, clamp(vec2i(v.uv * F.res.xy), vec2i(0), vec2i(F.res.xy) - 1), 0); let k = lens_c(z, fz); return vec4f(select(bokeh(v.uv, v.p.xy, K.d.z), textureSampleLevel(t0, s_lin, v.uv, 0.).rgb, k < .012), k); }
fn melt(uv: vec2f, c: vec3f) -> vec3f {
  let k = lens_c(textureLoad(t_depth, clamp(vec2i(uv * F.res.xy), vec2i(0), vec2i(F.res.xy) - 1), 0), max(length(F.car.xyz - F.cam.xyz), 2.)); let R = 15. * F.out.y / 1080. * K.d.z * k; if (R < .35) { return c; }
  let n = vec2f(textureDimensions(t5)); let q = uv * n - .5; let i = vec2i(floor(q)); let f = fract(q); let m = vec2i(n) - 1; var s = vec3f(0.); var w = 0.;
  for (var j = 0; j < 4; j++) { let o = vec2i(j & 1, j >> 1u); let e = textureLoad(t5, clamp(i + o, vec2i(0), m), 0); let b = mix(1. - f.x, f.x, f32(o.x)) * mix(1. - f.y, f.y, f32(o.y)) * max(1. - abs(e.a - k) * 5., 0.) + 1e-5; s += e.rgb * b; w += b; }
  return mix(c, s / w, smoothstep(.35, 1.6, R));
}
// While driving, the lens only lets go of what is very far away and what is almost touching it. The road in between is sharp, and so is all of
// the car, however close the camera sits to it: only things nearer than its nearest corner go soft.
fn drive_c(l: f32) -> f32 { let d = .1 * l; let n = clamp(length(F.car.xyz - F.cam.xyz) - 2.4, .2, 3.6); return max(smoothstep(110., 520., d) * .42, smoothstep(n, n * .42, d)); }
fn drive_dof(uv: vec2f, px: vec2f, c0: vec3f) -> vec3f {
  let m = vec2i(F.out.xy) - 1; let co = drive_c(textureLoad(t2, clamp(vec2i(uv * F.out.xy), vec2i(0), m), 0).y); if (co < .05) { return c0; }
  let R = 4.6 * F.out.y / 1080. * co; let j = ign(px, F.origin.w) * 6.283; var c = c0; var w = 1.;
  for (var i = 0; i < 7; i++) { let r = sqrt((f32(i) + .5) / 7.); let a = f32(i) * 2.39996 + j; let u = uv + vec2f(cos(a), sin(a)) * r * R * F.out.zw; let k = smoothstep(.0, .5 * co, drive_c(textureLoad(t2, clamp(vec2i(u * F.out.xy), vec2i(0), m), 0).y)); let s = min(textureSampleLevel(t0, s_lin, u, 0.).rgb, vec3f(30.)); let b = k * (1. + min(lum(s), 5.) * .4); c += s * b; w += b; } return c / w;
}
// A real lens, for photos. A point at distance d is spread into a disc whose size goes with |1/focus - 1/d|. Each frame looks through its own
// few dozen spots of the glass, and the sheet the photo gathers on adds them up to a clean blur. Stopped down, the opening shows its blades;
// towards the edges of the picture the barrel cuts it to a lemon.
fn far_(uv: vec2f) -> f32 { return F.cloud_dark.w / max(textureLoad(t_depth, clamp(vec2i(uv * F.res.xy), vec2i(0), vec2i(F.res.xy) - 1), 0), 2e-5); }
fn disc(d: f32) -> f32 { return min(K.f.y * abs(1. / K.f.x - 1. / d), K.g.z); }
fn glass(i: i32, n: i32, turn: f32, edge: vec2f) -> vec3f { let r = sqrt((f32(i) + fract(turn * 2.7183)) / f32(n)); let a = f32(i) * 2.39996 + turn; let w = 1.0472; let b = cos(w * .5) / cos((a + .3) - w * (floor((a + .3) / w) + .5)); let o = vec2f(cos(a), sin(a)) * r * mix(1., b, K.f.z); return vec3f(o, step(length(o + edge), 1.)); }
fn photo_lens(uv: vec2f, px: vec2f, c0: vec3f) -> vec3f {
  let d0 = far_(uv); let r0 = disc(d0); let turn = (ign(px, 0.) + K.n.z * .618034) * 6.2832; let ctr = uv - .5; let edge = ctr * vec2f(F.out.x * F.out.w, 1.) * .75 * (1. - K.f.z); var c = c0; let own = textureSampleLevel(t2, s_lin, uv, 0.).x;
  if (r0 > .7) {
    let vn = select(vec2f(0.), textureSampleLevel(t3, s_lin, uv, 0.).xy, own > .75); var s = vec3f(0.); var w = 0.;
    for (var i = 0; i < 56; i++) { let o = glass(i, 56, turn, edge); if (o.z < .5) { continue; } let h = fract(f32(i) * .7548777 + turn) * 2. - 1.; let u = uv + (o.xy * r0 + vn * h) * F.out.zw; if (any(u < vec2f(0.)) || any(u > vec2f(1.))) { continue; }
      let d = far_(u); let e = length(o.xy * r0 + vn * h); let k = select(1., smoothstep(e - 1.5, e + .5, disc(d)), d < d0 * .97); let q = min(textureSampleLevel(t0, s_lin, u, 0.).rgb, vec3f(70.)); let g = k * (1. + .30 * min(lum(q), 12.)); s += q * g; w += g; }
    if (w > .01) { c = mix(c0, s / w, smoothstep(.7, 1.8, r0)); }
  }
  // What stands between the lens and the subject spreads over it.
  let rn = min(K.f.y * abs(1. / K.f.x - 1. / max(.4, K.f.x * .12)), K.g.z); if (rn > 1.5) {
    var s = vec3f(0.); var w = 0.; var n = 0.; for (var i = 0; i < 40; i++) { let o = glass(i, 40, turn + 1.7, edge); let u = uv + o.xy * rn * F.out.zw; n += 1.; if (o.z < .5 || any(u < vec2f(0.)) || any(u > vec2f(1.))) { continue; } let d = far_(u); if (d > min(K.f.x * .93, d0 * .97)) { continue; }
      // A small opening nearby counts for more: its light is spread over less of the picture.
      let r = disc(d); let e = length(o.xy) * rn; let k = smoothstep(e - 1.5, e + .5, r) * rn * rn / max(r * r, 1.); s += min(textureSampleLevel(t0, s_lin, u, 0.).rgb, vec3f(70.)) * k; w += k; }
    if (w > 0.) { c = mix(c, s / w, sat(w / n)); }
  }
  return c;
}
// A wheel turns under the open shutter. Its spokes smear into an arc round the hub, while the brake behind them stands still.
fn spin(uv: vec2f, px: vec2f, c0: vec3f) -> vec3f {
  let z = textureLoad(t_depth, clamp(vec2i(uv * F.res.xy), vec2i(0), vec2i(F.res.xy) - 1), 0); if (K.n.w < .5 || z <= 0.) { return c0; } let p = spot(uv, z);
  for (var i = 0; i < 4; i++) {
    let H = K.hub[i]; let A = K.axle[i].xyz; if (H.w < .02 || dot(A, F.cam.xyz - H.xyz) <= 0.) { continue; } let q = p - H.xyz; let ax = dot(q, A); let r = length(q - A * ax); if (r > .328 || ax < -.12 || ax > .22) { continue; }
    let j = ign(px, K.n.z * 3.); var s = vec3f(0.); var n = 0.; var gap = 0.; var b = vec3f(0.); var m = 0.;
    for (var k = 0; k < 28; k++) { let a = H.w * ((f32(k) + j) / 28. - .5); let o = q * cos(a) + cross(A, q) * sin(a) + A * ax * (1. - cos(a)); let f = F.vp_nj * vec4f(H.xyz + o, 1.); let u = f.xy / f.w * vec2f(.5, -.5) + .5; let zz = textureLoad(t_depth, clamp(vec2i(u * F.res.xy), vec2i(0), vec2i(F.res.xy) - 1), 0); let g = spot(u, zz) - H.xyz; let gx = dot(g, A); if (length(g - A * gx) > .35 || gx < -.2 || gx > .25) { continue; }
      let t = textureSampleLevel(t0, s_lin, u, 0.).rgb; if (gx > IN) { s += t; n += 1.; } else { let e = exp(-abs(a) * 9.) + .002; b += t * e; m += e; gap += 1.; } }
    if (n + gap < 1.) { return c0; } let back = select(s / max(n, 1.), b / max(m, 1e-4), m > 0.); return mix(c0, (s + back * gap) / (n + gap), smoothstep(.328, .312, r));
  } return c0;
}
/// Spokes lie further out along the axle than this, the brake further in.
const IN = .03;
fn lens_c(z: f32, fz: f32) -> f32 { let d = .1 / max(z, 1e-6); return sat((abs(d - fz) - 2.6) / max(d, .1) * 1.35) * select(1., .30, d < fz); } // what lies in front keeps its grain
@fragment fn final_(v: V) -> @location(0) vec4f { return develop(v); }
@group(1) @binding(0) var t_art: texture_2d<f32>;
@group(1) @binding(1) var t_haze: texture_2d<f32>;
@fragment fn photo_(v: V) -> @location(0) vec4f {
  var c = develop(v); if (K.n.x < .5) { return c; } let a = textureSampleLevel(t_art, s_lin, v.uv, 0.); if (a.a <= 0.) { return c; }
  // The letters stand on the road behind the car: whatever is nearer covers them, smoke included. Edges are smoothed over the frames.
  let j = fract(vec2f(.5) + K.n.z * vec2f(.7548777, .5698403)) - .5; let m = step(K.n.y, far_(v.uv + j * F.out.zw)) * (1. - sat(textureSampleLevel(t_haze, s_lin, v.uv, 0.).a)); return vec4f(mix(c.rgb, a.rgb, a.a * m), 1.);
}
// The film: contrast, the mix of colours, tinted shadows and highlights. The filter thumbnails in web/photo.js do the same sums.
fn tone(c: vec3f, k: f32) -> vec3f { let x = clamp(c, vec3f(0.), vec3f(1.)); return select(mix(c, vec3f(.42) + (c - .42) * .45, -k), mix(c, x * x * (3. - 2. * x), k), k > 0.); }
fn film_(c0: vec3f) -> vec3f {
  let c = tone(c0, K.g.x); var o = vec3f(dot(c, K.h[0].xyz), dot(c, K.h[1].xyz), dot(c, K.h[2].xyz)); let y = sat(lum(o)); o += vec3f(K.h[0].w, K.h[1].w, K.h[2].w) * (1. - y) * (1. - y) + K.l.xyz * y * y; o = tone(o, K.l.w); o = K.m.w * .16 + o * (1. - K.m.w * .22); return mix(c, max(o, vec3f(0.)), K.g.y);
}
/// The water on the glass at one spot: where to look instead, how much of it is water, how far out from the middle of the drop.
fn drops(uv: vec2f) -> vec4f {
  if (K.d.x <= .02 || F.jitter.z > 0.) { return vec4f(0.); } // the middle stays clearest, so the road can always be read
  let as_ = F.out.x * F.out.w; let p = vec2f(uv.x * as_, uv.y); let e = uv - vec2f(.5, .55); let wet = K.d.x * mix(.22, 1., smoothstep(.03, .24, dot(e, e))); var film = beads(p, 7., wet * .50, 3.); var fr = .34; if (film.z < .05) { film = beads(p + 7.3, 19., wet * .42, 19.); fr = .26; } let r = runs(p, wet); if (r.z > film.z) { film = r; fr = .22; }
  return vec4f(film.xy * fr * (.45 + .55 * film.w * film.w), film.zw);
}
// Drops and falling threads are soft shapes: worked out for every second pixel, once a frame. Weighted by the water, so that nothing dry leaks
// into the rim of a drop.
@group(0) @binding(12) var t_film: texture_2d<f32>;
@group(0) @binding(13) var t_veil: texture_2d<f32>;
struct GO { @location(0) film: vec4f, @location(1) veil: vec4f }
@fragment fn glass_(v: V) -> GO { let f = drops(v.uv); var t = 0.; if (F.weather.y > .02) { t = veil(v.uv); } return GO(vec4f(f.xy * f.z, f.z, f.w * f.z), vec4f(t)); }
fn develop(v0: V) -> vec4f {
  let v = v0; let as_ = F.out.x * F.out.w; var film = vec4f(0.);
  if (F.jitter.w > .5) { film = drops(v.uv); } else if (K.d.x > .02 && F.jitter.z <= 0.) { film = textureSampleLevel(t_film, s_lin, v.uv, 0.); film = vec4f(film.xy / max(film.z, 1e-4), film.z, film.w / max(film.z, 1e-4)); }
  //%if (F.jitter.z > .295 && F.jitter.z < .345) { var l = textureSampleLevel(t0, s_lin, v.uv, 0.).rgb * select(1., 2.3, F.jitter.z < .315) * Xr[0] * exp2(K.c.w) * K.b.rgb; l = agx(l); l = pow(max(l + K.c.rgb * (1. - l), vec3f(0.)), vec3f(1.12)); l = max(mix(vec3f(lum(l)), l, K.b.w * 1.38), vec3f(0.)); return vec4f(agx_out(l), 1.); }
  let ctr = v0.uv - .5; let r2 = dot(ctr, ctr); let o = F.out.zw; if (F.jitter.z > 0.) { return vec4f(textureSampleLevel(t0, s_lin, v.uv, 0.).rgb, 1.); }
  let vt = length(textureSampleLevel(t3, s_lin, v.uv, 0.).xy); let here = textureSampleLevel(t0, s_lin, v.uv, 0.).rgb; var c = here; let moving = smoothstep(1.2, 3.5, vt);
  if (K.d.z <= .02) {
  if (moving < 1.) { // contrast-aware sharpening gives back what the filter softened, without halos
    let m = here; let n = textureSampleLevel(t0, s_lin, v.uv - vec2f(0., o.y), 0.).rgb; let s = textureSampleLevel(t0, s_lin, v.uv + vec2f(0., o.y), 0.).rgb; let w = textureSampleLevel(t0, s_lin, v.uv - vec2f(o.x, 0.), 0.).rgb; let e = textureSampleLevel(t0, s_lin, v.uv + vec2f(o.x, 0.), 0.).rgb;
    let k = vec3f(lum(n), lum(s), lum(w)); let le = lum(e); let lm = lum(m); let mn = min(min(min(k.x, k.y), min(k.z, le)), lm); let mx = max(max(max(k.x, k.y), max(k.z, le)), lm); let amp = sqrt(sat(min(mn, max(mx * 1.6 - mx, 0.) + mn * .4) / max(mx, 1e-5))) * -.165; c = max((n + s + w + e) * amp + m, vec3f(0.)) / (1. + 4. * amp);
  }
  if (moving > 0.) { c = mix(c, blurred(v.uv, v.p.xy), moving); }
  if (K.g.w > .5) { c = spin(v.uv, v.p.xy, c); c = photo_lens(v.uv, v.p.xy, c); }
  if (K.g.w < .5 && K.d.z <= .02 && moving < .6 && K.a.w < .3) { c = drive_dof(v.uv, v.p.xy, c); }
  // Nitro: the edges of the view streak outwards. The road ahead stays clear.
  if (K.a.w > .02) {
    let d = (v.uv - vec2f(.5, .46)) * vec2f(1., .8); let far = smoothstep(.20, .62, length(d)); let L = far * K.a.w * .11; if (L > .001) {
      let j = ign(v.p.xy, F.origin.w); var s = c; var w = 1.; for (var i = 0; i < 8; i++) { let k = (f32(i) + j) / 8.; let u = v.uv - d * L * k; let fr = K.a.w * .10 * k; s += min(textureSampleLevel(t0, s_lin, u, 0.).rgb, vec3f(50.)) * vec3f(1. - fr, 1., 1. + fr); w += 1.; } c = mix(c, s / w, smoothstep(0., .25, far)); }
  }
  // A drop is a very short lens: the whole view is squeezed into it upside down, so its lower edge holds the sky and whatever
  // lights are really there. Nothing is painted on. Towards the rim light can no longer get through.
  if (film.z > .01) {
    let k = length(film.xy) / max(film.w, .02); let at = v.uv - film.xy * vec2f(1. / as_, 1.); let j = ign(v.p.xy, F.origin.w) * 6.2832; let sp = k * .16; var g = vec3f(0.);
    for (var i = 0; i < 8; i++) { let q = sqrt((f32(i) + .5) / 8.) * sp; let an = f32(i) * 2.39996 + j; g += min(textureSampleLevel(t0, s_lin, clamp(at + vec2f(cos(an) / as_, sin(an)) * q, vec2f(.002), vec2f(.998)), 0.).rgb, vec3f(30.)) * .125; }
    let soft = textureSampleLevel(t1, s_lin, clamp(at, vec2f(.002), vec2f(.998)), 0.).rgb / 5.; g = mix(g, soft, .35) * (1. - .55 * smoothstep(.62, 1., film.w)); c = mix(c, g, film.z);
  }
  } else { if (F.jitter.w > 1.5) { c = bokeh(v.uv, v.p.xy, K.d.z); } else { c = melt(v.uv, c); } }
  // The faintest colour fringe towards the corners, as real glass has.
  let ca = ctr * (smoothstep(.06, .5, r2) * .0034 * (1. - moving) + K.d.y * .022 * sqrt(r2)); if ((r2 > .06 || K.d.y > .02) && film.z < .01 && K.d.z < .02 && K.g.w < .5) { c = vec3f(c.r + textureSampleLevel(t0, s_lin, v.uv + ca, 0.).r - here.r, c.g, c.b + textureSampleLevel(t0, s_lin, v.uv - ca, 0.).b - here.b); }
  c = max(c, vec3f(0.)); let halo4 = textureSampleLevel(t1, s_lin, v.uv, 0.) / 5.; let halo = halo4.rgb; if (F.weather.y > .02) { var fall_ = 0.; if (F.jitter.w > .5) { fall_ = veil(v.uv); } else { fall_ = textureSampleLevel(t_veil, s_lin, v.uv, 0.).r; } c += (halo * .8 + c * .5 + vec3f(.004, .005, .007)) * fall_ * F.weather.y * F.weather.y * .55; } { // Bloom: light scattered in the lens. A little of everything spreads, and whatever outshines the picture spreads much more.
    if (K.e.z > 0.) { let E = Xr[0] * exp2(K.c.w); return vec4f(lum(c) * E / 8., halo4.a * E, max(c.r, max(c.g, c.b)) * E / 8., 1.); }
    c = mix(c, halo, .07) + halo / max(lum(halo), 1e-5) * halo4.a * K.e.x * mix(.35, 1., F.weather.w) / (1. + .9 * max(c.r, max(c.g, c.b)) * Xr[0] * exp2(K.c.w)); } c += flare(v0.uv) + textureSampleLevel(t4, s_lin, v.uv, 0.).rgb * K.e.y; c *= Xr[0] * exp2(K.c.w); c *= K.b.rgb; let fall = 1. / sq(1. + r2 * (.55 + .5 * K.d.w + .8 * K.d.y)); c *= mix(1., fall, K.a.x * 4.); let hdr = c;
  c = agx(c); c = pow(max(c + K.c.rgb * (1. - c), vec3f(0.)), vec3f(1.12)); let y = lum(c); c = max(mix(vec3f(y), c, K.b.w * 1.38), vec3f(0.)); c = agx_out(c); if (F.glow.w > .01) { let q = smoothstep(.02, .62, lum(c)); c = max(c * mix(vec3f(1.), mix(vec3f(.80, .95, 1.26), vec3f(1.06, 1.0, .90), q), F.glow.w * .75), vec3f(0.)); } if (K.g.w > .5) { c = film_(c); } { let gp = floor(v0.p.xy * 1080. / max(F.out.y, 720.) * 1.05); let gt = floor(F.cam.w * 24.) * 13.7; let g = hash21(gp + fract(gt * .137) * 91.7) + hash21(gp.yx + fract(gt * .271) * 57.3) - 1.; c += g * K.a.y * (.35 + 1.3 * sqrt(sat(y)) * (1. - .72 * sat(y))) * vec3f(1.04, .97, 1.08); }
  if (F.car_misc.w > .5) { let hl = max(lum(hdr) - 2.2, 0.); let b = min(hl * .16, 2.2); c += c * b; } return vec4f(c, 1.);
}
