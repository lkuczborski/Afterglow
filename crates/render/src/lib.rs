//! Afterglow renderer: deferred HDR with probe GI, cascaded soft shadows, SSR, volumetrics and TAA.
//! Runs on Metal natively and WebGPU in the browser from the same code.
pub mod atmo;
pub mod driver;
pub mod fx;
pub mod garage;
pub mod gpu;
pub mod film;
pub mod look;
pub mod pace;
pub mod pack;
pub mod show;
pub mod photo;

pub mod tex;
use afterglow_core::geo::Vertex;
use afterglow_core::hazard::{Body, Item};
use afterglow_core::math::*;
use afterglow_core::meta::{CarSpec, CARS};
use afterglow_core::world::{Block, Key, Kind, World};
use afterglow_core::*;
use bytemuck::{Pod, Zeroable};
use glam::{vec3, vec4, Mat4, Quat, Vec3, Vec4};
use gpu::*;
use look::*;
use std::collections::HashMap;
use wgpu::util::DeviceExt;
use wgpu::*;

/// Axles of ordinary traffic: front and rear along the vehicle, front and rear half track to the outside of the tyre, wheel radius; the front and rear wheel.
const ROLL: [(&str, [f32; 5], &str, &str); 4] = [
    ("hatch", [1.300, -1.300, 0.842, 0.856, 0.318], "wheel2", "wheel2"), ("saloon", [1.365, -1.365, 0.814, 0.859, 0.318], "wheel2", "wheel2"),
    ("van", [1.4125, -1.4125, 0.823, 0.821, 0.318], "wheel2", "wheel2"), ("truck", [2.557, -1.643, 0.981, 1.140, 0.403], "twheel_f", "twheel_r"),
];
/// The four wheels of a traffic vehicle standing at `base`, turned by `spin`.
fn rolling(name: &str, base: Mat4, spin: f32) -> Option<[(&'static str, Mat4, Mat4); 4]> {
    let (_, [a, b, t, u, r], front, rear) = *ROLL.iter().find(|x| x.0 == name)?;
    Some([(a, -t, front), (a, t, front), (b, -u, rear), (b, u, rear)].map(|(x, z, mesh)| {
        let far = z > 0.0;
        let side = if far { Mat4::from_rotation_y(std::f32::consts::PI) } else { Mat4::IDENTITY };
        (mesh, base * Mat4::from_translation(vec3(x, r, z)), side * Mat4::from_rotation_z(if far { spin / r } else { -spin / r }))
    }))
}
const ALLOY: [u8; 4] = [196, 199, 204, 255];
/// Over which distances a model of this size gives way to its light version.
fn detail(r: f32) -> (f32, f32) { let e = (r * 18.0).clamp(34.0, 95.0); (e * 0.8, e) }
/// How much of a pattern of dots shows, as the shader reads it: `out` counts down what is leaving, otherwise up what is coming.
fn dither(a: f32, out: bool) -> u8 { if out { 128 + (a * 126.0) as u8 } else { (a * 127.0) as u8 } }
/// Paint of ordinary traffic.
const PAINT: [[f32; 3]; 6] = [[0.72, 0.70, 0.66], [0.30, 0.05, 0.04], [0.05, 0.12, 0.22], [0.50, 0.52, 0.55], [0.55, 0.38, 0.08], [0.08, 0.16, 0.10]];
const HDR: TextureFormat = TextureFormat::Rgba16Float;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const NEAR: f32 = 0.12;
/// Shader source built into the program. Natively, WGSL=<folder> reads it from disk instead, to try things without rebuilding.
/// Hinge of the hidden headlamps per car: metres ahead of the centre, height, and how far they turn. The model builder prints these.
const POPUP: [(f32, f32, f32); 6] = [(0.0, 0.0, 0.0), (1.802, 0.6840, 0.7518), (0.0, 0.0, 0.0), (0.0, 0.0, 0.0), (1.556, 0.6999, 0.5020), (0.0, 0.0, 0.0)];
macro_rules! wgsl { ($n:literal) => { &*shader_text($n, include_str!(concat!("../shaders/", $n))) } }
fn shader_text(_name: &str, text: &'static str) -> std::borrow::Cow<'static, str> {
    #[cfg(not(target_arch = "wasm32"))]
    // Lines starting with //% belong to the recorder's look inside the renderer (LAYER=20..34).
    if std::env::var_os("LAYER").is_some() {
        // The browser knows no @builtin(barycentric), so it comes in only here: where in its triangle a pixel lies.
        return text.replace("//%", "").replace("@fragment fn fs(v: VO) -> G { return shade(v); }", "@fragment fn fs(v: VO, @builtin(barycentric) b: vec3f) -> G { return wired(shade(v), b); }")
            .replace("fn fs_cut(v: VO) -> G {", "fn fs_cut(v: VO, @builtin(barycentric) b: vec3f) -> G {").replace("  return shade(v);\n}", "  return wired(shade(v), b);\n}").into();
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(t) = std::env::var_os("WGSL").and_then(|d| std::fs::read_to_string(std::path::Path::new(&d).join(_name)).ok()) { return t.into(); }
    text.into()
}
const SH: [u32; 3] = [48, 12, 48];
/// Moving things per frame, and behind them the bones of up to eight drivers.
const DYN: usize = 256 + 8 * driver::BONES;
const CELL: f32 = 3.0;
const HC: u32 = 256;
const HC_SIZE: f32 = 160.0;
/// Sharpest and blurred levels of the surroundings captured for reflections: the blur starts from the 128-pixel one.
const CUBE_BLUR: u32 = 6;
const BLOOM: usize = 6;
const LAMPS: usize = 40;
/// The picture is divided into this many tiles, each with a list of the lamps that can reach it. Same as in common.wgsl.
const TILES: (usize, usize) = (24, 14);
/// The smaller tiles the graphics chip sorts them into once it knows what is visible.
const FINE: (usize, usize) = (64, 40);
/// Distances (metres) over which things dissolve: fine blocks, the coarse landscape, tree meshes into cards.
const NEAR_FADE: (f32, f32) = (540.0, 620.0);
const FAR_FADE: (f32, f32) = (2050.0, 2330.0);
const CARD: [(f32, f32); 2] = [(94.0, 122.0), (58.0, 74.0)];
const TUFTS: f32 = 98.0;
const PANO: (u32, u32) = (1024, 512);

/// Frames spent painting one cloud picture, and dissolving into the last.
const CLOUD_FRAMES: u32 = 192;
/// Three cloud pictures take turns: the sky dissolves from `a` to `b` while the third is painted out of sight.
#[derive(Clone, Copy, Default)]
struct Deck { step: u32, a: usize, at: [Vec4; 3], live: bool, /// Only one picture painted so far: it stands for both.
    first: bool }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct FrameU { vp: Mat4, vp_nj: Mat4, inv_vp: Mat4, prev_vp: Mat4, shadow: [Mat4; 3], cam: Vec4, light: Vec4, light_col: Vec4, sun: Vec4, zenith: Vec4, mid: Vec4, horizon: Vec4, glow: Vec4, cloud_lit: Vec4, cloud_dark: Vec4, res: Vec4, jitter: Vec4, origin: Vec4, weather: Vec4, fog: Vec4, gi: Vec4, gi_prev: Vec4, hc: Vec4, car: Vec4, car_fwd: Vec4, car_misc: Vec4, counts: Vec4, atm: Vec4, night_lo: Vec4, night_hi: Vec4, cloudp: Vec4, cdrift: Vec4, clight: Vec4, out: Vec4, cube_at: [Vec4; 6], fine: Vec4, fire: [Vec4; 4], fire_a: Vec4, fire_b: Vec4, fire_s: [Vec4; 4], fire_v: Vec4, fire_r: Vec4, sky_a: Vec4, sky_b: Vec4, hill: Mat4, car_up: Vec4, small: Vec4 }
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
struct Inst { r: [Vec4; 3], tint: [u8; 4], tint2: [u8; 4], glow: f32, flex: f32 }
impl Inst {
    fn new(m: Mat4, tint: [u8; 4], glow: f32, flex: f32) -> Self { let t = m.transpose(); Inst { r: [t.x_axis, t.y_axis, t.z_axis], tint, tint2: [255; 4], glow, flex } }
    fn shift(mut self, o: Vec3) -> Self { self.r[0].w -= o.x; self.r[1].w -= o.y; self.r[2].w -= o.z; self }
}
#[derive(Clone, Copy, Debug, Default)]
struct MeshRef { first: u32, count: u32, base: i32, radius: f32, leaf: bool }
struct PropG { lods: [u16; 3], inst: Inst, p: Vec3, r: f32, class: Class, bush: bool }
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class { Tree, Small, Solid, Over }
type Geo = Option<(Buffer, Buffer, u32)>;
struct BlockG { vb: Geo, cards: Geo, origin: Vec3, centre: Vec3, radius: f32, props: Vec<PropG>, lights: Vec<afterglow_core::world::Light>, chunk: bool, far: bool }

#[derive(Clone, Copy, Debug)]
pub struct Quality { pub scale: f32, pub shadow: u32, pub gi: bool, pub cube: u32, pub particles: f32, pub sky: u32 }
impl Quality {
    pub const ULTRA: Quality = Quality { scale: 1.0, shadow: 3072, gi: true, cube: 512, particles: 1.0, sky: 3072 };
    pub const HIGH: Quality = Quality { scale: 0.77, shadow: 2048, gi: true, cube: 256, particles: 1.0, sky: 2048 };
    pub const MEDIUM: Quality = Quality { scale: 0.67, shadow: 1024, gi: true, cube: 128, particles: 0.7, sky: 2048 };
    pub const LOW: Quality = Quality { scale: 0.52, shadow: 1024, gi: true, cube: 0, particles: 0.45, sky: 1536 };
}

/// Presentation state shared by every platform shell: world streaming, camera, sky and effects.
pub struct Stage { pub air: atmo::Atmo, pub world: World, pub director: Director, pub cam: Camera, pub fx: fx::Fx, pub look: Look, pub time: f32, seed: u64,
    /// Water on the glass, the jolt of a hit, how far the background is out of focus, seconds of slow motion left, and glass seen through at speed.
    pub lens: f32, pub jolt: f32, pub focus: f32, pub slow: f32, pub rush: f32,
    /// A camera that somebody else holds: a film shot, or the player taking a photo.
    pub held: Option<Camera>,
    /// The camera in the player's hands, with the world standing still.
    pub photo: Option<photo::Photo>,
    /// Width over height of the last picture.
    pub shape: f32,
    /// The hall with all the cars, while it is on screen.
    pub garage: Option<garage::Garage> }
impl Stage {
    pub fn new(g: &Game) -> Self {
        let mut s = Stage { air: atmo::Atmo::new(), world: World::new(g.track.seed), director: Director::default(), cam: Camera::default(), fx: fx::Fx::default(), look: Look::default(), time: 0.0, seed: g.track.seed, lens: 0.0, jolt: 0.0, focus: 0.0, slow: 0.0, rush: 0.0, held: None, photo: None, shape: 1.78, garage: None };
        while !s.world.update(&g.track, g.car.s, 4000) {}
        s
    }
    /// Everything the HUD needs, in a fixed order (see web/hud.js). 30 and 31 are for the browser to fill in.
    pub fn view(&self, g: &Game) -> Vec<f32> {
        let c = &g.car;
        let rival = g.rival.as_ref().map_or(0.0, |r| r.car.s - c.s);
        let near = g.traffic.iter().map(|t| (t.p - c.pos).length()).fold(999.0f32, f32::min);
        vec![
            g.phase as u8 as f32, g.score, g.pending * g.mult, g.mult, (g.chain_left / g.window()).clamp(0.0, 1.0), g.combo as f32, g.streak as f32, g.light, c.speed * 3.6, c.gear as f32,
            c.rpm, c.charge, c.drifting as u8 as f32, c.slip, c.s, g.region as u8 as f32, g.fade, g.medal as f32, rival, g.rival.as_ref().map_or(0.0, |r| r.tandem),
            c.throttle, c.slide, c.heat, c.surface, self.director.tunnel, c.boost, g.intensity(), c.tuning.voice as u8 as f32, self.look.rain, near,
            0.0, 0.0, g.time, g.glow, c.steer, c.front_slide, self.look.night, self.jolt,
            c.aim, c.sweet, c.spun as u8 as f32, c.locked as u8 as f32, c.aim_v, c.nitro, c.burn,
            Self::bend(g),
        ]
    }
    /// The next bend that asks for something new, about two seconds before it starts: its curvature, right positive, or 0.
    fn bend(g: &Game) -> f32 {
        let (c, now) = (&g.car, g.track.at(g.car.s).k);
        let v = c.speed.max(12.0);
        let mut peak = 0.0f32;
        for i in 0..14 {
            let k = g.track.at(c.s + v * (0.5 + i as f32 * 0.13) + i as f32).k;
            if k.abs() > peak.abs() { peak = k; }
        }
        // Already in it, turning the same way just as hard: nothing to announce.
        if peak * now > 0.0 && now.abs() > 0.6 * peak.abs() { 0.0 } else { peak }
    }
    /// Swap to a new run without tearing down the renderer.
    pub fn reset(&mut self, g: &Game) { self.swap(g, World::new(g.track.seed)); }
    /// The same with a world that is partly or wholly built.
    pub fn swap(&mut self, g: &Game, world: World) {
        let old = self.world.keys();
        self.world = world;
        self.world.removed = old;
        self.garage = None;
        self.held = None;
        self.photo = None;
        self.seed = g.track.seed;
        self.director = Director::default();
        self.cam.cut();
        (self.lens, self.jolt, self.slow, self.rush) = (0.0, 0.0, 0.0, 0.0);
        self.fx.clear();
        while !self.world.update(&g.track, g.car.s, 4000) {}
    }
    pub fn event(&mut self, e: &Event, g: &Game) {
        self.fx.event(e, g);
        match e {
            Event::Crash(h) => { self.jolt = (0.45 + 0.6 * h).min(1.0); if *h > 0.35 { self.slow = 0.55 + 0.35 * h; } }
            Event::Spin => { self.jolt = 0.4; self.slow = 0.7; }
            Event::Contact { hard, .. } => { self.jolt = self.jolt.max(0.5 * hard); self.cam.kick(0.5 * hard); }
            Event::Pool(k) => self.lens = (self.lens + 0.10 * k).min(1.0),
            Event::Splash { .. } => self.lens = (self.lens + 0.55).min(1.0),
            Event::Boost(_) => { self.rush = (self.rush + 0.5).min(1.0); self.jolt = self.jolt.max(0.16); }
            _ => {}
        }
        match e { Event::Crash(h) => self.cam.kick(0.5 + 0.6 * h), Event::Clip { .. } => self.cam.kick(0.16), Event::Boost(_) => self.cam.kick(0.34), Event::Fireworks => self.director.flash = 0.4, Event::Lightning(b) => self.director.strike(b), _ => {} }
    }
    /// How much game time a real moment is worth: big hits play out slowly for half a second, then catch up.
    pub fn pace(&mut self, dt: f32) -> f32 {
        self.slow = (self.slow - dt).max(0.0);
        dt * (1.0 - 0.74 * smooth(0.0, 0.32, self.slow))
    }
    /// Swap the road for the garage. `g` becomes a stage without a play: nothing in it moves until the next `reset`.
    pub fn enter(&mut self, g: &mut Game, specs: [CarSpec; CARS.len()], car: usize) {
        let old = self.world.keys();
        self.world = garage::hall(g);
        self.world.removed = old;
        let k = self.fx.quality;
        self.fx = fx::Fx::default();
        self.fx.quality = k;
        self.director = Director::default();
        (self.lens, self.jolt, self.slow, self.rush, self.focus) = (0.0, 0.0, 0.0, 0.0, 0.5);
        self.garage = Some(garage::Garage::new(g, specs, car));
    }
    pub fn tick(&mut self, g: &Game, dt: f32, aspect: f32) {
        self.shape = aspect;
        if self.photo.is_some() { self.pose(g, dt, aspect); return; }
        self.time += dt;
        if let Some(h) = &mut self.garage {
            h.tick(dt);
            h.frame(&mut self.cam, aspect);
            self.look = self.director.indoors(&self.air);
            return;
        }
        self.world.update(&g.track, g.car.s, 3);
        self.look = self.director.update(g, &self.air, dt);
        self.cam.update(g, self.time, dt, aspect);
        if let Some(c) = &self.held { (self.cam.pos, self.cam.look, self.cam.fov, self.cam.roll) = (c.pos, c.look, c.fov, c.roll); }
        let wet = if self.director.tunnel > 0.5 { 0.0 } else { self.look.rain * 0.85 };
        self.lens = if wet > self.lens { damp(self.lens, wet, 0.8, dt) } else { damp(self.lens, wet, 0.45, dt) };
        self.jolt = damp(self.jolt, 0.0, 4.2, dt);
        self.focus = damp(self.focus, if self.cam.orbit.is_some() { self.cam.photo[5] } else { 0.0 }, 5.0, dt);
        self.rush = damp(self.rush, smooth(24.0, 52.0, g.car.speed) * 0.7 + g.car.boost * 0.03, 2.5, dt);
        // The edges only streak for a camera that looks where the car is going, and never across a car that fills the picture.
        if let Some(c) = &self.held {
            let ahead = (c.look - c.pos).normalize_or_zero().dot(vec3(g.car.vdir.cos(), 0.0, g.car.vdir.sin())).max(0.0);
            self.rush = self.rush.min(ahead * ahead * smooth(3.4, 5.6, (g.car.pos - c.pos).length()));
        }
        self.fx.update(g, self.cam.pos, self.time, dt, &self.look);
    }
}

struct Targets { /// Half-size occlusion and reflections, and the one-off hand-over from another resolution.
    past: [[Tex; 2]; 2], carry: Option<BindGroup>, ga: Tex, gn: Tex, gm: Tex, gv: Tex, depth: Tex, hdr: Tex, soft: [Tex; 2], lens: Tex, blur: Tex, glass: [Tex; 2], hist: [Tex; 2], tiles: [Tex; 2], bloom: Vec<Tex>, flare: [Tex; 2], w: u32, h: u32, /// Size of the small helper pictures, and how many full pixels fit across one of theirs.
    hw: u32, hh: u32, k: f32, groups: Vec<Groups> }
struct Groups { damp: BindGroup, light: BindGroup, sky: BindGroup, half: BindGroup, mist: BindGroup, fine: BindGroup, shade: BindGroup, screen: BindGroup, out: [BindGroup; 3], resolve: BindGroup, resolve_out: BindGroup, tile: BindGroup, tile_max: BindGroup, fx: BindGroup, soft: BindGroup, taa: BindGroup, down: Vec<BindGroup>, up: Vec<BindGroup>, flare: [BindGroup; 3], expose: BindGroup, last: BindGroup, defocus: BindGroup }
struct Layouts { damp: BindGroupLayout, sky: BindGroupLayout, flame: BindGroupLayout, half: BindGroupLayout, mist: BindGroupLayout, fine: BindGroupLayout, shade: BindGroupLayout, scene: BindGroupLayout, inst: BindGroupLayout, cube: BindGroupLayout, pane: BindGroupLayout, gi: BindGroupLayout, gi_out: BindGroupLayout, rl_out: BindGroupLayout, screen: BindGroupLayout, screen_out: BindGroupLayout, light: BindGroupLayout, fx: BindGroupLayout, post: BindGroupLayout, expose: BindGroupLayout, mip: BindGroupLayout, art: BindGroupLayout, conv_cube: BindGroupLayout, conv: BindGroupLayout, resolve: BindGroupLayout, pano: BindGroupLayout, atmo: BindGroupLayout, cloud: BindGroupLayout, cloud_sz: BindGroupLayout, decal: BindGroupLayout }
struct Pipes { damp: ComputePipeline, defocus: RenderPipeline, glass: RenderPipeline, flame: ComputePipeline, sky: RenderPipeline, calm: RenderPipeline, flare: [RenderPipeline; 3], half: ComputePipeline, mist: ComputePipeline, fine: ComputePipeline, shade: ComputePipeline, gbuf: RenderPipeline, gbuf_cut: RenderPipeline, shadow_cut: RenderPipeline, water: RenderPipeline, decal: RenderPipeline, pane: RenderPipeline, shadow: RenderPipeline, c_ground: RenderPipeline, c_over: RenderPipeline, c_over_chunk: RenderPipeline, c_low: RenderPipeline, c_low_chunk: RenderPipeline, cube: RenderPipeline, cube_sky: RenderPipeline, pano: RenderPipeline, atmo: RenderPipeline, cloud: RenderPipeline, conv: ComputePipeline, conv_cube: ComputePipeline, tile: RenderPipeline, tile_max: RenderPipeline, light: RenderPipeline, fx: RenderPipeline, soft: RenderPipeline, lay: RenderPipeline, taa: RenderPipeline, down0: RenderPipeline, down: RenderPipeline, up: RenderPipeline, last: RenderPipeline, photo: RenderPipeline, develop: RenderPipeline, relight: ComputePipeline, probes: ComputePipeline, ao: ComputePipeline, ssr: ComputePipeline, fog: ComputePipeline, resolve: ComputePipeline, expose: ComputePipeline }
const PASSES: usize = 9;
const MAIN: usize = 0;
const S0: usize = 1;
const CG: usize = 4;
const CO: usize = 5;
const CB: usize = 6;
/// Opaque props that are part-way through a distance fade; drawn with the cut-out pipeline.
const FADE: usize = 7;
/// Hills seen from the sun. Only light hanging in the air asks this map; the road itself always stays in the light the game is about.
const HILL: usize = 8;
const HILL_SIZE: u32 = 768;

pub struct Renderer {
    pub q: Quality,
    out: (u32, u32),
    pub hdr_out: bool,
    /// 0 off; 1 shadow, 2 GI, 3 AO, 4 screen reflections, 5 albedo, 6 normals, 7 fog.
    pub debug: u32,
    /// The picture as it stands after one step of the way, for films about the renderer: 20 triangles, 21 distance, 22 direction, 23 colour,
    /// 24 material; then light added up: 30 sun, 31 sky and bounced light, 32 lamps and neon, 33 reflections, 34 air. 0 is the finished picture.
    /// Needs the shaders of LAYER=.
    pub layer: u32,
    /// Keeps the eye's adaptation at this value instead of measuring it, so that unfinished pictures are as bright as they are in the finished one.
    pub expose: Option<f32>,
    /// Offline pictures take four times the reflection samples.
    pub fine_mirror: bool,
    /// Filming, where every frame may take its time: more samples for soft shadows.
    pub film: bool,
    /// This one frame is kept as a still: spend whatever it takes on its blurs.
    pub keep: bool,
    /// A photo gathers on its own sheet over many frames, each with its own grain of the blur; the count of frames on it, and what they showed.
    sheet: Option<Tex>,
    pub gathered: u32,
    gist: Vec<Vec4>,
    /// The lettering that stands behind the car.
    art: Tex,
    /// Ask how far away something in the picture is, and the answer once it is there (as bits; 0 = none yet).
    pub ask: Option<(f32, f32)>,
    pub told: std::sync::Arc<std::sync::atomic::AtomicU32>,
    l: Layouts,
    p: Pipes,
    t: Targets,
    meshes: Vec<MeshRef>,
    by_name: HashMap<String, u16>,
    vb: Buffer,
    ib: Buffer,
    blocks: HashMap<Key, BlockG>,
    /// Parts of the next run's world, already on the chip while the menu is still showing.
    ahead: HashMap<Key, BlockG>,
    /// The world was just swapped for the one sent ahead. Until then its parts must not be mistaken for the present ones: both use the same keys.
    moved: bool,
    frame_b: Buffer,
    look_b: Buffer,
    lamp_b: Buffer,
    tile_b: Buffer,
    fine_b: Buffer,
    flame_b: Buffer,
    g_flame: BindGroup,
    inst_b: Buffer,
    dyn_b: [Buffer; 2],
    fx_b: Buffer,
    mark_b: Buffer,
    expo_b: Buffer,
    pass_b: Vec<Buffer>,
    ipass_b: Vec<Buffer>,
    g_scene: BindGroup,
    g_inst: Vec<BindGroup>,
    g_dyn: Vec<BindGroup>,
    g_cube: [BindGroup; 2],
    g_pane: BindGroup,
    pop: f32,
    g_gi: [BindGroup; 2],
    g_gi_out: [BindGroup; 2],
    g_rl: [BindGroup; 2],
    g_rl_out: BindGroup,
    g_pano: BindGroup,
    g_atmo: BindGroup,
    g_cloud: BindGroup,
    g_cloud_sz: BindGroup,
    sky: Tex,
    cloud: Tex,
    cloud_layers: [TextureView; 3],
    cloud_b: Buffer,
    deck: Deck,
    mood: Vec4,
    g_decal: BindGroup,
    pano: Tex,
    pano_mips: Vec<BindGroup>,
    shadow: Tex,
    shadow_layers: Vec<TextureView>,
    hill: Tex,
    hill_at: (Mat4, Vec3),
    /// The far shadow map and the light cache are redrawn on alternate frames; between redraws they stay where they were drawn.
    far_shadow: [(Mat4, Vec3); 2],
    cube_at: [Vec3; 6],
    cache_at: (Vec3, f32),
    noise: Tex,
    puff: Tex,
    sh: [[Tex; 3]; 2],
    hc: [Tex; 6],
    hc_depth: Tex,
    cube: Tex,
    cube_faces: Vec<Vec<TextureView>>,
    cube_mips: Vec<Vec<BindGroup>>,
    cube_depth: Tex,
    s_lin: Sampler,
    s_rep: Sampler,
    s_cmp: Sampler,
    frame: u64,
    prev_vp: Mat4,
    prev_origin: Vec3,
    prev_fire: (Vec3, Vec3, bool),
    prev_gi: Vec4,
    prev_pose: HashMap<u32, Mat4>,
    /// What each driver was doing last frame, and where that put their bones.
    crew: HashMap<u32, (driver::Pose, [Mat4; driver::BONES])>,
    buckets: Vec<Vec<Vec<Inst>>>,
    format: TextureFormat,
    pub stats: Stats,
}
#[derive(Default, Clone, Copy, Debug)]
pub struct Stats { pub draws: u32, pub tris: u32, pub insts: u32, pub particles: u32, /// Running triangle count after shadows, probe cache, reflections and the main view.
    pub steps: [u32; 4] }

fn cube_axes(f: usize) -> (Vec3, Vec3, Vec3) {
    // (look, direction of increasing u, direction of decreasing v)
    [(Vec3::X, -Vec3::Z, Vec3::Y), (-Vec3::X, Vec3::Z, Vec3::Y), (Vec3::Y, Vec3::X, -Vec3::Z), (-Vec3::Y, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::X, Vec3::Y), (-Vec3::Z, -Vec3::X, Vec3::Y)][f]
}
fn cube_vp(f: usize, eye: Vec3) -> Mat4 {
    let (w, u, v) = cube_axes(f);
    Mat4::from_cols(vec4(u.x, v.x, 0.0, w.x), vec4(u.y, v.y, 0.0, w.y), vec4(u.z, v.z, 0.0, w.z), vec4(-u.dot(eye), -v.dot(eye), 0.3, -w.dot(eye)))
}

impl Renderer {
    pub fn new(d: &Device, queue: &Queue, format: TextureFormat, size: (u32, u32), q: Quality, packs: &[&[u8]], scans: &[u8]) -> Self {
        use TextureUsages as U;
        use B::*;
        let (vsf, cs, fs) = (ShaderStages::VERTEX_FRAGMENT, ShaderStages::COMPUTE, ShaderStages::FRAGMENT);
        let l = Layouts {
            scene: layout(d, vsf, &[(0, Uni), (1, T2a), (2, T2a), (3, T2), (4, Samp), (5, T2a), (6, T2a), (7, Samp), (8, T2a)]),
            inst: layout(d, vsf, &[(0, Ro), (1, Ro), (2, Uni), (3, Uni)]),
            cube: layout(d, fs, &[(0, D2a), (1, Cmp), (2, T3), (3, T3), (4, T3), (5, T2)]),
            pane: layout(d, fs, &[(0, D2a), (1, Cmp), (2, Cube), (3, T2), (4, Samp)]),
            gi: layout(d, cs, &[(0, Uni), (1, T2), (2, T2u), (3, T2), (4, T2u), (5, T2u), (6, D2a), (7, Cmp), (8, T3), (9, T3), (10, T3), (11, Samp), (12, T2), (13, T2), (14, T2), (15, Ro)]),
            gi_out: layout(d, cs, &[(0, W3(HDR)), (1, W3(HDR)), (2, W3(HDR))]),
            rl_out: layout(d, cs, &[(0, W2(HDR)), (1, W2(HDR))]),
            screen: layout(d, cs, &[(0, Uni), (1, D2), (2, T2), (3, T2), (4, T2), (5, Samp), (6, D2a), (7, Cmp), (8, T3), (9, T3), (10, T3), (11, Samp), (12, T2), (13, Ro), (14, T2), (15, Ro), (16, Cube), (17, T2u), (18, D2), (19, T2)]),
            half: layout(d, cs, &[(0, D2), (1, W2(TextureFormat::R32Float)), (2, T2), (3, W2(HDR))]),
            mist: layout(d, cs, &[(0, T2u), (1, T2u), (2, W2(HDR)), (3, Uni)]),
            fine: layout(d, cs, &[(0, Uni), (1, T2u), (2, Ro), (3, Ro), (4, Rw)]),
            shade: layout(d, cs, &[(0, Uni), (1, T2u), (2, T2), (3, D2a), (4, Rw)]),
            screen_out: layout(d, cs, &[(0, W2(HDR))]),
            light: layout(d, vsf, &[(0, Uni), (1, T2), (2, T2), (3, T2), (4, D2), (5, T2), (6, T2), (7, T2), (8, D2a), (9, Cmp), (10, T3), (11, T3), (12, T3), (13, T2), (14, T2), (15, Samp), (16, Samp), (17, Ro), (18, Cube), (21, Ro), (22, Ro), (23, Ro), (24, T2u), (25, T2)]),
            sky: layout(d, vsf, &[(0, Uni), (7, T2), (14, T2), (15, Samp), (16, Samp), (19, T2), (20, T2a)]),
            flame: layout(d, cs, &[(0, Uni), (14, T2), (15, Samp), (23, Rw)]),
            fx: layout(d, vsf, &[(0, Uni), (1, Ro), (2, T2), (3, Samp), (4, D2), (5, D2a), (6, Cmp), (7, T3), (8, T3), (9, T3), (10, Ro), (11, T2a), (12, Samp), (13, T2), (14, T2)]),
            post: layout(d, fs, &[(0, Uni), (1, T2), (2, T2), (3, T2), (4, D2), (5, Samp), (7, Ro), (8, Uni), (9, T2), (10, T2), (11, T2), (12, T2), (13, T2)]),
            expose: layout(d, cs, &[(0, Uni), (1, T2), (6, Rw)]),
            mip: layout(d, fs, &[(0, T2), (1, Samp)]),
            art: layout(d, fs, &[(0, T2), (1, T2)]),
            conv_cube: layout(d, cs, &[(0, Cube), (1, Samp), (2, Uni), (3, W2(HDR))]), conv: layout(d, cs, &[(0, T2), (1, Samp), (2, W2(HDR))]),
            damp: layout(d, cs, &[(0, Uni), (1, T2), (2, T2), (3, W2(HDR))]), resolve: layout(d, cs, &[(0, Uni), (1, D2), (3, T2), (4, T2), (5, T2), (6, T2), (7, T2), (8, T2), (9, Samp), (10, T2u), (11, T2)]),
            pano: layout(d, fs, &[(0, Uni), (1, T2), (2, Samp), (3, T2), (4, T2a), (5, Samp)]),
            atmo: layout(d, fs, &[(0, Uni), (1, T2), (2, T2), (3, Samp)]),
            cloud: layout(d, fs, &[(0, Uni), (1, T3), (2, T2), (3, Samp)]),
            cloud_sz: layout(d, fs, &[(0, Uni)]),
            decal: layout(d, vsf, &[(0, Uni), (1, T2), (2, Samp)]),
        };
        let common = shader_text("common.wgsl", include_str!("../shaders/common.wgsl"));
        let common = &*common;
        let fire = shader_text("fire.wgsl", include_str!("../shaders/fire.wgsl"));
        let fire = &*fire;
        let fire_over = shader_text("fire_over.wgsl", include_str!("../shaders/fire_over.wgsl"));
        let fire_over = &*fire_over;
        let sky = shader_text("sky.wgsl", include_str!("../shaders/sky.wgsl"));
        let sky = &*sky;
        let mirror = shader_text("mirror.wgsl", include_str!("../shaders/mirror.wgsl"));
        let mirror = &*mirror;
        let scene_src = shader_text("scene.wgsl", include_str!("../shaders/scene.wgsl"));
        let scene_src = &*scene_src;
        let m_scene = shader(d, "scene", &[common, scene_src]);
        let m_pane = shader(d, "panes", &[common, scene_src, mirror, wgsl!("pane.wgsl")]);
        let m_cube = shader(d, "cube", &[common, scene_src, wgsl!("cube.wgsl")]);
        let m_water = shader(d, "water", &[common, wgsl!("water.wgsl")]);
        let m_decal = shader(d, "decal", &[common, wgsl!("decal.wgsl")]);
        let m_gi = shader(d, "gi", &[common, wgsl!("gi.wgsl")]);
        let m_screen = shader(d, "screen", &[common, fire_over, wgsl!("screen.wgsl")]);
        // Lighting comes in two versions: the flame's code slows every pixel down even while nothing burns.
        let m_light = shader(d, "light", &["const FIRE = true;\n", common, fire, mirror, wgsl!("light.wgsl"), sky]);
        let m_calm = shader(d, "light, no flame", &["const FIRE = false;\n", common, fire, mirror, wgsl!("light.wgsl"), sky]);
        let m_pano = shader(d, "pano", &[common, wgsl!("pano.wgsl"), sky]);
        let m_atmo = shader(d, "atmo", &[common, wgsl!("atmo.wgsl")]);
        let m_cloud = shader(d, "clouds", &[common, wgsl!("clouds.wgsl")]);
        let m_fx = shader(d, "fx", &[common, fire, wgsl!("fx.wgsl")]);
        let m_post = shader(d, "post", &[common, fire_over, wgsl!("post.wgsl")]);
        let m_mip = shader(d, "mip", &[wgsl!("mip.wgsl")]);
        let m_copy = shader(d, "copy", &[wgsl!("copy.wgsl")]);
        let m_conv = shader(d, "conv", &[common, wgsl!("conv.wgsl")]);
        let m_convcube = shader(d, "convcube", &[common, wgsl!("convcube.wgsl")]);
        let m_resolve = shader(d, "resolve", &[common, wgsl!("resolve.wgsl")]);

        let attrs = vertex_attr_array![0 => Float32x3, 1 => Snorm8x4, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Float32x2];
        let vb = || Some(VertexBufferLayout { array_stride: 32, step_mode: VertexStepMode::Vertex, attributes: &attrs });
        let mattrs = vertex_attr_array![0 => Float32x4, 1 => Float32x4];
        let mvb = Some(VertexBufferLayout { array_stride: 32, step_mode: VertexStepMode::Vertex, attributes: &mattrs });
        let all = ColorWrites::ALL;
        let none = ColorWrites::empty();
        let (r8, n10, v16, r32) = (TextureFormat::Rgba8Unorm, TextureFormat::Rgb10a2Unorm, TextureFormat::Rg16Float, TextureFormat::R32Float);
        let g4 = [(r8, None, all), (n10, None, all), (r8, None, all), (v16, None, all)];
        let mark = [(r8, Some(BlendState::ALPHA_BLENDING), ColorWrites::COLOR), (n10, None, none), (r8, Some(BlendState::ALPHA_BLENDING), ColorWrites::RED), (v16, None, none)];
        let cache = [(r8, None, all), (r32, None, all)];
        let h1 = [(HDR, None, all)];
        let sum = BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
        let add = BlendState { color: sum, alpha: sum };
        // New value weighed against the old one by the pass's blend constant.
        let rp = |label: &str, m, vs, fs, layouts: &[&BindGroupLayout], vb, targets: &[(TextureFormat, Option<BlendState>, ColorWrites)], depth| render(d, label, Rp { m, vs, fs, layouts, vb, targets, depth, cull: None, bias: 0, strip: false });
        let strip = |label: &str, m, fs, l: &BindGroupLayout, targets: &[(TextureFormat, Option<BlendState>, ColorWrites)], depth| render(d, label, Rp { m, vs: "vs", fs: Some(fs), layouts: &[l], vb: None, targets, depth, cull: None, bias: 0, strip: true });
        let gr = CompareFunction::Greater;
        // Full-screen work inside the main pass, which keeps the depth buffer attached but untouched.
        let over = Some((DEPTH, false, CompareFunction::Always));
        // Drawn at the far end of the depth range these two share the picture between them: what stands in front of the sky, and the sky.
        let (land, bare) = (Some((DEPTH, false, CompareFunction::Less)), Some((DEPTH, false, CompareFunction::Equal)));
        let p = Pipes {
            gbuf: rp("gbuffer", &m_scene, "vs", Some("fs"), &[&l.scene, &l.inst], vb(), &g4, Some((DEPTH, true, gr))),
            gbuf_cut: rp("gbuffer cut", &m_scene, "vs", Some("fs_cut"), &[&l.scene, &l.inst], vb(), &g4, Some((DEPTH, true, gr))),
            shadow_cut: rp("shadow cut", &m_scene, "vs_shadow_cut", Some("fs_shadow"), &[&l.scene, &l.inst], vb(), &[], Some((DEPTH, true, gr))),
            water: rp("water", &m_water, "vs", Some("fs"), &[&l.scene], None, &[(r8, Some(BlendState::ALPHA_BLENDING), ColorWrites::COLOR), (n10, None, all), (r8, None, all), (v16, None, all)], Some((DEPTH, true, gr))),
            pane: rp("panes", &m_pane, "vs", Some("fs_pane"), &[&l.scene, &l.inst, &l.pane], vb(), &[(HDR, Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING), all)], Some((DEPTH, false, CompareFunction::GreaterEqual))),
            decal: rp("marks", &m_decal, "vs", Some("fs"), &[&l.decal], mvb, &mark, Some((DEPTH, false, CompareFunction::GreaterEqual))),
            shadow: rp("shadow", &m_scene, "vs_shadow", None, &[&l.scene, &l.inst], vb(), &[], Some((DEPTH, true, gr))),
            c_ground: rp("cache ground", &m_scene, "vs_cache", Some("fs_ground"), &[&l.scene, &l.inst], vb(), &cache, Some((DEPTH, true, gr))),
            c_over: rp("cache over", &m_scene, "vs_cache", Some("fs_over"), &[&l.scene, &l.inst], vb(), &cache, Some((DEPTH, true, gr))),
            c_over_chunk: rp("cache over chunk", &m_scene, "vs_cache", Some("fs_over_chunk"), &[&l.scene, &l.inst], vb(), &cache, Some((DEPTH, true, gr))),
            c_low: rp("cache low", &m_scene, "vs_cache", Some("fs_over"), &[&l.scene, &l.inst], vb(), &cache, Some((DEPTH, true, CompareFunction::Less))),
            c_low_chunk: rp("cache low chunk", &m_scene, "vs_cache", Some("fs_over_chunk"), &[&l.scene, &l.inst], vb(), &cache, Some((DEPTH, true, CompareFunction::Less))),
            cube: rp("cube", &m_cube, "vs_cube", Some("fs_cube"), &[&l.scene, &l.inst, &l.cube], vb(), &h1, Some((DEPTH, true, gr))),
            cube_sky: rp("cube sky", &m_cube, "vs_sky", Some("fs_sky"), &[&l.scene, &l.inst, &l.cube], None, &h1, Some((DEPTH, false, CompareFunction::Always))),
            pano: rp("pano", &m_pano, "vs", Some("fs"), &[&l.pano], None, &h1, None),
            atmo: rp("atmo", &m_atmo, "vs", Some("fs"), &[&l.atmo], None, &h1, None),
            cloud: rp("clouds", &m_cloud, "vs", Some("fs"), &[&l.cloud, &l.cloud_sz], None, &h1, None),
            conv: compute(d, &m_conv, "main", &[&l.conv]),
            conv_cube: compute(d, &m_convcube, "main", &[&l.conv_cube]),
            tile: rp("tile", &m_post, "vs", Some("tile"), &[&l.post], None, &[(v16, None, all)], None),
            tile_max: rp("tile max", &m_post, "vs", Some("tile_max"), &[&l.post], None, &[(v16, None, all)], None),
            light: rp("light", &m_light, "vs", Some("fs"), &[&l.light], None, &h1, land),
            calm: rp("light", &m_calm, "vs", Some("fs"), &[&l.light], None, &h1, land),
            sky: rp("sky", &m_calm, "vs", Some("fs_sky"), &[&l.sky], None, &h1, bare),
            flame: compute(d, &shader(d, "flame", &[common, fire, wgsl!("flame.wgsl")]), "main", &[&l.flame]),
            fx: strip("fx", &m_fx, "fs", &l.fx, &[(HDR, Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING), all)], Some((DEPTH, false, CompareFunction::GreaterEqual))),
            soft: strip("smoke", &m_fx, "fs_soft", &l.fx, &[(HDR, Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING), all), (HDR, Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING), all)], None),
            lay: rp("smoke layer", &m_fx, "vs_lay", Some("fs_lay"), &[&l.fx], None, &[(HDR, Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING), all)], over),
            glass: rp("glass", &m_post, "vs", Some("glass_"), &[&l.post], None, &[h1[0], (TextureFormat::R16Float, None, all)], None),
            defocus: rp("out of focus", &m_post, "vs", Some("defocus"), &[&l.post], None, &h1, None),
            taa: rp("taa", &m_post, "vs", Some("taa"), &[&l.post], None, &[h1[0], (TextureFormat::Rg16Float, None, all)], None),
            down0: rp("down0", &m_post, "vs", Some("down0"), &[&l.post], None, &h1, None),
            down: rp("down", &m_post, "vs", Some("down"), &[&l.post], None, &h1, None),
            up: rp("up", &m_post, "vs", Some("up"), &[&l.post], None, &[(HDR, Some(add), all)], None),
            flare: ["flare0", "flare1", "flare2"].map(|f| rp("flare", &m_post, "vs", Some(f), &[&l.post], None, &h1, None)),
            last: rp("final", &m_post, "vs", Some("final_"), &[&l.post], None, &[(format, None, all)], None),
            photo: rp("photo", &m_post, "vs", Some("photo_"), &[&l.post, &l.art], None, &[(HDR, Some(BlendState { color: BlendComponent { src_factor: BlendFactor::Constant, dst_factor: BlendFactor::OneMinusConstant, operation: BlendOperation::Add }, alpha: BlendComponent::REPLACE }), all)], None),
            develop: rp("develop", &m_copy, "vs", Some("fs"), &[&l.mip], None, &[(format, None, all)], None),
            relight: compute(d, &m_gi, "relight", &[&l.gi, &l.rl_out]), probes: compute(d, &m_gi, "probes", &[&l.gi, &l.gi_out]),
            ao: compute(d, &m_screen, "ao", &[&l.screen, &l.screen_out]), ssr: compute(d, &m_screen, "ssr", &[&l.screen, &l.screen_out]), fog: compute(d, &m_screen, "fog", &[&l.screen, &l.screen_out]),
            expose: compute(d, &m_post, "expose", &[&l.expose]),
            damp: compute(d, &shader(d, "damp", &[common, wgsl!("damp.wgsl")]), "main", &[&l.damp]),
            resolve: compute(d, &m_resolve, "main", &[&l.resolve, &l.rl_out]),
            half: compute(d, &shader(d, "half", &[common, wgsl!("half.wgsl")]), "main", &[&l.half]), mist: compute(d, &shader(d, "mist", &[common, wgsl!("mist.wgsl")]), "main", &[&l.mist]),
            fine: compute(d, &shader(d, "tiles", &[wgsl!("common.wgsl"), wgsl!("tiles.wgsl")]), "main", &[&l.fine]),
            shade: compute(d, &shader(d, "shade", &[wgsl!("common.wgsl"), wgsl!("shade.wgsl")]), "main", &[&l.shade]),
        };

        let samp = |a, m, cmp| d.create_sampler(&SamplerDescriptor { address_mode_u: a, address_mode_v: a, address_mode_w: a, mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, mipmap_filter: m, compare: cmp, anisotropy_clamp: if cmp.is_none() && a == AddressMode::Repeat { 8 } else { 1 }, ..Default::default() });
        let s_lin = samp(AddressMode::ClampToEdge, MipmapFilterMode::Linear, None);
        let s_rep = samp(AddressMode::Repeat, MipmapFilterMode::Linear, None);
        let s_cmp = samp(AddressMode::ClampToEdge, MipmapFilterMode::Nearest, Some(CompareFunction::GreaterEqual));

        // --- scanned materials, plus a tiling noise made on the GPU ---
        let mats = tex::load(d, queue, scans, (q.shadow < 2048) as usize);
        let noise = gpu::tex(d, "noise", 512, 512, 1, 9, TextureDimension::D2, TextureViewDimension::D2, r8, U::TEXTURE_BINDING | U::STORAGE_BINDING | U::RENDER_ATTACHMENT);
        {
            let gl = layout(d, cs, &[(2, W2(r8))]);
            let m = shader(d, "gen", &[wgsl!("gen.wgsl")]);
            let pn = compute(d, &m, "noise", &[&gl]);
            let bg = group(d, &gl, &[(2, R::T(&noise.mips[0]))]);
            let mip8 = render(d, "mip8", Rp { m: &m_mip, vs: "vs", fs: Some("fs"), layouts: &[&l.mip], vb: None, targets: &[(r8, None, all)], depth: None, cull: None, bias: 0, strip: false });
            let mut e = d.create_command_encoder(&Default::default());
            { let mut c = e.begin_compute_pass(&Default::default()); c.set_bind_group(0, &bg, &[]); c.set_pipeline(&pn); c.dispatch_workgroups(64, 64, 1); }
            for k in 1..9 {
                let g = group(d, &l.mip, &[(0, R::T(&noise.mips[k - 1])), (1, R::S(&s_lin))]);
                let mut r = pass(&mut e, "mip", &[(&noise.mips[k], Some([0.0; 4]))], None);
                r.set_pipeline(&mip8); r.set_bind_group(0, &g, &[]); r.draw(0..3, 0..1);
            }
            queue.submit([e.finish()]);
        }

        // --- mesh pack ---
        let (meshes, by_name, vdata, idata) = parse(packs);
        let vb = d.create_buffer_init(&util::BufferInitDescriptor { label: Some("meshes"), contents: &vdata, usage: BufferUsages::VERTEX });
        let ib = d.create_buffer_init(&util::BufferInitDescriptor { label: Some("indices"), contents: bytemuck::cast_slice(&idata), usage: BufferUsages::INDEX });

        let buf = |label, size: usize, usage| d.create_buffer(&BufferDescriptor { label: Some(label), size: size as u64, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false });
        let (un, st) = (BufferUsages::UNIFORM, BufferUsages::STORAGE);
        let frame_b = buf("frame", std::mem::size_of::<FrameU>(), un);
        let look_b = buf("look", 21 * 16, un);
        let lamp_b = buf("lamps", LAMPS * 32, st);
        let tile_b = buf("lamp tiles", TILES.0 * TILES.1 * 8, st);
        let fine_b = buf("lamps in reach", FINE.0 * FINE.1 * 8, st);
        let flame_b = buf("flame", 14 * 16, st);
        let g_flame = group(d, &l.flame, &[(0, R::B(&frame_b)), (14, R::T(&noise.v)), (15, R::S(&s_rep)), (23, R::B(&flame_b))]);
        let inst_b = buf("instances", 48_000 * 64, st);
        let dyn_b = [buf("dynamic", DYN * 64, st), buf("dynamic prev", DYN * 64, st)];
        let fx_b = buf("particles", (fx::MAX + 1500) * std::mem::size_of::<fx::Pt>(), st);
        let mark_b = buf("marks", fx::MARKS * 192, BufferUsages::VERTEX);
        let expo_b = buf("exposure", 16, st | BufferUsages::COPY_SRC);
        let pass_b: Vec<_> = (0..12).map(|_| buf("pass", 64, un)).collect();
        let ipass_b: Vec<_> = (0..12).map(|_| buf("ipass", 64, un)).collect();

        let sv = U::TEXTURE_BINDING | U::RENDER_ATTACHMENT;
        let shadow = gpu::tex(d, "shadow", q.shadow, q.shadow, 3, 1, TextureDimension::D2, TextureViewDimension::D2Array, DEPTH, sv);
        let hill = gpu::tex(d, "hill shadow", HILL_SIZE, HILL_SIZE, 1, 1, TextureDimension::D2, TextureViewDimension::D2, DEPTH, sv);
        let shadow_layers = (0..3).map(|i| shadow.t.create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::D2), base_array_layer: i, array_layer_count: Some(1), ..Default::default() })).collect();
        let sh3 = || [0; 3].map(|_| gpu::tex(d, "sh", SH[0], SH[1], SH[2], 1, TextureDimension::D3, TextureViewDimension::D3, HDR, U::TEXTURE_BINDING | U::STORAGE_BINDING));
        let sh = [sh3(), sh3()];
        let hc = [tex2(d, "ga", HC, HC, r8, false), tex2(d, "gh", HC, HC, r32, false), tex2(d, "oa", HC, HC, r8, false), tex2(d, "ot", HC, HC, r32, false), tex2(d, "ob", HC, HC, r32, false), tex2(d, "ox", HC, HC, r8, false)];
        let rad = [tex2(d, "rg", HC, HC, HDR, true), tex2(d, "ro", HC, HC, HDR, true)];
        let hc_depth = tex2(d, "hcz", HC, HC, DEPTH, false);
        let pano = gpu::tex(d, "pano", PANO.0, PANO.1, 1, 9, TextureDimension::D2, TextureViewDimension::D2, HDR, sv | U::STORAGE_BINDING);
        let pano_mips = (0..8).map(|m| group(d, &l.conv, &[(0, R::T(&pano.mips[m])), (1, R::S(&s_rep)), (2, R::T(&pano.mips[m + 1]))])).collect();
        let cube_n = q.cube.max(128); let cube_mips_n = CUBE_BLUR + (cube_n / 128).ilog2();
        let cube = gpu::tex(d, "cube", cube_n, cube_n, 6, cube_mips_n, TextureDimension::D2, TextureViewDimension::Cube, HDR, sv | U::STORAGE_BINDING);
        let face = |f: u32, m: u32| cube.t.create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::D2), base_array_layer: f, array_layer_count: Some(1), base_mip_level: m, mip_level_count: Some(1), ..Default::default() });
        let cube_faces: Vec<Vec<_>> = (0..6).map(|f| (0..cube_mips_n).map(|m| face(f, m)).collect()).collect();
