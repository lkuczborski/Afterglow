# Where this stands (28 Dec 2026)

The six new cars, the new traffic, the new sound, the new sky, sun rays and golden hour are all in the browser game (`dist`).
Folders: see `README.md`. `media/` (clips, stills, art proposals) and `attic/` (one-off checking scripts, old models) stay out of git. So do the scans: `bash tools/scans/fetch.sh` downloads what is missing.
Build: `bash tools/build_web.sh`; tests: `cargo test --release --workspace` (44).

## Speed, 26 Dec (branch `perf/sixty`)
Real browsers, Ultra, Auto sharpness (Safari 2654x1490, Chrome 3024x1694): 60 frames in menu, garage, coast and city, at most 0.3 % late; sharpness garage .77-1.0,
coast .59-.88, city .67. Before: Auto sat at .39-.45 in both browsers, and the menu ran at 37.
- Auto was steered by the time until the browser reported a frame done, 5-7 ms too long. Now by the chip's own clock (`Meter` in `gpu.rs`; every frame has its own pair of
  stamps, read three frames later: copied in the same frame, the last stamp is not there yet). Natively it matches the distance between frames to 0.05 ms. `pace.rs`: AIM 12.4, ROOM 13.4.
- Full sharpness 3024x1722: rainy city 28.5 -> about 22 ms; garage 32 -> 19. From: light shader built twice, with and without flame (`FIRE`), glowing spots worked out once
  (`flame.wgsl`), sky drawn on its own, half-size depth and directions shared (`half.wgsl`), fog at quarter size (`fog_at`, `mist.wgsl`), background blur of menu and
  garage at half size and without samples that cannot count (`defocus`), no sky painting in the garage.
- Drive: 510 ms of standing still -> one frame of about 45. `Next` in `crates/web/src/lib.rs` lays out the next run during menu and end screen. Restarting in the middle of a run has nothing prepared.
- `even` in `game.js`: Safari tells the time in whole milliseconds; the game moves by the display's beat instead.
- Pictures against the older build: 0.01-0.27 of 255 on average, trembling in motion the same or a little less in eight scenes.
- Safari refuses `a >> 1u & 1` without brackets, the parser in our tests does not: test `shifts_have_brackets`.
- Tools in `tools/speed`: `serve.py` + `run.sh safari|chrome "plan=garage,run,city&secs=10"` (the real page times itself), `ab.py` (shader variants in turns, skips moments when
  other programs use the chip), `same.sh` (same frames, two builds), `tremble.py` (films by `tools/flicker/flk.sh`).

