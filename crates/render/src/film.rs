//! Cameras for films. CAM=kind:values, where a value is a number or `from>to` over the length of the shot.
//!
//! `rig:angle,height,distance,lens,aim height,aim sideways` flies along with the car; the angle counts in degrees from straight ahead of
//! it, so 180 is behind. `body:` is the same but bolted to the car, so it turns with it. `drone:` is `rig` without the rule that the
//! camera stays between the barriers. `post:second,right,height,lens[,aim height]` stands beside the road where the car will be at that
//! second and pans with it as it goes by. `way:second,` and the six values of `rig`, once for each stop with `|` in between, is a drone
//! that flies smoothly through all of its stops.
use afterglow_core::glam::{vec3, Vec3};
use afterglow_core::math::*;
use afterglow_core::{Game, Input};
use crate::look::Camera;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Rig, Body, Drone, Post }
#[derive(Clone)]
pub struct Film { stops: Vec<[f32; 7]>, kind: Kind, v: Vec<(f32, f32)>, yaw: Option<f32>, spot: Option<Vec3>, look: Option<Vec3>, lens: Option<f32>, zoom: bool }

/// `a>b` or a plain number, several with commas.
pub fn ramps(s: &str) -> Vec<(f32, f32)> {
    s.split(',').map(|x| { let (a, b) = x.split_once('>').unwrap_or((x, x)); (a.trim().parse().unwrap(), b.trim().parse().unwrap()) }).collect()
}
pub fn along(v: (f32, f32), u: f32) -> f32 { v.0 + (v.1 - v.0) * u }

