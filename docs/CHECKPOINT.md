# Checkpoint (2026-11-28)
Game: **Cheesemageddon** (Rust+Bevy 0.20, ~/src/fun/cheesemageddon, git initialised, 1 commit). Tracker: http://192.168.1.245:4795/ (server + tokens.mjs watcher running; per-agent tokens/cost + header totals; tracker source in ../game-factory/swarm, committed 9e6b01b).
User decisions: name Cheesemageddon; Rust+Bevy+Solari RT (raster fallback); NVIDIA + Windows 11 must work (docs/PLATFORMS.md; laptop test later); add Fatniss Colberdeen (inputs/Fatniss_Colberdeen.jpeg) as archer ally; user wants quality images SOON; "commit it" done.
State: all modules compile, `cargo test` 34 pass. flow.rs integrates levels (Desert->Bunker->City->Won), `--level X --shot out/x.png`. Runtime: previously B0001 query conflict (fixed in render/mod.rs); asset path fixed in main.rs; now DeviceLost in private Xvfb (DISPLAY=:2, MESA_VK_WSI_DEBUG=sw) -> agent gpu-debug (a1b4a0d61bee82ede) is fixing + taking screenshots of all 3 levels.
Pending agents: gpu-debug, fatniss-model (a2b2159cb71598047, Blender procedural glb with Idle/Run/Shoot).
TODO: view screenshots, fix visuals; wire InteractPrompt (jesse -> ui::InteractPrompt "Hold E to free Jesse"); reset GlobalAmbientLight on bunker exit; game-factory rust-bevy-fps template + LEARNINGS (B0001 query conflicts, WorldAssetRoot rename, shadow_maps_enabled, assets path, tracker pkill self-match); copy new tracker to sibling games optional.
Gotchas: never `pkill -f`/`pgrep -f` with patterns matching own command line (kills shell, exit 144); cargo target /datanapps/cargo-target/cheesemageddon.

## Queued after visuals + datacenter agents finish (user request)
1. cargo build + cargo test; final commit.
2. Create PUBLIC GitHub repo bsommers/cheesemageddon (user said public repo + public pages), push.
3. Run /documenation skill (full docs/: README, purpose, running, how-to, architecture, diagrams).
4. Full GitHub Pages site: post-apocalyptic theme, snazzy graphics, level screenshots (desert/bunker/datacenter/city/characters), characters, download/install links (GitHub release with Linux binary; Windows build instructions/binary if available), play instructions.
5. Push game-factory commit 0a3b57e (branch multilang) - user must push if classifier denies.
