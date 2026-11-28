//! Cheese pickups (good heals, radioactive irradiates), radiation zones and Geiger ticks.
use bevy::prelude::*;
use crate::core::*;

pub struct CheesePlugin;

pub const HEAL_AMOUNT: f32 = 25.0;
pub const RAD_PICKUP_DOSE: f32 = 15.0;
pub const PICKUP_RADIUS: f32 = 1.3;
pub const DROP_CHANCE: f32 = 0.20;
pub const ZONE_MAX_RATE: f32 = 6.0; // dose per second at zone centre
pub const CHEESE_AURA_RADIUS: f32 = 3.0;
pub const CHEESE_AURA_RATE: f32 = 2.0;

// ---- pure math ----

/// Radiation per second at distance `d` inside a zone of `radius` (quadratic falloff, 0 outside).
pub fn zone_rate(d: f32, radius: f32, max_rate: f32) -> f32 {
    if radius <= 0.0 || d >= radius { return 0.0; }
    let t = 1.0 - (d / radius).max(0.0);
    max_rate * t * t
}

/// Geiger interval in seconds for a given intensity (0..=1+); `None` when silent.
pub fn geiger_interval(intensity: f32) -> Option<f32> {
    if intensity <= 0.001 { return None; }
    Some((1.2 / (0.15 + intensity * 4.0)).clamp(0.06, 2.0))
}

/// Intensity 0..=1 combining carried dose and current exposure rate.
pub fn geiger_intensity(dose: f32, exposure_rate: f32) -> f32 {
    ((dose / 100.0) * 0.5 + (exposure_rate / ZONE_MAX_RATE) * 0.8).clamp(0.0, 1.0)
}

/// Heal clamped to max.
pub fn heal(hp: f32, max: f32, amount: f32) -> f32 { (hp + amount).min(max) }

/// Vertical bob offset.
pub fn bob(t: f32, phase: f32) -> f32 { (t * 2.0 + phase).sin() * 0.08 }

/// Whether a roll in 0..1 yields a drop.
pub fn should_drop(roll: f32) -> bool { roll < DROP_CHANCE }

// ---- components/resources ----

#[derive(Component)]
pub struct CheesePickup { pub kind: CheeseKind, pub base_y: f32, pub phase: f32 }

#[derive(Resource, Default)]
struct GeigerTimer { t: f32 }

impl Plugin for CheesePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<EnemyKilled>()
            .add_message::<CheesePicked>()
            .add_message::<PlaySfx>()
            .init_resource::<Radiation>()
            .init_resource::<GeigerTimer>()
            .add_systems(OnEnter(AppState::Playing), spawn_level_cheese.in_set(SpawnSet::Entities))
            .add_systems(Update, (
                bob_cheese, pickup_cheese, drop_on_kill, radiation_exposure.before(geiger),
                geiger,
            ).run_if(in_state(AppState::Playing)));
    }
}

fn spawn_cheese(
    commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>,
    pos: Vec3, kind: CheeseKind,
) {
    let (base, emis, light) = match kind {
        CheeseKind::Good => (Color::srgb(0.95, 0.75, 0.15), crate::render::mats::glow(0.25, 0.15, 0.0), None),
        CheeseKind::Radioactive => (Color::srgb(0.35, 0.9, 0.2), crate::render::mats::glow(0.8, 4.0, 0.4), Some(Color::srgb(0.4, 1.0, 0.3))),
    };
    let body_mat = mats.add(StandardMaterial { base_color: base, emissive: emis, perceptual_roughness: 0.55, ..default() });
    let hole_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.25, 0.15, 0.02), perceptual_roughness: 1.0, ..default() });
    // Triangular prism = wedge of cheese.
    let wedge = meshes.add(Cylinder::new(0.3, 0.22).mesh().resolution(3));
    let hole = meshes.add(Sphere::new(0.05));
    let phase = (pos.x * 1.7 + pos.z * 2.3).fract() * std::f32::consts::TAU;
    let y = pos.y + 0.5;
    let mut e = commands.spawn((
        CheesePickup { kind, base_y: y, phase },
        kind,
        LevelEntity,
        Mesh3d(wedge),
        MeshMaterial3d(body_mat),
        Transform::from_xyz(pos.x, y, pos.z),
    ));
    e.with_children(|c| {
        for (dx, dy, dz) in [(0.12, 0.11, 0.05), (-0.08, 0.11, 0.1), (0.0, -0.11, -0.08), (-0.1, 0.0, 0.3)] {
            c.spawn((Mesh3d(hole.clone()), MeshMaterial3d(hole_mat.clone()), Transform::from_xyz(dx, dy, dz * 0.5)));
        }
        if let Some(col) = light {
            c.spawn((PointLight { color: col, intensity: 60_000.0, range: 6.0, ..default() }, Transform::default()));
        }
    });
}

fn spawn_level_cheese(
    mut commands: Commands, spec: Res<LevelSpec>, mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>, mut rad: ResMut<Radiation>,
) {
    rad.0 = 0.0;
    for &(pos, kind) in &spec.cheese_spawns { spawn_cheese(&mut commands, &mut meshes, &mut mats, pos, kind); }
}

