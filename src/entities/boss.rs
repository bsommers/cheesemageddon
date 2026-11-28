//! Perring Parkway Pete boss fight.
use std::time::Duration;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::core::*;

pub struct BossPlugin;

const BOSS_HEIGHT: f32 = 3.8;
const BOSS_HP: f32 = 800.0;
const PETE_GLB: &str = "models/perring_parkway_pete.glb";

// ---------------------------------------------------------------- pure logic

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BossPhase { Stalk, ChargeWindup, Charge, SlamWindup, Slam, Recover }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BossEv { Summon(u32), ChargeStart, Shockwave, Roar }

pub const STALK_TIME: f32 = 2.5;
pub const CHARGE_WINDUP: f32 = 1.0;
pub const CHARGE_TIME: f32 = 0.9;
pub const SLAM_WINDUP: f32 = 1.1;
pub const SLAM_TIME: f32 = 0.7;
pub const RECOVER_TIME: f32 = 1.2;
pub const SLAM_RANGE: f32 = 7.0;

#[derive(Component, Clone, Debug)]
pub struct Brain { pub phase: BossPhase, pub t: f32, pub summoned: [bool; 2] }

impl Default for Brain {
    fn default() -> Self { Self { phase: BossPhase::Stalk, t: 0.0, summoned: [false; 2] } }
}

/// Fight tempo by remaining health fraction (3 health phases).
pub fn tempo(frac: f32) -> f32 { if frac > 0.66 { 1.0 } else if frac > 0.33 { 1.25 } else { 1.6 } }

impl Brain {
    /// Advance the state machine. `dist` = horizontal distance to player, `frac` = hp/max.
    pub fn step(&mut self, dt: f32, dist: f32, frac: f32) -> Vec<BossEv> {
        let mut ev = Vec::new();
        if !self.summoned[0] && frac <= 0.66 { self.summoned[0] = true; ev.push(BossEv::Summon(3)); ev.push(BossEv::Roar); }
        if !self.summoned[1] && frac <= 0.33 { self.summoned[1] = true; ev.push(BossEv::Summon(5)); ev.push(BossEv::Roar); }
        self.t += dt * tempo(frac);
        use BossPhase::*;
        match self.phase {
            Stalk if self.t >= STALK_TIME => {
                self.t = 0.0;
                self.phase = if dist < SLAM_RANGE { SlamWindup } else { ChargeWindup };
                ev.push(BossEv::Roar);
            }
            ChargeWindup if self.t >= CHARGE_WINDUP => { self.t = 0.0; self.phase = Charge; ev.push(BossEv::ChargeStart); }
            Charge if self.t >= CHARGE_TIME => { self.t = 0.0; self.phase = Recover; }
            SlamWindup if self.t >= SLAM_WINDUP => { self.t = 0.0; self.phase = Slam; ev.push(BossEv::Shockwave); }
            Slam if self.t >= SLAM_TIME => { self.t = 0.0; self.phase = Recover; }
            Recover if self.t >= RECOVER_TIME => { self.t = 0.0; self.phase = Stalk; }
            _ => {}
        }
        ev
    }
    pub fn anim(&self) -> usize {
        match self.phase {
            BossPhase::Charge => 0,
            BossPhase::SlamWindup | BossPhase::Slam => 2,
            _ => 1,
        }
    }
}

// ---------------------------------------------------------------- components

#[derive(Component)] struct BossRoot { anim_nodes: Vec<AnimationNodeIndex>, graph: Handle<AnimationGraph>, charge_dir: Vec3, charge_hit: bool, last_anim: usize }
#[derive(Component)] struct PendingNormalize;
#[derive(Component)] struct BossAnimPlayer;
#[derive(Component)] struct Flash { base: LinearRgba }
#[derive(Component)] struct HitFlash(f32);
#[derive(Component)] struct Dying(f32);
#[derive(Component)] struct Telegraph(bool); // true = ring, false = charge strip
#[derive(Component)] struct Shockwave { r: f32, hit: bool }
#[derive(Component)] struct BossMinion { cd: f32 }

