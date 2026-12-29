//! layers <script> <out.mp4> <sound.wav> [bitrate]: lays films and pictures over each other as flat sheets, on the graphics chip.
//! The script comes from tools/layers.py:
//!   size W H FRAMES
//!   film NAME FILE FIRST W H            FIRST is the frame of the whole film its first picture belongs to
//!   picture NAME FILE W H               raw red, green, blue, alpha
//!   frame                               starts the next frame
//!   sheet NAME m0..m15 light alpha edge kind border fade
//! Sheets are drawn over the ones before them. `edge` (0..1) is how far a slanted edge has slid across; only the part it has passed shows. kind 1 gives
//! that edge a bright line and a shadow, 2 only cuts, 0 shows the whole sheet. `border` draws a thin rim, `fade` lets the sheet run out towards its
//! lower edge, as a mirror image on the floor does.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};

const WGSL: &str = r#"
struct U { m: mat4x4f, a: vec4f, b: vec4f }
@group(0) @binding(0) var<uniform> u: U; @group(0) @binding(1) var t: texture_2d<f32>; @group(0) @binding(2) var s: sampler;
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f }
@vertex fn vs(@builtin(vertex_index) i: u32) -> V { let q = vec2f(f32(i & 1u), f32(i >> 1u)); return V(u.m * vec4f(q.x * 2. - 1., 1. - q.y * 2., 0., 1.), q); }
@fragment fn fs(v: V) -> @location(0) vec4f {
  let tx = textureSample(t, s, v.uv); let alpha = u.a.y; let kind = u.a.w; var c = vec4f(tx.rgb * u.a.x, 1.) * tx.a * alpha;
  let g = max(fwidth(v.uv), vec2f(1e-6)); let rim = min(min(v.uv.x, 1. - v.uv.x) / g.x, min(v.uv.y, 1. - v.uv.y) / g.y);
  c = mix(c, vec4f(.86, .88, .96, 1.) * alpha, smoothstep(u.b.x + 1., u.b.x, rim) * step(.01, u.b.x) * .75);
  if (u.b.y > 0.) { c *= u.b.y * pow(v.uv.y, 2.2); }
  if (kind < .5) { return c; }
  let x = v.uv.x + (.5 - v.uv.y) * .16; let e = mix(-.12, 1.12, u.a.z); let on = clamp((e - x) / max(fwidth(x), 1e-6) + .5, 0., 1.);
  if (kind > 1.5) { return c * on; }
  let px = (e - x) * 3840.; let shade = .62 * exp(min(px, 0.) / 150.) * (1. - on); let line = smoothstep(9., 6., abs(px + 1.)); let glow = exp(-abs(px) / 46.) * .42;
  c = mix(c * on + vec4f(0., 0., 0., shade), vec4f(1., .95, .88, 1.), line); return vec4f(c.rgb + vec3f(1., .72, .46) * glow * (1. - line), c.a);
}
"#;
struct Film { child: Child, first: usize, at: usize, buf: Vec<u8> }
struct Sheet { tex: wgpu::Texture, bind: Option<wgpu::BindGroup>, size: (u32, u32), film: Option<Film> }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&a[1]).unwrap();
    let inst = wgpu::Instance::default();
    let ad = pollster::block_on(inst.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).unwrap();
    let (d, q) = pollster::block_on(ad.request_device(&Default::default())).unwrap();
    let f = wgpu::TextureFormat::Rgba8Unorm;
    let sh = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
    let pipe = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None, layout: None, vertex: wgpu::VertexState { module: &sh, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() }, depth_stencil: None, multisample: wgpu::MultisampleState { count: 4, ..Default::default() },
        fragment: Some(wgpu::FragmentState { module: &sh, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: f, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })] }),
        multiview_mask: None, cache: None,
    });
    let sm = d.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
    let ub = d.create_buffer(&wgpu::BufferDescriptor { label: None, size: 96, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let tex = |w: u32, h: u32, n: u32, usage| d.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: n, dimension: wgpu::TextureDimension::D2, format: f, usage, view_formats: &[], texture_binding_view_dimension: None });
    let load = |t: &wgpu::Texture, w: u32, px: &[u8]| q.write_texture(t.as_image_copy(), px, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, t.size());
    let seen = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let mut sheets: HashMap<String, Sheet> = HashMap::new();
    let (mut w, mut h, mut frames) = (0, 0, 0);
    let mut shots: Vec<Vec<(String, Vec<f32>)>> = vec![];
    let mut waiting: Vec<(String, String, usize, u32, u32)> = vec![];
    for l in text.lines() {
        let x: Vec<&str> = l.split_whitespace().collect();
        let n = |i: usize| x[i].parse::<u32>().unwrap();
        match x.first().copied() {
            Some("size") => (w, h, frames) = (n(1), n(2), n(3) as usize),
            Some("film") => waiting.push((x[1].into(), x[2].into(), n(3) as usize, n(4), n(5))),
            Some("picture") => { let t = tex(n(3), n(4), 1, seen); load(&t, n(3), &std::fs::read(x[2]).unwrap()); sheets.insert(x[1].into(), Sheet { tex: t, bind: None, size: (n(3), n(4)), film: None }); }
            Some("frame") => shots.push(vec![]),
            Some("sheet") => shots.last_mut().unwrap().push((x[1].into(), x[2..].iter().map(|v| v.parse().unwrap()).collect())),
            _ => {}
        }
    }
    let (ms, out) = (tex(w, h, 4, wgpu::TextureUsages::RENDER_ATTACHMENT), tex(w, h, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC));
    let views = (ms.create_view(&Default::default()), out.create_view(&Default::default()));
    let row = (w * 4).div_ceil(256) * 256;
    let rb = d.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    // FROM=frame TO=frame makes only a part, to look at; it has no sound.
    let num = |k: &str, d: usize| std::env::var(k).ok().and_then(|x| x.parse().ok()).unwrap_or(d);
    let (from, to) = (num("FROM", 0), num("TO", frames).min(shots.len()));
    let big = w > 2000;
    let mut ff = Command::new("ffmpeg");
    ff.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", "60", "-i", "-"]);
    if from == 0 && to == frames { ff.args(["-i", &a[3], "-map", "0:v", "-map", "1:a", "-c:a", "aac", "-b:a", "320k", "-shortest"]); }
    let mut ff = ff.args(["-vf", "scale=out_color_matrix=bt709:out_range=tv", "-c:v", if big { "hevc_videotoolbox" } else { "h264_videotoolbox" }, "-b:v", a.get(4).map_or("90M", |x| x), "-tag:v", if big { "hvc1" } else { "avc1" }, "-pix_fmt", "yuv420p",
        "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv", "-movflags", "+faststart", &a[2]]).stdin(Stdio::piped()).spawn().unwrap();
    let t0 = std::time::Instant::now();
    for g in from..to {
        let shot = &shots[g];
        for (name, _) in shot {
            // A film is opened when it is first needed.
            if !sheets.contains_key(name) {
                let (n, file, first, w, h) = waiting.iter().find(|x| &x.0 == name).unwrap_or_else(|| panic!("no sheet called {name}")).clone();
                let skip = g.checked_sub(first).unwrap_or_else(|| panic!("{name} starts at {first}, needed at {g}"));
                let child = Command::new("ffmpeg").args(["-v", "error", "-ss", &format!("{:.5}", (skip as f64 - 0.4).max(0.0) / 60.0), "-i", &file, "-an", "-vf", &format!("scale={w}:{h}:flags=area:in_color_matrix=bt709:in_range=tv"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                    .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
                sheets.insert(n, Sheet { tex: tex(w, h, 1, seen), bind: None, size: (w, h), film: Some(Film { child, first, at: first + skip, buf: vec![0; (w * h * 4) as usize] }) });
            }
            let s = sheets.get_mut(name).unwrap();
            if let Some(m) = &mut s.film {
                let mut new = false;
                while m.at <= g { m.child.stdout.as_mut().unwrap().read_exact(&mut m.buf).unwrap_or_else(|_| panic!("{name} (from {}) is over at {g}", m.first)); m.at += 1; new = true; }
                if new { load(&s.tex, s.size.0, &m.buf); }
            }
            if s.bind.is_none() {
                s.bind = Some(d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &pipe.get_bind_group_layout(0), entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&s.tex.create_view(&Default::default())) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sm) }] }));
            }
        }
        // One draw after the other, each with its own numbers.
        for (i, (name, v)) in shot.iter().enumerate() {
            let mut b = v.clone(); b.resize(24, 0.0); q.write_buffer(&ub, 0, &b.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>());
            let mut e = d.create_command_encoder(&Default::default());
            {
                let load = if i == 0 { wgpu::LoadOp::Clear(wgpu::Color { r: 0.012, g: 0.012, b: 0.024, a: 1.0 }) } else { wgpu::LoadOp::Load };
                let mut r = e.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &views.0, depth_slice: None, resolve_target: (i + 1 == shot.len()).then_some(&views.1), ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })], ..Default::default() });
                r.set_pipeline(&pipe); r.set_bind_group(0, sheets[name].bind.as_ref().unwrap(), &[]); r.draw(0..4, 0..1);
            }
            q.submit([e.finish()]);
        }
        let mut e = d.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(out.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &rb, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, out.size());
        q.submit([e.finish()]);
        rb.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap()); d.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).unwrap();
        { let v = rb.slice(..).get_mapped_range().unwrap(); let o = ff.stdin.as_mut().unwrap(); for l in v.chunks(row as usize) { o.write_all(&l[..(w * 4) as usize]).unwrap(); } }
        rb.unmap();
        // Films that are not coming back are closed.
        let gone: Vec<String> = sheets.iter().filter(|(n, s)| s.film.is_some() && !shots[g + 1..to].iter().any(|x| x.iter().any(|y| &y.0 == *n))).map(|x| x.0.clone()).collect();
        for n in gone { if let Some(mut m) = sheets.remove(&n).unwrap().film { let _ = m.child.kill(); let _ = m.child.wait(); } }
    }
    drop(ff.stdin.take());
    ff.wait().unwrap();
    println!("{}: {} frames in {:.0} s", a[2], to - from, t0.elapsed().as_secs_f32());
}