let cube_level = |m: u32| cube.t.create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), base_mip_level: m, mip_level_count: Some(1), ..Default::default() });
        let cube_mips = (0..6).map(|f| {
            let (w, u, v) = cube_axes(f);
            let b = d.create_buffer_init(&util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(&Mat4::from_cols(u.extend(0.0), v.extend(0.0), Vec4::ZERO, w.extend(1.0))), usage: BufferUsages::UNIFORM });
            (0..cube_mips_n - 1).map(|m| group(d, &l.conv_cube, &[(0, R::T(&cube_level(m))), (1, R::S(&s_lin)), (2, R::B(&b)), (3, R::T(&cube_faces[f][m as usize + 1]))])).collect()
        }).collect();
        let cube_depth = tex2(d, "cubez", cube_n, cube_n, DEPTH, false);

        let g_scene = group(d, &l.scene, &[(0, R::B(&frame_b)), (1, R::T(&mats.alb.v)), (2, R::T(&mats.nrm.v)), (3, R::T(&noise.v)), (4, R::S(&s_rep)), (5, R::T(&mats.fol.v)), (6, R::T(&mats.fol_n.v)), (7, R::S(&s_lin)), (8, R::T(&mats.city.v))]);
        let ig = |a: &Buffer, b: &Buffer, i: usize| group(d, &l.inst, &[(0, R::B(a)), (1, R::B(b)), (2, R::B(&pass_b[i])), (3, R::B(&ipass_b[i]))]);
        let g_inst = (0..12).map(|i| ig(&inst_b, &inst_b, i)).collect();
        let g_dyn = (0..12).map(|i| ig(&dyn_b[0], &dyn_b[1], i)).collect();
        let g_cube = [0, 1].map(|p| group(d, &l.cube, &[(0, R::T(&shadow.v)), (1, R::S(&s_cmp)), (2, R::T(&sh[p][0].v)), (3, R::T(&sh[p][1].v)), (4, R::T(&sh[p][2].v)), (5, R::T(&pano.v))]));
        let g_pane = group(d, &l.pane, &[(0, R::T(&shadow.v)), (1, R::S(&s_cmp)), (2, R::T(&cube.v)), (3, R::T(&pano.v)), (4, R::S(&s_lin))]);
        let dummy = tex2(d, "dummy", 1, 1, HDR, false);
        // Two views of the same data: relight reads geometry and writes radiance, probes read radiance and write SH.
        let gi_group = |r: usize, relight: bool| group(d, &l.gi, &[(0, R::B(&frame_b)), (1, R::T(&hc[0].v)), (2, R::T(&hc[1].v)), (3, R::T(&hc[2].v)), (4, R::T(&hc[3].v)), (5, R::T(&hc[4].v)), (6, R::T(&shadow.v)), (7, R::S(&s_cmp)), (8, R::T(&sh[r][0].v)), (9, R::T(&sh[r][1].v)), (10, R::T(&sh[r][2].v)), (11, R::S(&s_rep)), (12, R::T(if relight { &dummy.v } else { &rad[0].v })), (13, R::T(if relight { &dummy.v } else { &rad[1].v })), (14, R::T(&pano.v)), (15, R::B(&lamp_b))]);
        let g_gi = [gi_group(1, false), gi_group(0, false)];
        let g_rl = [gi_group(1, true), gi_group(0, true)];
        let g_gi_out = [0, 1].map(|p| group(d, &l.gi_out, &[(0, R::T(&sh[p][0].v)), (1, R::T(&sh[p][1].v)), (2, R::T(&sh[p][2].v))]));
        let g_rl_out = group(d, &l.rl_out, &[(0, R::T(&rad[0].v)), (1, R::T(&rad[1].v))]);
        let vol = gpu::tex(d, "cloud noise", 96, 96, 96, 1, TextureDimension::D3, TextureViewDimension::D3, r8, U::TEXTURE_BINDING | U::STORAGE_BINDING);
        {
            let gl = layout(d, cs, &[(0, W3(r8))]);
            let m = shader(d, "cloudgen", &[wgsl!("cloudgen.wgsl")]);
            let p = compute(d, &m, "main", &[&gl]);
            let bg = group(d, &gl, &[(0, R::T(&vol.v))]);
            let mut e = d.create_command_encoder(&Default::default());
            { let mut c = e.begin_compute_pass(&Default::default()); c.set_pipeline(&p); c.set_bind_group(0, &bg, &[]); c.dispatch_workgroups(24, 24, 24); }
            queue.submit([e.finish()]);
        }
        let (tt, tm) = atmo::Atmo::new().texels();
        let table = |label, w: usize, h: usize, data: &[[u16; 4]]| {
            let t = gpu::tex(d, label, w as u32, h as u32, 1, 1, TextureDimension::D2, TextureViewDimension::D2, HDR, U::TEXTURE_BINDING | U::COPY_DST);
            queue.write_texture(t.t.as_image_copy(), bytemuck::cast_slice(data), TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w as u32 * 8), rows_per_image: None }, Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 });
            t
        };
        let (tt, tm) = (table("transmittance", atmo::T_SIZE.0, atmo::T_SIZE.1, &tt), table("multi scatter", atmo::M_SIZE, atmo::M_SIZE, &tm));
        let sky = tex2(d, "sky", 256, 128, HDR, false);
        let cloud = gpu::tex(d, "clouds", q.sky, q.sky / 3, 3, 1, TextureDimension::D2, TextureViewDimension::D2Array, HDR, U::TEXTURE_BINDING | U::RENDER_ATTACHMENT);
        let cloud_layers = std::array::from_fn(|i| cloud.t.create_view(&TextureViewDescriptor { dimension: Some(TextureViewDimension::D2), base_array_layer: i as u32, array_layer_count: Some(1), ..Default::default() }));
        let cloud_b = d.create_buffer_init(&util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(&[Vec4::ZERO; 4]), usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST });
        let g_atmo = group(d, &l.atmo, &[(0, R::B(&frame_b)), (1, R::T(&tt.v)), (2, R::T(&tm.v)), (3, R::S(&s_lin))]);
        let g_cloud = group(d, &l.cloud, &[(0, R::B(&frame_b)), (1, R::T(&vol.v)), (2, R::T(&noise.v)), (3, R::S(&s_rep))]);
        let g_cloud_sz = group(d, &l.cloud_sz, &[(0, R::B(&cloud_b))]);
        let g_pano = group(d, &l.pano, &[(0, R::B(&frame_b)), (1, R::T(&noise.v)), (2, R::S(&s_lin)), (3, R::T(&sky.v)), (4, R::T(&cloud.v)), (5, R::S(&s_rep))]);
        let g_decal = group(d, &l.decal, &[(0, R::B(&frame_b)), (1, R::T(&noise.v)), (2, R::S(&s_rep))]);
        let puff = gpu::tex(d, "smoke puffs", 192, 192, 24, 1, TextureDimension::D2, TextureViewDimension::D2Array, r8, U::TEXTURE_BINDING | U::STORAGE_BINDING);
        {
            let gl = layout(d, cs, &[(0, T3), (1, Samp), (2, Uni), (3, W2a(r8))]);
            let p = compute(d, &shader(d, "smokegen", &[wgsl!("smokegen.wgsl")]), "main", &[&gl]);
            for i in 0..12 {
                let b = d.create_buffer_init(&util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(&vec4((i % 4) as f32, (i / 4) as f32, 0.0, 0.0)), usage: BufferUsages::UNIFORM });
                let bg = group(d, &gl, &[(0, R::T(&vol.v)), (1, R::S(&s_rep)), (2, R::B(&b)), (3, R::T(&puff.v))]);
                let mut e = d.create_command_encoder(&Default::default());
                { let mut c = e.begin_compute_pass(&Default::default()); c.set_pipeline(&p); c.set_bind_group(0, &bg, &[]); c.dispatch_workgroups(24, 24, 1); }
                queue.submit([e.finish()]);
            }
        }
        let bs = Borrowed { d, l: &l, frame_b: &frame_b, look_b: &look_b, lamp_b: &lamp_b, tile_b: &tile_b, fine_b: &fine_b, flame_b: &flame_b, fx_b: &fx_b, expo_b: &expo_b, shadow: &shadow, hill: &hill, sh: &sh, pano: &pano, noise: &noise, puff: &puff, sky: &sky, cloud: &cloud, cube: &cube, s_lin: &s_lin, s_rep: &s_rep, s_cmp: &s_cmp };
        let t = targets(&bs, size, q.scale, false, None);
        let nm = meshes.len();
        Renderer {
            ahead: HashMap::new(), moved: false, q, out: size, hdr_out: false, debug: 0, layer: 0, expose: None, fine_mirror: false, film: false, keep: false, sheet: None, gathered: 0, gist: vec![], art: tex2(d, "lettering", 1, 1, TextureFormat::Rgba8Unorm, false), ask: None, told: Default::default(), t, meshes, by_name, vb, ib, blocks: HashMap::new(), g_scene, g_inst, g_dyn, g_cube, g_pane, pop: 0.0, g_gi, g_gi_out, g_rl, g_rl_out, g_pano, g_atmo, g_cloud, g_cloud_sz, sky, cloud, cloud_layers, cloud_b, deck: Deck::default(), mood: Vec4::ZERO, g_decal, pano_mips, shadow_layers, cube_faces, cube_mips, l, p, frame_b, look_b, lamp_b, tile_b, fine_b, flame_b, g_flame, inst_b, dyn_b, fx_b, mark_b, expo_b, pass_b, ipass_b,
            pano, shadow, hill, hill_at: (Mat4::IDENTITY, Vec3::ZERO), noise, puff, sh, hc, hc_depth, cube, cube_depth, s_lin, s_rep, s_cmp, frame: 0, crew: HashMap::new(), prev_vp: Mat4::IDENTITY, prev_origin: Vec3::ZERO, prev_fire: (Vec3::ZERO, Vec3::ZERO, false), prev_gi: Vec4::splat(1e6), cube_at: [Vec3::ZERO; 6], far_shadow: [(Mat4::IDENTITY, Vec3::ZERO); 2], cache_at: (Vec3::ZERO, 0.0), prev_pose: HashMap::new(), buckets: vec![vec![vec![]; nm]; PASSES], format, stats: Stats::default(),
        }
    }

    pub fn resize(&mut self, d: &Device, size: (u32, u32), scale: f32) {
        if size == self.out && scale == self.q.scale { return; }
        self.out = size;
        self.q.scale = scale;
        let bs = Borrowed { d, l: &self.l, frame_b: &self.frame_b, look_b: &self.look_b, lamp_b: &self.lamp_b, tile_b: &self.tile_b, fine_b: &self.fine_b, flame_b: &self.flame_b, fx_b: &self.fx_b, expo_b: &self.expo_b, shadow: &self.shadow, hill: &self.hill, sh: &self.sh, pano: &self.pano, noise: &self.noise, puff: &self.puff, sky: &self.sky, cloud: &self.cloud, cube: &self.cube, s_lin: &self.s_lin, s_rep: &self.s_rep, s_cmp: &self.s_cmp };
        // A new resolution must not show: the picture gathered so far lives on, or every change would flash raw for a moment.
        let par = (self.frame & 1) as usize; let t = targets(&bs, size, scale, self.fine_mirror, (self.frame > 0).then_some((&self.t, par))); self.t = t;
    }
    /// Forget temporal history after a camera cut.
    pub fn cut(&mut self) { self.frame = 0; self.prev_gi = Vec4::splat(1e6); self.prev_pose.clear(); self.crew.clear(); }
    pub fn format(&self) -> TextureFormat { self.format }

    fn upload(&mut self, d: &Device, b: &Block, key: Key) -> BlockG {
        let (chunk, far) = (matches!(key, Key::Chunk(_)), matches!(key, Key::Far(..) | Key::Road(_)));
        let geo = |m: &afterglow_core::geo::Mesh| (!m.i.is_empty()).then(|| {
            let v = d.create_buffer_init(&util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice::<Vertex, u8>(&m.v), usage: BufferUsages::VERTEX });
            let i = d.create_buffer_init(&util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&m.i), usage: BufferUsages::INDEX });
            (v, i, m.i.len() as u32)
        });
        let mut radius = b.radius;
        let props = b.props.iter().map(|p| {
            let name = p.kind.name();
            let (lods, class, flex) = match p.kind {
                _ if name.ends_with('*') => { let n = &name[..name.len() - 1]; ([0, 1, 2].map(|i| self.by_name[&format!("{n}{i}")]), Class::Tree, 0.011) }
                Kind::RailPost | Kind::RockC | Kind::Chevron | Kind::GPost | Kind::Stud => ([self.by_name[name]; 3], Class::Small, 0.0),
                Kind::Lamp | Kind::Pole | Kind::Signal | Kind::LampC | Kind::Gate | Kind::Garland | Kind::Gantry | Kind::Pylon | Kind::PylonGlow | Kind::Portal | Kind::TLamp | Kind::JetFan | Kind::ExitSign | Kind::Billboard | Kind::Sign0 | Kind::Sign1 | Kind::Sign2 | Kind::Sign3 => ([self.by_name[name]; 3], Class::Over, 0.0),
                _ => ([self.by_name[name]; 3], Class::Solid, 0.0),
            };
            let mut lods = lods;
            if let Some(l) = self.by_name.get(&format!("{name}_l")) { lods[1] = *l; lods[2] = *l; }
            let sc = if p.scale < 0.0 { vec3(1.0, 1.0, -1.0) } else { Vec3::splat(p.scale) };
            let m = Mat4::from_scale_rotation_translation(sc, Quat::from_rotation_y(-p.yaw), p.p);
            let r = self.meshes[lods[0] as usize].radius * p.scale.abs();
            radius = radius.max((p.p - b.centre).length() + r);
            // A seed fixed to the spot in the world: anything random about a prop (lit windows, sign flicker) must not change as the draw list does.
            let seed = (p.p.x.to_bits().wrapping_mul(0x9E37_79B1) ^ p.p.z.to_bits().wrapping_mul(0x85EB_CA77)).wrapping_mul(0xC2B2_AE3D);
            let mut inst = Inst::new(m, p.tint, p.glow, flex);
            inst.tint2 = (seed ^ (seed >> 15)).to_le_bytes();
            inst.tint2[3] = 255;
            PropG { lods, inst, p: p.p + Vec3::Y * r * 0.4, r, class, bush: matches!(p.kind, Kind::BushA | Kind::BushB) }
        }).collect();
        BlockG { vb: geo(&b.mesh), cards: geo(&b.cards), origin: b.origin, centre: b.centre, radius, props, lights: b.lights.clone(), chunk, far }
    }

    /// Send part of a world that is not on screen yet to the chip; `drop_ahead` forgets all of it.
    pub fn send_ahead(&mut self, d: &Device, b: &Block, k: Key) { let bg = self.upload(d, b, k); self.ahead.insert(k, bg); }
    pub fn drop_ahead(&mut self) { self.ahead.clear(); }
    /// The stage has been given the world that was sent ahead.
    pub fn arrive(&mut self) { self.moved = true; }

    /// Render one frame of `g` as staged by `st` into `target`.
    pub fn render(&mut self, d: &Device, queue: &Queue, target: &TextureView, g: &Game, st: &mut Stage, spec: &CarSpec, dt: f32) {
        for k in std::mem::take(&mut st.world.removed) { self.blocks.remove(&k); }
        for k in std::mem::take(&mut st.world.added) {
            if let Some(b) = st.world.block(k) { let sent = if self.moved { self.ahead.remove(&k) } else { None }; let bg = sent.unwrap_or_else(|| self.upload(d, b, k)); self.blocks.insert(k, bg); }
        }
        if std::mem::take(&mut self.moved) { self.ahead.clear(); }
        // In a photo nothing moves, whatever the clock says.
        let still = st.photo.is_some();
        let dtm = if still { 0.0 } else { dt };
        let shown = st.photo.as_ref().is_none_or(|p| p.car);
        prof_begin();
        let par = (self.frame & 1) as usize;
        let carry = self.t.carry.take();
        let (w, h) = (self.t.w, self.t.h);
        let cam = st.cam;
        let look = st.look;
        let origin = vec3((cam.pos.x / 64.0).floor() * 64.0, 0.0, (cam.pos.z / 64.0).floor() * 64.0);
        let eye = cam.pos - origin;
        let fwd = (cam.look - cam.pos).normalize();
        let up = Quat::from_axis_angle(fwd, cam.roll) * Vec3::Y;
        let view = glam::camera::rh::view::look_to_mat4(eye, fwd, up);
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(cam.fov.to_radians(), w as f32 / h as f32, NEAR);
        let vp_nj = proj * view;
        let halton = |mut i: u32, b: u32| { let (mut f, mut r) = (1.0, 0.0); while i > 0 { f /= b as f32; r += f * (i % b) as f32; i /= b; } r };
        let ji = (self.frame % 32) as u32 + 1;
        let j = vec4(halton(ji, 2) - 0.5, halton(ji, 3) - 0.5, 0.0, 0.0);
        let mut pj = proj;
        // Shift clip space so the sample point moves by `j` pixels.
        pj.z_axis.x -= 2.0 * j.x / w as f32;
        pj.z_axis.y += 2.0 * j.y / h as f32;
        let vp = pj * view;
        let prev = if self.frame == 0 { vp_nj } else { self.prev_vp * Mat4::from_translation(origin - self.prev_origin) };

        let hall = st.garage.as_ref();
        let (cp, cyaw) = hall.map_or_else(|| g.pose(), |h| (h.centre(), 0.0));
        let c = &g.car;
        let cf = vec3(cyaw.cos(), 0.0, cyaw.sin());
        let ld = look.light;
        let flat = vec3(fwd.x, 0.0, fwd.z).normalize();
        let ortho = |centre: Vec3, half: f32, range: f32, res: f32| {
            let lv = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, -ld, if ld.y.abs() > 0.95 { Vec3::X } else { Vec3::Y });
            let q = lv.transform_point3(centre);
            let t = 2.0 * half / res;
            let (x, y) = ((q.x / t).round() * t, (q.y / t).round() * t);
            // Reversed depth: nearer the light is larger.
            Mat4::from_cols(vec4(1.0 / half, 0.0, 0.0, 0.0), vec4(0.0, 1.0 / half, 0.0, 0.0), vec4(0.0, 0.0, 1.0 / (2.0 * range), 0.0), vec4(-x / half, -y / half, 0.5 - q.z / (2.0 * range), 1.0)) * lv
        };
        let sr = self.q.shadow as f32;
        let carr = cp - origin;
        let snap = 1.0;
        let sc = |v: Vec3| (v / snap).round() * snap;
        let shadows = [ortho(sc(carr + flat * 2.0), 11.0, 40.0, sr), ortho(sc(carr + flat * 24.0), 40.0, 110.0, sr), ortho(sc(carr + flat * 85.0), 142.0, 330.0, sr)];
        let mut shadows = shadows;
        let (new_far, new_cache) = (self.frame < 2 || self.frame & 7 == 0, self.frame < 2 || par == 0);
        // The middle map takes the odd frames, the far one every eighth; both stay put in between.
        let draw_sh = [true, self.frame < 2 || par == 1, new_far];
        for i in 1..3 { let h = &mut self.far_shadow[i - 1]; if draw_sh[i] { *h = (shadows[i], origin); } else { shadows[i] = h.0 * Mat4::from_translation(origin - h.1); } }
        let lag = shadows[2].transform_point3(carr + flat * 85.0);
        let new_hill = self.frame < 2 || self.frame & 3 == 1;
        if new_hill { self.hill_at = (ortho(sc(carr + flat * 150.0), 330.0, 1500.0, HILL_SIZE as f32), origin); }
        let hill = self.hill_at.0 * Mat4::from_translation(origin - self.hill_at.1);
        let hcs = HC_SIZE / HC as f32;
        let hcc = carr + flat * 48.0;
        let hcc = vec3(((hcc.x + origin.x) / hcs).floor() * hcs - origin.x, 0.0, ((hcc.z + origin.z) / hcs).floor() * hcs - origin.z);
        let low = cp.y - 40.0;
        if new_cache { self.cache_at = (hcc + origin, low); }
        let (hcc, low) = (self.cache_at.0 - origin, self.cache_at.1);
        let topdown = |rng: f32| Mat4::from_cols(vec4(2.0 / HC_SIZE, 0.0, 0.0, 0.0), vec4(0.0, 0.0, 1.0 / rng, 0.0), vec4(0.0, -2.0 / HC_SIZE, 0.0, 0.0), vec4(-hcc.x * 2.0 / HC_SIZE, hcc.z * 2.0 / HC_SIZE, -low / rng, 1.0));
        let gic = cp + flat * 44.0;
        let gi = vec4((gic.x / CELL).floor() - 24.0, (cp.y / (CELL * 0.8)).floor() - 4.0, (gic.z / CELL).floor() - 24.0, CELL);

        // --- lights ---
        let mut lamps: Vec<(f32, Vec3, Vec3, f32, f32)> = vec![];
        let dusk = smooth(0.12, 0.6, look.night);
        for (_, b) in self.blocks.iter() {
            if b.lights.is_empty() || (b.centre - cp).length() > 260.0 { continue; }
            for q in &b.lights {
                let k = if q.always { 0.35 + 0.65 * look.night } else { dusk };
                let k = if q.down { 1.0 } else { k };
                if k < 0.02 { continue; }
                let e = q.p - cam.pos;
                if e.dot(fwd) < -q.radius { continue; }
                let k = k * hall.map_or(1.0, |h| h.lamp(q.p));
                lamps.push((e.length() - q.radius, q.p, q.color * k, q.radius, if q.down { 1.25 } else { 1.0 }));
            }
        }
        for (p, col, r) in &st.fx.lights { lamps.push((-100.0, *p, *col, *r, 0.0)); }
        for (p, col, r) in &st.fx.jet { lamps.push((-200.0, *p, *col, *r, 2.0)); }
        if (st.time * 2.6).fract() < 0.5 {
            for b in g.hazards.bodies.iter().filter(|b| matches!(b.item, Item::Board | Item::Wreck | Item::Van)) {
                let d = (b.p - cam.pos).length();
                if d < 160.0 { let f = vec3(b.yaw.cos(), 0.0, b.yaw.sin()); lamps.push((d - 12.0, b.p + Vec3::Y * 1.3 - f * if b.item == Item::Board { 0.7 } else { 2.4 }, vec3(9.0, 4.0, 0.7), 10.0, 1.0)); }
            }
        }
        lamps.sort_by(|a, b| a.0.total_cmp(&b.0));
        lamps.truncate(LAMPS);
        let far = lamps.last().map_or(100.0, |l| if lamps_full(&lamps) { l.0 } else { 1e9 });
        let ld_data: Vec<Vec4> = lamps.iter().flat_map(|(q, p, c, r, how)| [(*p - origin).extend(*r), (*c * (1.0 - smooth(far * 0.75, far, *q))).extend(*how)]).collect();

        let brake = if c.braking > 0.0 && shown { 1.0 } else { 0.0 };
        let head = smooth(0.05, 0.55, look.night.max(st.director.tunnel)) * (1.0 - g.fade * 1.4).max(0.0);
        let head = hall.map_or(head, |h| h.beam()) * shown as u8 as f32;
        self.cube_at[(self.frame % 6) as usize] = cp + Vec3::Y * 0.9;
        if self.frame == 0 { self.cube_at = [cp + Vec3::Y * 0.9; 6]; }
        // Where the flame and its mirror image sit in the picture, and how they moved since the last one.
        let fire = &st.fx.fire;
        let on = |m: &Mat4, p: Vec3| { let q = *m * (p - origin).extend(1.0); glam::vec2(q.x / q.w.max(0.1) * 0.5 + 0.5, 0.5 - q.y / q.w.max(0.1) * 0.5) };
        let flip = |p: Vec3| p - c.up * (2.0 * (p - cp).dot(c.up));
        let tip = |i: usize| fire.pipes[i * 2].truncate() + fire.pipes[i * 2 + 1].truncate() * fire.pipes[i * 2].w * 1.05 + fire.bend.truncate();
        let fire_s = std::array::from_fn(|k| { let i = k % 2; let g = |p: Vec3| on(&vp_nj, if k < 2 { p } else { flip(p) }); let (a, b) = (g(fire.pipes[i * 2].truncate()), g(tip(i))); vec4(a.x, a.y, b.x, b.y) });
        let mid = (fire.pipes[0].truncate() + tip(0)) * 0.5;
        let was = if self.prev_fire.2 { (self.prev_fire.0, self.prev_fire.1) } else { (mid, flip(mid)) };
        let (v0, v1) = (on(&vp_nj, mid) - on(&prev, was.0), on(&vp_nj, flip(mid)) - on(&prev, was.1));
        self.prev_fire = (mid, flip(mid), fire.on);
        let size = |p: Vec3| fire.look.w * 1.9 * proj.y_axis.y.abs() * 0.5 / (vp_nj * (p - origin).extend(1.0)).w.max(0.5);
        let (fire_v, fire_r) = (vec4(v0.x, v0.y, v1.x, v1.y), vec4(size(mid), size(flip(mid)) * smooth(0.25, 0.7, look.wet), if fire.on { 1.0 } else { 0.0 }, if hall.is_some() { afterglow_core::garage::BAY } else { 0.0 }));
        // Clouds slide past as the car covers ground, on top of the wind; every run starts under a different patch of sky.
        let k = (g.track.seed % 97) as f32; let drift = vec4(cam.pos.x * 0.001 + st.time * 0.011 + k * 3.71, cam.pos.z * 0.001 + st.time * 0.004 + k * 7.13, st.time * 0.05, look.gust);
        let cloudp = vec4(look.cover, 1.0 + 0.6 * look.rain, look.cirrus, 0.62);
        // A new run or a long jump needs a whole new sky at once; otherwise the next picture is started when the last one is done.
        // In a photo the player turns the sun and the weather, and wants to see the sky that goes with it.
        let mood = vec4(look.cover, look.cirrus, look.sun.y * 4.0, look.sun.z);
        let turned = still && !mood.abs_diff_eq(self.mood, 0.012);
        if turned || !still { self.mood = mood; }
        let fresh = !self.deck.live || hall.is_none() && (turned || (drift - self.deck.at[(self.deck.a + 1) % 3]).truncate().truncate().length() > 1.5);
        if fresh { self.deck = Deck { step: 0, a: 0, at: [drift; 3], live: true, first: true }; } else if hall.is_none() { self.deck.step += 1; if self.deck.step >= CLOUD_FRAMES { self.deck.step = 0; if !std::mem::take(&mut self.deck.first) { self.deck.a = (self.deck.a + 1) % 3; } } } // nobody sees the sky from the garage
        // A new sky begins as one picture; the second is painted behind it and only then do they start to take turns.
        let (sa, sb, sc) = if self.deck.first { (0, 0, 1) } else { (self.deck.a, (self.deck.a + 1) % 3, (self.deck.a + 2) % 3) };
        if self.deck.step == 0 { self.deck.at[sc] = drift; queue.write_buffer(&self.cloud_b, 0, bytemuck::cast_slice(&[vec4(self.q.sky as f32, (self.q.sky / 3) as f32, (self.frame % 64) as f32, look.gold), drift, cloudp, look.cloud_dir.extend(0.0)])); }
        let moved = |i: usize, w: f32| { let m = drift - self.deck.at[i]; vec4(m.x, m.y, i as f32, w) };
        let (sky_a, sky_b) = (moved(sa, (self.deck.step as f32 + 0.5) / CLOUD_FRAMES as f32), moved(sb, lag.x));
        let fu = FrameU {
            vp, vp_nj, inv_vp: vp.inverse(), prev_vp: prev, shadow: shadows, cam: eye.extend(st.time), light: ld.extend(0.11), light_col: look.light_col.extend(look.is_sun), sun: look.sun.extend(look.disc),
            zenith: look.zen.extend(look.stars), mid: look.mid.extend(look.cover), horizon: look.hor.extend(look.beam), glow: look.glow.extend(look.gold), cloud_lit: look.lit.extend(look.flash), cloud_dark: look.dark.extend(NEAR),
            res: vec4(w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32), jitter: vec4(j.x / w as f32, j.y / h as f32, if self.layer > 0 { self.layer as f32 / 100.0 } else { self.debug as f32 }, self.fine_mirror as u32 as f32 * if self.keep { 2.0 } else { 1.0 } + if self.film { 0.25 } else { 0.0 }), origin: origin.extend((self.frame % 4096) as f32), weather: vec4(look.wet, look.rain, look.mist, look.night), fog: look.fog.extend(cp.y),
            gi, gi_prev: vec4(self.prev_gi.x, self.prev_gi.y, self.prev_gi.z, if self.frame < 24 { 0.75 } else { 0.94 }), hc: vec4(hcc.x, hcc.z, HC_SIZE, low), car: carr.extend(brake), car_fwd: cf.extend(head),
            car_misc: vec4(c.speed, c.slip, if g.light < game::AFTERGLOW { 1.0 } else { 0.0 }, if self.hdr_out { 1.0 } else { 0.0 }), counts: vec4(lamps.len() as f32, if self.q.cube > 0 { 1.0 } else { 0.0 }, st.director.tunnel, dt),
            atm: look.atm.extend(SUN), night_lo: look.night_lo.extend(look.haze_km), night_hi: look.night_hi.extend(look.rays * (1.0 - st.director.tunnel)), cloudp, sky_a, sky_b, hill, car_up: if hall.is_some() { Vec3::Y } else { c.up }.extend(if shown { 0.0 } else { 1.0 }),
            cdrift: drift, clight: look.cloud_dir.extend(0.0),
            out: vec4(self.out.0 as f32, self.out.1 as f32, 1.0 / self.out.0 as f32, 1.0 / self.out.1 as f32),
            cube_at: {
                // How high the sea runs: open water at the coast and under the bridge, next to nothing in a city canal; more of it in a storm.
                let q = g.track.at(c.s); let sea = 0.62 * q.weight(Region::Coast) + 0.50 * q.weight(Region::Bridge) + 0.10 * q.weight(Region::City) + 0.12 * q.weight(Region::Pass);
                self.cube_at.map(|c| (c - origin).extend(sea * (1.0 + 0.7 * look.gust.clamp(0.0, 1.0))))
            },
            // Sample textures as sharply as the output deserves, not the smaller picture it is rebuilt from.
            fine: vec4((w as f32 / self.out.0 as f32).powf(1.15), look.pools, look.bolt.0, look.bolt.1),
            fire: std::array::from_fn(|i| fire.pipes[i] - if i % 2 == 0 { origin.extend(0.0) } else { Vec4::ZERO }), fire_a: fire.bend, fire_b: fire.look, fire_s, fire_v, fire_r,
            small: vec4(self.t.k, 1.0 / self.t.k, if self.t.k == 2.0 { -0.5 } else { 0.0 }, lag.y),
        };
        queue.write_buffer(&self.frame_b, 0, bytemuck::bytes_of(&fu));
        if !ld_data.is_empty() { queue.write_buffer(&self.lamp_b, 0, bytemuck::cast_slice(&ld_data)); }
        // Which lamps can touch what lies behind each tile: the outline of every lamp's sphere on the screen.
        let mut tiles = vec![[0u32; 2]; TILES.0 * TILES.1];
        for (i, l) in ld_data.chunks(2).enumerate() {
            let Some([x0, y0, x1, y1]) = outline(&vp, &proj, l[0].truncate(), l[0].w) else { continue };
            let at = |v: f32, n: usize| ((v * n as f32) as usize).min(n - 1);
            for y in at(y0, TILES.1)..=at(y1, TILES.1) { for x in at(x0, TILES.0)..=at(x1, TILES.0) { tiles[y * TILES.0 + x][i / 32] |= 1 << (i % 32); } }
        }
        queue.write_buffer(&self.tile_b, 0, bytemuck::cast_slice(&tiles));
        let lk = [vec4(0.24, 0.019, 0.006, if g.phase == Phase::Run { g.car.burn } else { 0.0 }), look.tint.extend(look.sat), look.lift.extend(look.bias - 0.35 * g.fade), vec4(st.lens, st.jolt, st.focus, st.rush), vec4(std::env::var("BL").ok().and_then(|x| x.parse().ok()).unwrap_or(0.95), 0.15, if std::env::var("BD").is_ok() { 1.0 } else { 0.0 }, 0.0)];
        let mut lk = lk.to_vec();
        if let Some(p) = &st.photo {
            (lk[0].x, lk[0].y, lk[0].w) = (p.vignette, p.grain, 0.0);
            lk[1] = (look.tint * p.balance()).extend(look.sat * p.colour);
            lk[2].w = look.bias + p.ev;
            lk[4].x *= p.glow; lk[4].y *= p.glow;
            // Anything new in front of the lens starts a new sheet.
            let mut gist = lk.clone();
            gist.extend(p.sheet(g, st, spec, origin, self.out, 0));
            gist.extend([eye.extend(cam.fov), fwd.extend(cam.roll), look.sun.extend(look.night), vec4(p.rev as f32, look.wet, look.rain, look.pools), vec4(shown as u8 as f32, p.others as u8 as f32, p.smoke as u8 as f32, p.marks as u8 as f32), vec4(self.out.0 as f32, self.out.1 as f32, w as f32, 0.0)]);
            // Weather still easing by a hair is not news.
            if gist.len() != self.gist.len() || gist.iter().zip(&self.gist).any(|(a, b)| !a.abs_diff_eq(*b, 6e-4 + 2e-4 * a.abs().max_element())) { self.gathered = 0; self.gist = gist; }
            lk.extend(p.sheet(g, st, spec, origin, self.out, self.gathered));
        } else { lk.resize(21, Vec4::ZERO); }
        queue.write_buffer(&self.look_b, 0, bytemuck::cast_slice(&lk));
        let face = (self.frame % 6) as usize;
        let ceye = carr + Vec3::Y * 0.9;
        let cvp = cube_vp(face, ceye);
        for (i, m) in shadows.iter().enumerate() { queue.write_buffer(&self.pass_b[S0 + i], 0, bytemuck::bytes_of(m)); }
        queue.write_buffer(&self.pass_b[HILL], 0, bytemuck::bytes_of(&hill));
        queue.write_buffer(&self.pass_b[CG], 0, bytemuck::bytes_of(&topdown(200.0)));
        queue.write_buffer(&self.pass_b[CB], 0, bytemuck::bytes_of(&cvp));
        let (cw, cu, cv) = cube_axes(face);
        // Sky directions per cube face: clip xy -> world direction.
        queue.write_buffer(&self.ipass_b[CB], 0, bytemuck::bytes_of(&Mat4::from_cols(cu.extend(0.0), cv.extend(0.0), Vec4::ZERO, cw.extend(1.0))));

        // --- visibility: fill per-pass, per-mesh instance buckets ---
        for p in &mut self.buckets { for b in p { b.clear(); } }
        let planes = { let m = vp_nj.transpose(); [m.w_axis + m.x_axis, m.w_axis - m.x_axis, m.w_axis + m.y_axis, m.w_axis - m.y_axis].map(|p| p / p.truncate().length()) };
        let vis = |p: Vec3, r: f32| planes.iter().all(|q| q.truncate().dot(p) + q.w > -r);
        let in_sh = |i: usize, p: Vec3, r: f32| { let half = [11.0, 40.0, 142.0][i]; let q = shadows[i].transform_point3(p); let e = 1.0 + r / half; q.x.abs() < e && q.y.abs() < e && q.z > -0.1 }; // whatever stands nearer the sun than the map reaches is pressed flat onto its front and still casts its shade
        let mut insts: Vec<Inst> = Vec::with_capacity(16_000);
        let mut blocks: [Vec<(Key, u32)>; PASSES] = Default::default();
        let mut cards: Vec<(Key, u32)> = vec![];
        let mut order: Vec<(f32, Key)> = self.blocks.iter().map(|(k, b)| ((b.centre - origin - eye).length() - b.radius, *k)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (edge, k) in &order {
            let b = &self.blocks[k];
            let bc = b.centre - origin;
            let v = vis(bc, b.radius) && *edge < if b.far { FAR_FADE.1 } else { NEAR_FADE.1 };
            let near = (bc - carr).length();
            let sh = [0, 1, 2].map(|i| draw_sh[i] && in_sh(i, bc, b.radius));
            let cached = new_cache && near < 150.0 + b.radius;
            if b.vb.is_some() || b.cards.is_some() {
                let ix = insts.len() as u32;
                insts.push(Inst::new(Mat4::from_translation(b.origin - origin), [255; 4], 1.0, if b.far { -2.0 } else { -1.0 }));
                if b.cards.is_some() {
                    if v && (b.far || *edge < TUFTS) { cards.push((*k, ix)); }
                }
                if b.vb.is_some() {
                    if v { blocks[if edge + 2.0 * b.radius > if b.far { FAR_FADE.0 } else { NEAR_FADE.0 } { FADE } else { MAIN }].push((*k, ix)); }
                    // Hills never put the road itself in the shade, only the air: that must stay in the light the game is about.
                    if new_hill && hall.is_none() && !b.chunk && !matches!(k, Key::Road(_)) { let q = hill.transform_point3(bc); let e = 1.0 + b.radius / 330.0; if q.x.abs() < e && q.y.abs() < e && q.z > -0.1 { blocks[HILL].push((*k, ix)); } }
                    for i in 0..3 { if sh[i] && b.chunk { blocks[S0 + i].push((*k, ix)); } }
                    if cached && !b.far { blocks[CG].push((*k, ix)); if b.chunk { blocks[CO].push((*k, ix)); } }
                    if near < 120.0 + b.radius * 0.3 && !(hall.is_some() && *k == Key::Chunk(1)) { blocks[CB].push((*k, ix)); }
                }
            }
            for p in &b.props {
                let rel = p.p - origin;
                let dist = (rel - eye).length();
                if dist > 400.0 && !v { continue; }
                let f = p.inst.shift(origin);
                let seen = v && vis(rel, p.r);
                // Every change of detail is a dithered cross-fade driven by distance alone: no pops, whatever the loading order.
                let fade = |t: f32, inv: bool| { let mut q = f; q.tint2[3] = if inv { 128 + (t * 126.0) as u8 } else { (t * 127.0) as u8 }; q };
                if p.class == Class::Tree {
                    let near = if p.r < 4.0 { (9.0, 14.0) } else { (20.0, 28.0) };
                    let (a, m) = (smooth(near.0, near.1, dist), { let c = CARD[p.bush as usize]; smooth(c.0, c.1, dist) });
                    if seen && m < 1.0 {
                        if a <= 0.0 { self.buckets[MAIN][p.lods[0] as usize].push(f); }
                        else if a < 1.0 { self.buckets[MAIN][p.lods[0] as usize].push(fade(a, true)); self.buckets[MAIN][p.lods[1] as usize].push(fade(a, false)); }
                        else { self.buckets[MAIN][p.lods[1] as usize].push(if m > 0.0 { fade(m, true) } else { f }); }
                    }
                } else if seen {
                    let size = p.r / dist.max(1.0);
                    let (lim, small) = if b.far { (FAR_FADE, 0.0024) } else { (NEAR_FADE, 0.0036) };
                    let t = smooth(small, small * 1.35, size) * (1.0 - smooth(lim.0, lim.1, dist));
                    let a = if p.lods[0] != p.lods[1] { smooth(p.r * 9.0, p.r * 11.0, dist) } else { 0.0 };
                    if a > 0.0 && a < 1.0 { self.buckets[FADE][p.lods[0] as usize].push(fade(a, true)); self.buckets[FADE][p.lods[1] as usize].push(fade(a, false)); }
                    else if t >= 1.0 { self.buckets[MAIN][p.lods[(a > 0.0) as usize] as usize].push(f); } else if t > 0.0 { self.buckets[FADE][p.lods[(a > 0.0) as usize] as usize].push(fade(t, false)); }
                }
                if dist > 400.0 { continue; }
                if sh[0] && in_sh(0, rel, p.r) { self.buckets[S0][p.lods[if dist < 14.0 && p.class != Class::Tree { 0 } else { 1 }] as usize].push(f); }
                if sh[1] && in_sh(1, rel, p.r) { self.buckets[S0 + 1][p.lods[if dist < 22.0 { 1 } else { 2 }] as usize].push(f); }
                let small = p.class == Class::Small || p.r < 1.8;
                if !small && sh[2] && in_sh(2, rel, p.r) { self.buckets[S0 + 2][p.lods[2] as usize].push(f); }
                if new_cache && !small && (rel - carr).length() < 150.0 + p.r { let over = matches!(p.class, Class::Tree | Class::Over); self.buckets[if over { CO } else { CG }][p.lods[2] as usize].push(f); }
                if (rel - ceye).length() < if small { 26.0 } else { 90.0 } + p.r && p.r > 0.25 { self.buckets[CB][p.lods[if (rel - ceye).length() < 40.0 + p.r { if p.class == Class::Tree { 1 } else { 0 } } else { 2 }] as usize].push(f); }
            }
        }
        let mp = self.by_name["clippost"] as usize;
        for q in &g.gates {
            let col = if q.state == 1 { [255, 225, 150, 255] } else { [255, 90, 175, 255] };
            let tilt = q.lean.length();
            let bent = if tilt > 1e-3 { Quat::from_axis_angle(Vec3::Y.cross(q.lean / tilt), tilt) } else { Quat::IDENTITY };
            let i = Inst::new(Mat4::from_rotation_translation(bent, q.p - origin), col, 0.8 + 2.0 * q.glow, 0.0);
            for p in [MAIN, S0, S0 + 1, CB] { self.buckets[p][mp].push(i); }
        }

        if let Some(h) = hall {
            for (name, m, tint, tint2, glow) in h.things() {
                let Some(&k) = self.by_name.get(name) else { continue };
                let mut i = Inst::new(Mat4::from_translation(-origin) * m, tint, glow, 0.0);
                i.tint2 = tint2;
                let (p, r) = (m.w_axis.truncate() - origin, self.meshes[k as usize].radius);
                if vis(p, r) { self.buckets[MAIN][k as usize].push(i); }
                for s in 0..3 { if draw_sh[s] && name != "g_halo" && in_sh(s, p, r) { self.buckets[S0 + s][k as usize].push(i); } }
                if (p - ceye).length() < 16.0 { self.buckets[CB][k as usize].push(i); }
            }
        }

        // --- obstacles: still ones are instanced, struck ones join the moving objects below ---
        let blink = (st.time * 2.6).fract() < 0.5;
        let place = |b: &Body| {
            let turn = if b.loose { b.body.q } else { Quat::from_rotation_y(-b.yaw) * Quat::from_rotation_z(b.pitch) };
            Mat4::from_rotation_translation(turn, b.p) * Mat4::from_scale(Vec3::splat(b.scale))
        };
        let mesh_of = |b: &Body| match b.item {
            Item::Cone => "cone", Item::Drum => "drum", Item::BarrierRed => "barrier_r", Item::BarrierWhite => "barrier_w", Item::Board => if b.lat > 0.0 { "board_l" } else { "board_r" }, Item::Triangle => "triangle",
            Item::Wreck => if b.tint % 2 == 0 { "hatch" } else { "saloon" }, Item::Van => "van", Item::Rock => ["rock_a", "rock_b", "rock_c"][b.tint as usize % 2], Item::Oil => "oil", Item::Puddle => "puddle",
        };
        let tinted = |b: &Body| match b.item {
            Item::Wreck => { let c = PAINT[b.tint as usize % 6].map(|x| (x.sqrt() * 255.0) as u8); ([c[0], c[1], c[2], if blink { 255 } else { 10 }], 0.05) }
            Item::Van => ([245, 235, 220, if blink { 255 } else { 10 }], 0.05),
            Item::Drum => ([255; 4], if ((st.time * 1.5 + b.id as f32 * 0.37).fract()) < 0.35 { 2.2 } else { 0.05 }),
            Item::Board => ([255; 4], if blink { 1.6 } else { 0.06 }),
            Item::Rock => ([200, 190, 178, 255], 0.0),
            _ => ([255; 4], 0.25),
        };
        for b in g.hazards.bodies.iter().filter(|b| !b.loose) {
            let (rel, name) = (b.p - origin, mesh_of(b));
            let dist = (rel - eye).length();
            if dist > 620.0 { continue; }
            let hi = self.by_name[name] as usize;
            let lo = self.by_name.get(&format!("{name}_l")).map_or(hi, |l| *l as usize);
            let r = self.meshes[hi].radius * b.scale;
            let (tint, glow) = tinted(b);
            let mut i = Inst::new(Mat4::from_translation(-origin) * place(b), tint, glow, 0.0);
            // Far ones dissolve in instead of appearing.
            let near = 1.0 - smooth(540.0, 615.0, dist);
            // The full model dissolves into its light version over a stretch of road, well before the difference could be seen.
            let (n0, n1) = detail(r); let a = if hi == lo { 0.0 } else { smooth(n0, n1, dist) };
            if vis(rel, r) {
                if near < 1.0 { i.tint2[3] = (near * 127.0) as u8; self.buckets[FADE][lo].push(i); i.tint2[3] = 255; }
                else if a <= 0.0 || a >= 1.0 { self.buckets[MAIN][if a <= 0.0 { hi } else { lo }].push(i); }
                else { for (m, k) in [(hi, dither(a, true)), (lo, dither(a, false))] { i.tint2[3] = k; self.buckets[FADE][m].push(i); } i.tint2[3] = 255; }
                if a < 1.0 && !b.item.flat() { for (w, hub, turn) in rolling(name, Mat4::from_translation(-origin) * place(b), 0.4).into_iter().flatten() { let mut k = Inst::new(hub * turn, [255; 4], 0.0, 0.0); k.tint2 = ALLOY; if a > 0.0 { k.tint2[3] = dither(a, true); } self.buckets[if a > 0.0 { FADE } else { MAIN }][self.by_name[w] as usize].push(k); } }
            }
            if b.item.flat() { continue; }
            // Shadows always come from the version that has its wheels on.
            if in_sh(0, rel, r) { self.buckets[S0][if dist < 20.0 && !b.item.vehicle() { hi } else { lo }].push(i); }
            if in_sh(1, rel, r) { self.buckets[S0 + 1][lo].push(i); }
            if (rel - ceye).length() < 60.0 && !b.item.light() { self.buckets[CB][lo].push(i); }
        }

        // --- moving objects carry last frame's transform for motion vectors ---
        struct Moving { glass: bool, fade: bool, ghost: bool, mesh: u16, low: u16, now: Inst, old: Inst, p: Vec3, r: f32 }
        let mut dynv: Vec<Moving> = vec![];
        let mut poses = std::mem::take(&mut self.prev_pose);
        let mut minds = std::mem::take(&mut self.crew);
        let mut crew: (Vec<Inst>, Vec<Inst>) = (vec![], vec![]);
        let mut aboard = vec![];
        let mut riders: Vec<Moving> = vec![];
        let slope = |up: Vec3| Mat4::from_quat(Quat::from_rotation_arc(Vec3::Y, up));
        let body = look::body;
        let model = |sp: &CarSpec| CARS.iter().position(|c| c.name == sp.name).unwrap_or(0);
        // Hidden headlamps swing up in half a second once the lights are needed, and only fold away again well after they are not.
        let want = if head > if self.pop > 0.5 { 0.08 } else { 0.2 } { 1.0 } else { 0.0 };
        self.pop = if self.frame < 2 { want } else { self.pop + (want - self.pop).clamp(-dt * 2.0, dt * 2.0) };
        let pop = self.pop * self.pop * (3.0 - 2.0 * self.pop);
        let others = st.photo.as_ref().is_none_or(|p| p.others);
        let mut cars: Vec<(u32, &Car, Vec3, f32, &CarSpec, f32, f32, f32)> = match hall {
            Some(h) => (0..CARS.len()).filter(|i| if *i == h.car { shown } else { others }).map(|i| { let k = h.lit[i]; (200 + 50 * i as u32, &h.parked, afterglow_core::garage::spot(i as f32), 0.0, &h.specs[i], 0.0, h.beam() * k, k * k * (3.0 - 2.0 * k)) }).collect(),
            None => if shown { vec![(0, c, cp, cyaw, spec, brake, head, pop)] } else { vec![] },
        };
        if let Some(r) = g.rival.as_ref().filter(|_| others) { cars.push((100, &r.car, r.car.pos, r.car.yaw, &CARS[r.tint as usize % CARS.len()], if r.car.braking > 0.0 { 1.0 } else { 0.0 }, head, pop)); }
        // `local` is applied after the pose, so wheel spin never reaches the motion vectors (it is far too fast for them).
        let mut add_ = |glass: bool, reach: f32, id: u32, (mesh, low): (u16, u16), m: Mat4, local: Mat4, pm: Option<Mat4>, tint: [u8; 4], tint2: [u8; 4], glow: f32, flex: f32| {
            let old = pm.or_else(|| poses.get(&id).copied()).unwrap_or(m);
            poses.insert(id, m);
            let mk = |m: Mat4| { let mut i = Inst::new(Mat4::from_translation(-origin) * m, tint, glow, flex); i.tint2 = tint2; i };
            let p = m.w_axis.truncate() - origin;
            let r = self.meshes[mesh as usize].radius;
            // A body dissolves into its light version over the last fifth of its reach; wheels, lids and glass, which that version has built in, just dissolve.
            if !vis(p, r) && (p - carr).length() >= 60.0 { return; }
            let a = smooth(reach * 0.8, reach, (p - eye).length());
            for (k, m_) in [mesh, low].into_iter().enumerate() {
                if (k == 0 && a >= 1.0) || (k == 1 && (a <= 0.0 || mesh == low)) { continue; }
                let (mut now, mut old) = (mk(m * local), mk(old * local));
                let fade = a > 0.0 && a < 1.0; if fade { let t = dither(a, k == 0); now.tint2[3] = t; old.tint2[3] = t; }
                dynv.push(Moving { glass, fade, ghost: k == 1 && a < 1.0, mesh: m_, low, now, old, p, r });
            }
        };
        let enc = |v: [f32; 3], a: f32| { let e = |x: f32| (x.clamp(0.0, 1.0).sqrt() * 255.0) as u8; [e(v[0]), e(v[1]), e(v[2]), (a.clamp(0.0, 1.0) * 255.0) as u8] };
        for (id, c, p, yaw, sp, br, head, pop) in cars {
            let cal_m = self.by_name["caliper"];
            let (car_m, wheel_m) = (self.by_name[&format!("car{}", model(sp))], self.by_name[&format!("wheel{}", sp.wheel)]);
            let b = body(c, p, yaw);
            let tail = if br > 0.5 { 1.0 } else { 0.30 + 0.12 * look.night };
            add_(false, 48.0, id, (car_m, self.by_name[&format!("car{}_l", model(sp))]), b, Mat4::IDENTITY, None, enc(sp.paint, tail), enc(sp.rim, 1.0), head, sp.flake);
            // Whoever is driving. In the garage only the car on show has somebody in it.
            if (p - origin - eye).length() < 50.0 && crew.0.len() < 8 * driver::BONES {
                let there = hall.map_or(1.0, |h| if id >= 200 { smooth(0.02, 0.5, h.lit[(id as usize - 200) / 50]) } else { 1.0 });
                let to = eye + origin - p;
                let glance = wrap_angle(yaw - to.z.atan2(to.x));
                let live = (st.time * 1.7).sin() * 0.006;
                let want = if hall.is_some() { driver::Pose { wheel: c.wheel_angle() * 2.6, look: glance.clamp(-0.55, 0.55) * smooth(2.6, 1.9, glance.abs()) + 0.05 * (st.time * 0.43).sin(), nod: 0.02 + live, lean: 0.0 } }
                    else { driver::Pose { wheel: c.wheel_angle() * 3.2, look: (c.slip * 0.80 - c.yaw_rate * 0.16).clamp(-0.85, 0.85), nod: (0.02 - c.pitch * 1.6 + live).clamp(-0.12, 0.16), lean: (-c.roll * 1.5).clamp(-0.11, 0.11) } };
                let (mut now, was) = minds.get(&id).copied().map_or((want, None), |(q, b)| (q, Some(b)));
                let go = |x: &mut f32, to: f32, rate: f32| *x = damp(*x, to, rate, dt);
                go(&mut now.wheel, want.wheel, 22.0); go(&mut now.look, want.look, if hall.is_some() { 2.2 } else { 7.0 }); go(&mut now.nod, want.nod, 9.0); go(&mut now.lean, want.lean, 6.0);
                let seat = b * driver::seat(model(sp));
                let set = driver::bones(&now).map(|m| seat * m);
                let at = (256 + crew.0.len()) as u32;
                let shift = Mat4::from_translation(-origin);
                for (m, o) in set.iter().zip(was.as_ref().unwrap_or(&set)) { crew.0.push(Inst::new(shift * *m, [255; 4], 0.0, 0.0)); crew.1.push(Inst::new(shift * *o, [255; 4], 0.0, 0.0)); }
                minds.insert(id, (now, set));
                aboard.push(id);
                let (q, far) = (seat.w_axis.truncate() - origin, 11.0 * (45.0 / st.cam.fov).max(1.0));
                let a = smooth(far * 0.8, far, (q - eye).length());
                for (k, name, share) in [(0, "driver", there * (1.0 - a)), (1, "driver_l", if a > 0.0 { there } else { 0.0 }), (0, "dwheel", 1.0 - a), (1, "dwheel_l", if a > 0.0 { 1.0 } else { 0.0 })] {
                    if share <= 0.0 || !(vis(q, 1.2) || (q - carr).length() < 60.0) { continue; }
                    let mesh = self.by_name[name];
                    let mut i = Inst::new(shift * seat, enc(sp.accent(), 1.0), 0.0, 0.0);
                    i.tint2 = at.to_le_bytes();
                    let fade = share < 1.0 || (k == 1 && a < 1.0);
                    i.tint2[3] = if k == 1 && a < 1.0 { dither(a, false) } else if fade { dither(1.0 - share, true) } else { 255 };
                    riders.push(Moving { glass: false, fade, ghost: k == 1 && a < 1.0, mesh, low: mesh, now: i, old: i, p: q, r: 1.2 });
                }
            }
            let pane = self.by_name[&format!("car{}_g", model(sp))];
            add_(true, 48.0, id + 20, (pane, pane), b, Mat4::IDENTITY, None, [255; 4], [255; 4], 0.0, 0.0);
            if let (Some(&lid), Some(&glass)) = (self.by_name.get(&format!("car{}_p", model(sp))), self.by_name.get(&format!("car{}_q", model(sp)))) {
                let (x, y, turn) = POPUP[model(sp)];
                let swing = Mat4::from_translation(vec3(x, y, 0.0)) * Mat4::from_rotation_z(turn * pop) * Mat4::from_translation(vec3(-x, -y, 0.0));
                { add_(false, 48.0, id + 40, (lid, lid), b, swing, None, enc(sp.paint, tail), enc(sp.rim, 1.0), head * pop, sp.flake); add_(true, 48.0, id + 41, (glass, glass), b, swing, None, [255; 4], [255; 4], 0.0, 0.0); }
            }
            let base = Mat4::from_translation(p) * slope(c.up) * Mat4::from_rotation_y(-yaw);
            for (i, (x, z, front)) in { let [a, b, t, u] = sp.axles; [(a, -t, true), (a, t, true), (b, -u, false), (b, u, false)] }.into_iter().enumerate() {
                let steer = if front { c.wheel_angle() } else { 0.0 };
                let spin = if front { c.wheel } else { c.rear_wheel };
                // Suspension: the wheel stays on the road while the body rolls over it.
                let hub = base * Mat4::from_translation(vec3(x, 0.325, z)) * Mat4::from_rotation_y(-steer) * Mat4::from_rotation_x(if z < 0.0 { 0.045 } else { -0.045 });
                let side = if z > 0.0 { Mat4::from_rotation_y(std::f32::consts::PI) } else { Mat4::IDENTITY };
                let local = side * Mat4::from_rotation_z(if z > 0.0 { spin } else { -spin });
                { add_(false, 48.0, id + 10 + i as u32, (cal_m, cal_m), hub, side, None, [255; 4], [255; 4], 0.0, 0.0); }
                add_(false, 48.0, id + 1 + i as u32, (wheel_m, wheel_m), hub, local, None, [255; 4], enc(sp.rim, 1.0), 0.0, 0.0);
            }
        }
        for (i, t) in g.traffic.iter().enumerate().filter(|_| others) {
            if (t.p - cp).length() > 420.0 { continue; }
            let (s, lat) = g.track.project(t.p.x, t.p.z, t.s);
            let sl = slope(g.track.up(s, lat));
            let m = Mat4::from_translation(t.p) * sl * Mat4::from_rotation_y(-t.yaw);
            let old = Mat4::from_translation(t.p - t.v * dtm) * sl * Mat4::from_rotation_y(-(t.yaw - t.yaw_rate * dtm));
            let name = [if t.tint % 2 == 0 { "hatch" } else { "saloon" }, "van", "truck"][t.kind as usize];
            let reach = detail(self.meshes[self.by_name[name] as usize].radius).1;
            add_(false, reach, 1000 + i as u32, (self.by_name[name], self.by_name[&format!("{name}_l")]), m, Mat4::IDENTITY, Some(old), enc(PAINT[t.tint as usize % 6], if t.loose > 0.0 || t.speed.abs() < t.pace.abs() - 1.5 { 1.0 } else { 0.25 + 0.2 * look.night }), [255; 4], head.max(0.15), 0.1);
            if (t.p - origin - eye).length() > reach + 6.0 { continue; }
            if let Some(&pane) = self.by_name.get(&format!("{name}_g")) { add_(true, reach, 3000 + i as u32, (pane, pane), m, Mat4::IDENTITY, Some(old), [255; 4], [255; 4], 0.0, 0.0); }
            let was = rolling(name, old, 0.0).unwrap();
            for (k, (w, hub, turn)) in rolling(name, m, t.s * if t.lane < 0.0 { -1.0 } else { 1.0 }).into_iter().flatten().enumerate() { let w = self.by_name[w]; add_(false, reach, 4000 + i as u32 * 4 + k as u32, (w, w), hub, turn, Some(was[k].1), [255; 4], ALLOY, 0.0, 0.0); }
        }
        for b in g.hazards.bodies.iter().filter(|b| b.loose && (b.p - cp).length() < 200.0) {
            let name = mesh_of(b);
            let hi = self.by_name[name];
            let (tint, glow) = tinted(b);
            let reach = detail(self.meshes[hi as usize].radius * b.scale).1;
            add_(false, reach, 100_000 + b.id, (hi, self.by_name.get(&format!("{name}_l")).copied().unwrap_or(hi)), place(b), Mat4::IDENTITY, None, tint, [255; 4], glow, 0.0);
            if (b.p - origin - eye).length() <= reach + 6.0 { for (k, (w, hub, turn)) in rolling(name, place(b), 0.4).into_iter().flatten().enumerate() { let w = self.by_name[w]; add_(false, reach, 50_000 + (b.id % 4000) * 4 + k as u32, (w, w), hub, turn, None, [255; 4], ALLOY, 0.0, 0.0); } }
        }
        poses.retain(|k, _| *k < 100_000 || g.hazards.bodies.iter().any(|b| b.id + 100_000 == *k));
        self.prev_pose = poses;
        minds.retain(|k, _| aboard.contains(k));
        self.crew = minds;
        riders.append(&mut dynv);
        let mut dynv = riders;
        dynv.truncate(256);

        // --- flatten buckets ---
        // Trees nearest the sun go into the shadow maps first: what they already cover is then turned away before its leaves are looked up.
        for i in (0..3).filter(|i| draw_sh[*i]) {
            let near = |q: &Inst| q.r[0].w * ld.x + q.r[1].w * ld.y + q.r[2].w * ld.z;
            for (m, b) in self.buckets[S0 + i].iter_mut().enumerate() { if b.len() > 1 && self.meshes[m].leaf { b.sort_by(|a, b| near(b).total_cmp(&near(a))); } }
        }
        let mut draws: [Vec<(u16, u32, u32)>; PASSES] = Default::default();
        for (p, meshes) in self.buckets.iter().enumerate() {
            for (m, b) in meshes.iter().enumerate() {
                if b.is_empty() { continue; }
                let n = b.len().min(48_000usize.saturating_sub(insts.len()));
                draws[p].push((m as u16, insts.len() as u32, n as u32));
                insts.extend_from_slice(&b[..n]);
            }
        }
        queue.write_buffer(&self.inst_b, 0, bytemuck::cast_slice(&insts));
        let (dc, dp): (Vec<Inst>, Vec<Inst>) = dynv.iter().map(|x| (x.now, x.old)).unzip();
        queue.write_buffer(&self.dyn_b[0], 0, bytemuck::cast_slice(&dc));
        queue.write_buffer(&self.dyn_b[1], 0, bytemuck::cast_slice(&dp));
        if !crew.0.is_empty() { queue.write_buffer(&self.dyn_b[0], 256 * 64, bytemuck::cast_slice(&crew.0)); queue.write_buffer(&self.dyn_b[1], 256 * 64, bytemuck::cast_slice(&crew.1)); }
        // Smoke first (it has its own layer), then everything with a sharp outline; both stay sorted from far to near.
        st.fx.out.sort_by_key(|p| p.k.x > 0.5);
        let nfx = st.fx.out.len() as u32;
        let nsoft = st.fx.out.partition_point(|p| p.k.x < 0.5) as u32;
        // The part of the picture that smoke can touch.
        let veil = {
            let mut o = [1.0f32, 1.0, 0.0, 0.0];
            for p in &st.fx.out[..nsoft as usize] { if let Some(q) = outline(&vp, &proj, p.p.truncate() - origin, (p.p.w + p.e.truncate().length()) * 1.5) { o = [o[0].min(q[0]), o[1].min(q[1]), o[2].max(q[2]), o[3].max(q[3])]; } }
            let px = |v: f32, n: u32, e: f32| (v * n as f32 + e).clamp(0.0, n as f32) as u32;
            let (x0, y0, x1, y1) = (px(o[0], w, -3.0), px(o[1], h, -3.0), px(o[2], w, 3.0), px(o[3], h, 3.0));
            (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
        };
        if nfx > 0 { queue.write_buffer(&self.fx_b, 0, bytemuck::cast_slice(&st.fx.out)); }
        let nmk = if st.photo.as_ref().is_none_or(|p| p.marks) { st.fx.marks.len() as u32 * 6 } else { 0 };
        for i in std::mem::take(&mut st.fx.fresh) { if let Some(m) = st.fx.marks.get(i) { queue.write_buffer(&self.mark_b, i as u64 * 192, bytemuck::cast_slice(m)); } }

        if self.debug == 99 && self.frame == 45 {
            let name: HashMap<u16, &String> = self.by_name.iter().map(|(k, v)| (*v, k)).collect();
            for (p, d) in draws.iter().enumerate() {
                let mut v: Vec<(u32, u32, &str)> = d.iter().map(|(m, _, n)| (self.meshes[*m as usize].count / 3 * n, *n, name[m].as_str())).collect();
                v.sort(); v.reverse();
                let b: u32 = blocks[p].iter().map(|(k, _)| self.blocks[k].vb.as_ref().unwrap().2 / 3).sum();
                println!("pass {p}: props {} blocks {b} top {:?}", v.iter().map(|x| x.0).sum::<u32>(), &v[..v.len().min(7)]);
            }
            { println!("cards: {}", cards.iter().map(|(k, _)| self.blocks[k].cards.as_ref().unwrap().2 / 3).sum::<u32>()); }
        }
        // --- record ---
        let mut stats = Stats { insts: insts.len() as u32, particles: nfx, ..Default::default() };
        let mut e = d.create_command_encoder(&CommandEncoderDescriptor { label: Some("frame") });
        let slab = |r: &mut RenderPass, (v, ib, n): &(Buffer, Buffer, u32), ix: u32, stats: &mut Stats| { r.set_vertex_buffer(0, v.slice(..)); r.set_index_buffer(ib.slice(..), IndexFormat::Uint32); r.draw_indexed(0..*n, 0, ix..ix + 1); stats.draws += 1; stats.tris += n / 3; };
        let geo = |r: &mut RenderPass, i: usize, pb: usize, dynamic: bool, stats: &mut Stats| {
            r.set_bind_group(1, &self.g_inst[pb], &[]);
            self.props(r, &draws[i], if i == MAIN || (S0..S0 + 3).contains(&i) { Some(false) } else { None }, stats);
            if dynamic { r.set_bind_group(1, &self.g_dyn[pb], &[]); for (x, q) in dynv.iter().enumerate() { if q.glass || (i == MAIN && q.fade) || (i != MAIN && q.ghost) { continue; } if (S0..S0 + 3).contains(&i) && (!in_sh(i - S0, q.p, q.r) || (i > S0 && q.r < 0.8)) { continue; } let m = self.meshes[if i == MAIN { q.mesh } else { q.low } as usize]; r.draw_indexed(m.first..m.first + m.count, m.base, x as u32..x as u32 + 1); stats.draws += 1; stats.tris += m.count / 3; } r.set_bind_group(1, &self.g_inst[pb], &[]); }
            for (k, ix) in &blocks[i] { slab(r, self.blocks[k].vb.as_ref().unwrap(), *ix, stats); }
        };
        if self.frame % 4 == 0 { let mut r = pass(&mut e, "atmo", &[(&self.sky.v, Some([0.0; 4]))], None); r.set_pipeline(&self.p.atmo); r.set_bind_group(0, &self.g_atmo, &[]); r.draw(0..3, 0..1); }
        {
            // The next cloud picture grows a slice at a time where nobody sees it. A fresh sky is painted whole.
            let jobs: &[(usize, bool)] = if fresh { &[(0, true), (1, false)] } else if hall.is_none() { &[(sc, false)] } else { &[] };
            for &(i, whole) in jobs {
                let mut r = pass(&mut e, "clouds", &[(&self.cloud_layers[i], whole.then_some([0.0; 4]))], None);
                r.set_pipeline(&self.p.cloud); r.set_bind_group(0, &self.g_cloud, &[]); r.set_bind_group(1, &self.g_cloud_sz, &[]);
                if !whole { let k = self.deck.step; let (a, b) = (self.q.sky * k / CLOUD_FRAMES, self.q.sky * (k + 1) / CLOUD_FRAMES); r.set_scissor_rect(a, 0, b - a, self.q.sky / 3); }
                r.draw(0..3, 0..1);
            }
        }
        // The distant environment turns slowly enough to be redrawn every fourth frame, never together with the far shadows.
        let new_pano = self.frame < 2 || self.frame & 3 == 2;
        if new_pano { let mut r = pass(&mut e, "pano", &[(&self.pano.mips[0], Some([0.0; 4]))], None); r.set_pipeline(&self.p.pano); r.set_bind_group(0, &self.g_pano, &[]); r.draw(0..3, 0..1); }
// Many small steps in one go: a pass of its own for each would spend more time starting and stopping than working.
        if new_pano { let mut c = compute_pass(&mut e, "pano mip"); c.set_pipeline(&self.p.conv); for (m, g) in self.pano_mips.iter().enumerate() { c.set_bind_group(0, g, &[]); c.dispatch_workgroups((PANO.0 >> (m + 1)).div_ceil(8), (PANO.1 >> (m + 1)).div_ceil(8), 1); } }
        for i in (0..3).filter(|i| draw_sh[*i]) {
            let mut r = pass(&mut e, ["shadow near", "shadow mid", "shadow far"][i], &[], Some((&self.shadow_layers[i], Some(0.0), true)));
            r.set_pipeline(&self.p.shadow); r.set_bind_group(0, &self.g_scene, &[]);
            geo(&mut r, S0 + i, S0 + i, i < 2, &mut stats);
            r.set_pipeline(&self.p.shadow_cut);
            self.props(&mut r, &draws[S0 + i], Some(true), &mut stats);

        }
        if new_hill { let mut r = pass(&mut e, "shadow hills", &[], Some((&self.hill.v, Some(0.0), true))); r.set_pipeline(&self.p.shadow); r.set_bind_group(0, &self.g_scene, &[]); r.set_bind_group(1, &self.g_inst[HILL], &[]); for (k, ix) in &blocks[HILL] { slab(&mut r, self.blocks[k].vb.as_ref().unwrap(), *ix, &mut stats); } }
        stats.steps[0] = stats.tris;
        if new_cache {
            let hz = &self.hc_depth.v;
            { let mut r = pass(&mut e, "cache ground", &[(&self.hc[0].v, Some([0.0; 4])), (&self.hc[1].v, Some([-1000.0, 0.0, 0.0, 0.0]))], Some((hz, Some(0.0), true))); r.set_pipeline(&self.p.c_ground); r.set_bind_group(0, &self.g_scene, &[]); geo(&mut r, CG, CG, false, &mut stats); }
            for (a, h, clear_h, z, pc, pp) in [(2, 3, -1e4, 0.0, &self.p.c_over_chunk, &self.p.c_over), (5, 4, 1e4, 1.0, &self.p.c_low_chunk, &self.p.c_low)] {
                let mut r = pass(&mut e, "cache over", &[(&self.hc[a].v, Some([0.0; 4])), (&self.hc[h].v, Some([clear_h, 0.0, 0.0, 0.0]))], Some((hz, Some(z), true)));
                r.set_bind_group(0, &self.g_scene, &[]); r.set_bind_group(1, &self.g_inst[CG], &[]); r.set_pipeline(pc);
                for (k, ix) in &blocks[CO] { let (v, ib, n) = self.blocks[k].vb.as_ref().unwrap(); r.set_vertex_buffer(0, v.slice(..)); r.set_index_buffer(ib.slice(..), IndexFormat::Uint32); r.draw_indexed(0..*n, 0, *ix..*ix + 1); }
                r.set_pipeline(pp); self.props(&mut r, &draws[CO], None, &mut stats);
            }
        }
        { let mut c = compute_pass(&mut e, "relight"); c.set_pipeline(&self.p.relight); c.set_bind_group(0, &self.g_rl[par], &[]); c.set_bind_group(1, &self.g_rl_out, &[]); c.dispatch_workgroups(HC / 8, HC / 8, 1); }
        { let mut c = compute_pass(&mut e, "probes"); c.set_pipeline(&self.p.probes); c.set_bind_group(0, &self.g_gi[par], &[]); c.set_bind_group(1, &self.g_gi_out[par], &[]); c.dispatch_workgroups(SH[0] / 4, SH[1] / 4, SH[2] / 4); }
        stats.steps[1] = stats.tris;
        if self.q.cube > 0 {
            { let mut r = pass(&mut e, "cube", &[(&self.cube_faces[face][0], Some([0.0; 4]))], Some((&self.cube_depth.v, Some(0.0), true))); r.set_bind_group(0, &self.g_scene, &[]); r.set_bind_group(1, &self.g_inst[CB], &[]); r.set_bind_group(2, &self.g_cube[par], &[]); r.set_pipeline(&self.p.cube_sky); r.draw(0..3, 0..1); r.set_pipeline(&self.p.cube); geo(&mut r, CB, CB, false, &mut stats); }
            { let mut c = compute_pass(&mut e, "cube mip"); c.set_pipeline(&self.p.conv_cube); for (m, g) in self.cube_mips[face].iter().enumerate() { let n = (self.cube.t.width() >> (m + 1)).div_ceil(8); c.set_bind_group(0, g, &[]); c.dispatch_workgroups(n, n, 1); } }
        }
        stats.steps[2] = stats.tris;
        let t = &self.t;
        let gs = &t.groups[par];
        {
            let z = Some([0.0; 4]);
            let mut r = pass(&mut e, "gbuffer", &[(&t.ga.v, z), (&t.gn.v, z), (&t.gm.v, z), (&t.gv.v, z)], Some((&t.depth.v, Some(0.0), true)));
            r.set_pipeline(&self.p.gbuf); r.set_bind_group(0, &self.g_scene, &[]);
            geo(&mut r, MAIN, MAIN, true, &mut stats);
            r.set_pipeline(&self.p.gbuf_cut);
            self.props(&mut r, &draws[MAIN], Some(true), &mut stats);
            self.props(&mut r, &draws[FADE], None, &mut stats);
            r.set_bind_group(1, &self.g_dyn[MAIN], &[]); for (x, q) in dynv.iter().enumerate().filter(|(_, q)| q.fade && !q.glass) { let m = self.meshes[q.mesh as usize]; r.draw_indexed(m.first..m.first + m.count, m.base, x as u32..x as u32 + 1); stats.draws += 1; } r.set_bind_group(1, &self.g_inst[MAIN], &[]);
            for (k, ix) in &blocks[FADE] { slab(&mut r, self.blocks[k].vb.as_ref().unwrap(), *ix, &mut stats); }
            for (k, ix) in &cards { slab(&mut r, self.blocks[k].cards.as_ref().unwrap(), *ix, &mut stats); }
            r.set_pipeline(&self.p.water); r.draw(0..170 * 72 * 6, 0..1);
            if nmk > 0 && self.layer != 20 { r.set_pipeline(&self.p.decal); r.set_bind_group(0, &self.g_decal, &[]); r.set_vertex_buffer(0, self.mark_b.slice(..)); r.draw(0..nmk, 0..1); }
        }
        {
            let (x, y) = (t.hw.div_ceil(8), t.hh.div_ceil(8));
            // Run as one batch the chip can overlap these; only the stopwatch needs them apart.
            let jobs: [(&str, &ComputePipeline, &BindGroup, Option<&BindGroup>, (u32, u32)); 9] = [
                ("half depth", &self.p.half, &gs.half, None, (x, y)), ("lamp tiles", &self.p.fine, &gs.fine, None, (FINE.0 as u32 / 8, FINE.1 as u32 / 8)), ("shadow edges", &self.p.shade, &gs.shade, None, (x, y)),
                ("ao", &self.p.ao, &gs.screen, Some(&gs.out[0]), (x, y)), ("ssr", &self.p.ssr, &gs.screen, Some(&gs.out[1]), (x, y)), ("fog", &self.p.fog, &gs.screen, Some(&gs.out[2]), (t.hw.div_ceil(2).div_ceil(8), t.hh.div_ceil(2).div_ceil(8))), ("fog", &self.p.mist, &gs.mist, None, (x, y)),
                ("resolve", &self.p.resolve, carry.as_ref().unwrap_or(&gs.resolve), Some(&gs.resolve_out), (x, y)), ("damp road", &self.p.damp, &gs.damp, None, (x, y))];
            let run = |c: &mut ComputePass, j: &(&str, &ComputePipeline, &BindGroup, Option<&BindGroup>, (u32, u32))| { c.set_pipeline(j.1); c.set_bind_group(0, j.2, &[]); if let Some(o) = j.3 { c.set_bind_group(1, o, &[]); } c.dispatch_workgroups(j.4.0, j.4.1, 1); };
            if fire.on { let mut c = compute_pass(&mut e, "flame"); c.set_pipeline(&self.p.flame); c.set_bind_group(0, &self.g_flame, &[]); c.dispatch_workgroups(1, 1, 1); }
            if prof_on() { for j in &jobs { run(&mut compute_pass(&mut e, j.0), j); } } else { let mut c = compute_pass(&mut e, "screen"); for j in &jobs { run(&mut c, j); } }
        }
        let airy = self.layer == 0 || self.layer > 33;
        // One pass for everything that builds the picture: on a phone or a Mac it never leaves the chip's fast tile memory in between.
        { let mut r = pass(&mut e, "smoke", &[(&t.soft[0].v, Some([0.0; 4])), (&t.soft[1].v, Some([0.0; 4]))], None); if veil.is_some() && airy { r.set_pipeline(&self.p.soft); r.set_bind_group(0, &gs.soft, &[]); r.draw(0..4, 0..nsoft); } }
        {
            let mut r = pass(&mut e, "light", &[(&t.hdr.v, Some([0.0; 4]))], Some((&t.depth.v, None, false)));
            r.set_pipeline(if fire.on { &self.p.light } else { &self.p.calm }); r.set_bind_group(0, &gs.light, &[]); r.draw(0..3, 0..1);
            r.set_pipeline(&self.p.sky); r.set_bind_group(0, &gs.sky, &[]); r.draw(0..3, 0..1);
            r.set_pipeline(&self.p.pane); r.set_bind_group(0, &self.g_scene, &[]); r.set_bind_group(1, &self.g_dyn[MAIN], &[]); r.set_bind_group(2, &self.g_pane, &[]); r.set_vertex_buffer(0, self.vb.slice(..)); r.set_index_buffer(self.ib.slice(..), IndexFormat::Uint32);
            for (x, q) in dynv.iter().enumerate().filter(|(_, q)| q.glass && (self.layer == 0 || self.layer > 32)) { let m = self.meshes[q.mesh as usize]; r.draw_indexed(m.first..m.first + m.count, m.base, x as u32..x as u32 + 1); stats.draws += 1; }
            r.set_bind_group(0, &gs.fx, &[]);
            if let Some((x, y, w, h)) = veil.filter(|_| airy) { r.set_pipeline(&self.p.lay); r.set_scissor_rect(x, y, w, h); r.draw(0..3, 0..1); r.set_scissor_rect(0, 0, t.w, t.h); }
            if nfx > nsoft && airy { r.set_pipeline(&self.p.fx); r.draw(0..4, nsoft..nfx); }
        }
        { let mut r = pass(&mut e, "taa", &[(&t.hist[par].v, Some([0.0; 4])), (&t.lens.v, Some([0.0; 4]))], None); r.set_pipeline(&self.p.taa); r.set_bind_group(0, &gs.taa, &[]); r.draw(0..3, 0..1); }
        if !self.fine_mirror && (st.lens > 0.02 || look.rain > 0.02) { let mut r = pass(&mut e, "glass", &[(&t.glass[0].v, Some([0.0; 4])), (&t.glass[1].v, Some([0.0; 4]))], None); r.set_pipeline(&self.p.glass); r.set_bind_group(0, &gs.defocus, &[]); r.draw(0..3, 0..1); }
        let mut quad = |n: &str, v: &TextureView, p: &RenderPipeline, g: &BindGroup, clear: bool| { let mut r = pass(&mut e, n, &[(v, clear.then_some([0.0; 4]))], None); r.set_pipeline(p); r.set_bind_group(0, g, &[]); r.draw(0..3, 0..1); };
        quad("blur tiles", &t.tiles[0].v, &self.p.tile, &gs.tile, true); quad("blur tiles", &t.tiles[1].v, &self.p.tile_max, &gs.tile_max, true);
        if st.focus > 0.02 && !(self.fine_mirror && self.keep) { quad("out of focus", &t.blur.v, &self.p.defocus, &gs.defocus, true); }
        for i in 0..BLOOM { quad("bloom", &t.bloom[i].v, if i == 0 { &self.p.down0 } else { &self.p.down }, &gs.down[i], true); }
        for i in 0..3 { quad("flare", &t.flare[i & 1].v, &self.p.flare[i], &gs.flare[i], true); }
        for i in (0..BLOOM - 1).rev() { quad("bloom", &t.bloom[i].v, &self.p.up, &gs.up[i], false); }
        if let Some(x) = self.expose { queue.write_buffer(&self.expo_b, 0, bytemuck::bytes_of(&[x, 0.0, 0.0, 0.0])); }
        else { let mut c = e.begin_compute_pass(&Default::default()); c.set_pipeline(&self.p.expose); c.set_bind_group(0, &gs.expose, &[]); c.dispatch_workgroups(1, 1, 1); }
        let mut answer = None;
        if still {
            if self.sheet.as_ref().is_none_or(|s| (s.t.width(), s.t.height()) != self.out) { self.sheet = Some(tex2(d, "photo", self.out.0, self.out.1, HDR, false)); self.gathered = 0; }
            let sheet = self.sheet.as_ref().unwrap();
            let art = group(d, &self.l.art, &[(0, R::T(&self.art.v)), (1, R::T(&t.soft[0].v))]);
            // The first frames carry half-settled mirrors; later ones slowly replace them.
            let k = (1.0 / (self.gathered + 1) as f64).max(0.03);
            { let mut r = pass(&mut e, "final", &[(&sheet.v, if self.gathered == 0 { Some([0.0; 4]) } else { None })], None); r.set_pipeline(&self.p.photo); r.set_blend_constant(Color { r: k, g: k, b: k, a: k }); r.set_bind_group(0, &gs.last, &[]); r.set_bind_group(1, &art, &[]); r.draw(0..3, 0..1); }
            self.gathered += 1;
            let show = group(d, &self.l.mip, &[(0, R::T(&sheet.v)), (1, R::S(&self.s_lin))]);
            { let mut r = pass(&mut e, "develop", &[(target, Some([0.0; 4]))], None); r.set_pipeline(&self.p.develop); r.set_bind_group(0, &show, &[]); r.draw(0..3, 0..1); }
            if let Some((u, v)) = self.ask.take() {
                let b = d.create_buffer(&BufferDescriptor { label: Some("distance"), size: 256, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
                let px = |u: f32, n: u32| ((u * n as f32) as u32).min(n - 1);
                e.copy_texture_to_buffer(TexelCopyTextureInfo { texture: &t.lens.t, mip_level: 0, origin: Origin3d { x: px(u, self.out.0), y: px(v, self.out.1), z: 0 }, aspect: TextureAspect::All }, TexelCopyBufferInfo { buffer: &b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: None } }, Extent3d { width: 1, height: 1, depth_or_array_layers: 1 });
                answer = Some(b);
            }
        } else {
            self.sheet = None;
            let mut r = pass(&mut e, "final", &[(target, Some([0.0; 4]))], None); r.set_pipeline(&self.p.last); r.set_bind_group(0, &gs.last, &[]); r.draw(0..3, 0..1);
        }
        prof_resolve(&mut e);
        queue.submit([e.finish()]);
        prof_end();
        if let Some(b) = answer {
            let (told, c) = (self.told.clone(), b.clone());
            b.slice(..).map_async(MapMode::Read, move |r| {
                if r.is_err() { return; }
                let v = c.slice(..4).get_mapped_range().map(|m| half(u16::from_le_bytes([m[2], m[3]]))).unwrap_or(0.0);
                told.store((v * NEAR).clamp(0.1, 2000.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
            });
        }
        self.prev_vp = vp_nj;
        self.prev_origin = origin;
        self.prev_gi = gi;
        self.frame += 1;
        stats.steps[3] = stats.tris;
        self.stats = stats;
    }

    /// Where the eye's adaptation is kept.
    pub fn eye(&self) -> &Buffer { &self.expo_b }

    /// Lettering for photos, as red, green, blue, alpha.
    pub fn letter(&mut self, d: &Device, queue: &Queue, w: u32, h: u32, px: &[u8]) {
        self.art = gpu::tex(d, "lettering", w, h, 1, 1, TextureDimension::D2, TextureViewDimension::D2, TextureFormat::Rgba8Unorm, TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);
        queue.write_texture(self.art.t.as_image_copy(), px, TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, self.art.t.size());
        self.gathered = 0;
    }

    /// `leaf`: only meshes with (true) or without (false) cut-out leaves.
    fn props(&self, r: &mut RenderPass, draws: &[(u16, u32, u32)], leaf: Option<bool>, stats: &mut Stats) {
        r.set_vertex_buffer(0, self.vb.slice(..));
        r.set_index_buffer(self.ib.slice(..), IndexFormat::Uint32);
        for (m, first, n) in draws { let m = self.meshes[*m as usize]; if leaf.is_some_and(|l| l != m.leaf) { continue; } r.draw_indexed(m.first..m.first + m.count, m.base, *first..first + n); stats.draws += 1; stats.tris += m.count / 3 * n; }
    }
}
/// Part of the picture (left, top, right, bottom, 0..1) a sphere can cover. None if it is out of view.
fn outline(vp: &Mat4, proj: &Mat4, c: Vec3, r: f32) -> Option<[f32; 4]> {
    let q = *vp * c.extend(1.0);
    if q.w < -r { return None; }
    if q.w < r + 0.1 { return Some([0.0, 0.0, 1.0, 1.0]); }
    let span = |x: f32, k: f32| { let (a, b) = (x - r * k, x + r * k); (a / if a < 0.0 { q.w - r } else { q.w + r }, b / if b > 0.0 { q.w - r } else { q.w + r }) };
    let ((l, rt), (b, t)) = (span(q.x, proj.x_axis.x.abs()), span(q.y, proj.y_axis.y.abs()));
    if l > 1.0 || rt < -1.0 || b > 1.0 || t < -1.0 { return None; }
    let f = |v: f32| (v * 0.5 + 0.5).clamp(0.0, 1.0);
    Some([f(l), 1.0 - f(t), f(rt), 1.0 - f(b)])
}
fn lamps_full(l: &[(f32, Vec3, Vec3, f32, f32)]) -> bool { l.len() >= LAMPS }

fn pass<'a>(e: &'a mut CommandEncoder, label: &str, colors: &[(&TextureView, Option<[f64; 4]>)], depth: Option<(&TextureView, Option<f32>, bool)>) -> RenderPass<'a> {
    let c: Vec<_> = colors.iter().map(|(v, clear)| Some(RenderPassColorAttachment { view: v, depth_slice: None, resolve_target: None, ops: Operations { load: clear.map_or(LoadOp::Load, |c| LoadOp::Clear(Color { r: c[0], g: c[1], b: c[2], a: c[3] })), store: StoreOp::Store } })).collect();
    e.begin_render_pass(&RenderPassDescriptor { label: Some(label), color_attachments: &c, depth_stencil_attachment: depth.map(|(view, clear, write)| RenderPassDepthStencilAttachment { view, depth_ops: write.then_some(Operations { load: clear.map_or(LoadOp::Load, LoadOp::Clear), store: StoreOp::Store }), stencil_ops: None }), timestamp_writes: stamp_r(label), ..Default::default() })
}
fn compute_pass<'a>(e: &'a mut CommandEncoder, label: &str) -> ComputePass<'a> { e.begin_compute_pass(&ComputePassDescriptor { label: Some(label), timestamp_writes: stamp_c(label) }) }

