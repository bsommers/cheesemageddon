# Cheesemageddon - architecture
Rust + Bevy 0.20 (wgpu/Vulkan). Photoreal = PBR + Solari ray-traced GI (opt-in, auto-fallback to SSAO/bloom/volumetric fog/AgX/TAA).
Contract: `src/core.rs` (states, components, messages, `LevelSpec`, `SpawnSet`). Flow: Boot -> Menu -> Playing(level Desert->Bunker->City) -> Won/Lost.
Modules (one plugin each): render/, audio.rs, ui/, flow.rs (integrator), levels/{desert,bunker,city}.rs, entities/{player,enemies,boss,jesse,cheese}.rs.
Level plugins build the world on `OnEnter(Playing)` in `SpawnSet::Level` (only if `LevelId` matches), tag all with `LevelEntity`, add `Solid` AABBs, fill `LevelSpec`. Entity plugins spawn in `SpawnSet::Entities` from `LevelSpec`.
Models: assets/models/{super_colby,perring_parkway_pete,jesse}.glb (Meshy rigged, animated). Colby = player (shown in HUD/portrait/intro, viewmodel arms+blaster), Pete = boss, Jesse = rescue target (animations: idle, outro, special, summon_intro). Pete anims: Running, Walking, Boxing_Practice. Colby anims: Running, Walking, _360_Power_Spin_Jump, Angry_Stomp, air_squat.
Textures: assets/textures/<biome>/<name>_{color,normal,rough}.jpg (CC0, fetched by tools/fetch_textures.mjs). Audio: assets/audio/*.wav (procedural, tools/gen_audio.py).
Win: rescue Jesse in each level (reach her, hold E / proximity, clear/outlast radiation) ; City ends with Pete boss fight. Controls: WASD, mouse, LMB fire, R reload, Shift sprint, Space jump, E interact, Esc pause, F1 toggle ray tracing.
CLI: `--rt` force ray tracing, `--no-rt`, `--level desert|bunker|city`, `--shot <png>` (autoscreenshot after 3s then exit), `--windowed`.
