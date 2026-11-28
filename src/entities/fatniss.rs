//! Fatniss Colberdeen: Super Colby's archer ally.
use std::time::Duration;

use bevy::asset::LoadState;
use bevy::camera::primitives::Aabb;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::core::*;

pub struct FatnissPlugin;

const GLB: &str = "models/fatniss_colberdeen.glb";
const HEIGHT: f32 = 1.3;
const FOLLOW_DIST: f32 = 3.0;
const SPEED: f32 = 6.5;
const RADIUS: f32 = 0.35;
const RANGE: f32 = 25.0;
const FIRE_INTERVAL: f32 = 1.2;
const DRAW_TIME: f32 = 0.4;
const ARROW_SPEED: f32 = 45.0;
const ARROW_GRAVITY: f32 = 3.0;
const ARROW_LIFE: f32 = 3.0;
const DMG_NORMAL: f32 = 14.0;
const DMG_BOSS: f32 = 6.0;

/// HUD-facing stats.
#[derive(Resource, Default)]
pub struct FatnissState { pub kills: u32 }

// ---------------------------------------------------------------- pure logic

/// Nearest candidate within `range` of `from` (3D distance).
pub fn pick_target(from: Vec3, cands: &[(Entity, Vec3)], range: f32) -> Option<(Entity, Vec3)> {
    cands
        .iter()
        .filter(|(_, p)| p.distance(from) <= range)
        .min_by(|a, b| a.1.distance_squared(from).total_cmp(&b.1.distance_squared(from)))
        .copied()
}

/// Segment vs AABB (slab test). `center`/`half` describe the box.
pub fn segment_hits_box(a: Vec3, b: Vec3, center: Vec3, half: Vec3) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for i in 0..3 {
        let (lo, hi) = (center[i] - half[i], center[i] + half[i]);
        if d[i].abs() < 1e-8 {
            if a[i] < lo || a[i] > hi { return false; }
        } else {
            let (mut n, mut f) = ((lo - a[i]) / d[i], (hi - a[i]) / d[i]);
            if n > f { std::mem::swap(&mut n, &mut f); }
            t0 = t0.max(n);
            t1 = t1.min(f);
            if t0 > t1 { return false; }
        }
    }
    true
}

/// Rough line of sight: no solid box intersects the segment.
pub fn line_of_sight(a: Vec3, b: Vec3, solids: &[(Vec3, Vec3)]) -> bool {
    !solids.iter().any(|(c, h)| segment_hits_box(a, b, *c, *h))
}

/// Move `pos` toward a point `dist` from `player` (only if farther than that), smoothed, horizontal.
/// Returns (new position, moving).
pub fn follow_step(pos: Vec3, player: Vec3, dist: f32, speed: f32, dt: f32) -> (Vec3, bool) {
    let mut to = player - pos;
    to.y = 0.0;
    let d = to.length();
    if d <= dist + 0.3 || d < 1e-4 { return (pos, false); }
    // Faster when far behind (smoothing: speed scales with excess distance).
    let s = (speed * (0.5 + (d - dist) * 0.25)).min(speed * 2.0);
    let step = (s * dt).min(d - dist);
    (pos + to / d * step, true)
}

/// Horizontal push-out of a circle at `pos` (radius r) from solids overlapping vertically y..y+1.
pub fn push_out(mut pos: Vec3, r: f32, solids: &[(Vec3, Vec3)]) -> Vec3 {
    for (c, h) in solids {
        if pos.y + 1.0 < c.y - h.y || pos.y > c.y + h.y { continue; }
        let dx = pos.x - c.x;
        let dz = pos.z - c.z;
        let (ox, oz) = (h.x + r - dx.abs(), h.z + r - dz.abs());
        if ox > 0.0 && oz > 0.0 {
            if ox < oz { pos.x += ox * dx.signum(); } else { pos.z += oz * dz.signum(); }
        }
    }
    pos
}

/// Launch velocity toward `target` with a small arc.
pub fn arrow_velocity(from: Vec3, target: Vec3) -> Vec3 {
    let d = target - from;
    let t = (d.length() / ARROW_SPEED).max(0.02);
    let mut v = d / t;
    v.y += 0.5 * ARROW_GRAVITY * t; // compensate gravity so it lands on target
    v
}

// ---------------------------------------------------------------- components

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Anim { Idle, Run, Shoot }

