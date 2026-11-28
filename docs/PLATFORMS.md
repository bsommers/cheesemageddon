# Platforms: AMD, NVIDIA, Windows 11
- Renderer is wgpu via Bevy: Vulkan on Linux, **DX12 or Vulkan on Windows** (do not force a backend in code; the `WGPU_BACKEND=vulkan` env var is only used for headless Linux screenshots).
- Default is plain raster PBR (SSAO, TAA, bloom, volumetric fog): works on any GPU incl. NVIDIA GTX/RTX and AMD.
- Ray tracing (`--rt`, F1 toggle) uses Bevy Solari and needs wgpu ray-query + acceleration-structure features: RTX 20-series and newer (recent drivers), RDNA2+. If the adapter lacks them the game logs a warning and stays raster (never panics). On NVIDIA/Windows try `--rt` with `WGPU_BACKEND=vulkan` first, then dx12.
- Never hard-code adapter names/indices; use `WGPU_ADAPTER_NAME` / `WGPU_POWER_PREF=high` to pick the dGPU on hybrid laptops.
- Windows build: `rustup default stable` (>= 1.95), MSVC build tools, `cargo build --release`; run from the repo folder (assets/ is found next to Cargo.toml or in cwd). No Linux-only deps are used (audio = rodio via Bevy, gamepads = gilrs).
- Laptop test checklist: `cargo run --release -- --level desert`, then `--level bunker`, `--level city`, then add `--rt`; report GPU name from the first log line (`AdapterInfo`), fps, any `ERROR bevy_render`.