#[derive(Resource)] struct MinionAssets { mesh: Handle<Mesh>, mat: Handle<StandardMaterial> }

impl Plugin for BossPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BossBar>()
            .add_message::<DamageEnemy>()
            .add_message::<DamagePlayer>()
            .add_message::<EnemyKilled>()
            .add_message::<LevelComplete>()
            .add_message::<PlaySfx>()
            .add_systems(OnEnter(AppState::Playing), spawn_boss.in_set(SpawnSet::Entities))
            .add_systems(
                Update,
                (
                    normalize_scene, take_damage, boss_ai, minion_ai, shockwaves, telegraphs, hit_flash, dying, boss_bar,
                    drive_animation,
                )
                    .chain()
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

// ---------------------------------------------------------------- spawn

fn spawn_boss(
    mut commands: Commands,
    spec: Res<LevelSpec>,
    assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut bar: ResMut<BossBar>,
) {
    bar.0 = None;
    let Some(pos) = spec.boss_pos else { return };

    let clips: Vec<Handle<AnimationClip>> =
        (0..3).map(|i| assets.load(GltfAssetLabel::Animation(i).from_asset(PETE_GLB))).collect();
    let (graph, nodes) = AnimationGraph::from_clips(clips);
    let graph = graphs.add(graph);

    let ring_mat = mats.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.1, 0.0, 0.5),
        emissive: crate::render::mats::glow(8.0, 0.8, 0.0),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    commands.insert_resource(MinionAssets {
        mesh: meshes.add(Capsule3d::new(0.18, 0.4)),
        mat: mats.add(StandardMaterial { base_color: Color::srgb(0.25, 0.2, 0.18), perceptual_roughness: 0.9, ..default() }),
    });

    bar.0 = Some((BOSS_HP, BOSS_HP));
    commands
        .spawn((
            Name::new("Perring Parkway Pete"),
            Boss,
            Hostile,
            Health { hp: BOSS_HP, max: BOSS_HP },
            Brain::default(),
            BossRoot { anim_nodes: nodes, graph, charge_dir: Vec3::Z, charge_hit: false, last_anim: usize::MAX },
            LevelEntity,
            Transform::from_translation(pos),
            Visibility::Inherited,
        ))
        .with_children(|p| {
            p.spawn((
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(PETE_GLB))),
                Transform::default(),
                Visibility::Hidden,
                PendingNormalize,
            ))
            .observe(on_scene_ready);
            // menace: radioactive underglow + cold rim kicker that travels with him
            p.spawn((PointLight { color: Color::srgb(0.45, 1.0, 0.3), intensity: 500_000.0, range: 9.0, shadow_maps_enabled: false, ..default() }, Transform::from_xyz(0.0, 2.6, -1.4)));
            p.spawn((SpotLight { color: Color::srgb(0.55, 0.7, 1.0), intensity: 3_000_000.0, range: 22.0, outer_angle: 0.7, inner_angle: 0.4, shadow_maps_enabled: false, ..default() },
                Transform::from_xyz(2.4, 5.2, 4.5).looking_at(Vec3::new(0.0, 2.0, 0.0), Vec3::Y)));
            // slam telegraph ring (flat, on ground)
            p.spawn((
                Telegraph(true),
                Mesh3d(meshes.add(Annulus::new(0.92, 1.0))),
                MeshMaterial3d(ring_mat.clone()),
                Transform::from_xyz(0.0, 0.05, 0.0)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
                    .with_scale(Vec3::splat(SLAM_RANGE)),
                Visibility::Hidden,
            ));
            // charge telegraph strip (ground, along +Z of boss-local space)
            p.spawn((
                Telegraph(false),
                Mesh3d(meshes.add(Cuboid::new(2.0, 0.04, 1.0))),
                MeshMaterial3d(ring_mat),
                Transform::from_xyz(0.0, 0.05, 7.0).with_scale(Vec3::new(1.0, 1.0, 14.4)),
                Visibility::Hidden,
            ));
        });
}