fn bob_cheese(time: Res<Time>, mut q: Query<(&CheesePickup, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (c, mut tf) in &mut q {
        tf.translation.y = c.base_y + bob(t, c.phase);
        tf.rotate_y(time.delta_secs() * 1.2);
    }
}

fn pickup_cheese(
    mut commands: Commands,
    player: Query<(&Transform, Option<&mut Health>), With<Player>>,
    cheeses: Query<(Entity, &CheesePickup, &Transform), Without<Player>>,
    mut rad: ResMut<Radiation>,
    mut picked: MessageWriter<CheesePicked>, mut sfx: MessageWriter<PlaySfx>,
) {
    let mut player = player;
    let Ok((ptf, mut health)) = player.single_mut() else { return };
    for (e, c, tf) in &cheeses {
        if ptf.translation.distance(tf.translation) > PICKUP_RADIUS { continue; }
        match c.kind {
            CheeseKind::Good => if let Some(h) = health.as_mut() { h.hp = heal(h.hp, h.max, HEAL_AMOUNT); },
            CheeseKind::Radioactive => rad.0 = (rad.0 + RAD_PICKUP_DOSE).min(100.0),
        }
        picked.write(CheesePicked { kind: c.kind });
        sfx.write(PlaySfx(Sfx::Pickup));
        commands.entity(e).despawn();
    }
}

fn drop_on_kill(
    mut commands: Commands, mut ev: MessageReader<EnemyKilled>,
    mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>,
) {
    for k in ev.read() {
        if should_drop(rand::random::<f32>()) {
            spawn_cheese(&mut commands, &mut meshes, &mut mats, Vec3::new(k.pos.x, k.pos.y, k.pos.z), CheeseKind::Good);
        }
    }
}

/// Current exposure rate (dose/s) at `p`, from zones and nearby radioactive cheese.
fn exposure_at(p: Vec3, spec: &LevelSpec, cheeses: &Query<(&CheesePickup, &Transform), Without<Player>>) -> f32 {
    let mut r: f32 = spec.radiation_zones.iter().map(|&(c, rad)| zone_rate(p.distance(c), rad, ZONE_MAX_RATE)).sum();
    for (c, tf) in cheeses {
        if c.kind == CheeseKind::Radioactive { r += zone_rate(p.distance(tf.translation), CHEESE_AURA_RADIUS, CHEESE_AURA_RATE); }
    }
    r
}

#[derive(Resource, Default)]
struct Exposure(f32);

fn radiation_exposure(
    mut commands: Commands, time: Res<Time>, spec: Res<LevelSpec>, mut rad: ResMut<Radiation>,
    player: Query<&Transform, With<Player>>, cheeses: Query<(&CheesePickup, &Transform), Without<Player>>,
    exposure: Option<ResMut<Exposure>>,
) {
    let Ok(p) = player.single() else { return };
    let rate = exposure_at(p.translation, &spec, &cheeses);
    rad.0 = (rad.0 + rate * time.delta_secs()).clamp(0.0, 100.0);
    match exposure { Some(mut e) => e.0 = rate, None => commands.insert_resource(Exposure(rate)) }
}

fn geiger(
    time: Res<Time>, rad: Res<Radiation>, exposure: Option<Res<Exposure>>,
    mut timer: ResMut<GeigerTimer>, mut sfx: MessageWriter<PlaySfx>,
) {
    let inten = geiger_intensity(rad.0, exposure.map(|e| e.0).unwrap_or(0.0));
    let Some(interval) = geiger_interval(inten) else { timer.t = 0.0; return };
    timer.t += time.delta_secs();
    if timer.t >= interval {
        timer.t = 0.0;
        sfx.write(PlaySfx(Sfx::Geiger));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn zone_falloff() {
        assert_eq!(zone_rate(10.0, 5.0, 6.0), 0.0);
        assert_eq!(zone_rate(0.0, 5.0, 6.0), 6.0);
        assert!(zone_rate(1.0, 5.0, 6.0) > zone_rate(3.0, 5.0, 6.0));
        assert_eq!(zone_rate(1.0, 0.0, 6.0), 0.0);
    }
    #[test] fn geiger_scales() {
        assert!(geiger_interval(0.0).is_none());
        assert!(geiger_interval(1.0).unwrap() < geiger_interval(0.1).unwrap());
        assert!(geiger_interval(1.0).unwrap() >= 0.06);
        assert!(geiger_intensity(100.0, 100.0) <= 1.0);
    }
    #[test] fn heal_clamps() { assert_eq!(heal(90.0, 100.0, 25.0), 100.0); assert_eq!(heal(10.0, 100.0, 25.0), 35.0); }
    #[test] fn drop_chance() { assert!(should_drop(0.1)); assert!(!should_drop(0.2)); assert!(!should_drop(0.9)); }
    #[test] fn bob_bounded() { for i in 0..100 { assert!(bob(i as f32 * 0.3, 1.0).abs() <= 0.08 + 1e-6); } }
}
