# Platforms: AMD, NVIDIA, Windows 11
- Renderer is wgpu via Bevy: Vulkan on Linux, **DX12 or Vulkan on Windows** (do not force a backend in code; the `WGPU_BACKEND=vulkan` env var is only used for headless Linux screenshots).
- Default is plain raster PBR (SSAO, TAA, bloom, volumetric fog): works on any GPU incl. NVIDIA GTX/RTX and AMD.
- Ray tracing (`--rt`, F1 toggle) uses Bevy Solari and needs wgpu ray-query + acceleration-structure features: RTX 20-series and newer (recent drivers), RDNA2+. If the adapter lacks them the game logs a warning and stays raster (never panics). On NVIDIA/Windows try `--rt` with `WGPU_BACKEND=vulkan` first, then dx12.
- Never hard-code adapter names/indices; use `WGPU_ADAPTER_NAME` / `WGPU_POWER_PREF=high` to pick the dGPU on hybrid laptops.
- Windows build: `rustup default stable` (>= 1.95), MSVC build tools, `cargo build --release`; run from the repo folder (assets/ is found next to Cargo.toml or in cwd). No Linux-only deps are used (audio = rodio via Bevy, gamepads = gilrs).
- Laptop test checklist: `cargo run --release -- --level desert`, then `--level bunker`, `--level city`, then add `--rt`; report GPU name from the first log line (`AdapterInfo`), fps, any `ERROR bevy_render`.

## Headless screenshots (`tools/shot.sh <desert|bunker|city> out.png`)
- Root cause of the `DeviceLost` / "Surface is not configured" crash under Xvfb: the desktop session exported `WAYLAND_DISPLAY`, so winit created a Wayland surface that could not present on the private X server. Fix: `env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11` (winit then uses X11). Xvfb has no DRI3, so `MESA_VK_WSI_DEBUG=sw` is needed too (RADV renders on the GPU, presents by CPU copy). These env vars live only in `tools/shot.sh`, never in game code.
- The script also sets `BEVY_ASSET_ROOT` to the repo (otherwise assets/ is looked up next to the binary in target/ and textures/models/audio are missing).
- Bevy needs the `wav` feature for assets/audio/*.wav (Cargo.toml); without it audio decode panics.
- Debug toggles (env): `CHEESE_NOVOL`, `CHEESE_NOSSAO`, `CHEESE_NOTAA`, `CHEESE_NOMB`, `CHEESE_NOBLOOM`, `CHEESE_NOSHADOW`, `CHEESE_AMB=<brightness>`.