/// Fires when the glb scene is instantiated: wire up the animation graph and uniquify materials for hit flashes.
fn on_scene_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    roots: Query<&BossRoot>,
    parents: Query<&ChildOf>,
    mat_q: Query<&MeshMaterial3d<StandardMaterial>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let scene = ready.entity;
    let Ok(parent) = parents.get(scene) else { return };
    let Ok(root) = roots.get(parent.parent()) else { return };
    for e in children.iter_descendants(scene) {
        if let Ok(mut player) = players.get_mut(e) {
            let mut tr = AnimationTransitions::new();
            tr.play(&mut player, root.anim_nodes[1], Duration::ZERO).repeat();
            commands.entity(e).insert((AnimationGraphHandle(root.graph.clone()), tr, BossAnimPlayer));
        }
        if let Ok(m) = mat_q.get(e) {
            if let Some(orig) = mats.get(&m.0).cloned() {
                let base = orig.emissive;
                let h = mats.add(orig);
                commands.entity(e).insert((MeshMaterial3d(h), Flash { base }));
            }
        }
    }
}

/// One-shot per scene: compute bounds after load and scale/offset the model to ~2.4m tall, feet at the root.
fn normalize_scene(
    mut commands: Commands,
    mut scenes: Query<(Entity, &mut Transform, &mut Visibility, &ChildOf), With<PendingNormalize>>,
    roots: Query<&GlobalTransform, With<BossRoot>>,
    children: Query<&Children>,
    aabbs: Query<(&Aabb, &GlobalTransform)>,
) {
    for (scene, mut tf, mut vis, parent) in &mut scenes {
        let Ok(root_gt) = roots.get(parent.parent()) else { continue };
        let inv = root_gt.affine().inverse();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let mut any = false;
        for e in children.iter_descendants(scene) {
            let Ok((aabb, gt)) = aabbs.get(e) else { continue };
            let (c, h) = (Vec3::from(aabb.center), Vec3::from(aabb.half_extents));
            for i in 0..8u32 {
                let corner = c + h * Vec3::new(
                    if i & 1 == 0 { -1.0 } else { 1.0 },
                    if i & 2 == 0 { -1.0 } else { 1.0 },
                    if i & 4 == 0 { -1.0 } else { 1.0 },
                );
                let p = inv.transform_point3(gt.transform_point(corner));
                lo = lo.min(p);
                hi = hi.max(p);
                any = true;
            }
        }
        if !any { continue; }
        let size = hi - lo;
        // Height is Y; if the rig arrived lying down (Y tiny vs another axis), fall back to the largest extent.
        let height = if size.y * 3.0 < size.x.max(size.z) { size.x.max(size.z) } else { size.y };
        if !height.is_finite() || height < 1e-4 { continue; }
        let s = BOSS_HEIGHT / height;
        let center = (lo + hi) * 0.5;
        tf.scale = Vec3::splat(s);
        tf.translation = Vec3::new(-center.x * s, -lo.y * s, -center.z * s);
        *vis = Visibility::Inherited;
        commands.entity(scene).remove::<PendingNormalize>();
    }
}

// ---------------------------------------------------------------- gameplay