#[derive(Component)]
struct Fatniss {
    fire_cd: f32,
    draw: Option<(f32, Entity)>,
    shout_cd: f32,
    anim: Anim,
    want: Anim,
}
#[derive(Component)] struct Placeholder;
#[derive(Component)] struct ModelPending(Handle<Gltf>);
#[derive(Component)] struct NeedsNormalize;
#[derive(Component)] struct FatnissAnimPlayer;
#[derive(Component)] struct Arrow { vel: Vec3, life: f32, dmg_boss: bool }
#[derive(Component)] struct FatnissClips { nodes: [Option<AnimationNodeIndex>; 3], graph: Handle<AnimationGraph> }
#[derive(Resource)] struct ArrowAssets { mesh: Handle<Mesh>, mat: Handle<StandardMaterial> }

impl Plugin for FatnissPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FatnissState>()
            .add_message::<DamageEnemy>()
            .add_message::<PlaySfx>()
            .add_systems(OnEnter(AppState::Playing), spawn_fatniss.in_set(SpawnSet::Entities))
            .add_systems(
                Update,
                (attach_model, normalize_scene, follow_and_aim, arrows, drive_animation)
                    .chain()
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

// ---------------------------------------------------------------- spawn

fn spawn_fatniss(
    mut commands: Commands,
    spec: Res<LevelSpec>,
    existing: Query<(), With<Fatniss>>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut state: ResMut<FatnissState>,
) {
    if !existing.is_empty() { return; }
    state.kills = 0;
    commands.insert_resource(ArrowAssets {
        mesh: meshes.add(Cylinder::new(0.015, 0.7)),
        mat: mats.add(StandardMaterial { base_color: Color::srgb(0.6, 0.45, 0.25), perceptual_roughness: 0.8, ..default() }),
    });
    let pos = spec.player_spawn + Vec3::new(2.0, 0.0, 0.0);
    commands
        .spawn((
            Name::new("Fatniss Colberdeen"),
            Fatniss { fire_cd: 1.0, draw: None, shout_cd: 8.0, anim: Anim::Idle, want: Anim::Idle },
            ModelPending(assets.load(GLB)),
            LevelEntity,
            Transform::from_translation(pos),
            Visibility::Inherited,
        ))
        .with_children(|p| {
            p.spawn((
                Placeholder,
                Mesh3d(meshes.add(Capsule3d::new(0.3, 0.7))),
                MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.55, 0.1), ..default() })),
                Transform::from_xyz(0.0, 0.65, 0.0),
            ));
        });
}

/// Once the glb is loaded, swap the placeholder for the real scene; if it failed, keep the placeholder.
fn attach_model(
    mut commands: Commands,
    assets: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    roots: Query<(Entity, &ModelPending, &Children), With<Fatniss>>,
    placeholders: Query<(), With<Placeholder>>,
) {
    for (root, pending, children) in &roots {
        match assets.load_state(&pending.0) {
            LoadState::Failed(_) | LoadState::NotLoaded => {
                commands.entity(root).remove::<ModelPending>();
            }
            LoadState::Loaded => {
                commands.entity(root).remove::<ModelPending>();
                let Some(gltf) = gltfs.get(&pending.0) else { continue };
                let Some(scene) = gltf.scenes.first().cloned() else { continue };
                let find = |n: &str| gltf.named_animations.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, h)| h.clone());
                let mut graph = AnimationGraph::new();
                let mut nodes = [None; 3];
                for (i, n) in ["Idle", "Run", "Shoot"].iter().enumerate() {
                    if let Some(clip) = find(n) { nodes[i] = Some(graph.add_clip(clip, 1.0, graph.root)); }
                }
                let graph = graphs.add(graph);
                for c in children.iter() {
                    if placeholders.get(c).is_ok() { commands.entity(c).despawn(); }
                }
                commands.entity(root).insert(FatnissClips { nodes, graph });
                commands.entity(root).with_children(|p| {
                    p.spawn((WorldAssetRoot(scene), Transform::default(), Visibility::Hidden, NeedsNormalize)).observe(on_scene_ready);
                });
            }
            _ => {}
        }
    }
}

fn on_scene_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    parents: Query<&ChildOf>,
    clips: Query<&FatnissClips>,
) {
    let scene = ready.entity;
    let Ok(parent) = parents.get(scene) else { return };
    let Ok(clips) = clips.get(parent.parent()) else { return };
    for e in children.iter_descendants(scene) {
        if let Ok(mut player) = players.get_mut(e) {
            let mut tr = AnimationTransitions::new();
            if let Some(n) = clips.nodes[0] { tr.play(&mut player, n, Duration::ZERO).repeat(); }
            commands.entity(e).insert((AnimationGraphHandle(clips.graph.clone()), tr, FatnissAnimPlayer));
        }
    }
}

