# Architecture

Rust + Bevy 0.20 (wgpu). One Bevy `Plugin` per module; `src/core.rs` is the shared contract (states, components, messages, `LevelSpec`, `SpawnSet`). Source is about 7.3k lines.

## Layout

```
src/
  main.rs        window, wgpu features (Solari when --rt), plugin list, asset_root()
  core.rs        AppState, LevelId, components, messages, LevelSpec, SpawnSet
  flow.rs        state/level lifecycle, --level, level advance, teardown
  render/        mod (look presets, post, RT toggle), mats, props, sky (HDRI cubemap), vignette, shotcam
  audio.rs       PlaySfx -> samples, ambience per level, music
  ui/            menu, hud
  levels/        desert, bunker, datacenter, city, volcano
  entities/      player, enemies, boss, jesse, cheese, fatniss
```

## ASCII overview

```
            +---------------- main.rs ----------------+
            | DefaultPlugins + wgpu features (Solari) |
            +----------------------+------------------+
                                   |
  +--------+  +---------+  +-------v------+  +-------+  +-------+
  | flow   |  | render  |  |   core.rs    |  | audio |  |  ui   |
  | states |  | look,RT |  | states, msgs |  | sfx   |  | menu  |
  +---+----+  +----+----+  | LevelSpec    |  +---^---+  | hud   |
      |            |       +-------^------+      |      +---^---+
      |            |               |             |          |
 +----v------------v---------------+-------------+----------+----+
 | levels: desert bunker datacenter city  --> fill LevelSpec      |
 | entities: player enemies boss jesse cheese fatniss <- LevelSpec|
 +----------------------------------------------------------------+
   messages: DamageEnemy DamagePlayer EnemyKilled CheesePicked
             JesseRescued LevelComplete PlaySfx
```

## State machine

```mermaid
stateDiagram-v2
    [*] --> Boot
    Boot --> Menu: after 1s
    Menu --> Playing: 1-4 / Enter (or --level)
    Playing --> Paused: Esc
    Paused --> Playing: Esc
    Playing --> Playing: LevelComplete (next level)
    Playing --> Won: last level complete
    Playing --> Lost: hp <= 0 or radiation >= 100
    Lost --> Playing: R
    Lost --> Menu: Esc
    Won --> Menu: Enter / Space
```

Level order: Desert -> Bunker -> Datacenter -> City -> Volcano (`LevelId::next`). Pause does not rebuild the level (`FreshStart` flag).

## Spawn ordering

On `OnEnter(Playing)` the sets run chained: `SpawnSet::Level` (level plugin builds world, tags `LevelEntity`, adds `Solid` AABB colliders, fills `LevelSpec`), then `SpawnSet::Entities` (player, enemies, boss, Jesse, cheese, Fatniss read `LevelSpec`), then `SpawnSet::Post`. Each level system returns early unless the `LevelId` resource matches.

```mermaid
sequenceDiagram
    participant F as flow
    participant L as level plugin
    participant S as LevelSpec
    participant E as entity plugins
    F->>L: OnEnter(Playing) SpawnSet::Level
    L->>S: spawns, zones, boss_pos
    L-->>F: LevelEntity-tagged world + Solid AABBs
    F->>E: SpawnSet::Entities
    E->>S: read spawns
    E-->>F: Player, Enemies, Boss, Jesse, Cheese, Fatniss
    F->>F: SpawnSet::Post (end_fresh)
```

## Gameplay messages

```mermaid
flowchart LR
  Player -- hitscan --> DamageEnemy
  Fatniss -- arrows --> DamageEnemy
  DamageEnemy --> Enemies
  DamageEnemy --> Boss
  Enemies -- EnemyKilled --> Cheese
  Boss -- EnemyKilled/LevelComplete --> Flow
  Jesse -- JesseRescued/LevelComplete --> Flow
  Enemies -- DamagePlayer --> Player
  Cheese -- CheesePicked + radiation --> Player
  Player -- PlaySfx --> Audio
```

## Rendering

Base: PBR materials from CC0 textures (`assets/textures/<biome>/*_{color,normal,rough}.jpg`), HDRI sky turned into a cubemap for IBL (`render/sky.rs`), per-level `LookPreset` (sun, ambient, fog, exposure), SSAO + TAA, bloom, volumetric fog, AgX tonemapping, vignette. `--rt`/F1 adds `SolariPlugins` (needs ray-query + acceleration-structure wgpu features); `main.rs` only requests those features when `--rt` is passed and `render/mod.rs` checks support and stays raster otherwise.

```mermaid
flowchart LR
  A[main.rs wgpu features] --> B{--rt and GPU supports?}
  B -- yes --> C[Solari ray-traced GI]
  B -- no --> D[Raster PBR: SSAO, TAA, bloom, vol. fog]
  E[HDRI cubemap + LookPreset] --> C
  E --> D
```

## Assets

Models are glTF (`assets/models`), Meshy-rigged for Colby, Pete and Jesse; Fatniss and enemies are procedural. Audio is procedural WAV. Larger shared assets: https://github.com/bsommers/cheesemageddon-assets .

Mermaid sources: [diagrams/](diagrams). ASCII: [diagrams/ascii_architecture.txt](diagrams/ascii_architecture.txt).
