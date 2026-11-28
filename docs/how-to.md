# How-to

## Take a screenshot (headless-ish)

`tools/shot.sh <level> <out.png> [flags]` runs the game in a private Xvfb. It unsets `WAYLAND_DISPLAY` (so winit uses X11), sets `MESA_VK_WSI_DEBUG=sw`, `WGPU_BACKEND=vulkan` and `BEVY_ASSET_ROOT`. Point it at a binary with `CHEESE_BIN`.

```sh
export CHEESE_BIN=/path/to/cheesemageddon
tools/shot.sh city out/pete.png --shot-target boss --shot-dist 7 --shot-h 1.8 --shot-lookh 1.4 --shot-nohud
tools/shot.sh datacenter out/dc.png --shot-pos 0,1.7,0 --shot-look 0,1.5,-20
```

These env vars are Linux/AMD specific and live only in the script. Output dir `out/` is git-ignored; curated images are in `docs/screens/`.

## Add a level

1. Add a variant to `LevelId` in `src/core.rs` (`ALL`, `next`, `title`).
2. Create `src/levels/<name>.rs` with a plugin. On `OnEnter(AppState::Playing)` in `SpawnSet::Level`, return early unless `*level` matches; build the world, tag everything `LevelEntity`, add `Solid` AABBs, fill `LevelSpec` (player spawn, Jesse, enemy and cheese spawns, radiation zones, optional boss).
3. Register the plugin in `src/main.rs`, map the CLI name in `src/flow.rs`, the menu key in `src/ui/menu.rs`, and a look preset / ambience in `src/render` and `src/audio.rs`.

## Textures, sky, audio, models

- Textures and HDRIs: `node tools/fetch_textures.mjs` (Poly Haven, CC0; see `assets/textures/MANIFEST.json`).
- Audio: `python3 tools/gen_audio.py` (numpy; writes `assets/audio/*.wav`).
- Fatniss: `tools/build_fatniss.py` (run with Blender headless) writes `assets/models/fatniss_colberdeen.glb`.
- Bigger reusable assets live in https://github.com/bsommers/cheesemageddon-assets .

## Swarm tracker

`tools/swarm-tracker/` holds `bin/track.mjs` (agents report progress), `bin/tokens.mjs` (reads Claude session logs to estimate tokens and cost into `.tracker/tokens.json`), `swarm-plan.mjs`/`swarm-next.mjs` and a dashboard (`dashboard/server.mjs`). Agent task prompts: `docs/swarm/`. Token figures are estimates from session logs and list prices.

## Add a unit test

Keep logic in pure functions (see tests in `src/entities/*.rs`) and run `cargo test`.