fn normalize_scene(
    mut commands: Commands,
    mut scenes: Query<(Entity, &mut Transform, &mut Visibility, &ChildOf), With<NeedsNormalize>>,
    roots: Query<&GlobalTransform, With<Fatniss>>,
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
        let height = if size.y * 3.0 < size.x.max(size.z) { size.x.max(size.z) } else { size.y };
        if !height.is_finite() || height < 1e-4 { continue; }
        let s = HEIGHT / height;
        let center = (lo + hi) * 0.5;
        tf.scale = Vec3::splat(s);
        tf.translation = Vec3::new(-center.x * s, -lo.y * s, -center.z * s);
        *vis = Visibility::Inherited;
        commands.entity(scene).remove::<NeedsNormalize>();
    }
}

// ---------------------------------------------------------------- behaviour

#[allow(clippy::too_many_arguments)]
fn follow_and_aim(
    time: Res<Time>,
    mut commands: Commands,
    mut fat: Query<(&mut Transform, &mut Fatniss)>,
    player: Query<&Transform, (With<Player>, Without<Fatniss>)>,
    hostiles: Query<(Entity, &Transform), (With<Hostile>, Without<Fatniss>, Without<Player>)>,
    solids: Query<(&Transform, &Solid), (Without<Fatniss>, Without<Hostile>)>,
    arrows: Option<Res<ArrowAssets>>,
    bosses: Query<(), With<Boss>>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    let dt = time.delta_secs();
    let Ok((mut tf, mut f)) = fat.single_mut() else { return };
    let Ok(ptf) = player.single() else { return };
    let boxes: Vec<(Vec3, Vec3)> = solids.iter().map(|(t, s)| (t.translation, s.half)).collect();

    // Follow.
    let (new_pos, moving) = follow_step(tf.translation, ptf.translation, FOLLOW_DIST, SPEED, dt);
    let mut pos = push_out(new_pos, RADIUS, &boxes);
    pos.y = ptf.translation.y;
    let move_dir = pos - tf.translation;
    tf.translation = pos;

    f.fire_cd -= dt;
    f.shout_cd -= dt;

    let eye = tf.translation + Vec3::Y * 0.9;
    let face = |tf: &mut Transform, dir: Vec3, rate: f32| {
        let flat = Vec3::new(dir.x, 0.0, dir.z);
        if flat.length_squared() > 1e-6 {
            let want = Transform::IDENTITY.looking_to(flat, Vec3::Y).rotation;
            tf.rotation = tf.rotation.slerp(want, (rate * dt).min(1.0));
        }
    };

    // Drawing a shot.
    if let Some((t, target)) = f.draw {
        let t = t - dt;
        if let Ok((_, ttf)) = hostiles.get(target) {
            let dir = ttf.translation - tf.translation;
            face(&mut tf, dir, 14.0);
            if t <= 0.0 {
                f.draw = None;
                if let Some(a) = arrows.as_ref() {
                    let aim = ttf.translation + Vec3::Y * 0.4;
                    let vel = arrow_velocity(eye, aim);
                    let is_boss = bosses.get(target).is_ok();
                    commands.spawn((
                        Arrow { vel, life: ARROW_LIFE, dmg_boss: is_boss },
                        LevelEntity,
                        Mesh3d(a.mesh.clone()),
                        MeshMaterial3d(a.mat.clone()),
                        Transform::from_translation(eye).looking_to(vel, Vec3::Y) * Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    ));
                    sfx.write(PlaySfx(Sfx::Shot));
                }
            } else {
                f.draw = Some((t, target));
            }
        } else {
            f.draw = None; // target died during draw
        }
        f.want = Anim::Shoot;
        return;
    }

    // Look for a target.
    if f.fire_cd <= 0.0 {
        let cands: Vec<(Entity, Vec3)> = hostiles
            .iter()
            .filter(|(_, t)| line_of_sight(eye, t.translation + Vec3::Y * 0.4, &boxes))
            .map(|(e, t)| (e, t.translation))
            .collect();
        if let Some((e, _)) = pick_target(tf.translation, &cands, RANGE) {
            f.draw = Some((DRAW_TIME, e));
            f.fire_cd = FIRE_INTERVAL;
            f.want = Anim::Shoot;
            if f.shout_cd <= 0.0 {
                sfx.write(PlaySfx(Sfx::Pickup));
                f.shout_cd = 12.0 + (time.elapsed_secs() * 7.0).fract() * 10.0;
            }
            return;
        }
    }

    if moving { face(&mut tf, move_dir, 10.0); }
    f.want = if moving { Anim::Run } else { Anim::Idle };
}

