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

## Ray tracing (`--rt`, Solari) on the dev box (AMD RX 7900 XTX, RADV Mesa 26.0.8, Vulkan)
- Works: `tools/shot.sh desert out/final_rt_1.png --rt --shot-nohud` runs without crash, log says `ray tracing ON` (RADV exposes ray-query + acceleration structures).
- Compared with raster: Solari gives sun/sky GI and soft contact lighting on the textured terrain, but most procedural meshes (rocks, cars, viewmodel, props) render as flat pale grey/untextured, so raster is clearly better today. Likely cause: those meshes lack the vertex attributes Solari needs (tangents) / use materials Solari ignores; terrain (which has them) is fine. Not root-caused. Raster stays the default; post-FX (DoF, CA, grain) still apply under RT but SSAO/TAA are replaced by Solari's denoiser.
- Capture: `out/final_rt_1.png`.

## Post-FX stack (src/render/mod.rs, vignette.rs)
Bloom, AgX, per-level ColorGrading (temperature/tint/shadow gamma/highlight gain via `post_tune`), Gaussian DepthOfField (fixed 9 m focus), subtle ChromaticAberration, built-in Vignette, CAS sharpening with TAA, motion blur, and a UI-layer animated film-grain overlay (`CHEESE_NOGRAIN`, `CHEESE_NOPOST`, `CHEESE_NODOF` disable). All portable wgpu, no vendor code. Bevy 0.20 has no built-in film grain, hence the overlay.
