//! ace [region] [seconds] [seed] [car] [keep] [out.plan]: plans a run, reports how clean it is and saves it for `shot` (PLAN=out.plan).
use afterglow_core::meta::CARS;
use afterglow_core::{game::STEP, *};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let arg = |i: usize, d: &str| a.get(i).cloned().unwrap_or(d.into());
    // ace scan <seconds> <seeds>: where each route leads, and when the sun comes down.
    if arg(1, "") == "scan" {
        let (secs, n): (f32, u64) = (arg(2, "50").parse().unwrap(), arg(3, "60").parse().unwrap());
        for r in Region::ALL { for seed in 1..=n {
            let mut g = Game::with(Mode::Journey(r), seed, CARS[5].tuning, false); let mut out = format!("{r:?} {seed}:"); let mut gold = false;
            while g.time < secs && g.phase == game::Phase::Run { let i = game::autopilot(&g.car, &g.track, 1.6, None); g.tick(i); g.light = g.light.max(0.6); for e in g.events.drain(..) { match e { Event::Region(x) => out += &format!(" {x:?}@{:.0}", g.time), Event::Golden(b) => { gold = true; out += &format!(" gold{}@{:.0}", if b { "+" } else { "-" }, g.time); } Event::Front(f) => out += &format!(" {f:?}@{:.0}", g.time), _ => {} } } }
            if gold { println!("{out}"); }
        } }
        return;
    }
    let region = match arg(1, "coast").as_str() { "pass" => Region::Pass, "city" => Region::City, "bridge" => Region::Bridge, _ => Region::Coast };
    let (secs, seed, car, keep): (f32, u64, usize, usize) = (arg(2, "40").parse().unwrap(), arg(3, "1").parse().unwrap(), arg(4, "5").parse().unwrap(), arg(5, "120").parse().unwrap());
    let mut fresh = Game::with(Mode::Journey(region), seed, CARS[car].tuning, false);
    // Rain takes grip away, so a run filmed with WEATHER=... has to be planned with it too.
    if let Ok(w) = std::env::var("WEATHER") { fresh.climate.set(match w.as_str() { "mist" => Front::Mist, "rain" => Front::Rain, "storm" => Front::Storm, _ => Front::Clear }, 1e9); fresh.climate.settle(); }
    let t = std::time::Instant::now();
    // AFTER=run.plan,85 keeps the first 85 seconds of a run planned earlier and works out how it goes on.
    let p = match std::env::var("AFTER") {
        Ok(v) => {
            let (f, at) = v.split_once(',').unwrap(); let mut head = afterglow_shot::ace::unpack(&std::fs::read(f).unwrap()); head.truncate((at.parse::<f32>().unwrap() / STEP) as usize);
            let mut g = fresh.clone(); for i in &head { g.tick(*i); g.events.clear(); }
            let rest = afterglow_shot::ace::plan(&g, secs - head.len() as f32 * STEP, keep); head.extend(rest); head
        }
        _ => afterglow_shot::ace::plan(&fresh, secs, keep),
    };
    let took = t.elapsed().as_secs_f32();
    if let Some(f) = a.get(6) { std::fs::write(f, afterglow_shot::ace::pack(&p)).unwrap(); }
    let mut trace = String::new();
    let mut g = fresh; let (mut slid, mut worst, mut jolts, mut turns) = (0, 0.0f32, 0, 0); let mut was = 0.0f32; let mut areas = vec![]; let mut bad = vec![];
    for (i, inp) in p.iter().enumerate() {
        g.tick(*inp);
        for e in g.events.drain(..) { match e { Event::Crash(_) | Event::Contact { .. } | Event::Smash { .. } | Event::Knock { .. } | Event::Spin | Event::Scrape(_) | Event::LightOut | Event::Slip => bad.push((i as f32 * STEP, format!("{e:?}").split([' ', '(']).next().unwrap().to_string())), Event::Boost(_) => areas.push(format!("nitro@{:.1}", i as f32 * STEP)), Event::Golden(b) => areas.push(format!("gold{}@{:.0}", b as u8, i as f32 * STEP)), Event::Front(f) => areas.push(format!("{f:?}@{:.0}", i as f32 * STEP)), Event::Region(r) => areas.push(format!("{r:?}@{:.0}", i as f32 * STEP)), _ => {} } }
        if g.car.drifting && g.car.slip.abs() > 0.2 { slid += 1; }
        if (g.car.aim_v - was).abs() > 0.5 { jolts += 1; } was = g.car.aim_v;
        if i % 24 == 0 { trace += &format!("{:.0}{} ", g.car.slip * 57.3, if g.car.burn > 0.3 { "*" } else { "" }); }
        if g.car.switched { turns += 1; } worst = worst.max(g.car.slip.abs());
    }
    if std::env::var("TRACE").is_ok() { println!("{trace}"); }
    bad.dedup_by(|a, b| a.1 == b.1 && a.0 - b.0 < 0.5);
    println!("{} seed {seed}: planned in {took:.1}s, sliding {:.0}%, switches {turns}, widest {:.0} deg, jolts {jolts}, x{:.1} best x{:.1}, score {:.0}, clips {}, near {}, threaded {}, light {:.2}, s {:.0}, {areas:?}, bad {bad:?}", arg(1, "coast"), 100.0 * slid as f32 / p.len() as f32, worst * 57.3, g.mult, g.stats.best_mult, g.score + g.pending * g.mult, g.stats.clips, g.stats.near, g.stats.threaded, g.light, g.car.s);
}