impl Film {
    pub fn new(s: &str) -> Self {
        let (k, v) = s.split_once(':').unwrap();
        if k == "way" {
            let stops = v.split('|').map(|x| { let n: Vec<f32> = x.split(',').map(|x| x.trim().parse().unwrap()).collect(); n.try_into().expect("a stop is seven numbers") }).collect();
            return Film { stops, ..Film::of(Kind::Drone, &[]) };
        }
        let kind = match k { "rig" => Kind::Rig, "body" => Kind::Body, "drone" => Kind::Drone, "post" => Kind::Post, _ => panic!("no camera called {k}") };
        Film { stops: vec![], kind, v: ramps(v), yaw: None, spot: None, look: None, lens: None, zoom: false }
    }
    pub fn of(kind: Kind, v: &[(f32, f32)]) -> Self { Film { stops: vec![], kind, v: v.to_vec(), yaw: None, spot: None, look: None, lens: None, zoom: false } }
    /// A camera waiting at `spot` for the car to come by, zooming to keep it `fill` of the picture's height; `wide` is its widest lens.
    pub fn post(spot: Vec3, fill: f32, wide: f32, aim: f32) -> Self { Film { spot: Some(spot), zoom: true, ..Film::of(Kind::Post, &[(fill, fill), (0.0, 0.0), (0.0, 0.0), (wide, wide), (aim, aim)]) } }
    /// The same camera before its first frame.
    pub fn fresh(self) -> Self { Film { yaw: None, look: None, lens: None, ..self } }
    /// For a camera on a post: drive ahead in secret to see where the car will come by. `lead` is how long until the shot starts.
    pub fn scout(&mut self, g: &Game, plan: Option<&[Input]>, step: usize, lead: f32) {
        if self.kind != Kind::Post { return; }
        let mut g = g.clone();
        let n = ((lead + self.v[0].0) / afterglow_core::game::STEP) as usize;
        for i in 0..n { let inp = plan.and_then(|p| p.get(step + i).copied()).unwrap_or_else(|| g.bot()); g.tick(inp); g.events.clear(); }
        self.spot = Some(g.track.at(g.car.s).at(self.v[1].0, self.v[2].0));
    }
    /// For `way:`: where it is after `t` seconds. A curve through the stops that never overshoots one.
    pub fn fly(&mut self, t: f32) {
        let s = &self.stops;
        if s.is_empty() { return; }
        let i = s.iter().rposition(|x| x[0] <= t).unwrap_or(0).min(s.len() - 2);
        let slope = |i: usize, k: usize| (s[i + 1][k] - s[i][k]) / (s[i + 1][0] - s[i][0]);
        let lean = |i: usize, k: usize| { if i == 0 || i + 1 == s.len() { return 0.0; } let (a, b) = (slope(i - 1, k), slope(i, k)); if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) } };
        let h = s[i + 1][0] - s[i][0];
        let u = ((t - s[i][0]) / h).clamp(0.0, 1.0);
        let (u2, u3) = (u * u, u * u * u);
        self.v = (1..7).map(|k| { let x = s[i][k] * (2.0 * u3 - 3.0 * u2 + 1.0) + lean(i, k) * h * (u3 - 2.0 * u2 + u) + s[i + 1][k] * (3.0 * u2 - 2.0 * u3) + lean(i + 1, k) * h * (u3 - u2); (x, x) }).collect();
    }
    /// `u` runs from 0 to 1 over the shot.
    pub fn frame(&mut self, cam: &mut Camera, g: &Game, u: f32, dt: f32, time: f32) {
        let at = |i: usize, d: f32| self.v.get(i).map_or(d, |v| along(*v, u.clamp(0.0, 1.0)));
        let (p, yaw) = g.pose();
        let n = |s: f32| (vnoise(time * 2.2, s) - 0.5) * 2.0;
        if self.kind == Kind::Post {
            let eye = self.spot.unwrap();
            // The hand on the camera is a touch late, and leads again once the car has gone by.
            let want = p + Vec3::Y * at(4, 0.6);
            let look = self.look.map_or(want, |l| l + (want - l) * (1.0 - (-22.0 * dt).exp()) + vec3(g.car.vdir.cos(), 0.0, g.car.vdir.sin()) * g.car.speed * dt * 0.95);
            let look = want + (look - want).clamp_length_max(1.6);
            self.look = Some(look);
            let far = (look - eye).length();
            // With a first value above 0 the lens follows too: that is how much of the picture's height a car's length should fill.
            let fill = at(0, 0.0);
            let lens = if self.zoom && fill > 0.0 { (2.0 * (2.2 / (far * fill)).atan()).to_degrees().clamp(11.0, at(3, 40.0)) } else { at(3, 30.0) };
            let lens = self.lens.map_or(lens, |l| damp(l, lens, if self.zoom { 9.0 } else { 5.0 }, dt));
            self.lens = Some(lens);
            (cam.pos, cam.look, cam.fov, cam.roll) = (eye, look + vec3(n(1.0), n(2.0), n(3.0)) * 0.004 * far * (lens / 30.0).min(1.0), lens, 0.0);
            return;
        }
        let base = if self.kind == Kind::Body { yaw } else {
            let y = self.yaw.map_or(g.car.vdir, |y| y + wrap_angle(g.car.vdir - y) * (1.0 - (-4.5 * dt).exp()));
            self.yaw = Some(y);
            y
        };
        let a = base + at(0, 180.0).to_radians();
        let (f, r) = (vec3(a.cos(), 0.0, a.sin()), vec3(a.sin(), 0.0, -a.cos()));
        let mut eye = p + f * at(2, 5.0) + Vec3::Y * at(1, 1.0);
        let q = { let (s, l) = g.track.project(eye.x, eye.z, g.car.s); let q = g.track.at(s); if self.kind != Kind::Drone { let lim = q.hw - 0.3; if l.abs() > lim { eye += q.right() * (l.signum() * lim - l); } } q };
        eye.y = eye.y.max(q.p.y + 0.2);
        let shake = (0.006 + 0.00016 * g.car.speed) * if self.kind == Kind::Drone { 0.5 } else { 1.0 };
        let quick = |s: f32| (vnoise(time * 13.0, s) - 0.5) * 2.0;
        eye += vec3(quick(1.0), quick(2.0), quick(3.0)) * shake * 0.5;
        (cam.pos, cam.look, cam.fov, cam.roll) = (eye, p + Vec3::Y * at(4, 0.6) + r * at(5, 0.0) + vec3(n(4.0), n(5.0), n(6.0)) * shake * 1.5, at(3, 45.0), n(7.0) * 0.006);
    }
}