fn arrows(
    time: Res<Time>,
    mut commands: Commands,
    mut arrows: Query<(Entity, &mut Transform, &mut Arrow)>,
    hostiles: Query<(Entity, &Transform, Option<&Health>), (With<Hostile>, Without<Arrow>)>,
    solids: Query<(&Transform, &Solid), (Without<Arrow>, Without<Hostile>)>,
    mut dmg: MessageWriter<DamageEnemy>,
    mut sfx: MessageWriter<PlaySfx>,
    mut state: ResMut<FatnissState>,
) {
    let dt = time.delta_secs();
    for (e, mut tf, mut a) in &mut arrows {
        a.life -= dt;
        let prev = tf.translation;
        a.vel.y -= ARROW_GRAVITY * dt;
        let next = prev + a.vel * dt;
        let mut done = a.life <= 0.0;

        for (t, s) in &solids {
            if segment_hits_box(prev, next, t.translation, s.half) { done = true; }
        }
        if !done {
            for (he, ht, hp) in &hostiles {
                let c = ht.translation + Vec3::Y * 0.4;
                let r = if a.dmg_boss { 1.4 } else { 0.7 };
                if dist_point_segment(c, prev, next) <= r {
                    let amount = if a.dmg_boss { DMG_BOSS } else { DMG_NORMAL };
                    dmg.write(DamageEnemy { target: he, amount });
                    sfx.write(PlaySfx(Sfx::Shot));
                    if hp.is_some_and(|h| h.hp <= amount) { state.kills += 1; }
                    done = true;
                    break;
                }
            }
        }
        if done {
            commands.entity(e).despawn();
        } else {
            let look = a.vel;
            *tf = Transform::from_translation(next).looking_to(look, Vec3::Y) * Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        }
    }
}

fn dist_point_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let l2 = ab.length_squared();
    let t = if l2 < 1e-9 { 0.0 } else { ((p - a).dot(ab) / l2).clamp(0.0, 1.0) };
    p.distance(a + ab * t)
}

fn drive_animation(
    mut fat: Query<(&mut Fatniss, &FatnissClips)>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions), With<FatnissAnimPlayer>>,
) {
    let Ok((mut f, clips)) = fat.single_mut() else { return };
    if f.anim == f.want { return; }
    let idx = match f.want { Anim::Idle => 0, Anim::Run => 1, Anim::Shoot => 2 };
    let Some(node) = clips.nodes[idx] else { f.anim = f.want; return };
    for (mut p, mut tr) in &mut players {
        let a = tr.play(&mut p, node, Duration::from_millis(150));
        if f.want != Anim::Shoot { a.repeat(); }
    }
    f.anim = f.want;
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_nearest_in_range() {
        let a = Entity::from_raw_u32(1).unwrap();
        let b = Entity::from_raw_u32(2).unwrap();
        let c = [(a, Vec3::new(10.0, 0.0, 0.0)), (b, Vec3::new(5.0, 0.0, 0.0))];
        assert_eq!(pick_target(Vec3::ZERO, &c, 25.0).unwrap().0, b);
        assert!(pick_target(Vec3::ZERO, &c, 4.0).is_none());
    }

    #[test]
    fn los_blocked_by_wall() {
        let walls = [(Vec3::new(5.0, 1.0, 0.0), Vec3::new(0.5, 2.0, 5.0))];
        assert!(!line_of_sight(Vec3::new(0.0, 1.0, 0.0), Vec3::new(10.0, 1.0, 0.0), &walls));
        assert!(line_of_sight(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.0, 10.0), &walls));
    }

    #[test]
    fn follows_only_when_far() {
        let (p, m) = follow_step(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), 3.0, 6.0, 0.1);
        assert!(!m && p == Vec3::ZERO);
        let (p, m) = follow_step(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 3.0, 6.0, 0.1);
        assert!(m && p.x > 0.0 && p.x < 7.0);
    }

    #[test]
    fn push_out_leaves_box() {
        let boxes = [(Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 1.0))];
        let p = push_out(Vec3::new(0.8, 0.0, 0.0), 0.35, &boxes);
        assert!(p.x >= 1.35 - 1e-4);
        let far = push_out(Vec3::new(5.0, 0.0, 0.0), 0.35, &boxes);
        assert_eq!(far.x, 5.0);
    }

    #[test]
    fn arrow_reaches_target_height() {
        let v = arrow_velocity(Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0));
        assert!(v.y > 0.0 && v.x > 0.0);
    }
}