fn take_damage(
    mut dmg: MessageReader<DamageEnemy>,
    mut boss: Query<(Entity, &mut Health, Option<&mut HitFlash>), (With<Boss>, Without<Dying>)>,
    mut minions: Query<(&mut Health, &Transform), (With<BossMinion>, Without<Boss>)>,
    mut commands: Commands,
    mut killed: MessageWriter<EnemyKilled>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    for d in dmg.read() {
        if let Ok((e, mut h, _)) = boss.get_mut(d.target) {
            h.hp = (h.hp - d.amount).max(0.0);
            commands.entity(e).insert(HitFlash(0.12));
            sfx.write(PlaySfx(Sfx::Hit));
        } else if let Ok((mut h, tf)) = minions.get_mut(d.target) {
            h.hp -= d.amount;
            if h.hp <= 0.0 {
                killed.write(EnemyKilled { pos: tf.translation, kind: Some(EnemyKind::Rat), boss: false });
                commands.entity(d.target).despawn();
            }
        }
    }
}

fn flat(v: Vec3) -> Vec3 { Vec3::new(v.x, 0.0, v.z) }

#[allow(clippy::too_many_arguments)]
fn boss_ai(
    time: Res<Time>,
    spec: Res<LevelSpec>,
    mut commands: Commands,
    mut boss: Query<(Entity, &mut Transform, &mut Brain, &mut BossRoot, &Health), (With<Boss>, Without<Dying>, Without<Player>)>,
    player: Query<&Transform, (With<Player>, Without<Boss>)>,
    assets: Option<Res<MinionAssets>>,
    mut hurt: MessageWriter<DamagePlayer>,
    mut sfx: MessageWriter<PlaySfx>,
    mut killed: MessageWriter<EnemyKilled>,
    mut done: MessageWriter<LevelComplete>,
) {
    let dt = time.delta_secs();
    let Ok(ptf) = player.single() else { return };
    for (e, mut tf, mut brain, mut root, hp) in &mut boss {
        if hp.hp <= 0.0 {
            killed.write(EnemyKilled { pos: tf.translation, kind: None, boss: true });
            done.write(LevelComplete);
            commands.entity(e).remove::<(Boss, Hostile)>().insert(Dying(1.5));
            continue;
        }
        let to_p = flat(ptf.translation - tf.translation);
        let dist = to_p.length();
        let dir = to_p.normalize_or_zero();
        let frac = hp.hp / hp.max;
        let ev = brain.step(dt, dist, frac);
        for ev in ev {
            match ev {
                BossEv::Roar => { sfx.write(PlaySfx(Sfx::BossRoar)); }
                BossEv::ChargeStart => { root.charge_dir = dir; root.charge_hit = false; }
                BossEv::Shockwave => {
                    // spawned in `shockwaves` via marker entity at boss feet
                    commands.spawn((Shockwave { r: 0.5, hit: false }, LevelEntity, Transform::from_translation(tf.translation + Vec3::Y * 0.08), Visibility::Inherited));
                }
                BossEv::Summon(n) => {
                    if let Some(a) = &assets {
                        for i in 0..n {
                            let ang = i as f32 / n as f32 * std::f32::consts::TAU;
                            let p = tf.translation + Vec3::new(ang.cos(), 0.0, ang.sin()) * 3.0 + Vec3::Y * 0.3;
                            commands.spawn((
                                Enemy { kind: EnemyKind::Rat }, Hostile, BossMinion { cd: 0.0 },
                                Health { hp: 20.0, max: 20.0 }, LevelEntity,
                                Mesh3d(a.mesh.clone()), MeshMaterial3d(a.mat.clone()),
                                Transform::from_translation(p).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
                            ));
                        }
                    }
                }
            }
        }
        let he = spec.half_extent.max(5.0) - 2.0;
        match brain.phase {
            BossPhase::Stalk => tf.translation += dir * 2.4 * tempo(frac) * dt,
            BossPhase::ChargeWindup | BossPhase::SlamWindup => {}
            BossPhase::Charge => {
                let d = root.charge_dir;
                tf.translation += d * 16.0 * dt;
                if !root.charge_hit && dist < 2.2 {
                    root.charge_hit = true;
                    hurt.write(DamagePlayer { amount: 30.0 });
                }
            }
            _ => {}
        }
        tf.translation.x = tf.translation.x.clamp(-he, he);
        tf.translation.z = tf.translation.z.clamp(-he, he);
        // face the player (or charge direction); glTF models face +Z
        let face = if brain.phase == BossPhase::Charge { root.charge_dir } else { dir };
        if face != Vec3::ZERO {
            let target = Quat::from_rotation_y(face.x.atan2(face.z));
            tf.rotation = tf.rotation.slerp(target, (8.0 * dt).min(1.0));
        }
    }
}