Second round, resolution **Full** (the first round had only measured Auto; the owner saw 47 on Full). Safari 2654x1490, Ultra, bot at the wheel, medians of the chip's clock:
city 18.4 -> 13.8 ms, pass 14.8, coast 12.0, bridge 11.2, garage 11.9; 60 in all of them, at most 0.4 % late. Full really drawn at 1.0: city 67-90 % of the time, pass 90 %, others always. Chrome (3024x1694): city 59.7, at 1.0 for 40 % of the time; pass 60, 86 %.
- Helper pictures (reflections, haze, soft shade) no longer grow with the picture: step `k` 2, 2.5 or 3 by megapixels (`small_step`, `big()` in `common.wgsl`). Env `SMALL` forces it; the recorder uses 2 except with `BENCH`.
- Blur chains of sky and car reflections in one compute pass each (`conv`, `convcube`); reflections on damp road smoothed once per small pixel (`damp.wgsl`); drops and rain threads at half size (`glass_` in `post.wgsl`).
- Far shadow map every eighth frame, its soft edge follows the car (`sky_b.w`, `small.w`); trees sorted towards the sun. Do NOT cull casters that stand nearer the sun than the map reaches: they still shade (tried; the hill's shadow went).
- `Pacer::sharp` for Full: down to .67 at most and only when late, back up by trying, because an idle chip slows its clock and looks busy at every size. The page passes on gaps of 100 ms at most, so loading is recognised from 90.
- Without use: 16-bit arithmetic (0), a light shader per material (-0.2), fewer blur samples (more grain), half of the pixels lit (-1.9 but may flicker).
- Pictures against round one: 0.2-0.7 of 255 on average, trembling equal in seven scenes. `try.py` measures shader variants, `even.sh` the spread over frames.
- Left: 0.2-0.4 s standing still when a stage starts, once a single 80 ms gap in the city; cause unknown.

## Full screen, 29 Dec (branch `feature/full-screen`)
F anywhere, the button in the corner of the menu, `Full` next to `View` and `Photo` on touch screens. The whole page goes full screen, so meters and menus come along. Escape leaves full screen first and does not close the garage or Photo Mode with it.
iPhone: Safari lets only video fill the screen, so the buttons hide and the menu says to add the page to the Home Screen; `web/app.webmanifest` makes it open without browser bars.
Check: `node tools/pagecam/full.mjs OUT_DIR` (dist served on 8123).

## Launch check, 29 Dec (branch `fix/launch-check`)
- Phones: start on Low (tablets Medium), meters at least .76 of full size on touch screens, menus keep clear of the notch. Nitro could not be pressed at all: `#hud` lets touches through and `#nos` had inherited it.
- WebGPU is asked for before anything is downloaded; without it `cannot()` says where the game runs. The iOS Simulator has no WebGPU, so it is good for testing exactly that page and nothing else.
- When the browser takes the graphics chip away (`App::lost`) the page reloads, once in 30 s at most. Tested by destroying the device.
- Link preview: tags in `index.html`, `web/share.jpg` (still 76). The addresses in the tags are absolute: change them if the game gets a domain of its own.
- Not tried on a real phone yet: frame rate, heat, sound.

## Smaller download, 26 Dec (branch `perf/download`)
- `dist` 78 -> 31 MB, bit for bit the same after unpacking. `tools/build_web.sh` zips everything big (`crates/shot/src/bin/squeeze.rs`, which checks each file); models are first put in order by `crates/render/src/pack.rs`. `assets/` and the recorder keep the plain files.
- In the page: `web/unzip.js` (`DecompressionStream`). Until Drive can be pressed, 50 Mbit/s: Safari 14.7 -> 6.4 s, Chrome 14.8 -> 6.5 s; from the own disk 1.0-1.2 s both before and after. Measured with `tools/speed/load.py DIST PORT MBIT`.
- Half of what is left is `tex.agt` (16.4 MB of photos, already coded tightly). Smaller only with visible or invisible loss, or by loading some of it later. Guessing corners from their neighbours would save about 2 % more.
- Plan: GitHub Pages once the repository is public; a fresh public repository would keep the owner's address out of the history (undecided).

## Done on 24 Dec
- Cars and traffic exported and in the game (`bash tools/build_cars.sh`), studio pictures in `media/stills/studio`.
- Sound: four stick-slip tyres (`crates/audio/src/tyre.rs`), engines with more lows and mids. Judged by measurement only; needs the owner's ears.
- Sky: two whole cloud pictures dissolve into each other while drifting (`shaders/clouds.wgsl`, `sky.wgsl`, `Deck` in `crates/render/src/lib.rs`);
  before, one picture was repainted strip by strip, which looked like a slide moving across.
- Sun rays: half-resolution light volume with a depth-aware blur (`mist.wgsl`, `fog` in `screen.wgsl`), strength from `Look.beam`.
- Golden hour: `Game::golden` in `crates/core/src/game.rs`. 20 s on open road under a clear sky, first after 16 s, then 65 s apart; drifting pays 1.5x; event 38.
- Speed at 3024x1722 Ultra, sharpness .67, constant smoke: medians 12.0-14.3 ms, 95 % under 16.4 ms, worst single frame 17.8 ms.

## Done later on 24 Dec (clip 19, stills 52-61)
- Rays come only through real gaps: the hills now cast shadow into the air too (`HILL` map, `hill1` in `screen.wgsl`); few steps at night.
- Distance models rebuilt (`lod.py` overflow), so nothing changes shape on approach. Glow (`post.wgsl`, 4th channel) and film lens flare (`flare0-2`).
- City puddles: `crates/core/src/puddle.rs` and the identical `pool_at` in `scene.wgsl`; change both together. `Fx::wash` splashes; no sound of its own (the owner found it artificial). Driving is unaffected.
- Rain on paint and glass: `rained` in `scene.wgsl`, also in `pane.wgsl`. Flying drops and sheets: kinds 6 and 7 in `fx.wgsl`.
- Fireworks wait for dark.
- `STILL=1 WARM=80` for photo stills: stops the world for the last 40 frames, otherwise the road shows straight-edged blocks.
- Real page, 3024x1722 Ultra: coast sharpness .67, no late frames; rainy city holds 60 by drawing at .52 (Auto). The older engine measured within 0.3 ms there.
- Page query: `stage` and `q` are numbers (`stage=2` is the city).

## Flicker and puddles, 24 Dec (clip 20: before, after, close-up)
Causes found and fixed, all in `post.wgsl` unless noted:
- The anti-aliasing took the sub-pixel shift with the wrong sign, so every frame landed a little off. `J = -jitter` is right (a frozen scene must stand still).
- Motion blur took 9 samples however long it was: a mesh pattern that changed every frame on all that passes fast. Now 9 to 28 by length.
- Overhead wires and poles lent their movement to the signs behind them; a pixel now remembers which of the two it belongs to (`away`).
- Lines thinner than a pixel were forgotten whenever a frame missed them (`ridge`). History is kept by surface depth (`trust`) and by how much of the
  light is the surface's own rather than mirrored (`own`, alpha of the lit picture from `light.wgsl`).
- Every change of sharpness by Auto wiped the gathered picture; it is handed over now (`targets(.., old)`, `carry` in `lib.rs`).
- Frozen scenes tremble 2.3-3 times less. In motion the measured gain is smaller (0-13 % by area, bridge none) before the blur fix.
- Cost: about 0.5 ms of graphics time. City .52, bridge .52, coast .67 with moments at .52; no late frames.
- Road checked on its own (`flr.py`, `star.py` frozen, `pul.py` frame by frame): dry asphalt and lane lines are steady, only softer than the clean reference.
  Damp asphalt was not: its wide reflections were sparsely sampled and showed as crawling streaks. `light.wgsl` now shares what the neighbours found (puddles stay
  sharp), `resolve.wgsl` keeps a little more history (28 instead of 20). Rain, road only: 1.88 -> 1.66. Cost about 0.1-0.2 ms.
- `pace.rs`: Auto could get stuck at .39 after one hiccup, because an idle chip lowers its clock and reports ~13 ms at any size. Below .50 it may now climb
  into 14.6 ms (test `comes_back_after_a_hiccup`).
- Puddles: two free-scattered layers (long pools, gutter pools, small patches), clusters and dry stretches; test `pools_show_no_pattern`.
- Tools (in `tools/flicker`; films land in `target/flicker`; the .py ones need numpy, Blender's own Python has it; scenes in `scenes.txt`, `now` = the game's shaders): `truth.sh SHADERS scenes` clean reference (HALF=1), `flk.sh BIN TAG scale` films, `flm.py REF scene tags` scores,
  `sta.py` frozen scenes (STILL=1 W=70), `seq.sh` consecutive frames enlarged, `mk.sh` shader variants, `HOP=.52` changes sharpness in mid-film.

## Lake, neon and wet asphalt, evening of 24 Dec
- Lake and bay flashed darker in single frames: ambient occlusion (`ao` in `screen.wgsl`) took distant flat water for a crevice through rounding. Water is
  skipped, and the pixel's own position is computed exactly like its neighbours'. Bay: average jump 1.99 -> 0.06 brightness levels. The clean reference flashed too,
  so comparing against it hid the fault: look at plain brightness over time as well (`lum.py`).
- Neon tubes are 4-6 cm thick, thinner than a pixel from afar, and broke into crawling dashes. `tubes` in `lib.rs` marks every straight one with its centre line when the
  models load; `vs` in `scene.wgsl` keeps it about a pixel wide and dims it to match. The intended stutter of some signs is gone.
- Wet slopes sparkled: ground and rock get rougher where the bumps vary inside a pixel, and wet soil shines less.
- Asphalt: crushed stone drawn by `tools/blender/stones.py` (surface layer 12 of `tex.agt`; run it again after `textures.py`), tar joints, drier wheel tracks, damp patches.
  On wet road the even surface carries the traced reflection; each stone's lean travels in normal.z and material.z (road only!) and bends the lookup in `light.wgsl`
  (`STONE`, `SPREAD`). Puddles unchanged.
- Single stones are smaller than a pixel at driving sharpness, so the wet look at speed comes from bigger things: water in blots with crisp outlines (`film`, `damp`),
  coarse `grit` that fades out near the lens, cracks, straight-edged repairs with a sealed rim (`mend`, `rim`) and iron covers in the city. Always judge the road in a
  driving frame at `SCALE=.52`, not only in a still.
- Tail lamps used to throw a hard-edged, far too strong red patch on the road and walls when braking; now a soft lobe (`light.wgsl`).
- Motion blur halved (`SHUTTER` .24, `MAXB` 14): it had smeared the road. Lens blur in front of the car is weaker in photo views.
- `Renderer.keep`: the kept frame of a still gets a finer lens blur, otherwise 8K stills show repeated outlines.
- Browser, about 5.2 million pixels, Ultra, rainy city: usual frame 16.6 ms, slowest 1 in 1,000 about 21 ms, sharpness .67.
- `WEATHER=rain ./target/release/ace city 34 9 5 420 out.plan` plans a drive for forced rain (rain costs grip). City drive film: plan `city-9-rain-nocturne.plan`, light held at .19.
- Raindrops nearer than 5 m fade out (`fx.rs`): through a long lens they became thick rods.
- Clip 20 was filmed before all of this.

## Garage and trailer, night of 24 Dec (stills 80-85, clip 24)
- Glow: from a low side camera very bright shop signs right behind the car veil its roof (seen while filming, violet car at 16.2 s; shot moved). Possible later: let the glow count less over near surfaces.
- Garage: menu -> Garage. All six cars stand in one hall; arrows or buttons change car, six paints each, drag turns, wheel zooms, Up/Space revs, Enter drives. Hall in `crates/core/src/garage.rs`,
  screen in `crates/render/src/garage.rs` and `web/garage.js`, paints and figures in `crates/core/src/meta.rs`. Every car is open for now; unlocking them comes with missions.
- Fixed while filming: the car's height followed the road with a delay, so it hovered about 10 cm going downhill and sank going uphill. It now stands exactly on the road (test `tyres_stay_on_the_road`),
  and the shade under body and tyres follows the slope (`car_up` in the frame data, `tread` in `light.wgsl`, applied to all light).
- Fixed too: every 640 m the last two metres of a road piece showed the whole surface pattern as a striped smear (road, barriers, tunnel walls), and the distant road had an 8 m gap there (`along` in `world.rs`, checked in `world_streams`).
- Trailer: `WORK=folder SHOT=target/release/afterglow-shot tools/trailer.py film draft|4k [bars...]`, then `cut draft|4k OUT.mp4`, `sheet draft OUT.jpg`. The shot list in that file is the whole edit: every shot starts on a bar.
  Plans in `tools/runs/trailer`, lettering in `titles` there. The music comes from `target/release/score` (energy per bar). `target/release/bores 40 1300` lists roads with a tunnel.
- Film cameras of the recorder: `CAM=rig:|body:|drone:|post:` (see `crates/render/src/film.rs`), `SLOW=a>b`, `HALL=` and `LIT=` for the garage, `QUIET=1` car sound only, `KEEPWAV=1`.

- Second trailer, 26 Dec (clip 26, 49 bars, 66 s): `tools/trailer2.py`, same commands plus `ui draft|4k [garage replay photo]` (films the real page through `tools/pagecam/scenes.mjs`: one at a time and nothing else
  running, game on 8123; two windowless Chromes at once stall) and `words draft` (captions, `tools/pagecam/letters.mjs`). New kinds of shot: `view:0..3` (the player's own view with meters), `page:`, `photo:` (finished photos
  `WORK/photos/p0..3.jpg`, made with `trailer2.py prints 4k` while `recv.py` listens), `strike` in the last field for lightning. Plans and lettering in `tools/runs/trailer2`. `cut` needs a Python with numpy (Blender's).
- Its second cut (clip 28) after the user's notes. Close shots were soft: the driving lens blurred everything nearer than 3.6 m, the car too. `drive_c` in `post.wgsl` now starts in front of the car's nearest
  corner, and a film camera beside or near the car gets no speed streaks (`rush` in `Stage::tick`). `Renderer.film` (recorder only) takes 40 samples for soft shadows: their edge was grainy on paint.
  Cameras: more chase and high ones, only a few low; `seat:0..3` films the player's view without meters.
- Third cut (clip 29, 53 bars, 72 s): new intro of 8 bars in place of the bridge, `INTRO` and `orbit()` in `trailer2.py`. One camera bolted to Nocturne (`body:`) goes once around it, from the nose through the neon gate in
  slow motion to the tail lights, while the world changes on the beat; nitro, then the name over the neon street. All later shots keep their old bar numbers in the list, `LATE=4` moves them. The intro has its own
  stretch of the score (`INTRO_MUSIC`, joined on the bar line in `score()`), so the name falls on the drop, plus two deep hits. Captions take a fourth value: how far above the middle they stand.
- Raw run with Nocturne (clip 27, 83 s, one take): plan `tools/runs/coast-31-nocturne.plan`, `EVENTS=1 HUD=both ... coast 4 83 3840x2160 31 - - 5`.
- Seen at 4K, open: on Nocturne the groove between front bumper and wing has a small jagged edge (left front, garage view), in the model itself.

## Camera views, replay and Photo Mode, 25 Dec (stills 86-93, clip 25)
- Views: C or Settings -> Camera (Chase, Low, High, Bonnet; stored as `gfx.v`), `Seat` in `crates/render/src/look.rs`, page method `seat`.
- Replay: every run is a `Tape` (`crates/core/src/replay.rs`: start values and one input per 1/120 s) and is driven again exactly. `show.rs` picks the best takes (`reel`), `film.rs`
  is the camera work shared with the trailer, `web/replay.js` the screen. R or the button after a run; P stops it for a photo.
- Photo Mode: `web/photo.js` (panel, frames, lettering, films, saving) and `crates/render/src/photo.rs` (camera, lens, shutter, scene switches). P from anywhere, also from the title, garage and replay.
  The run is untouched by it: afterwards every value is the same to the last digit. "Moment" drives the tape again up to 8 s back.
- A photo gathers up to 60 finished frames; any change starts over, after 160 quiet frames nothing is drawn any more. Saving: up to 3840 on the long side.
- Rain between lens and car is left out in photos (`clear`): the shutter smeared single drops into flat patches. Ready angles look over the wall where the road leaves no room.
- Recorder: `VIEW=0..3`, `REPLAY=seconds ONLY=n VERBOSE=1`, `SHOOT="angle=0,lens=85,stop=1.4"`.
- `tools/pagecam`: the real page in a private windowless Chrome (`hc.mjs` opens it, `f.mjs` takes pictures, `demo.mjs` films the panel; start `recv.py FOLDER` first). One at a time; about 250 frames a second at 1512x860.

## Driver, 26 Dec (stills 94-96)
- Model: `tools/blender/d*.py`, built by `bash tools/build_driver.sh` (about 40 s; `sim` also sews the suit and shapes the hands again). `dbody.py` holds the measured body and
  the sitting pose, `dsuit.py` the cloth, `dhand.py` gloves round the rim, `dhelm.py` the helmet, `dparts.py` belts, neck brace, boots and wheel, `dpaint.py` colours, `driver.py` baking.
- Results: `assets/driver.agp` (full, light, and the steering wheel of each) and surface layers 13-15 of `tex.agt` (`dtex.py`; run it again after `textures.py`).
- Seats are part of the cars (`dseat.py`). `build_cars.sh` prints a `HIP` line per car into `target/cars/logN.txt`: copy changed values into `SEAT` in `crates/render/src/driver.rs`.
- Movement: `driver.rs`, worked out every frame. Arms follow the wheel, the head turns towards where the car is going, the body leans; in the garage the driver looks at the camera.
  Eleven bones per driver sit behind the moving things in the same buffer (`DYN`); material 25 in `scene.wgsl`. Stripes take the paint's colour (`CarSpec::accent`).
- Windows: slanted glass used to darken far too much (`pane.wgsl`); it now follows how glass bends light, so cabins are visible from outside by day.
- The passenger seat has cushions and a harness (`dress` in `dseat.py`). The end of the glove's cuff follows the forearm, not the hand, so it stays in the sleeve.
- Every finger has measured bone lengths (`REAL` in `dhand.py`, X-rays of 66 adults); never stretch one to make it reach. Fingertips level with a spoke rest behind it.
- The thumb is laid on the rim by `reach` in `dhand.py`; the rim is a circle there, not a straight bar.
- Dashboard and cowl start beyond everything the hands sweep over the whole turn of the wheel (`furniture` and `SWEEP` in `cars.py`). If the hand, wheel or seat changes, measure `SWEEP` again.
- Judge a hand in bare clay from all sides, not only painted: rounded shapes that overlap add thickness and make lumps (that was the bump at the index knuckle).
- Blocky squares in dappled sun on paint came from `shade.wgsl`: it now also tests the very spot, not only its surroundings.
- Cost at 1080p Ultra: 0.1-0.3 ms a frame. Recorder: `HALL=` takes three more numbers that shift the aim (forward, up, right).

## The renderer, taken apart, 28 Dec (clip 30)
- One ride (coast seed 31, Nocturne, `tools/runs/layers/ride.plan`, from 52.9 s) filmed once per step of the picture and slid over each other; `tools/layers.py` is the whole edit (header has the commands):
  `scout`, `film draft|4k`, `words`, `sound` (Blender's Python), `cut draft|4k OUT.mp4`. After changing `AT`, `STOPS` or the plan run `scout` again: it also stores the exposure of every frame.
- Recorder: `LAYER=20` triangles, 21 distance, 22 direction, 23 colour, 24 material; light added up: 30 sun, 31 sky and bounce, 32 lamps and neon, 33 reflections, 34 air. Shader lines starting with `//%` do this and are
  comments in the browser. 30 and 31 are shown 2.3 times brighter than they are in the finished picture. `LIGHT=file` keeps exposure the same in every layer, `SPAN=a,b` draws only those seconds of a run.
- `CAM='way:second,angle,height,distance,lens,aim up,aim sideways|...'` flies a camera around the car. `AFTER=run.plan,85 ace ...` continues an earlier run from second 85.
- `target/release/layers` lays films over each other as sheets on the graphics chip (slides, the 3D pile); `FROM=` / `TO=` make only a part.

## Small things left
Seen in close photos: the mirrored outline on a bonnet can have a slightly serrated edge (still 88).
AE86-type front corner and rough edge of its front arch: creased paint under the smoked corner lens; `media/clips/18` was filmed before the RX-type's plate and AE86-type's headlamps were fixed (neither car is in it);
A80 indicator lens plain; S15 wheel fold slightly rough and plate bay hard to see; R34 step at the rear lower bar and rough fold line at the front bumper corner;
truck windscreen wavy; stretched barrier texture on the coast at about 6 s; stills 36-40, 45, 50 and 51 show the older light.

## Not started
Stages, daily run, unlocks, missions, difficulty tuning, notes for porting to the App Store, smaller download, optional HDR output.

## Tools for films and stills
- Plan a clean drive: `./target/release/ace pass 58 22 5 420 out.plan` (about 15 s; must report `bad []`). `ace scan 46 60` lists routes with their weather and golden hour.
- Film: `EVENTS=1 HUD=both PLAN=tools/runs/pass-22-nocturne.plan RATE=70M SCALE=1 WARM=40 LEAD=5 ./target/release/afterglow-shot media/clips/NAME.mp4 pass 10.5 40 3840x2160 22 - - 5`.
- `st8.sh`: stills drawn at 8K and scaled to 4K; `scout2.sh`: sheets of candidates; `duo.sh`: contact sheet; `fl.sh`, `sp.sh`: speed; `skyt.sh`: sky over time;
  `st2.sh` + `studio2.py`: studio pictures; `page.mjs`, `fps2.mjs`: the real page (`q` quality, `stage` area, `s` SHARPNESS and `w` WIDTH, not seed or world).
- A plan is only good for the rules it was made with: plan again after changing physics, score or traffic.

## Tools for engine sound
In `tools/engines`; results land in `target/engines`. `data/` holds measurements of real engines (strength of each half order by revs and load), no recordings.
- `fit.py`, then `voices.py`: rewrite `crates/audio/src/voices.rs` from the measurements (gives exactly the present file). Both need numpy.
- `mix.sh CAR AREA`: loudness of car, music and both; `play.sh`: every engine alone; `ty.sh`: tyres alone; `run.sh CAR AREA SECS`: a run without music.
- `cmp.py`: the game's engines against the real ones; first measure the sound files from `play.sh` with `snd.html` and `recv.py` (as `syn_0`..`syn_5`).

## Tools for checking cars
`attic/carcheck/scripts` is a copy of the temporary folder's scripts; the `S=` line in each still names that folder.
If that folder is gone, copy the scripts to a new one, change `S`, and link `g` there to the project folder.
- `zm.sh <cars>`: rear close-ups in dark grey through the photo cameras; `cr.sh "<car> <view> <x,y,w>"`: very close; `qv.sh "<rear|front|>" <views> <cars>`; `pv.sh all <cars>`.
- `fs.sh` (all six: front, side, rear at full quality; `CARS=1` for one), `fronts.sh` (quick front close-ups), `cl.sh "<car> <view> <x,y,w>"` (one crop per car and view at a time).
- Side by side with the photos: serve `ref` with `python3 -m http.server 8177 --bind 127.0.0.1`, open `pv.html?k=jzx&v=rear,side`, `p6.html?a=jzx:rear:77,358,870;s15:rear:166,384,896`.
- Do NOT rerun `w1.py`-`w37.py` (one-off edits, all applied), `go.sh` or `cars_all.sh`.