/// Join any number of mesh packs into one vertex and index buffer.
fn parse(packs: &[&[u8]]) -> (Vec<MeshRef>, HashMap<String, u16>, Vec<u8>, Vec<u32>) {
    let (mut meshes, mut names, mut vdata, mut idata) = (vec![], HashMap::new(), vec![], vec![]);
    for b in packs {
        let (m, n, v, i) = parse_one(b);
        let (mo, vo, io) = (meshes.len() as u16, (vdata.len() / 32) as i32, idata.len() as u32);
        meshes.extend(m.into_iter().map(|m| MeshRef { first: m.first + io, base: m.base + vo, ..m }));
        names.extend(n.into_iter().map(|(k, x)| (k, x + mo)));
        let from = vdata.len();
        vdata.extend_from_slice(v);
        for r in &meshes[mo as usize..] {
            let k = (r.first - io) as usize;
            let at = r.base as usize * 32;
            let end = meshes[mo as usize..].iter().map(|q| q.base as usize * 32).filter(|&q| q > at).min().unwrap_or(vdata.len());
            debug_assert!(at >= from);
            tubes(&mut vdata[at..end], &i[k..k + r.count as usize]);
        }
        idata.extend(i);
    }
    (meshes, names, vdata, idata)
}
/// Neon tubes are a few centimetres thick: further off that is less than a pixel, and a line that thin breaks into crawling dashes. Every
/// straight glowing tube remembers the way from its centre line (as the normal) and its thickness, so the shader can keep it a pixel wide.
fn tubes(v: &mut [u8], idx: &[u32]) {
    const NEON: u8 = 10;
    let n = v.len() / 32;
    if !(0..n).any(|i| v[i * 32 + 23] == NEON) {
        return;
    }
    let at = |v: &[u8], i: usize| Vec3::from([0, 1, 2].map(|k| f32::from_le_bytes(v[i * 32 + k * 4..i * 32 + k * 4 + 4].try_into().unwrap())));
    // Bars of one frame touch at the corners, so only faces running the same way belong together; the small end faces join afterwards.
    let spot = |v: &[u8], i: usize| (at(v, i) * 2000.0).round().as_ivec3().to_array();
    let faces: Vec<([usize; 3], Option<Vec3>)> = idx.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).filter(|t| t.iter().all(|&i| v[i * 32 + 23] == NEON)).map(|t| {
        let p = t.map(|i| at(v, i));
        let e = [p[1] - p[0], p[2] - p[1], p[0] - p[2]].into_iter().max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap();
        let wide = (p[1] - p[0]).cross(p[2] - p[0]).length() / e.length().max(1e-6);
        (t, (e.length() > 5.0 * wide).then(|| e.normalize_or_zero()))
    }).collect();
    let mut up: Vec<usize> = (0..faces.len()).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut by: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (k, (t, d)) in faces.iter().enumerate() {
        let Some(d) = d else { continue };
        for &i in t {
            let l = by.entry(spot(v, i)).or_default();
            for &o in l.iter() {
                if faces[o].1.unwrap().dot(*d).abs() > 0.96 {
                    let (a, b) = (root(&mut up, k), root(&mut up, o));
                    up[a] = b;
                }
            }
            l.push(k);
        }
    }
    let mut parts: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut held = vec![false; n];
    for (k, (t, _)) in faces.iter().enumerate().filter(|f| f.1.1.is_some()) {
        let r = root(&mut up, k);
        for &i in t.iter() {
            if !std::mem::replace(&mut held[i], true) {
                parts.entry(r).or_default().push(i);
            }
        }
    }
    for (t, _) in faces.iter().filter(|f| f.1.is_none()) {
        let mut votes: HashMap<usize, usize> = HashMap::new();
        for &i in t {
            let mut l: Vec<usize> = by.get(&spot(v, i)).map(|l| l.iter().map(|&k| root(&mut up, k)).collect()).unwrap_or_default();
            l.sort_unstable();
            l.dedup();
            l.iter().for_each(|&r| *votes.entry(r).or_default() += 1);
        }
        if let Some((&r, _)) = votes.iter().max_by_key(|&(&r, &c)| (c, r)).filter(|q| *q.1 == 3) {
            for &i in t {
                if !std::mem::replace(&mut held[i], true) {
                    parts.entry(r).or_default().push(i);
                }
            }
        }
    }
    for part in parts.values() {
        let p: Vec<Vec3> = part.iter().map(|&i| at(v, i)).collect();
        let (lo, hi) = p.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &q| (l.min(q), h.max(q)));
        let mid = (lo + hi) * 0.5;
        let far = p.iter().map(|&q| q - mid).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap();
        // The two ends, each averaged over its own corners, give the centre line.
        let side = |s: f32| {
            let e: Vec<Vec3> = p.iter().copied().filter(|&q| (q - mid).dot(far) * s > far.length_squared() * 0.8).collect();
            e.iter().sum::<Vec3>() / e.len().max(1) as f32
        };
        let (a, b) = (side(1.0), side(-1.0));
        let len = a.distance(b);
        let dir = (a - b) / len.max(1e-6);
        let off: Vec<Vec3> = p.iter().map(|&q| (q - b) - dir * (q - b).dot(dir)).collect();
        let r = off.iter().map(|o| o.length()).fold(0.0, f32::max);
        if r < 0.004 || r > 0.12 || len < 8.0 * r {
            continue;
        }
        for (&i, o) in part.iter().zip(&off) {
            let q = o.normalize_or_zero() * 127.0;
            v[i * 32 + 12..i * 32 + 15].copy_from_slice(&[q.x as i8 as u8, q.y as i8 as u8, q.z as i8 as u8]);
            v[i * 32 + 24..i * 32 + 28].copy_from_slice(&o.length().to_le_bytes());
            v[i * 32 + 28..i * 32 + 32].copy_from_slice(&9f32.to_le_bytes());
        }
    }
}
fn parse_one(b: &[u8]) -> (Vec<MeshRef>, HashMap<String, u16>, &[u8], Vec<u32>) {
    assert_eq!(&b[..4], b"AGP2", "mesh pack version");
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let (n, vbytes) = (u(4) as usize, u(8) as usize);
    let (mut meshes, mut names) = (vec![], HashMap::new());
    let (mut vo, mut io) = (0u32, 0u32);
    for i in 0..n {
        let o = 16 + i * 48;
        let name = String::from_utf8_lossy(&b[o..o + 16]).trim_end_matches('\0').to_string();
        let (vc, ic) = (u(o + 16), u(o + 20));
        let ext = [0, 1, 2].map(|k| f(o + 24 + k * 4).abs().max(f(o + 36 + k * 4).abs()));
        names.insert(name, i as u16);
        let vs = 16 + n * 48 + vo as usize * 32;
        let leaf = b[vs..vs + vc as usize * 32].chunks_exact(32).any(|v| v[23] == 3);
        meshes.push(MeshRef { first: io, count: ic, base: vo as i32, radius: Vec3::from(ext).length(), leaf });
        vo += vc;
        io += ic;
    }
    let vs = 16 + n * 48;
    let idx = b[vs + vbytes..].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    (meshes, names, &b[vs..vs + vbytes], idx)
}

