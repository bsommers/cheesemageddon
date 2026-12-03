# Checkpoint (2026-11-28)
Game: **Cheesemageddon** (Rust+Bevy 0.20). Repo PUBLIC: https://github.com/bsommers/cheesemageddon (master). Pages: https://bsommers.github.io/cheesemageddon/ . Release v0.1.0 (Linux only, pre-release). Asset lib: https://github.com/bsommers/cheesemageddon-assets . Tracker: http://192.168.1.245:4795/ (swarm in ../game-factory/swarm).
Levels: Desert, Bunker, Datacenter (4th, added), City. Characters: Colby, Jesse, Pete, Fatniss (ally archer; glb built). 46 tests pass.
Rules from user: always backport reusable tools/learnings to ../game-factory (memory feedback-update-game-factory); NVIDIA/Windows 11 must work (untested); no AMD-specific code; temp/build on /datanapps; never pkill -f.
Screenshots: `tools/shot.sh <level> out/x.png [--shot-target jesse|boss|enemy|fatniss ...]` (unsets WAYLAND_DISPLAY: root cause of DeviceLost).
TODO: photoreal polish (desert too orange, bunker murky red, city windows regular/no smoke, rocks low-poly, no DoF/grain, Jesse the cat not visible in cage, datacenter emissives vs new glow() helper); InteractPrompt wiring; reset GlobalAmbientLight on bunker exit; Windows laptop test + Windows release build; push game-factory commit 0a3b57e (branch multilang; user must push if classifier denies) and fix its DeviceLost note (now resolved: Wayland); update docs/site as visuals improve.

## Update after photoreal round 2 (HEAD c37a195)
Done: 4-agent pass (desert/bunker+datacenter/city+characters/postfx). Bunker best; city better but flat asphalt, boxy cars, thin fire/smoke; desert still orange/washed; datacenter grainy/dark; Jesse now visible in cage; Pete 3.8m; fur-shell rats. `--rt` renders broken (out/final_rt_1.png) -> experimental.
Open: Pete hit sphere in src/entities/player.rs still sized for 2.4m; ground materials; perf unmeasured; Windows/NVIDIA untested. Agent a96e1f1053d38b1b9 is updating Pages/docs and publishing release v0.1.1 (relay URLs when done).
game-factory commits 0a3b57e, 16cb05e unpushed (user must `git push` there). Tracker restart: TRACKER_PORT=4795 TRACKER_HOST=0.0.0.0 setsid nohup node tools/swarm-tracker/dashboard/server.mjs

## Update: desert/city realism pass (assets2)
Desert now uses Poly Haven `goegap` (CC0, clear midday 2k HDRI, sun taken from the sky); city uses `german_town_street` HDRI. New CC0 PBR sets (desert: sand_gravel, mud_cracked, rock_dry; city: asphalt_cracked2, sidewalk_slabs, facade_precast, facade_plaster, brick_worn), ~25 MB added; see assets/textures/INDEX.md. `tools/fetch_textures.mjs` is now idempotent (`--force`, `--only <biome|biome/name>`, per-sky `res`). Known: far desert hills show contour banding (planar UVs stretch on steep slopes); city lighting only marginally changed by the new HDRI. Shots: out/final3_{desert,city}_{1..4}.png.

## Update (visual pass 3 + 5th level)
Done: desert neutral grade + clear-sky HDRI (goegap) + PBR sand/mud/rock; city cars/windows/fire/smoke + asphalt/sidewalk/facade PBR + daytime HDRI; Pete hit sphere fixed (3.8m); InteractPrompt wired for Jesse; tracker agent map updated.
NEW level 5 (finale): **Mouldor: Mount Cheddoom** (LevelId::Volcano, `--level volcano`, src/levels/volcano{,_gfx}.rs). Molten cheese rivers/craters damage player, pepper rain, Saurind's tower/eye, procedural fire sky (tools/gen_volcano_sky.py). 58 tests pass.
Known weak: volcano sky muddy orange w/ contour, mountain smooth cone, peppers look like lumps; desert far hills contour banding (needs triplanar), city lighting flat, billboards mint rectangles; `--rt` broken; perf unmeasured; Windows/NVIDIA untested.
Pages/README/docs updated for 5 levels. game-factory commit 58cd00a (+0a3b57e, 16cb05e) local, user must push.

