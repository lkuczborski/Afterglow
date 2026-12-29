//! Browser shell. All rules live in `afterglow-core`; all drawing in `afterglow-render`. This only wires them to a canvas
//! and hands the page flat numbers for the HUD and the sound engine.
#![cfg(target_arch = "wasm32")]
use afterglow_core::meta::{Profile, CARS};
use afterglow_core::*;
use afterglow_render::*;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

fn now() -> f64 { web_sys::window().unwrap().performance().unwrap().now() }

#[wasm_bindgen]
pub struct App {
    lost: Arc<std::sync::atomic::AtomicBool>,
    d: wgpu::Device,
    q: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    r: Renderer,
    st: Stage,
    g: Game,
    profile: Profile,
    /// Car on show; differs from the owned one while browsing the garage.
    car: usize,
    events: Vec<f32>,
    /// Milliseconds from submit to finished on the GPU, and how many frames are still in flight.
    gpu: Arc<AtomicU32>,
    flying: Arc<AtomicU32>,
    seed: u64,
    pacer: Option<pace::Pacer>, paced: bool, /// Speed of time in the last frame, below 1 in slow motion.
    rate: f32,
    /// What was pressed since the run began, and the car it was driven in.
    tape: Option<replay::Tape>,
    driven: meta::CarSpec,
    /// The best drifts of the last run, cut and ready; the game as it stood when the replay started; whether it is on screen.
    show: Option<show::Show>,
    kept: Option<Game>,
    rolling: bool,
    done: bool,
    /// For photos: the game a few seconds earlier, at which step that is, and the step now; frames since anything was touched; a picture being
    /// taken; and how much longer the run eases back in afterwards.
    past: Option<(Game, usize, usize)>,
    quiet: u32,
    plate: Option<Plate>,
    thaw: f32,
    /// `None` until things have been calm for a moment.
    next: Option<Next>,
    calm: u32,
}
/// The next run, laid out piece by piece while the menu or the end screen is showing, so that pressing Drive has nothing left to wait for.
struct Next { seed: u64, first: bool, g: Game, world: world::World, keys: Vec<world::Key>, done: bool }
struct Plate { t: wgpu::Texture, v: wgpu::TextureView, n: u32, size: (u32, u32), back: f32 }
/// Frames that let mirrors and light settle at the new size, then frames that are kept.
const SETTLE: u32 = 26;
const KEEP: u32 = 34;

fn region(i: u32) -> Region { Region::ALL[i as usize % 4] }