/// A sixteen-bit float.
fn half(b: u16) -> f32 { let (e, m) = ((b >> 10 & 31) as i32, (b & 1023) as f32); if e == 31 { 65504.0 } else if e == 0 { m * 2f32.powi(-24) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) } }
struct Borrowed<'a> { d: &'a Device, l: &'a Layouts, frame_b: &'a Buffer, look_b: &'a Buffer, lamp_b: &'a Buffer, tile_b: &'a Buffer, fine_b: &'a Buffer, flame_b: &'a Buffer, fx_b: &'a Buffer, expo_b: &'a Buffer, shadow: &'a Tex, hill: &'a Tex, sh: &'a [[Tex; 3]; 2], pano: &'a Tex, noise: &'a Tex, puff: &'a Tex, sky: &'a Tex, cloud: &'a Tex, cube: &'a Tex, s_lin: &'a Sampler, s_rep: &'a Sampler, s_cmp: &'a Sampler }
/// Occlusion, reflections, fog and smoke are soft: past a certain size, drawing them larger costs a great deal and shows nothing new.
/// Every second pixel up to 2.6 million of them, then every third, so that they stay near half a million. `fine`: for photos, always every second one.
fn small_step(w: u32, h: u32, fine: bool) -> f32 {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(k) = std::env::var("SMALL").ok().and_then(|x| x.parse().ok()) { return k; }
    let n = w as f32 * h as f32 / 1e6;
    if fine || n < 2.6 { 2.0 } else if n < 3.5 { 2.5 } else { 3.0 }
}
fn targets(b: &Borrowed, size: (u32, u32), scale: f32, fine: bool, old: Option<(&Targets, usize)>) -> Targets {
    let d = b.d;
    let (w, h) = (((size.0 as f32 * scale) as u32).max(64), ((size.1 as f32 * scale) as u32).max(64));
    let k = small_step(w, h, fine);
    let (hw, hh) = ((w as f32 / k).ceil() as u32, (h as f32 / k).ceil() as u32);
    let t = |l: &str, w, h, f, s| tex2(d, l, w, h, f, s);
    let (ga, gn, gm, gv, depth) = (t("albedo", w, h, TextureFormat::Rgba8Unorm, false), t("normal", w, h, TextureFormat::Rgb10a2Unorm, false), t("material", w, h, TextureFormat::Rgba8Unorm, false), t("velocity", w, h, TextureFormat::Rg16Float, false), t("depth", w, h, DEPTH, false));
    let half = |l: &str| t(l, hw, hh, HDR, true);
    let (ao0, ssr0, fog0, fog, ao, ssr) = (half("ao raw"), half("ssr raw"), t("fog raw", hw.div_ceil(2), hh.div_ceil(2), HDR, true), half("fog"), [half("ao"), half("ao")], [half("ssr"), half("ssr")]);
    let hz = t("half depth", hw, hh, TextureFormat::R32Float, true);
    let hn = half("half directions");
    let damp = half("damp reflections");
    // History, bloom and the final image live at output size, whatever the scene is rendered at.
    let (ow, oh) = size;
    let tiles = [0, 1].map(|_| t("blur tiles", ow.div_ceil(16), oh.div_ceil(16), TextureFormat::Rg16Float, false));
    let hdr = t("hdr", w, h, HDR, false);
    let soft = [t("smoke", hw, hh, HDR, false), t("smoke distance and motion", hw, hh, HDR, false)];
    let kept = old.filter(|o| { let z = o.0.hist[0].t.size(); (z.width, z.height) == (ow, oh) });
    let hist = match kept { Some(o) => o.0.hist.clone(), None => [t("hist0", ow, oh, HDR, false), t("hist1", ow, oh, HDR, false)] };
    let lens = t("speed and distance", ow, oh, TextureFormat::Rg16Float, false);
    let bloom: Vec<Tex> = (0..BLOOM).map(|i| t("bloom", (ow >> (i + 1)).max(2), (oh >> (i + 1)).max(2), HDR, false)).collect();
    let edges = d.create_buffer(&BufferDescriptor { label: Some("shadow edges"), size: (hw as u64 / 4 + 2) * (hh as u64 / 4 + 2) * 4, usage: BufferUsages::STORAGE, mapped_at_creation: false });
    let l = b.l;
    let flare: [Tex; 2] = std::array::from_fn(|_| t("flare", (ow / 4).max(2), (oh / 4).max(2), HDR, false));
    let glass = [t("water on the glass", (ow / 2).max(2), (oh / 2).max(2), HDR, false), t("falling rain", (ow / 2).max(2), (oh / 2).max(2), TextureFormat::R16Float, false)];
    let blur = t("out of focus", (ow / 2).max(2), (oh / 2).max(2), HDR, false);
    let post8 = |a: &TextureView, bb: &TextureView, c: &TextureView, e: &TextureView, f: &TextureView, g: &TextureView, x: &TextureView, y: &TextureView| group(d, &l.post, &[(0, R::B(b.frame_b)), (1, R::T(a)), (2, R::T(bb)), (3, R::T(c)), (4, R::T(&depth.v)), (5, R::S(b.s_lin)), (7, R::B(b.expo_b)), (8, R::B(b.look_b)), (9, R::T(e)), (10, R::T(f)), (11, R::T(g)), (12, R::T(x)), (13, R::T(y))]);
    let post6 = |a: &TextureView, bb: &TextureView, c: &TextureView, e: &TextureView, f: &TextureView, g: &TextureView| post8(a, bb, c, e, f, g, a, a);
    let post5 = |a: &TextureView, bb: &TextureView, c: &TextureView, e: &TextureView, f: &TextureView| post6(a, bb, c, e, f, a);
    let post4 = |a: &TextureView, bb: &TextureView, c: &TextureView, e: &TextureView| post5(a, bb, c, e, a);
    let post = |a: &TextureView, bb: &TextureView, c: &TextureView| post4(a, bb, c, &gm.v);
    let wipe = |a: &TextureView, s: &TextureView| group(d, &l.resolve, &[(0, R::B(b.frame_b)), (1, R::T(&depth.v)), (3, R::T(&gm.v)), (4, R::T(&gv.v)), (5, R::T(&ao0.v)), (6, R::T(&ssr0.v)), (7, R::T(a)), (8, R::T(s)), (9, R::S(b.s_lin)), (10, R::T(&hz.v)), (11, R::T(&hn.v))]);
    // Older occlusion and reflections are read by position, not by pixel, so those of another size do for the first frame.
    let carry = kept.map(|(t, par)| wipe(&t.past[0][1 - par].v, &t.past[1][1 - par].v));
    let groups = [0usize, 1].map(|p| {
        let sh = &b.sh[p];
        let prev = &hist[1 - p].v;
        let screen = group(d, &l.screen, &[(0, R::B(b.frame_b)), (1, R::T(&depth.v)), (2, R::T(&gn.v)), (3, R::T(&gm.v)), (4, R::T(prev)), (5, R::S(b.s_lin)), (6, R::T(&b.shadow.v)), (7, R::S(b.s_cmp)), (8, R::T(&sh[0].v)), (9, R::T(&sh[1].v)), (10, R::T(&sh[2].v)), (11, R::S(b.s_rep)), (12, R::T(&b.noise.v)), (13, R::B(b.lamp_b)), (14, R::T(&b.pano.v)), (15, R::B(b.tile_b)), (16, R::T(&b.cube.v)), (17, R::T(&hz.v)), (18, R::T(&b.hill.v)), (19, R::T(&hn.v))]);
        let fx = |a: &TextureView, z: &TextureView| group(d, &l.fx, &[(0, R::B(b.frame_b)), (1, R::B(b.fx_b)), (2, R::T(&b.noise.v)), (3, R::S(b.s_rep)), (4, R::T(&depth.v)), (5, R::T(&b.shadow.v)), (6, R::S(b.s_cmp)), (7, R::T(&sh[0].v)), (8, R::T(&sh[1].v)), (9, R::T(&sh[2].v)), (10, R::B(b.lamp_b)), (11, R::T(&b.puff.v)), (12, R::S(b.s_lin)), (13, R::T(a)), (14, R::T(z))]);
        let out = |v: &TextureView| group(d, &l.screen_out, &[(0, R::T(v))]);
        Groups {
            light: group(d, &l.light, &[(0, R::B(b.frame_b)), (1, R::T(&ga.v)), (2, R::T(&gn.v)), (3, R::T(&gm.v)), (4, R::T(&depth.v)), (5, R::T(&ao[p].v)), (6, R::T(&ssr[p].v)), (7, R::T(&fog.v)), (8, R::T(&b.shadow.v)), (9, R::S(b.s_cmp)), (10, R::T(&sh[0].v)), (11, R::T(&sh[1].v)), (12, R::T(&sh[2].v)), (13, R::T(&b.pano.v)), (14, R::T(&b.noise.v)), (15, R::S(b.s_rep)), (16, R::S(b.s_lin)), (17, R::B(b.lamp_b)), (18, R::T(&b.cube.v)), (21, R::B(b.fine_b)), (22, R::B(&edges)), (23, R::B(b.flame_b)), (24, R::T(&hz.v)), (25, R::T(&damp.v))]),
            sky: group(d, &l.sky, &[(0, R::B(b.frame_b)), (7, R::T(&fog.v)), (14, R::T(&b.noise.v)), (15, R::S(b.s_rep)), (16, R::S(b.s_lin)), (19, R::T(&b.sky.v)), (20, R::T(&b.cloud.v))]),
            shade: group(d, &l.shade, &[(0, R::B(b.frame_b)), (1, R::T(&hz.v)), (2, R::T(&hn.v)), (3, R::T(&b.shadow.v)), (4, R::B(&edges))]),
            fine: group(d, &l.fine, &[(0, R::B(b.frame_b)), (1, R::T(&hz.v)), (2, R::B(b.lamp_b)), (3, R::B(b.tile_b)), (4, R::B(b.fine_b))]),
            half: group(d, &l.half, &[(0, R::T(&depth.v)), (1, R::T(&hz.v)), (2, R::T(&gn.v)), (3, R::T(&hn.v))]), mist: group(d, &l.mist, &[(0, R::T(&fog0.v)), (1, R::T(&hz.v)), (2, R::T(&fog.v)), (3, R::B(b.frame_b))]),
            screen, out: [out(&ao0.v), out(&ssr0.v), out(&fog0.v)],
            resolve: wipe(&ao[1 - p].v, &ssr[1 - p].v),
            damp: group(d, &l.damp, &[(0, R::B(b.frame_b)), (1, R::T(&ssr[p].v)), (2, R::T(&gm.v)), (3, R::T(&damp.v))]),
            resolve_out: group(d, &l.rl_out, &[(0, R::T(&ao[p].v)), (1, R::T(&ssr[p].v))]),
            tile: post4(&hist[p].v, &hist[p].v, &gv.v, &soft[1].v),
            tile_max: post(&tiles[0].v, &tiles[0].v, &gv.v),
            fx: fx(&soft[0].v, &soft[1].v),
            soft: fx(&b.noise.v, &b.noise.v),
            taa: post4(&hdr.v, prev, &gv.v, &soft[1].v),
            down: (0..BLOOM).map(|i| { let s = if i == 0 { &hist[p].v } else { &bloom[i - 1].v }; post(s, s, &gv.v) }).collect(),
            up: (0..BLOOM - 1).map(|i| post(&bloom[i + 1].v, &bloom[i + 1].v, &gv.v)).collect(),
            expose: group(d, &l.expose, &[(0, R::B(b.frame_b)), (1, R::T(&bloom[4].v)), (6, R::B(b.expo_b))]),
            flare: [post(&bloom[1].v, &bloom[1].v, &gv.v), post(&flare[0].v, &flare[0].v, &gv.v), post(&flare[1].v, &bloom[3].v, &gv.v)],
            last: post8(&hist[p].v, &bloom[0].v, &lens.v, &tiles[1].v, &flare[0].v, &blur.v, &glass[0].v, &glass[1].v),
            defocus: post(&hist[p].v, &hist[p].v, &gv.v),
        }
    }).into_iter().collect();
    Targets { blur, glass, ga, gn, gm, gv, depth, hdr, soft, lens, hist, tiles, bloom, flare, w, h, hw, hh, k, groups, past: [ao, ssr], carry }
}