## Update (terrain realism + v0.1.2)
v0.1.2 pre-release published (volcano included; Linux only). Merged terrain work: desert heightfield (dunes/mesas/arroyos, splat blending, drifts, buried rocks, oasis with shoreline) in src/levels/terrain.rs; volcano carved lava channels/craters with crust rims, heat/scorch, splash pools in src/levels/terrain_lava.rs. 80 tests pass. game-factory has template terrain module + skill (37bb622, local) — TODO reconcile with these two files.
Known: desert grey outlined patches on hills facing sun (shadow cascade 140m + volumetric fog), still orange; volcano dark/grainy/muddy sky; mid-distance still weak; perf unmeasured; Windows/NVIDIA untested; --rt broken. Next release would be v0.1.3 if shipped.

## Update (v0.1.3)
v0.1.3 pre-release published (Linux x86_64 only). Desert grey/posterised hill patches were NOT shadow cascades: they came from ColorGrading `shadows.gamma` (luminance-weighted, flips per pixel on lit surfaces, amplified by chroma aberration/TAA). Lesson: do not use shadow gamma/lift for brightening; use `LookPreset.midtone_gamma`. Desert and city now use midtone_gamma (city had mild blotchy road patches); bunker, datacenter and volcano were checked and left on shadow_gamma (1.05-1.12, clean). Volcano/datacenter dark-area grain is not grading related (same with shadow gamma neutralised).
Open: volcano dark/grainy sky and ground (likely TAA/SSAO/grain, not grading); mid-distance weak; perf unmeasured; Windows/NVIDIA untested; --rt broken.

## Update (grain fix)
Volcano/bunker/datacenter "grainy dark" WAS the film-grain overlay (src/render/vignette.rs): white speckles alpha-blended in display space on near-black. Fixed: white speckle alpha x0.35, grain 0.01 on dark levels. Verify via `CHEESE_NOGRAIN=1` A/B (PNG size is a good noise proxy). Remaining open: volcano muddy sky/contour, mid-distance weak, perf unmeasured, Windows/NVIDIA untested, --rt broken.