fn minion_ai(
    time: Res<Time>,
    mut minions: Query<(&mut Transform, &mut BossMinion), Without<Player>>,
    player: Query<&Transform, With<Player>>,
    mut hurt: MessageWriter<DamagePlayer>,
) {
    let Ok(p) = player.single() else { return };
    let dt = time.delta_secs();
    for (mut tf, mut m) in &mut minions {
        m.cd -= dt;
        let to = flat(p.translation - tf.translation);
        let d = to.length();
        if d > 1.0 {
            tf.translation += to / d * 4.5 * dt;
        } else if m.cd <= 0.0 {
            m.cd = 1.0;
            hurt.write(DamagePlayer { amount: 5.0 });
        }
        if d > 0.01 {
            tf.rotation = Quat::from_rotation_y(to.x.atan2(to.z)) * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        }
    }
}

fn shockwaves(
    mut commands: Commands,
    time: Res<Time>,
    mut waves: Query<(Entity, &mut Shockwave, &mut Transform, Option<&Mesh3d>)>,
    player: Query<&Transform, (With<Player>, Without<Shockwave>)>,
    mut hurt: MessageWriter<DamagePlayer>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    for (e, mut w, mut tf, mesh) in &mut waves {
        if mesh.is_none() {
            let _ = &assets;
            commands.entity(e).insert((
                Mesh3d(meshes.add(Annulus::new(0.85, 1.0))),
                MeshMaterial3d(mats.add(StandardMaterial {
                    base_color: Color::srgba(1.0, 0.5, 0.1, 0.6),
                    emissive: crate::render::mats::glow(10.0, 3.0, 0.0),
                    alpha_mode: AlphaMode::Add,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })),
            ));
            tf.rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        }
        let prev = w.r;
        w.r += 14.0 * dt;
        tf.scale = Vec3::splat(w.r);
        if !w.hit {
            if let Ok(p) = player.single() {
                let d = flat(p.translation - tf.translation).length();
                let grounded = p.translation.y - tf.translation.y < 1.3;
                if grounded && d >= prev - 0.6 && d <= w.r + 0.6 {
                    w.hit = true;
                    hurt.write(DamagePlayer { amount: 25.0 });
                }
            }
        }
        if w.r > 22.0 { commands.entity(e).despawn(); }
    }
}

fn telegraphs(
    boss: Query<(&Brain, &Children), (With<BossRoot>, Without<Dying>)>,
    mut tele: Query<(&Telegraph, &mut Visibility)>,
    time: Res<Time>,
) {
    let pulse = (time.elapsed_secs() * 14.0).sin() > -0.3;
    for (brain, kids) in &boss {
        for k in kids.iter() {
            if let Ok((t, mut v)) = tele.get_mut(k) {
                let on = pulse
                    && match brain.phase {
                        BossPhase::SlamWindup => t.0,
                        BossPhase::ChargeWindup => !t.0,
                        _ => false,
                    };
                *v = if on { Visibility::Inherited } else { Visibility::Hidden };
            }
        }
    }
}