impl App {
    fn sow(&self) -> u64 { self.seed.wrapping_mul(6364136223846793005).wrapping_add(now().to_bits() | 1) }
    /// A little of the next run's world each frame, for as long as nobody is driving.
    fn lay(&mut self) {
        if self.g.phase == Phase::Run { self.calm = 0; return; }
        self.calm += 1;
        if self.calm < 90 { return; }
        let first = self.profile.runs == 0;
        if self.next.as_ref().is_none_or(|n| n.first != first) {
            self.r.drop_ahead();
            let seed = self.sow();
            let g = Game::with(Mode::Journey(region(0)), seed, CARS[self.car].tuning, first);
            self.next = Some(Next { seed, first, world: world::World::new(g.track.seed), g, keys: vec![], done: false });
            return;
        }
        let n = self.next.as_mut().unwrap();
        let t = now();
        while !n.done && now() - t < 1.5 {
            n.done = n.world.update(&n.g.track, n.g.car.s, 1);
            for k in std::mem::take(&mut n.world.added) { if let Some(b) = n.world.block(k) { self.r.send_ahead(&self.d, b, k); n.keys.push(k); } }
        }
    }
}
#[wasm_bindgen]
impl App {
    /// `packs`: model packs in any order; `scans`: the texture pack. Quality 0 low .. 3 ultra.
    pub async fn create(canvas: web_sys::HtmlCanvasElement, packs: Vec<js_sys::Uint8Array>, scans: js_sys::Uint8Array, quality: u32, scale: f32, save: String) -> Result<App, JsValue> {
        std::panic::set_hook(Box::new(|i| web_sys::console::error_1(&i.to_string().into())));
        let err = |e: &dyn std::fmt::Display| JsValue::from_str(&e.to_string());
        let (w, h) = (canvas.width().max(1), canvas.height().max(1));
        let inst = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = inst.create_surface(wgpu::SurfaceTarget::Canvas(canvas)).map_err(|e| err(&e))?;
        let ad = inst.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: Some(&surface), ..Default::default() }).await.map_err(|e| err(&e))?;
        let (d, q) = ad.request_device(&wgpu::DeviceDescriptor { required_limits: wgpu::Limits::default(), required_features: ad.features() & wgpu::Features::TIMESTAMP_QUERY, ..Default::default() }).await.map_err(|e| err(&e))?;
        let lost = Arc::new(std::sync::atomic::AtomicBool::new(false));
        { let l = lost.clone(); d.set_device_lost_callback(move |_, _| l.store(true, Relaxed)); }
        d.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| web_sys::console::error_1(&format!("gpu: {e}").into())));
        let caps = surface.get_capabilities(&ad);
        let format = caps.formats.iter().copied().find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)).unwrap_or(caps.formats[0]);
        let mut config = surface.get_default_config(&ad, w, h).ok_or("no surface configuration")?;
        config.format = format;
        surface.configure(&d, &config);
        let packs: Vec<Vec<u8>> = packs.iter().map(|p| afterglow_render::pack::unfold(&p.to_vec())).collect();
        let packs: Vec<&[u8]> = packs.iter().map(|p| &p[..]).collect();
        let mut ql = [Quality::LOW, Quality::MEDIUM, Quality::HIGH, Quality::ULTRA][quality.min(3) as usize];
        // A negative scale is only where the automatic one starts, below 1 it is fixed, and 1 stays full unless a scene does not fit.
        if scale != 0.0 { ql.scale = scale.abs(); }
        let pacer = if scale <= 0.0 { Some(pace::Pacer::new(ql.scale, 1.0)) } else if scale == 1.0 { Some(pace::Pacer::sharp(0.67)) } else { None };
        gpu::meter_start(&d, &q);
        let r = Renderer::new(&d, &q, format, (w, h), ql, &packs, &scans.to_vec());
        let profile = Profile::load(&save);
        let seed = now().to_bits() ^ profile.runs as u64;
        let g = Game::attract(seed, region((profile.runs + 1) % 4));
        let st = Stage::new(&g);
        let driven = profile.dressed(profile.car);
        Ok(App { lost, tape: None, driven, show: None, kept: None, rolling: false, done: false, past: None, quiet: 0, plate: None, thaw: 0.0, next: None, calm: 0, d, q, surface, config, r, st, g, car: profile.car, profile, events: vec![], gpu: Arc::new(AtomicU32::new(0)), flying: Arc::new(AtomicU32::new(0)), seed, pacer, paced: true, rate: 1.0 })
    }

    pub fn resize(&mut self, w: u32, h: u32, scale: f32) {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) != (self.config.width, self.config.height) { (self.config.width, self.config.height) = (w, h); self.surface.configure(&self.d, &self.config); }
        self.r.resize(&self.d, (w, h), scale);
    }
    pub fn debug(&mut self, v: u32) { self.r.debug = v; }
    /// The browser took the graphics chip away; nothing can be drawn any more.
    pub fn lost(&self) -> bool { self.lost.load(Relaxed) }
    pub fn set_particles(&mut self, k: f32) { self.st.fx.quality = k; }

    /// Mode 0 journey, 1 stage, 2 daily (arg = day number), 3 showcase behind the menus.
    pub fn start(&mut self, mode: u32, arg: u32) {
        let first = self.profile.runs == 0;
        let ready = if (mode, arg) == (0, 0) { self.next.take().filter(|n| n.first == first) } else { None };
        self.seed = ready.as_ref().map_or_else(|| self.sow(), |n| n.seed);
        let t = CARS[self.car].tuning;
        self.g = match mode {
            0 => Game::with(Mode::Journey(region(arg)), self.seed, t, first),
            1 => Game::with(Mode::Stage(region(arg)), self.seed, t, false),
            2 => Game::with(Mode::Daily(arg), self.seed, t, false),
            _ => { let mut g = Game::attract(self.seed, region(arg)); g.car.tuning = t; g }
        };
        self.events.clear();
        if mode < 3 { self.tape = Some(replay::Tape::new(&self.g)); self.driven = self.profile.dressed(self.car); self.show = None; }
        (self.kept, self.rolling) = (None, false);
        match ready {
            Some(mut n) => { n.world.added = n.keys; self.st.swap(&self.g, n.world); self.r.arrive(); }
            None => self.st.reset(&self.g),
        }
        self.r.cut();
    }

    /// What the autopilot would press now: steering, drift, brake. For demos and tests.
    pub fn bot(&self) -> Vec<f32> { let i = self.g.bot(); vec![i.steer, i.kick as u8 as f32, i.brake, i.gas, i.nitro as u8 as f32] }
    pub fn profile(&mut self) { gpu::prof_start(&self.d, &self.q); }
    /// Browsers slow down windows in the background; those frame times must not cost any picture quality.
    pub fn watch(&mut self, focused: bool) { self.paced = focused; }
    /// The display itself is running slow, whatever the game draws.
    pub fn held(&self) -> bool { self.pacer.as_ref().is_some_and(|p| p.held()) }
    /// The state of the car and its surroundings for the sound; `scene` 0 menu, 1 driving, 2 after a run.
    pub fn sound(&self, scene: u8) -> Vec<f32> { let s = afterglow_core::cue::sound(&self.g, self.rate, scene); self.st.garage.as_ref().map_or(s, |h| h.sound(s)).to_vec() }
    /// Frames handed to the graphics chip that are not finished yet. Queueing more only adds delay between the keys and the picture.
    pub fn queued(&self) -> u32 { self.flying.load(Relaxed) }
    pub fn scale(&self) -> f32 { self.r.q.scale }
    /// Milliseconds the graphics chip really spent on a frame. Without a clock on the chip, the time until the browser reported it done.
    pub fn load(&self) -> f32 { let m = gpu::meter_busy(); if m > 0.0 { m } else { f32::from_bits(self.gpu.load(Relaxed)) } }
    pub fn frame(&mut self, dt: f32, steer: f32, kick: bool, brake: f32, gas: f32, nitro: bool) {
        let still = self.st.photo.is_some();
        if still { self.quiet += 1; if self.quiet > 160 { return; } }
        if !still { self.lay(); }
        let load = self.load();
        if let Some(k) = self.pacer.as_mut().filter(|_| self.paced && !still).and_then(|p| p.update(dt * 1000.0, load)) { self.r.resize(&self.d, (self.config.width, self.config.height), k); }
        let real = dt;
        let aspect = self.config.width as f32 / self.config.height as f32;
        self.thaw = (self.thaw - real).max(0.0);
        let mut dt = if still { real } else { self.st.pace(dt) * (1.0 - math::smooth(0.0, 1.4, self.thaw)).max(0.02) };
        if self.rolling && !still {
            let show = self.show.as_mut().unwrap();
            let (events, cut, over) = show.frame(real, &mut self.g, &mut self.st, aspect);
            if cut { self.r.cut(); }
            self.done = over;
            dt = real * show.rate;
            for e in &events { if self.events.len() < 600 { self.events.extend(afterglow_core::cue::code(e)); } }
        }
        self.rate = if still { 1.0 } else { dt / real.max(1e-4) };
        let input = Input { steer, kick, brake, gas, nitro };
        if self.st.garage.is_none() && !self.rolling && !still { match &mut self.tape { Some(t) if self.kept.is_none() => t.drive(&mut self.g, dt, input), _ => self.g.update(dt, input) } }
        for e in std::mem::take(&mut self.g.events) {
            self.st.event(&e, &self.g);
            if let Event::Region(r) = e { if self.g.phase == Phase::Run { self.profile.reach(r); } }
            let v = afterglow_core::cue::code(&e);
            if self.events.len() < 600 { self.events.extend(v); }
        }
        if !self.rolling || still { self.st.tick(&self.g, dt, aspect); }
        use wgpu::CurrentSurfaceTexture::*;
        let tex = match self.surface.get_current_texture() { Success(t) | Suboptimal(t) => t, _ => { self.surface.configure(&self.d, &self.config); return; } };
        let view = tex.texture.create_view(&Default::default());
        let spec = self.spec();
        self.r.render(&self.d, &self.q, &view, &self.g, &mut self.st, &spec, dt);
        let (gpu, fly, t0) = (self.gpu.clone(), self.flying.clone(), now());
        fly.fetch_add(1, Relaxed);
        self.q.on_submitted_work_done(move || { gpu.store(((now() - t0) as f32).to_bits(), Relaxed); fly.fetch_sub(1, Relaxed); });
        self.q.present(tex);
    }

    /// Everything the HUD needs, in a fixed order (see web/hud.js), with the two numbers only the browser knows.
    pub fn view(&self) -> Vec<f32> {
        let mut v = self.st.view(&self.g);
        v[30] = self.load(); v[31] = self.flying.load(Relaxed) as f32;
        v
    }
    /// Events since the last call, three numbers each: code, value, value.
    pub fn events(&mut self) -> Vec<f32> { std::mem::take(&mut self.events) }
    pub fn stats(&self) -> String { format!("{:?} scale {:.2}\n{}", self.r.stats, self.r.q.scale, gpu::prof_report()) }

    // --- progression ---
    pub fn save(&self) -> String { self.profile.save() }
    pub fn finish(&mut self) -> String {
        let r = self.profile.finish(&self.g);
        self.show = self.tape.take().and_then(show::Show::new);
        let takes = self.show.as_ref().map_or(0, |s| s.takes.len());
        let s = &self.g.stats;
        let (end, why) = self.g.verdict();
        let list = |v: &[String]| v.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(",");
        format!(
            "{{\"takes\":{takes},\"score\":{:.0},\"best\":{},\"embers\":{},\"completed\":[{}],\"unlocked\":[{}],\"distance\":{:.0},\"drift\":{:.0},\"chain\":{:.0},\"mult\":{:.2},\"clips\":{},\"near\":{},\"streak\":{},\"threaded\":{},\"crashes\":{},\"regions\":{},\"medal\":{},\"glow\":{:.0},\"end\":{:?},\"why\":{:?}}}",
            self.g.score, r.best, r.embers, list(&r.completed), list(&r.unlocked), s.distance, s.drift_metres, s.best_chain, s.best_mult, s.clips, s.near, s.best_streak, s.threaded, s.crashes, s.regions, self.g.medal, s.afterglow_time, end, why
        )
    }
    /// Menu data: wallet, records, cars, missions, areas.
    pub fn menu(&self) -> String {
        let p = &self.profile;
        let cars: Vec<String> = CARS.iter().enumerate().map(|(i, c)| {
            format!("{{\"name\":{:?},\"blurb\":{:?},\"cost\":{},\"owned\":{},\"stats\":{:.2?}}}", c.name, c.blurb, c.cost, p.owns(i), c.stats())
        }).collect();
        let miss: Vec<String> = p.missions.iter().map(|m| format!("{{\"text\":{:?},\"progress\":{},\"target\":{},\"reward\":{}}}", m.text(), m.progress, m.target, m.reward)).collect();
        let areas: Vec<String> = Region::ALL.iter().map(|r| format!("{{\"name\":{:?},\"open\":{},\"medal\":{},\"best\":{},\"goals\":{:?}}}", r.name(), p.unlocked(*r), p.medals[*r as usize], p.stage_best[*r as usize], game::medal_scores(*r))).collect();
        format!("{{\"embers\":{},\"best\":{},\"distance\":{},\"runs\":{},\"car\":{},\"daily_day\":{},\"daily_best\":{},\"cars\":[{}],\"missions\":[{}],\"areas\":[{}],\"twist\":{:?},\"twist_text\":{:?}}}", p.embers, p.best, p.best_distance, p.runs, p.car, p.daily_day, p.daily_best, cars.join(","), miss.join(","), areas.join(","), self.g.twist.name(), self.g.twist.text())
    }
    fn spec(&self) -> meta::CarSpec { if self.rolling { self.driven } else { self.profile.dressed(self.car) } }

    // --- cameras ---
    /// Where to sit: 0 behind the car, 1 close and low, 2 far and high, 3 on the bonnet.
    pub fn seat(&mut self, i: u8) {
        let was = std::mem::replace(&mut self.st.cam.view, i.min(3));
        if was != i && (was == 3 || i == 3) { self.st.cam.cut(); self.r.cut(); }
    }

    // --- replay ---
    /// Play take `k` of the last run. False if there is nothing worth showing.
    pub fn replay(&mut self, k: usize) -> bool {
        let Some(show) = &mut self.show else { return false };
        if self.kept.is_none() { self.kept = Some(self.g.clone()); }
        self.events.clear();
        self.rolling = true;
        self.done = false;
        show.open(k, &mut self.g, &mut self.st, self.config.width as f32 / self.config.height as f32);
        self.r.cut();
        true
    }
    /// Back to where the run ended.
    pub fn stop(&mut self) {
        let Some(g) = self.kept.take() else { return };
        self.g = g;
        (self.rolling, self.done) = (false, false);
        self.events.clear();
        self.st.reset(&self.g);
        self.r.cut();
    }
    /// The replay in numbers: take, how many, whether it is over, how dark, how far through, slow motion, then points, multiplier, degrees, km/h and whether it is the best.
    pub fn reel(&self) -> Vec<f32> {
        let Some(s) = self.show.as_ref().filter(|_| self.rolling) else { return vec![] };
        let t = s.take();
        vec![s.at as f32, s.takes.len() as f32, self.done as u8 as f32, s.dark, s.through(), s.rate, t.points, t.mult, t.angle.to_degrees(), t.speed * 3.6, t.best as u8 as f32]
    }

    // --- photo mode ---
    /// Stop the world and take the camera in hand. Works on the road, in a replay and in the garage.
    pub fn aim(&mut self) {
        if self.st.photo.is_some() { return; }
        self.st.aim(&self.g);
        self.quiet = 0;
        self.past = None;
        if self.st.garage.is_some() { return; }
        let (tape, end) = if self.rolling { self.show.as_ref().unwrap().reel() } else if let Some(t) = &self.tape { (t, t.steps.len()) } else { return };
        // Far enough back that the earliest moment still has its smoke.
        let from = end.saturating_sub(120 * 12);
        let mut g = tape.start.clone();
        for i in 0..from { g.tick(tape.at(i)); g.events.clear(); }
        self.past = Some((g, from, end));
    }
    /// Put the camera away; the run eases back in.
    pub fn lower(&mut self) {
        self.st.lower(&mut self.g);
        self.r.fine_mirror = false;
        self.past = None;
        if !self.rolling && self.st.garage.is_none() { self.thaw = 1.4; }
        self.r.cut();
    }
    pub fn photo_set(&mut self, name: &str, v: f32) { self.quiet = 0; if let Some(p) = &mut self.st.photo { p.set(name, v); } }
    /// Nine numbers that mix the colours, the tint of the shadows, the tint of the highlights, contrast and fade.
    pub fn photo_film(&mut self, v: &[f32]) {
        self.quiet = 0;
        let Some(p) = self.st.photo.as_mut().filter(|_| v.len() == 17) else { return };
        let t = |i: usize| glam::Vec3::new(v[i], v[i + 1], v[i + 2]);
        p.film = photo::Film { mix: [t(0).into(), t(3).into(), t(6).into()], low: t(9), high: t(12), contrast: v[15], fade: v[16] };
    }
    /// How: 0 walk round (radians), 1 turn the head (radians), 2 step right, up, ahead (metres), 3 slide the picture (parts of its height), 4 nearer (times).
    pub fn photo_move(&mut self, how: u8, a: f32, b: f32, c: f32) {
        self.quiet = 0;
        let shape = self.st.shape;
        let Some(p) = &mut self.st.photo else { return };
        match how { 0 => p.orbit(a, b), 1 => p.turn(a, b), 2 => p.step(a, b, c), 3 => p.slide(a, b, shape), _ => p.nearer(a) }
    }
    pub fn photo_angle(&mut self, k: usize) {
        self.quiet = 0;
        let (spec, shape) = (self.spec(), self.config.width as f32 / self.config.height as f32);
        let (at, roomy) = match &self.st.garage { Some(h) => ((h.centre(), 0.0), false), None => (self.g.pose(), true) };
        if let Some(p) = &mut self.st.photo { p.angle(k, &self.g, (at.0 + glam::Vec3::Y * 0.62, at.1), &spec, roomy, shape); }
    }
    /// Weather by number, below 0 as it was.
    pub fn photo_sky(&mut self, i: i32) { use climate::Front::*; self.quiet = 0; self.st.sky(&mut self.g, [Clear, Mist, Rain, Storm].get(i as usize).copied().filter(|_| i >= 0)); }
    /// Wind the run back by this many seconds.
    pub fn photo_back(&mut self, secs: f32) {
        self.quiet = 0;
        let Some((base, from, end)) = &self.past else { return };
        let tape = if self.rolling { self.show.as_ref().unwrap().reel().0 } else { self.tape.as_ref().unwrap() };
        self.st.earlier(&mut self.g, base, *from, *end, (secs * 120.0) as usize, |i| tape.at(i));
    }
    /// Ask how far away a spot in the picture is (0..1 from the top left); `photo_told` has the answer a moment later, 0 until then.
    pub fn photo_ask(&mut self, u: f32, v: f32) { self.quiet = 0; self.r.told.store(0, Relaxed); self.r.ask = Some((u.clamp(0.0, 1.0), v.clamp(0.0, 1.0))); }
    pub fn photo_told(&self) -> f32 { f32::from_bits(self.r.told.swap(0, Relaxed)) }
    /// Lettering that stands behind the car, as red, green, blue, alpha. Nothing: none.
    pub fn photo_letter(&mut self, w: u32, h: u32, px: &[u8]) {
        self.quiet = 0;
        if let Some(p) = &mut self.st.photo { p.art = !px.is_empty(); }
        if !px.is_empty() { self.r.letter(&self.d, &self.q, w, h, px); }
    }
    /// Focal length, distance in focus, seconds that can be wound back, height of the sun, km/h, degrees of slide, area, car, indoors, frames gathered.
    pub fn photo_info(&self) -> Vec<f32> {
        let Some(p) = &self.st.photo else { return vec![] };
        let car = CARS.iter().position(|c| c.name == self.spec().name).unwrap_or(0);
        let back = self.past.as_ref().map_or(0.0, |(_, f, e)| ((e - f) as f32 / 120.0).min(8.0));
        vec![p.lens, p.sharp(&self.g, &self.st), back, self.st.director.elev, self.g.car.speed * 3.6, self.g.car.slip.abs().to_degrees(), self.g.track.at(self.g.car.s).region() as u8 as f32, car as f32, self.st.garage.is_some() as u8 as f32, self.r.gathered as f32]
    }
    /// Take the picture at this size: call `photo_expose` until it says true, then `photo_print`.
    pub fn photo_shoot(&mut self, w: u32, h: u32) {
        use wgpu::*;
        let t = gpu::tex(&self.d, "plate", w, h, 1, 1, TextureDimension::D2, TextureViewDimension::D2, self.r.format(), TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
        self.plate = Some(Plate { t: t.t, v: t.v, n: 0, size: (w, h), back: self.r.q.scale });
        self.r.fine_mirror = true;
        self.r.resize(&self.d, (w, h), 1.0);
    }
    pub fn photo_expose(&mut self) -> bool {
        let spec = self.spec();
        let Some(p) = &mut self.plate else { return true };
        self.st.tick(&self.g, 1.0 / 60.0, p.size.0 as f32 / p.size.1 as f32);
        if p.n == SETTLE { self.r.gathered = 0; }
        self.r.render(&self.d, &self.q, &p.v, &self.g, &mut self.st, &spec, 1.0 / 60.0);
        p.n += 1;
        let fly = self.flying.clone();
        fly.fetch_add(1, Relaxed);
        self.q.on_submitted_work_done(move || { fly.fetch_sub(1, Relaxed); });
        p.n >= SETTLE + KEEP
    }
    /// How far along the picture is, 0..1.
    pub fn photo_progress(&self) -> f32 { self.plate.as_ref().map_or(1.0, |p| p.n as f32 / (SETTLE + KEEP) as f32) }
    /// The finished picture as red, green, blue, alpha.
    pub fn photo_print(&mut self) -> js_sys::Promise {
        use wgpu::*;
        let Some(p) = self.plate.take() else { return js_sys::Promise::reject(&"no picture".into()) };
        let (w, h) = p.size;
        let row = (w * 4).div_ceil(256) * 256;
        let b = self.d.create_buffer(&BufferDescriptor { label: Some("print"), size: row as u64 * h as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = self.d.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(p.t.as_image_copy(), TexelCopyBufferInfo { buffer: &b, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, p.t.size());
        self.q.submit([e.finish()]);
        self.r.fine_mirror = false;
        self.quiet = 0;
        self.r.resize(&self.d, (self.config.width, self.config.height), p.back);
        let swap = matches!(self.r.format(), TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb);
        js_sys::Promise::new(&mut |yes, no| {
            let c = b.clone();
            b.slice(..).map_async(MapMode::Read, move |r| {
                let Ok(m) = r.map_err(|_| ()).and_then(|_| c.slice(..).get_mapped_range().map_err(|_| ())) else { let _ = no.call1(&JsValue::NULL, &"the picture could not be read back".into()); return };
                let mut px = Vec::with_capacity((w * h * 4) as usize);
                for l in m.chunks(row as usize) { px.extend_from_slice(&l[..w as usize * 4]); }
                if swap { for q in px.chunks_mut(4) { q.swap(0, 2); } }
                let _ = yes.call1(&JsValue::NULL, &js_sys::Uint8Array::from(&px[..]));
            });
        })
    }

    // --- garage ---
    fn dressed(&self) -> [meta::CarSpec; CARS.len()] { std::array::from_fn(|i| self.profile.dressed(i)) }
    /// Open the garage at the car last driven. `start` leads out of it again.
    pub fn enter(&mut self) {
        self.g = Game::attract(self.seed, Region::Coast);
        self.events.clear();
        let specs = self.dressed();
        self.st.enter(&mut self.g, specs, self.car);
        self.r.cut();
    }
    /// Walk to car `i`; it is the one that will be driven.
    pub fn show(&mut self, i: usize) -> bool { let ok = self.choose(i); if let Some(h) = &mut self.st.garage { h.show(i); } ok }
    pub fn paint(&mut self, i: u8) { self.profile.paints[self.car] = i; let s = self.dressed(); if let Some(h) = &mut self.st.garage { h.specs = s; } }
    pub fn drag(&mut self, dx: f32, dy: f32) { if let Some(h) = &mut self.st.garage { h.drag(dx, dy); } }
    pub fn zoom(&mut self, k: f32) { if let Some(h) = &mut self.st.garage { h.zoom(k); } }
    pub fn rev(&mut self, k: f32) { if let Some(h) = &mut self.st.garage { h.rev(k); } }
    /// What the garage screen says: every car's name, a line about it, engine, four bars 0..1, paints with their colours, and the choices made.
    pub fn cars(&self) -> String {
        let cars: Vec<String> = CARS.iter().enumerate().map(|(i, c)| {
            let paints: Vec<String> = meta::PAINTS[i].iter().map(|p| format!("{{\"name\":{:?},\"rgb\":{:?},\"flake\":{}}}", p.name, p.rgb, p.flake)).collect();
            format!("{{\"name\":{:?},\"blurb\":{:?},\"engine\":{:?},\"stats\":{:?},\"paint\":{},\"paints\":[{}]}}", c.name, c.blurb, c.engine(), c.stats(), self.profile.paints[i], paints.join(","))
        }).collect();
        format!("{{\"car\":{},\"cars\":[{}]}}", self.car, cars.join(","))
    }
    /// Put a car on show without choosing it.
    pub fn look_at(&mut self, i: usize) { self.car = i.min(CARS.len() - 1); self.g.car.tuning = CARS[self.car].tuning; }
    pub fn choose(&mut self, i: usize) -> bool { let ok = self.profile.choose(i); if ok { self.look_at(i); } ok }
    /// Camera circling the car for the garage; pass a negative angle to go back to driving.
    pub fn orbit(&mut self, a: f32) { self.st.cam.orbit = (a >= 0.0).then_some(a); }
}