Sky investigation: volcano sky hard-edged flat cloud plateaus are NOT from the HDR resolution (2048x1024 gave identical shapes), not from DoF/volumetric fog/bloom (A/B'd), not grain. Generator now uses a smooth sqrt floor instead of hard max() on channels (cosmetic). Needs numpy: use /datanapps/venv-cheese/bin/python. Next suspect: cloud rim/under_grad term or tonemapping; try viewing the .hdr directly.

## Update (volcano sky + mid-distance)
Sky root cause: gen_volcano_sky.py cloud smoothstep too narrow + steep rim-light gradient -> hard-edged plateaus. Fixed (wider transition, blurred cloud/rim, billow mottling). View an .hdr with `convert x.hdr -evaluate Pow 0.45 out.png`. Volcano mid-distance: +90 mid boulders (no collision) and a second ridge layer (d 165-225). Gain is modest; boulders dark-on-dark. Open: volcano ground still flat/dark in 20-130 m, perf unmeasured, Windows/NVIDIA untested, --rt broken.

## Update (perf measurement)
New: `tools/bench.sh <level|all> [--bench-frames N]` (game flag `--bench`, src/render/bench.rs: vsync off, 240-frame warm-up, prints `BENCH avg_fps p50/p95/p99`). Hardware: RX 7900 XTX (RADV), 1280x720, dev profile (opt+debuginfo), Xvfb. CAVEAT: Xvfb software WSI paces at 60 fps, so levels at 60.0 are only lower bounds (no headroom info); first run after a build is noisy (shader compile / other GPU load) -- repeat it.
Results (300-600 frames): desert 60 (capped), datacenter 60, volcano 60, bunker ~37 (27 ms, p99 39), city ~42 (avg 23.8 ms, p95 42, p99 55 ms) = heaviest. City A/B (fps): base 42; NOMB 50.6, NOBLOOM 51.6, NOPLUME 51.7, NOTAA 45.5, NOVOL 45.3, NODOF 43.4, NOSSAO 41.5. So city cost = motion blur + bloom + smoke/fire plume overdraw, none dominant. Not measured: real window on Wayland/NVIDIA/Windows, release profile, uncapped headroom.

## Update (city perf trim, UNVERIFIED gain)
City: motion blur off (new LookPreset.motion_blur, default true), tower-fire smoke 44->28 puffs (size x1.2), far smoke columns 30->16 (size 60->78). Visuals checked in a shot. Gain NOT confirmed: a Godot process (user's other job, load avg ~16) is contending for the GPU, making benches bimodal (11-27 fps even on untouched desert, which was 60 earlier). Re-run `tools/bench.sh city` (compare old/new via CHEESE_BIN) once the machine is idle. Expected: ~+8 fps from NOMB, up to ~+9 from plume, per earlier A/B. Tip: `git stash pop` fails if .tracker/* auto-changed; `git checkout -- .tracker` first.

A/B tool: `tools/ab_bench.sh <level> <binA> <binB> [runs] [frames]` alternates A/B and prints medians. First 10x300 city run (old vs new, load avg 16-19 from other jobs): old median 38.0 fps, new 23.7 fps, both with huge spread (new min 10.9, max 49.7) -> INCONCLUSIVE, machine too loaded. Note: smoke trim keeps fill area ~unchanged (fewer but larger puffs: 28*1.2^2 vs 44), so only the motion-blur removal should help; to cut overdraw, shrink size/alpha, not just count.

## Checkpoint (session end, HEAD cfc9d79, pushed to origin/master)
State: clean except auto-modified .tracker/* and .gitignore (never commit/stash those; `git checkout -- .tracker` before stash pop). 80 tests pass. Build: CARGO_TARGET_DIR=/datanapps/cargo-target/cheesemageddon. Python w/ numpy: /datanapps/venv-cheese/bin/python.
Done this session: grain fix (dark levels), volcano sky regen (soft clouds), volcano mid boulders + 2nd ridge, `--bench` + tools/bench.sh + tools/ab_bench.sh, city motion blur off + smoke trim.
Open / next:
1. Re-run `tools/ab_bench.sh city /datanapps/cheese-old /datanapps/cheese-new 10 300` on an IDLE machine (user's Godot/rustc jobs cause load 14-19 and bimodal noise). If new is slower, revert smoke trim (fill area unchanged) and keep motion-blur-off; to cut overdraw shrink size/alpha.
2. Volcano 20-130 m ground flat/dark (needs rim light or lava-lit variation).
3. Release-profile and real-window perf; Windows/NVIDIA untested; --rt broken.
4. game-factory commits (58cd00a, 0a3b57e, 16cb05e, 37bb622) are local; user must push; backport bench.sh/ab_bench.sh and the grain/shadow-gamma lessons there.

## Update (2026-11-30): city A/B + volcano ground
- City A/B (8 alternating runs, load ~8-11): old 12.4 fps vs new 12.4 fps median -> the motion-blur/smoke trim changed nothing measurable. City is ~12 fps in the Xvfb env while desert hits the 60 cap: bottleneck is elsewhere. Next: sweep NOSSAO/NOTAA/NOVOL/NODOF/NOBLOOM on city to find it.
- Volcano ground: ground_mat albedo 0.36->0.52 + faint warm emissive (furnace bounce); ground_colour (terrain_lava.rs) gained 30-60 m patches, streaks and a warm tint toward the volcano. Mid-distance now brown-lit rather than black.

## Update (2026-12-01): city bottleneck hunt
- BENCH line now prints meshes/visible/entities/lights. desert: 2632 visible meshes, 11 lights, 60 fps cap. city: 8756 visible, 108 lights, ~13-26 fps. volcano: 3901 visible, 43 lights, ~12 fps.
- Debug toggles are `CHEESE_NOxxx` (earlier sweep used bare `NOSSAO` = no-ops; discard it). Shadows: `CHEESE_NOSHADOW`.
- Corrected sweeps (3 passes) are pure noise: fps clusters at ~12.5/26/45 whatever is disabled (GPU shared with other jobs). Only mild signals: NOSHADOW ~+1 fps. fps cannot attribute cost on this box.
- Real lead: city has 3.3x the visible meshes and ~10x the lights of the desert. Next: cap/merge lights (point/spot count) and merge static city meshes; measure by counts + GPU timestamps, not fps.
- `CHEESE_MAXLIGHTS=N` (render/mod.rs cap_lights) hides all but N point/spot lights. City, 4 alternating rounds: 108 lights ~14 fps avg, 32 lights ~15, 0 lights ~15 (load avg 13-16). Lights are NOT the city bottleneck. Remaining suspects: visible mesh count (8.7k, CPU draw submission / main-pass), resolution (fill), or just machine load. Next: resolution scaling test and a mesh-visibility cap.
- `--res WxH` window-size flag added (main.rs). City resolution test (4 alternating rounds, load 4-8): 640x360 = 17/48/17/51 fps, 1280x720 = 41/16/17/13, 1920x1080 = 15/15/11/11. Slow mode is ~resolution-independent (17 -> 16 -> 13), a fast mode (~45) shows up randomly at <=720p. => NOT fill-bound; fixed per-frame cost (per-mesh CPU/driver submission or contention). Next: mesh-visibility cap, then merge static city meshes.
- `CHEESE_MESHDIV=K` keeps every Kth mesh. City: all 8.7k meshes = 17 fps (4/4 slow); 4.3k and 2.2k = bimodal 14-19 vs 55-60. Slow mode (~60-75 ms) does NOT shrink with mesh count => not draw-bound; likely GPU time-slicing vs other processes (Chrome/qemu etc. hold all 3 render nodes, load ~11). **PERF PARKED by user decision (2026-12-01).** Lights, shadows, post effects, resolution, mesh count all ruled out as city bottleneck. To resume: GPU timestamp queries per pass, or bench on an idle machine / real window. Don't merge city meshes without evidence.
- Next focus: visuals. Open: volcano ground only checked from spawn view; city/desert/others unreviewed this session.
- Desert vent beams: 4 nested frustums (rs 2.4..0.7, alpha .16..34) = soft gaussian shaft instead of hard cylinder (desert.rs beam_mesh takes alpha; frustum has only top/bottom verts so don't add per-height fades). Remaining visual weak spots: desert far hills faceted white low-poly; city/datacenter floors flat.
- Desert far hills fixed: they were white/lavender because of DistanceFog (ExpSq 0.0007, cold blue) not baked haze. Desert fog now (0.78,0.79,0.84) @ 0.00052; far_rock tint (0.78,0.66,0.56); baked haze warm (0.82,0.72,0.62) @0.38; far grid 325->450 cells. Lesson: far-terrain colour problems -> check DistanceFog first.

## Update: city neon signs
City asphalt checked from two angles: already fine (cracks, mottling, patches), left alone. Real eyesore was the flat mint neon slabs (factory + billboards + blade signs): added `sign_tex()` LED-matrix emissive texture (tile 2 m, `uv_transform` 0.5) and cut neon emissive 6 -> 4.5. Lesson: `tools/shot.sh` runs the DEBUG binary (`/datanapps/cargo-target/cheesemageddon/debug`), so `cargo build --release` does not change shots; use `cargo build`.

## Update: volcano ground from other angles
Checked 3 angles (plain, spikes, crater): ground fine apart from the crack network reading as straight-edged polygons. `crack_image` now domain-warps the voronoi (pfbm 6x6, 0.9 cells) and jitters edges (48x, 0.10). Datacenter floor checked and left alone.

## Checkpoint 2026-12-02 (end of visual polish session)
State: cheesemageddon master clean at fc91a0c (pushed); only auto-modified `.tracker/*` and `.gitignore` dirty (never commit). 80 tests pass. No background jobs.
Done this session: city neon LED-matrix signs (85e5126), volcano meandering cracks (fc91a0c); city asphalt and datacenter floor checked and left alone.
game-factory: branch `backport-cheese-perf-visual` (a58ef38) pushed, PR https://github.com/bsommers/game-factory/pull/14 open (bench.sh/ab_bench.sh, template BenchPlugin, learnings). Untracked template Cargo.lock left out. Older commits 58cd00a/0a3b57e/16cb05e/37bb622 already on origin/main.
gh: active account is `bsommers` (user: "stay on bsommers for this repo"); nonont1010 cannot create PRs on bsommers/*.
Open: PR #14 review/merge (user); MAXLIGHTS/MESHDIV/--res code not in template; Windows/NVIDIA build; parked city perf (GPU timestamp queries or idle machine); `--rt` broken.
Next: ask user; candidates = Windows build, PR #14 follow-up, volcano near-ground detail (optional).