fn hit_flash(
    time: Res<Time>,
    mut commands: Commands,
    mut boss: Query<(Entity, &mut HitFlash, &Children)>,
    desc: Query<&Children>,
    flash: Query<(&MeshMaterial3d<StandardMaterial>, &Flash)>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    for (e, mut f, kids) in &mut boss {
        f.0 -= time.delta_secs();
        let on = f.0 > 0.0;
        for k in kids.iter() {
            for d in std::iter::once(k).chain(desc.iter_descendants(k)) {
                if let Ok((m, fl)) = flash.get(d) {
                    if let Some(mut mat) = mats.get_mut(&m.0) {
                        mat.emissive = if on { crate::render::mats::glow(6.0, 1.5, 1.5) } else { fl.base };
                    }
                }
            }
        }
        if !on { commands.entity(e).remove::<HitFlash>(); }
    }
}

fn dying(time: Res<Time>, mut commands: Commands, mut q: Query<(Entity, &mut Dying, &mut Transform)>) {
    for (e, mut d, mut tf) in &mut q {
        d.0 -= time.delta_secs();
        tf.scale = Vec3::splat((d.0 / 1.5).clamp(0.0, 1.0));
        if d.0 <= 0.0 { commands.entity(e).despawn(); }
    }
}

fn boss_bar(mut bar: ResMut<BossBar>, boss: Query<&Health, With<Boss>>) {
    bar.0 = boss.single().ok().map(|h| (h.hp.max(0.0), h.max));
}

fn drive_animation(
    mut boss: Query<(&Brain, &mut BossRoot), With<Boss>>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions), With<BossAnimPlayer>>,
) {
    let Ok((brain, mut root)) = boss.single_mut() else { return };
    let want = brain.anim();
    if root.last_anim == want { return; }
    for (mut p, mut tr) in &mut players {
        tr.play(&mut p, root.anim_nodes[want], Duration::from_millis(250)).repeat();
        root.last_anim = want;
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn run(b: &mut Brain, secs: f32, dist: f32, frac: f32) -> Vec<BossEv> {
        let mut out = vec![];
        let mut t = 0.0;
        while t < secs { out.extend(b.step(0.05, dist, frac)); t += 0.05; }
        out
    }

    #[test]
    fn far_player_gets_charge() {
        let mut b = Brain::default();
        let ev = run(&mut b, STALK_TIME + CHARGE_WINDUP + 0.2, 20.0, 1.0);
        assert!(ev.contains(&BossEv::ChargeStart));
        assert!(!ev.contains(&BossEv::Shockwave));
    }

    #[test]
    fn near_player_gets_slam() {
        let mut b = Brain::default();
        let ev = run(&mut b, STALK_TIME + SLAM_WINDUP + 0.2, 3.0, 1.0);
        assert!(ev.contains(&BossEv::Shockwave));
        assert!(!ev.contains(&BossEv::ChargeStart));
    }

    #[test]
    fn full_cycle_returns_to_stalk() {
        let mut b = Brain::default();
        run(&mut b, STALK_TIME + CHARGE_WINDUP + CHARGE_TIME + RECOVER_TIME + 0.3, 20.0, 1.0);
        assert_eq!(b.phase, BossPhase::Stalk);
    }

    #[test]
    fn summons_once_per_threshold() {
        let mut b = Brain::default();
        assert!(b.step(0.01, 10.0, 0.9).is_empty());
        let e = b.step(0.01, 10.0, 0.60);
        assert!(e.contains(&BossEv::Summon(3)));
        assert!(!b.step(0.01, 10.0, 0.55).iter().any(|e| matches!(e, BossEv::Summon(_))));
        assert!(b.step(0.01, 10.0, 0.30).contains(&BossEv::Summon(5)));
        assert!(!b.step(0.01, 10.0, 0.10).iter().any(|e| matches!(e, BossEv::Summon(_))));
    }

    #[test]
    fn tempo_rises_and_anim_map() {
        assert!(tempo(0.2) > tempo(0.5) && tempo(0.5) > tempo(1.0));
        let mut b = Brain::default();
        assert_eq!(b.anim(), 1);
        b.phase = BossPhase::Charge; assert_eq!(b.anim(), 0);
        b.phase = BossPhase::Slam; assert_eq!(b.anim(), 2);
    }
}
