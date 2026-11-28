//! Shared contracts. Every module depends on this; only the integrator edits it.
use bevy::prelude::*;

#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppState { #[default] Boot, Menu, Playing, Paused, Won, Lost }

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LevelId { #[default] Desert, Bunker, Datacenter, City, Volcano }
impl LevelId {
    pub const ALL: [LevelId; 5] = [LevelId::Desert, LevelId::Bunker, LevelId::Datacenter, LevelId::City, LevelId::Volcano];
    pub fn next(self) -> Option<LevelId> { match self { LevelId::Desert => Some(LevelId::Bunker), LevelId::Bunker => Some(LevelId::Datacenter), LevelId::Datacenter => Some(LevelId::City), LevelId::City => Some(LevelId::Volcano), LevelId::Volcano => None } }
    pub fn title(self) -> &'static str { match self { LevelId::Desert => "The Glowing Wastes", LevelId::Bunker => "Vault 11-Brie", LevelId::Datacenter => "Gouda-Mind Datacenter", LevelId::City => "Downtown Cheddar City", LevelId::Volcano => "Mouldor: Mount Cheddoom" } }
}

/// Marker: despawned when a level is torn down.
#[derive(Component)] pub struct LevelEntity;
/// The first-person player body (capsule). Camera is a child.
#[derive(Component)] pub struct Player;
#[derive(Component)] pub struct Health { pub hp: f32, pub max: f32 }
/// Player radiation dose 0..=100; >=100 kills.
#[derive(Resource, Default)] pub struct Radiation(pub f32);
#[derive(Component)] pub struct Enemy { pub kind: EnemyKind }
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum EnemyKind { Rat, Mouse, RatBrute }
#[derive(Component)] pub struct Boss; // Perring Parkway Pete
#[derive(Component)] pub struct Jesse; // rescue target
#[derive(Component)] pub struct Hostile; // anything the player's bullets damage

#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)] pub enum CheeseKind { Good, Radioactive }
/// Axis-aligned static collider (world space). Levels spawn these; the player controller collides against them.
#[derive(Component, Clone, Copy)] pub struct Solid { pub half: Vec3 }

// ---- cross-module events ----
#[derive(Event, Message)] pub struct DamageEnemy { pub target: Entity, pub amount: f32 }
#[derive(Event, Message)] pub struct DamagePlayer { pub amount: f32 }
#[derive(Event, Message)] pub struct EnemyKilled { pub pos: Vec3, pub kind: Option<EnemyKind>, pub boss: bool }
#[derive(Event, Message)] pub struct CheesePicked { pub kind: CheeseKind }
#[derive(Event, Message)] pub struct JesseRescued;
#[derive(Event, Message)] pub struct LevelComplete;
#[derive(Event, Message)] pub struct PlaySfx(pub Sfx);
#[derive(Clone, Copy, Debug)] pub enum Sfx { Shot, Hit, RatSqueak, Pickup, Geiger, Hurt, BossRoar, Rescue, Win }

/// Level plugins publish where things go; gameplay modules read it.
#[derive(Resource, Default)]
pub struct LevelSpec { pub player_spawn: Vec3, pub jesse_pos: Vec3, pub boss_pos: Option<Vec3>, pub enemy_spawns: Vec<(Vec3, EnemyKind)>, pub cheese_spawns: Vec<(Vec3, CheeseKind)>, pub radiation_zones: Vec<(Vec3, f32)>, pub half_extent: f32 }

/// OnEnter(AppState::Playing) ordering: Level systems run first (build world, fill `LevelSpec`, tag everything `LevelEntity`),
/// then Entities systems (player, enemies, boss, jesse, cheese read `LevelSpec`), then Post.
/// Each level plugin's system must early-return unless `*level == its LevelId`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpawnSet { Level, Entities, Post }

/// Per-run stats the HUD shows.
#[derive(Resource, Default)]
pub struct Score { pub kills: u32, pub good_cheese: u32, pub rad_cheese: u32 }
/// Boss health snapshot for the HUD (None = no boss active). Written by the boss module.
#[derive(Resource, Default)] pub struct BossBar(pub Option<(f32, f32)>);
/// Ammo snapshot for the HUD. Written by the player module.
#[derive(Resource, Default)] pub struct AmmoHud { pub mag: u32, pub reserve: u32 }
/// Player health snapshot mirror for HUD (hp, max). Written by the player module.
#[derive(Resource, Default)] pub struct HealthHud { pub hp: f32, pub max: f32 }

/// True when the next OnEnter(Playing) must build a fresh level (false when resuming from Paused). Owned by flow.rs.
#[derive(Resource)] pub struct FreshStart(pub bool);
impl Default for FreshStart { fn default() -> Self { FreshStart(true) } }

pub fn configure_sets(app: &mut App) {
    app.init_resource::<FreshStart>().configure_sets(OnEnter(AppState::Playing),
        (SpawnSet::Level, SpawnSet::Entities, SpawnSet::Post).chain().run_if(|f: Res<FreshStart>| f.0));
}
