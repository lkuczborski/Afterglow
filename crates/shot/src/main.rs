//! shot <out.png|out.mp4> [region] [start_s] [seconds] [WxH] [seed] [light 0..1 or -] [orbit]
//!
//! HUD=1 puts the game's own meters over the picture; HUD=both keeps the clean picture and adds NAME-hud beside it; without it the
//! picture is clean. The meters are the page's real ones, replayed frame by frame (tools/hud/burn.mjs; needs Node and Chrome).

use afterglow_core::meta::CARS;
use afterglow_core::math::smooth;
use afterglow_core::*;
use afterglow_render::*;
use afterglow_shot::wav;
use std::io::Write;
use std::process::{Command, Stdio};

/// Rec. 709 with the sRGB curve, which is what the game draws.
const COLOUR: [&str; 10] = ["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "iec61966-2-1", "-color_range", "tv"];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let arg = |i: usize, d: &str| a.get(i).cloned().unwrap_or(d.into());
    let out = arg(1, "shot.png");
    let region = match arg(2, "coast").as_str() { "pass" => Region::Pass, "city" => Region::City, "bridge" => Region::Bridge, _ => Region::Coast };
    let start: f32 = arg(3, "6").parse().unwrap();
    let secs: f32 = arg(4, "0").parse().unwrap();
    let (w, h) = arg(5, "1600x900").split_once('x').map(|(a, b)| (a.parse::<u32>().unwrap(), b.parse::<u32>().unwrap())).unwrap();
    let seed: u64 = arg(6, "0").parse().unwrap();
    let hold: Option<f32> = arg(7, "-").parse().ok();
    let orbit: Option<f32> = a.get(8).and_then(|x| x.parse().ok());
    let car: usize = arg(9, "0").parse().unwrap();

    // Pictures and films are never in a hurry: the helper pictures (reflections, haze, soft shade) at their finest. Timings use what the game uses.
    if std::env::var("BENCH").is_err() && std::env::var("SMALL").is_err() { std::env::set_var("SMALL", "2"); }
    let inst = wgpu::Instance::default();
    let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).unwrap();
    // Default limits are what browsers guarantee, so anything that passes here runs on the web.
    let (d, q) = pollster::block_on(ad.request_device(&wgpu::DeviceDescriptor { required_limits: wgpu::Limits::default(), required_features: ad.features() & if std::env::var("LAYER").is_ok() { wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::SHADER_BARYCENTRICS } else { wgpu::Features::TIMESTAMP_QUERY }, ..Default::default() })).unwrap();
    let f = wgpu::TextureFormat::Rgba8Unorm;
    let [pack, nature, cars, low, far, land, props, props_l, city, tunnel, skyline, hall, crew, scans] = ["world.agp", "nature.agp", "cars.agp", "cars_l.agp", "towers_l.agp", "nature_l.agp", "props.agp", "props_l.agp", "city.agp", "tunnel.agp", "skyline.agp", "garage.agp", "driver.agp", "tex.agt"].map(|f| std::fs::read(format!("assets/{f}")).unwrap());
    let mut r = Renderer::new(&d, &q, f, (w, h), Quality { scale: std::env::var("SCALE").ok().and_then(|x| x.parse().ok()).unwrap_or(1.0), ..Quality::ULTRA }, &[&pack, &nature, &cars, &low, &far, &land, &props, &props_l, &city, &tunnel, &skyline, &hall, &crew], &scans);
    r.film = std::env::var("BENCH").is_err();
    // LAYER=20..34 films an unfinished picture (Renderer::layer; 0 is the finished one), LIGHT=file reads the eye's adaptation from there, frame by
    // frame, or writes it if the file does not exist. SPAN=a,b draws only those seconds of the film; the run and the camera still go through all of it,
    // so films of different layers fit onto each other exactly.
    r.layer = std::env::var("LAYER").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let eye = std::env::var("LIGHT").ok(); let seen: Option<Vec<f32>> = eye.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| s.lines().map(|x| x.parse().unwrap()).collect()); let mut saw = String::new();
    let span = std::env::var("SPAN").ok().map(|s| { let (a, b) = s.split_once(',').unwrap(); ((a.parse::<f32>().unwrap() * 60.0).round() as usize, (b.parse::<f32>().unwrap() * 60.0).round() as usize) });
    r.debug = std::env::var("DEBUG").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    let tex = d.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: f, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[], texture_binding_view_dimension: None });
    let view = tex.create_view(&Default::default());
    let row = (w * 4).div_ceil(256) * 256;
    let rb = d.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let grab = || -> Vec<u8> {
        let mut e = d.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &rb, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, tex.size());
        q.submit([e.finish()]);
        rb.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        d.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap();
        let v = rb.slice(..).get_mapped_range().unwrap();
        let o = v.chunks(row as usize).flat_map(|l| l[..(w * 4) as usize].to_vec()).collect();
        drop(v);
        rb.unmap();
        o
    };

    let mut g = Game::with(Mode::Stage(region), seed, CARS[car].tuning, false);
    if seed > 0 { g = Game::with(Mode::Journey(region), seed, CARS[car].tuning, false); }
    // WEATHER=clear|mist|rain|storm holds one kind of weather; otherwise it changes as it does in play.
    let hold_front = std::env::var("WEATHER").ok().map(|w| match w.as_str() { "mist" => Front::Mist, "rain" => Front::Rain, "storm" => Front::Storm, _ => Front::Clear });
    if let Some(f) = hold_front { g.climate.set(f, 1e9); g.climate.settle(); }
    // PLAN=file drives a run worked out by `ace` instead of asking the autopilot.
    let plan = std::env::var("PLAN").ok().map(|f| afterglow_shot::ace::unpack(&std::fs::read(f).unwrap()));
    let mut step = 0usize;
    if let Some(p) = &plan { while g.time < start && step < p.len() { g.tick(p[step]); step += 1; g.events.clear(); } }
    let dt = 1.0 / 60.0;
    while g.time < start && g.phase == Phase::Run { let i = drive(&g); g.update(dt, i); g.events.clear(); if let Some(l) = hold { g.light = l; g.glow = l; } }
    let mut st = Stage::new(&g);
    st.time = g.time;
    if std::env::var("FIREWORKS").is_ok() { st.event(&Event::Fireworks, &g); }
    st.cam.orbit = orbit;
    // VIEW=0..3 is the seat the player chose: behind, close, high, bonnet.
    st.cam.view = std::env::var("VIEW").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
    // PHOTO=distance,height,fov,aim height,aim sideways,softness frames a still.
    if let Ok(v) = std::env::var("PHOTO") { for (i, x) in v.split(',').filter_map(|x| x.parse().ok()).enumerate().take(6) { st.cam.photo[i] = x; } }
    // EYE=along,right,up,along,right,up,lens puts the camera on a stand next to the road; FREEZE stops the world for the last frames of a still.
    if let Ok(v) = std::env::var("EYE") { let v: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect(); if v.len() == 7 { st.cam.stand = Some(std::array::from_fn(|i| v[i])); } }
    // GARAGE=angle,height angle,distance[,paint] shows the car in the garage. WALK=second:car,... moves on to others.
    let garage: Option<Vec<f32>> = std::env::var("GARAGE").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect());
    if let Some(v) = &garage {
        let mut pr = afterglow_core::meta::Profile::default();
        if v.len() > 3 { pr.paints[car] = v[3] as u8; }
        st.enter(&mut g, std::array::from_fn(|i| pr.dressed(i)), car);
        if v.len() > 2 { st.garage.as_mut().unwrap().stand([v[0], v[1], v[2]]); }
    }
    let walk: Vec<(f32, usize)> = std::env::var("WALK").ok().map(|v| v.split(',').filter_map(|x| { let (a, b) = x.split_once(':')?; Some((a.parse().ok()?, b.parse().ok()?)) }).collect()).unwrap_or_default();
    // CAM=... films with one of the cameras in film.rs. SLOW=a>b is the speed of time over the shot. HALL=bay,angle,height angle,distance,lens
    // does the same in the garage, and LIT=second,... says when the light over each bay comes on.
    let mut film = std::env::var("CAM").ok().map(|c| afterglow_shot::cam::Film::new(&c));
    let slow = std::env::var("SLOW").ok().map(|v| afterglow_shot::cam::ramps(&v)[0]);
    let hallway = std::env::var("HALL").ok().map(|v| afterglow_shot::cam::ramps(&v));
    let lit: Vec<f32> = std::env::var("LIT").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    let freeze = std::env::var("FREEZE").is_ok() || st.cam.stand.is_some();
    if let Ok(b) = std::env::var("BENCH") {
        // Frame cost without any capture: BENCH=<quality>, percentiles over real driving.
        let ql = match b.as_str() { "low" => Quality::LOW, "medium" => Quality::MEDIUM, "high" => Quality::HIGH, _ => Quality::ULTRA };
        let ql = match std::env::var("SCALE").ok().and_then(|x| x.parse().ok()) { Some(scale) => Quality { scale, ..ql }, None => ql };
        let mut r = Renderer::new(&d, &q, f, (w, h), ql, &[&pack, &nature, &cars, &low, &far, &land, &props, &props_l, &city, &tunnel, &skyline, &hall, &crew], &scans);
        if std::env::var("PROF").is_ok() { gpu::prof_start(&d, &q); } else { gpu::meter_start(&d, &q); }
        let mut chip = vec![];
        let (mut sim, mut cpu, mut all) = (vec![], vec![], vec![]);
        let (flight, busy, mut last) = (std::env::var("FLIGHT").is_ok(), std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)), std::time::Instant::now());
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f32() * 1000.0;
        for i in 0..std::env::var("N").ok().and_then(|x| x.parse().ok()).unwrap_or(360) {
            let t = std::time::Instant::now();
            if st.garage.is_none() { let inp = drive(&g); g.update(dt, inp); }
            if let Some(l) = hold { g.light = l; g.glow = l; }
            // SMOKE keeps all four tyres burning: the worst a long drift can do.
            if std::env::var("SMOKE").is_ok() { st.fx.stoke(); }
            for e in std::mem::take(&mut g.events) { st.event(&e, &g); }
            st.tick(&g, dt, w as f32 / h as f32);
            let a = ms(t);
            r.render(&d, &q, &view, &g, &mut st, &CARS[car], dt);
            let b = ms(t);
            // FLIGHT queues the next frame while the last one is still being drawn, as a real display loop does; the time is then the
            // distance between finished frames.
            if flight {
                let n = busy.clone(); n.fetch_add(1, std::sync::atomic::Ordering::SeqCst); q.on_submitted_work_done(move || { n.fetch_sub(1, std::sync::atomic::Ordering::SeqCst); });
                while busy.load(std::sync::atomic::Ordering::SeqCst) > 1 { let _ = d.poll(wgpu::PollType::Poll); std::thread::sleep(std::time::Duration::from_micros(50)); }
                let now = std::time::Instant::now(); if i > 60 { chip.push(gpu::meter_busy()); sim.push(a); cpu.push(b - a); all.push((now - last).as_secs_f32() * 1000.0); } last = now; continue;
            }
            d.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap();
            if i > 60 { sim.push(a); cpu.push(b - a); all.push(ms(t)); }
        }
        // Some work is done only every second or fourth frame: how evenly is it spread?
        println!("by turn     {}", (0..4).map(|k| { let v: Vec<f32> = all.iter().skip(k).step_by(4).copied().collect(); format!("{:.2}", v.iter().sum::<f32>() / v.len() as f32) }).collect::<Vec<_>>().join("  "));
        for (n, v) in [("sim+stream", &mut sim), ("record", &mut cpu), ("total", &mut all), ("chip clock", &mut chip)] { if v.is_empty() { continue; } v.sort_by(|a, b| a.total_cmp(b)); let k = v.len(); println!("{n:11} median {:5.2}  p95 {:5.2}  worst {:5.2} ms", v[k / 2], v[k * 95 / 100], v[k - 1]); }
        println!("{:?}", r.stats);
        println!("{}", gpu::prof_report());
        return;
    }
    // REPLAY=seconds drives that long from the start, then films the replay the player would be shown.
    if let Some(run) = std::env::var("REPLAY").ok().and_then(|x| x.parse::<f32>().ok()) {
        let mut g = Game::with(Mode::Journey(region), seed, CARS[car].tuning, false);
        if let Some(f) = hold_front { g.climate.set(f, 1e9); g.climate.settle(); }
        let mut tape = afterglow_core::replay::Tape::new(&g);
        let mut k = 0;
        while g.phase == Phase::Run && g.time < run { let i = plan.as_ref().and_then(|p| p.get(k).copied()).unwrap_or_else(|| g.bot()); tape.drive(&mut g, afterglow_core::game::STEP * 1.0001, i); g.events.clear(); k = tape.steps.len(); }
        let mut show = show::Show::new(tape).expect("no drift worth showing");
        let t0 = std::time::Instant::now();
        let mut slowest = 0.0f32;
        let (mut snd, mut heard, mut buf) = (afterglow_audio::Audio::new(48000.0), Vec::<[f32; 2]>::new(), ([0.0f32; afterglow_audio::BLOCK], [0.0f32; afterglow_audio::BLOCK]));
        snd.vol = [0.86, 0.86, 0.95]; snd.begin(seed as u32 + 1, region as usize);
        let raw = format!("{out}.silent.mp4");
        let mut ff = Command::new("ffmpeg");
        ff.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", "60", "-i", "-"]).args(COLOUR).args(["-c:v", "h264_videotoolbox", "-b:v", &std::env::var("RATE").unwrap_or("14M".into()), "-pix_fmt", "yuv420p"]).arg(&raw).stdin(Stdio::piped());
        let mut ff = ff.spawn().unwrap();
        let only: Option<usize> = std::env::var("ONLY").ok().and_then(|x| x.parse().ok());
        for t in 0..show.takes.len() {
            if only.is_some_and(|o| o != t) { continue; }
            let c = std::time::Instant::now();
            show.open(t, &mut g, &mut st, w as f32 / h as f32); r.cut();
            slowest = slowest.max(c.elapsed().as_secs_f32() * 1000.0);
            let x = show.take(); println!("take {t}: {:.0} points x{:.1} {:.0} deg {:.0} km/h{}", x.points, x.mult, x.angle.to_degrees(), x.speed * 3.6, if x.best { ", the best" } else { "" });
            loop {
                let (ev, cut, over) = show.frame(dt, &mut g, &mut st, w as f32 / h as f32);
                if cut { r.cut(); }
                r.render(&d, &q, &view, &g, &mut st, &CARS[car], dt * show.rate);
                for e in &ev { let c = cue::code(e); snd.event(c[0] as u32, c[1], c[2]); }
                snd.state = afterglow_audio::State::from(&cue::sound(&g, show.rate, 1));
                let mut px = grab();
                if show.dark > 0.0 { let k = 1.0 - show.dark; for p in px.chunks_mut(4) { for c in 0..3 { p[c] = (p[c] as f32 * k) as u8; } } }
                ff.stdin.as_mut().unwrap().write_all(&px).unwrap();
                let want = heard.len() + 800; while heard.len() < want { snd.render(&mut buf.0, &mut buf.1); heard.extend(buf.0.iter().zip(&buf.1).map(|(a, b)| [*a, *b])); }
                if over { break; }
            }
        }
        drop(ff.stdin.take()); ff.wait().unwrap();
        let wv = format!("{out}.wav"); wav(&wv, 48000, &heard);
        if Command::new("ffmpeg").args(["-v", "error", "-y", "-i", &raw, "-i", &wv, "-c:v", "copy", "-c:a", "aac", "-b:a", "256k", "-shortest", "-movflags", "+faststart", &out]).status().unwrap().success() { let _ = std::fs::remove_file(&raw); let _ = std::fs::remove_file(&wv); }
        println!("{out}: replay filmed in {:.0} s, opening a take at most {slowest:.0} ms", t0.elapsed().as_secs_f32());
        return;
    }
    let video = secs > 0.0;
    let tall = w as f32 / h as f32;
    let frames = if video { (secs * 60.0) as usize } else { 1 };
    // Films come with sound, made by the same code the browser runs. LEAD=seconds lets the music play in before the first picture.
    let mut snd = afterglow_audio::Audio::new(48000.0); snd.vol = [if std::env::var("QUIET").is_ok() { 0.0 } else { 0.86 }, 0.86, 0.95]; snd.begin(seed as u32 + 1, region as usize); let mut heard: Vec<[f32; 2]> = vec![];
    let lead: f32 = std::env::var("LEAD").ok().and_then(|x| x.parse().ok()).unwrap_or(0.0); let mut buf = ([0.0f32; afterglow_audio::BLOCK], [0.0f32; afterglow_audio::BLOCK]);
    if video { snd.state = afterglow_audio::State::from(&cue::sound(&g, 1.0, 1)); for _ in 0..(lead * 375.0) as usize { snd.render(&mut buf.0, &mut buf.1); } }
    let raw = format!("{out}.silent.mp4");
    let mut ff = Command::new("ffmpeg");
    ff.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", "60", "-i", "-"]);
    // Say how the colours are packed, or players guess and shift them.
    // HALF=1 draws at twice the size and shrinks the film: the clean picture others are measured against.
    let half = std::env::var("HALF").is_ok();
    if video { ff.args(COLOUR); if half { ff.args(["-vf", "scale=iw/2:ih/2:flags=area:out_color_matrix=bt709:out_range=tv"]); } ff.args(["-c:v", "h264_videotoolbox", "-b:v", &std::env::var("RATE").unwrap_or("14M".into()), "-pix_fmt", "yuv420p", "-movflags", "+faststart"]); }
    let mut ff = ff.arg(if video { &raw } else { &out }).stdin(Stdio::piped()).spawn().unwrap();
    let hud = std::env::var("HUD").ok().filter(|x| x != "0" && !x.is_empty());
    let mut log: Vec<String> = vec![];
    let warm: usize = std::env::var("WARM").ok().and_then(|x| x.parse().ok()).unwrap_or(40);
    if let Some(c) = &mut film { c.scout(&g, plan.as_deref(), step, warm as f32 / 60.0); }
    let t0 = std::time::Instant::now();
    let turn: f32 = std::env::var("TURN").ok().and_then(|x| x.parse().ok()).unwrap_or(0.0);
    let brake = std::env::var("BRAKE").is_ok();
    // HAND=from,to holds the handbrake between those seconds of the recording.
    let pull = std::env::var("HAND").ok().and_then(|h| { let (a, b) = h.split_once(',')?; Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)) });
    r.fine_mirror = (st.cam.orbit.is_some() || std::env::var("FINE").is_ok()) && std::env::var("BENCH").is_err();
    let mut late = r.debug;
    for i in 0..warm + span.map_or(frames, |s| s.1.min(frames)) {
        // Views 8 and up look at one frame only: reflections are read from the frame before, which has to be the real picture.
        if r.debug > 7 || i == 0 { late = late.max(r.debug); r.debug = 0; }
        if late > 7 { if i + 1 == warm + frames { r.debug = late; } } else { r.debug = late; }
        r.keep = !video && i + 1 == warm + frames;
        if let Some(o) = &mut st.cam.orbit { *o += turn * dt; }
        let mut inp = drive(&g);
        if brake { inp.brake = 1.0; }
        // NITRO=full starts the recording with a full bottle, NITRO=hold keeps it burning, NITRO=3-5,12-14 starts full and holds Shift from second 3 to 5 and 12 to 14.
        if let Ok(n) = std::env::var("NITRO") { if n == "hold" { g.car.nitro = 1.0; inp.nitro = true; } else { if i == warm { g.car.nitro = 1.0; }
            let t = (i as f32 - warm as f32) / 60.0; for (a, b) in n.split(',').filter_map(|x| { let (a, b) = x.split_once('-')?; Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)) }) { inp.nitro |= t >= a && t < b; } } }
        if let Some((a, b)) = pull { let t = i as f32 / 60.0 - warm as f32 / 60.0; if t >= a && t < b { inp.kick = true; inp.steer = if g.car.drifting { g.car.drift_dir * 0.6 } else { inp.steer }; } }
        let real = dt; let dt = st.pace(dt);
        // STILL=1 stops the world for the last forty frames, so a camera flying along with the car has settled mirrors everywhere.
        // SHOOT=angle=0,lens=85,stop=1.4,... takes the camera out of the player's bag for the last eighty frames; names as in Photo::set, angle and sky by number.
        if let Some(v) = std::env::var("SHOOT").ok().filter(|_| i + 80 >= warm.max(80)) {
            if st.photo.is_none() {
                st.aim(&g);
                let at = if let Some(h) = &st.garage { (h.centre(), 0.0) } else { g.pose() };
                for (k, x) in v.split(',').filter_map(|x| { let (k, v) = x.split_once('=')?; Some((k.to_string(), v.parse::<f32>().unwrap())) }) {
                    match k.as_str() { "angle" => { let roomy = st.garage.is_none(); st.photo.as_mut().unwrap().angle(x as usize, &g, (at.0 + afterglow_core::glam::Vec3::Y * 0.62, at.1), &CARS[car], roomy, w as f32 / h as f32); }, "sky" => st.sky(&mut g, Some([Front::Clear, Front::Mist, Front::Rain, Front::Storm][x as usize])), _ => st.photo.as_mut().unwrap().set(&k, x) }
                }
                r.fine_mirror = true;
            }
            if i + 40 == warm { r.gathered = 0; }
        }
        let still = i + 40 > warm && std::env::var("STILL").is_ok(); // in a film too: a frozen moment shows whether the picture itself stands still
        let dt = if still { 1e-5 } else { dt };
        let u = (i as f32 - warm as f32) / frames.max(1) as f32;
        let dt = slow.map_or(dt, |v| dt * afterglow_shot::cam::along(v, smooth(0.0, 1.0, u)));
        if garage.is_some() { let t = (i as f32 - warm as f32) / 60.0; for (a, k) in &walk { if t >= *a && t < a + dt { if let Some(h) = &mut st.garage { h.show(*k); } } } }
        else if still || st.photo.is_some() || freeze && !video && i + 24 > warm {} else if let Some(p) = &plan { g.update_with(dt, |_| { step += 1; p.get(step - 1).copied().unwrap_or(inp) }); } else { g.update(dt, inp); }
        if let Some(l) = hold { g.light = l; g.glow = l; }
        let mut told: Vec<f32> = vec![];
        for e in std::mem::take(&mut g.events) { told.extend(cue::code(&e)); if video { let c = cue::code(&e); snd.event(c[0] as u32, c[1], c[2]); } if i >= warm && std::env::var("EVENTS").is_ok() && matches!(e, Event::Smash { .. } | Event::Contact { .. } | Event::Knock { .. } | Event::Crash(_) | Event::Boost(_) | Event::Lightning(_)) { println!("{:.2} {e:?}", (i - warm) as f32 * dt); } st.event(&e, &g); }
        if i == warm - 3 && std::env::var("STRIKE").is_ok() { st.director.strike(&afterglow_core::climate::Bolt { bearing: g.track.at(g.car.s).h + 0.22, km: 1.2, seed: 7.0 }); }
        // PARADE=kind:tint:along:right[:turn],... parks traffic beside the car for a close look (kind 0 car, 1 van, 2 truck).
        if let Ok(v) = std::env::var("PARADE") {
            g.traffic.clear();
            let still = st.cam.stand.is_some(); let q = g.track.at(g.car.s); let (c, up, pace) = if still { (q.p, q.h, 0.0) } else { (g.car.pos, g.car.yaw, g.car.speed) }; let (f, rt) = (afterglow_core::glam::vec3(up.cos(), 0.0, up.sin()), afterglow_core::glam::vec3(-up.sin(), 0.0, up.cos()));
            for x in v.split(',') {
                let n: Vec<f32> = x.split(':').filter_map(|x| x.parse().ok()).collect(); if n.len() < 4 { continue; }
                let mut p = c + f * n[2] + rt * n[3]; let (s, lat) = g.track.project(p.x, p.z, g.car.s); p.y = g.track.at(s).p.y + g.track.at(s).crown(lat);
                g.traffic.push(afterglow_core::game::Traffic { kind: n[0] as u8, s, lane: lat, speed: pace, p, yaw: up + n.get(4).copied().unwrap_or(0.0), done: true, tint: n[1] as u8, gap: 99.0, pace, v: g.car.vdir.cos() * pace * afterglow_core::glam::Vec3::X + g.car.vdir.sin() * pace * afterglow_core::glam::Vec3::Z, yaw_rate: 0.0, loose: 0.0, turn: 0.0 });
            }
        }
        if let Some(c) = &mut film { c.fly((i as f32 - warm as f32) / 60.0); let mut cam = st.cam; c.frame(&mut cam, &g, u, dt, st.time); st.held = Some(cam); }
        st.tick(&g, dt, w as f32 / h as f32);
        if let (Some(v), Some(h)) = (&hallway, &mut st.garage) {
            let at = |k: usize| afterglow_shot::cam::along(v[k], u.clamp(0.0, 1.0));
            let t = (i as f32 - warm as f32) / 60.0;
            // A lamp strikes twice before it holds.
            let on = |t: f32| if t < 0.0 { 0.0 } else if t < 0.05 { 0.7 } else if t < 0.13 { 0.05 } else if t < 0.18 { 0.8 } else if t < 0.25 { 0.25 } else { (0.8 + (t - 0.25) * 0.8).min(1.0) };
            h.film(at(0), [at(1), at(2), at(3)], std::array::from_fn(|k| on(t - lit.get(k).copied().unwrap_or(-9.0))));
            h.frame(&mut st.cam, tall);
            if v.len() > 4 { st.cam.fov = at(4); }
            // Three more numbers aim the camera that far from the middle of the car: forward, up, right.
            if v.len() > 7 { st.cam.look += afterglow_core::glam::vec3(at(5), at(6), at(7)); }
        }
        if hud.is_some() { log.push(format!("[{:?},{:?}]", st.view(&g), told)); }
        // HOP=.52 : swap to that sharpness and back every ten frames, as the browser does when the load changes; HOP=-.52 forgets the past each time.
        if let Some(k) = std::env::var("HOP").ok().and_then(|x| x.parse::<f32>().ok()).filter(|_| i >= warm && i % 10 == 0) { let home = std::env::var("SCALE").ok().and_then(|x| x.parse().ok()).unwrap_or(1.0f32); if k < 0.0 { r.cut(); } r.resize(&d, (w, h), if r.q.scale == home { k.abs() } else { home }); }
        // Before its span a film only drives; the last second and a half of that is drawn, for everything that builds up over frames.
        if let Some((a, _)) = span { if i + 90 < warm + a { continue; } if i + 90 == warm + a { r.cut(); } }
        if let Some(e) = &seen { r.expose = Some(e[i.min(e.len() - 1)]); }
        r.render(&d, &q, &view, &g, &mut st, &CARS[car], dt);
        if eye.is_some() && seen.is_none() {
            let b = d.create_buffer(&wgpu::BufferDescriptor { label: None, size: 16, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            let mut e = d.create_command_encoder(&Default::default()); e.copy_buffer_to_buffer(r.eye(), 0, &b, 0, 16); q.submit([e.finish()]);
            b.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap()); d.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap();
            saw += &format!("{}\n", f32::from_le_bytes(b.slice(..4).get_mapped_range().unwrap()[..4].try_into().unwrap()));
        }
        if video { { let s = cue::sound(&g, dt / real, 1); snd.state = afterglow_audio::State::from(&st.garage.as_ref().map_or(s, |h| h.sound(s))); } let want = ((i + 1) as f32 * 800.0) as usize; while heard.len() < want { snd.render(&mut buf.0, &mut buf.1); heard.extend(buf.0.iter().zip(&buf.1).map(|(a, b)| [*a, *b])); } }
        if i >= warm + span.map_or(0, |s| s.0) { ff.stdin.as_mut().unwrap().write_all(&grab()).unwrap(); } else if i % 3 == 0 { d.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap(); }
    }
    drop(ff.stdin.take());
    ff.wait().unwrap();
    if let Some(f) = eye.filter(|_| !saw.is_empty()) { std::fs::write(f, saw).unwrap(); }
    if span.is_some() { let _ = std::fs::rename(&raw, &out); println!("{out}: {} fps", (r.stats.draws > 0) as u32 as f32 * (warm + frames) as f32 / t0.elapsed().as_secs_f32()); return; }
    if video {
        let (n, m) = (heard.len(), 480usize); let cut = &mut heard[(warm * 800).min(n)..]; let k = cut.len(); let end = std::env::var("QUIET").map_or(24000usize, |_| 1); for i in 0..m.min(k) { let a = i as f32 / m as f32; for c in 0..2 { cut[i][c] *= a; } } for i in 0..end.min(k) { let a = i as f32 / end as f32; for c in 0..2 { cut[k - 1 - i][c] *= a; } }
        let w = format!("{out}.wav"); wav(&w, 48000, cut);
        let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-i", &raw, "-i", &w, "-c:v", "copy", "-c:a", "aac", "-b:a", "256k", "-shortest", "-movflags", "+faststart", &out]).status().unwrap().success();
        if ok { let _ = std::fs::remove_file(&raw); if std::env::var("KEEPWAV").is_err() { let _ = std::fs::remove_file(&w); } }
    }
    if let Some(mode) = hud {
        let (stem, ext) = out.rsplit_once('.').unwrap();
        let (note, with) = (format!("{out}.hud.json"), format!("{stem}-hud.{ext}"));
        std::fs::write(&note, format!("{{\"warm\":{warm},\"frames\":[{}]}}", log.join(","))).unwrap();
        let ok = Command::new("node").args(["tools/hud/burn.mjs", &out, &note, &with]).status().unwrap().success();
        if ok { let _ = std::fs::remove_file(&note); if mode != "both" { std::fs::rename(&with, &out).unwrap(); } } else { eprintln!("the meters could not be drawn; {out} is clean and {note} is kept"); }
    }
    let mut kinds = std::collections::BTreeMap::new();
    for b in st.world.chunks.values().chain(st.world.tiles.values()) { for p in &b.props { *kinds.entry(p.kind.name()).or_insert(0) += 1; } }
    let smoke = st.fx.out.iter().filter(|p| p.k.x == 0.0).count();
    if std::env::var("VERBOSE").is_ok() { println!("marks {} slide {:.1}", st.fx.marks.len(), g.car.slide); println!("{kinds:?}\nsmoke {smoke} slide {:.1} heat {:.2} smoke() {:.2}", g.car.slide, g.car.heat, g.car.smoke()); }
    println!("{out}: {frames} frames, {:.1} ms/frame, s={:.0} slip={:.2} drift={} mult={:.1} {:?}", t0.elapsed().as_secs_f32() * 1000.0 / (warm + frames) as f32, g.car.s, g.car.slip, g.car.drifting, g.mult, r.stats);
}

/// The autopilot, or with RECKLESS set one that aims at whatever is in the way.
fn drive(g: &Game) -> Input {
    if std::env::var("RECKLESS").is_err() { return g.bot(); }
    let s = g.car.s;
    let aim = g.hazards.bodies.iter().filter(|b| !b.loose && b.s > s && b.s < s + 70.0 && !b.item.light()).min_by(|a, b| a.s.total_cmp(&b.s)).map(|b| b.lat);
    afterglow_core::game::autopilot(&g.car, &g.track, 1.6, aim)
}
