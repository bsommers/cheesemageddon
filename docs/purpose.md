# Purpose

Cheesemageddon is a for-fun, photoreal-leaning, post-apocalyptic FPS. It is also a testbed: how far can a swarm of coding agents get on a real-time 3D game in Rust + Bevy with ray-traced lighting, when each agent owns one module behind a shared contract?

## Story

The cheese wars are over and cheese won. Radioactive cheese glows across the wastes; rats and mice have mutated into an army. You are **Super Colby**, an orange cat with a Cheese Blaster. In each of five locations, **Jesse the Grey** (a dilute tortie) is held in a cage of glowing radioactive cheese. Reach her, survive, hold **E** to free her. In Downtown Cheddar City and again at Mount Cheddoom the boss **Perring Parkway Pete**, a hulking rat, must fall first.

## Characters

| Character | Role | Model |
|---|---|---|
| Super Colby | Player (first person; seen in menu/HUD) | `assets/models/super_colby.glb` |
| Jesse the Grey | Rescue target | `assets/models/jesse.glb` |
| Perring Parkway Pete | Boss, 3-phase fight (stalk, charge, slam + summons) | `assets/models/perring_parkway_pete.glb` |
| Fatniss Colberdeen | Archer ally, follows you and shoots hostiles within range | `assets/models/fatniss_colberdeen.glb` (procedural Blender build, `tools/build_fatniss.py`) |
| Rats, mice, rat brutes | Enemies (procedural meshes) | built in `src/entities/enemies.rs` |

## Cheese rules

- **Good cheese** (golden wedge): heals.
- **Radioactive cheese** (green wedge) and radiation zones: raise your radiation dose; at 100 you die. Dose decays outside zones; the HUD shows a Geiger-style meter and the Geiger audio ticks faster.

## Levels

1. **The Glowing Wastes** - desert, wrecked cars, rock spires, dust haze.
2. **Vault 11-Brie** - concrete bunker with decals and wet floors.
3. **Gouda-Mind Datacenter** - server hall, core, coolant leak, planar floor reflections.
4. **Downtown Cheddar City** - gutted, burning skyline; the bigger Pete boss fight.
5. **Mouldor: Mount Cheddoom** - finale: Lord Saurind's cheese volcano with burning slit-eye tower, rivers and craters of molten cheddar/swiss/leicester (touch = damage, cross by bridges), scotch-bonnet pepper rain, boss Pete and Jesse's cage at the gate.

Screenshots live in `docs/screens/`. The look is improved but not yet fully photoreal.

## Design goals

- Best-looking result achievable procedurally: CC0 PBR textures, HDRI image-based lighting, post-fx (depth of field, film grain, grading). Solari ray tracing (`--rt`) exists but is experimental and currently broken.
- Never crash for lack of a feature: raster is the default and the supported path.
- Honest scope: prototype quality, native only (no browser build).
