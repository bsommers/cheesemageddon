# Running Cheesemageddon

## Requirements

- Rust >= 1.95 (pinned by `rust-toolchain.toml`), edition 2024.
- GPU with Vulkan (Linux) or DX12/Vulkan (Windows).
- Linux build packages (Debian/Ubuntu): `build-essential pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libx11-dev`.
- ~1 GB disk for the target dir. Put it off tmpfs: `export CARGO_TARGET_DIR=/path/with/space`.

## Build and run

```sh
cargo run --release
```

The menu starts; press **1-5** to pick a level (Desert, Bunker, Datacenter, City, Volcano), **Enter** to start, **Q** to quit. The first release build is slow (Bevy).

### Asset location

`assets/` is used from the current directory if present, otherwise from the compile-time repo path (`asset_root()` in `src/main.rs`). Bevy's own `BEVY_ASSET_ROOT` variable also relocates assets. When running the release tarball, run from the extracted folder.

## CLI flags

| Flag | Effect |
|---|---|
| `--level desert\|bunker\|datacenter\|city\|volcano` | skip the menu and start that level (default desert) |
| `--rt` | request Solari ray tracing (adds the required wgpu features at startup) |
| `--no-rt` | force raster even if `--rt` is given |
| `--shot <png>` | auto-screenshot after a delay then exit (QA tool) |
| `--shot-wait <s>` | seconds before the screenshot |
| `--shot-pos x,y,z --shot-look x,y,z` | free camera position and target |
| `--shot-target jesse\|boss\|enemy\|fatniss` | orbit-style camera on an entity; tune with `--shot-dist --shot-side --shot-h --shot-lookh --shot-fov --shot-index` |
| `--shot-nohud` | hide the HUD in the screenshot |

Debug env toggles: `CHEESE_NOVOL`, `CHEESE_NOSSAO`, `CHEESE_NOTAA`, `CHEESE_NOMB`, `CHEESE_NOBLOOM`, `CHEESE_NOSHADOW`, `CHEESE_AMB=<brightness>`.

## Controls

W/A/S/D move, mouse look, Shift sprint, Space jump, Left mouse fire, R reload, hold E to free Jesse, F1 toggle ray tracing, Esc pause. Lost screen: R retry, Esc menu. Won screen: Enter or Space.

## Ray tracing (Solari)

**Experimental and currently renders incorrectly (v0.1.3); do not rely on it.** Bevy's Solari is meant to render ray-traced lighting. It requires the wgpu ray-query and acceleration-structure features: NVIDIA RTX 20-series and newer, AMD RDNA2 and newer (recent drivers). Start with `--rt`, or press **F1** in game. If the adapter lacks the features the game logs a warning and stays on raster (SSAO, TAA, bloom, volumetric fog); it should not panic. The default is raster.

## NVIDIA and Windows 11

Status: **not yet tested on Windows or on NVIDIA hardware.** The code uses no Linux-only dependencies (audio via Bevy/rodio, gamepad via gilrs), and does not force a graphics backend, so it is expected to build with the MSVC toolchain:

```powershell
rustup default stable
cargo build --release
.\target\release\cheesemageddon.exe --level desert
```

Run from the repo folder so `assets/` is found. Suggested checklist: run each level, then add `--rt`; report the adapter name from the first log line, fps, and any `ERROR bevy_render`. On hybrid laptops pick the dGPU with `WGPU_ADAPTER_NAME` or `WGPU_POWER_PREF=high`; try `WGPU_BACKEND=vulkan` then `dx12`. Details: [PLATFORMS.md](PLATFORMS.md).

## Release tarball (Linux x86_64)

Download from https://github.com/bsommers/cheesemageddon/releases , then:

```sh
tar xzf cheesemageddon-v0.1.3-linux-x86_64.tar.gz
cd cheesemageddon-v0.1.3-linux-x86_64
./cheesemageddon --level desert
```

Windows binaries are not published; build from source.

## Tests

`cargo test` runs unit tests of pure logic (movement, AI, boss phases, etc.).
