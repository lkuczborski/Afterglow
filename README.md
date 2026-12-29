# Afterglow

An endless drifting game for the browser. Slide to keep the sun up, link the next drift before the bar burns out, and the multiplier climbs. The road is built anew for every run, through coast, mountain pass, neon city and bridge.

![City](docs/city.jpg)

Written in Rust with its own engine on WebGPU. All sound and music is synthesised in code.

## Play

**[Play Afterglow in your browser](https://lkuczborski.github.io/Afterglow/)**, a 31 MB download. It needs a browser with WebGPU, such as a recent Chrome or Safari, and is best on a computer with a keyboard.

To build and run it yourself:

```sh
bash tools/build_web.sh                      # builds dist/
python3 -m http.server 8123 -d dist          # then open http://localhost:8123
```

| Key | |
|---|---|
| Up, Down, Left, Right | Drive, brake, steer |
| Space | Handbrake: tap to start a slide, hold to lock the rear wheels |
| Shift | Nitro |
| C | Camera view |
| P | Photo Mode |
| F | Full screen |
| R | Replay, after a run |
| M | Sound off or on |

## How it works

![One frame of the game, taken apart: direction, own colour, dark corners, finished picture](docs/primer/frame-layers.jpg)

Every picture is built up in layers like these, up to 60 times a second. The engine underneath is our own: a core that drives the world, a renderer that lights it and a sound part that plays it. The same engine runs in the browser and in the recorder on a Mac.

![Map of the project](docs/primer/map.svg)

The **[project primer](docs/primer.md)** explains the rest with diagrams: the technologies, what happens in one frame, the endless road, drifting and sound.

## Build

- Rust with the `wasm32-unknown-unknown` target
- `wasm-bindgen` command line tool, in the version `Cargo.lock` names
- `wasm-opt` from Binaryen (`FAST=1` skips it)

```sh
cargo test --release --workspace
```

Every change of `main` is tested, built and put online by [`.github/workflows/pages.yml`](.github/workflows/pages.yml).

Blender is only needed to rebuild the models. The finished packs are in `assets/`. The scans the plants, rocks and ground textures were made from are not in git; `bash tools/scans/fetch.sh` downloads them (185 MB).

## Folders

| | |
|---|---|
| `crates/core` | The game itself: car physics, road, scoring, replay. No platform code |
| `crates/audio` | Engines, tyres, weather and music |
| `crates/render` | The renderer and its shaders |
| `crates/web` | The thin layer between the engine and the page |
| `crates/shot` | Records films and stills without a window, and packs the files for the browser |
| `web` | The page: menus, meters, garage, replay, Photo Mode |
| `assets` | Finished model and texture packs |
| `tools` | Build scripts, Blender models, the list of source scans, diagrams, tools for recording and for checking speed, flicker and engine sound |
| `docs` | The [project primer](docs/primer.md) and pictures |

Two folders exist only on the original computer and are not in git: `media` (films and stills) and `attic` (old experiments).

`NEXT.md` holds the working notes and what is still to do.

## Credits

The plant, rock and surface scans listed in `tools/scans/files.txt` are from [Poly Haven](https://polyhaven.com) (CC0). Everything else, cars included, was modelled for this game.

## Licence

[MIT](LICENSE), for the code and for everything made for this game. The Poly Haven scans stay CC0.

![Coast](docs/coast.jpg)
![Bridge](docs/bridge.jpg)
