//! Player controller, Cheese Blaster weapon, viewmodel, damage / radiation handling.
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use rand::Rng;

use crate::core::*;

pub struct PlayerPlugin;

// ---- tuning ----
const EYE_HEIGHT: f32 = 1.6;
const HALF: Vec3 = Vec3::new(0.35, 0.9, 0.35); // collision half extents, centre at feet + 0.9
const WALK: f32 = 5.0;
const SPRINT: f32 = 8.5;
const JUMP_V: f32 = 7.5;
const GRAVITY: f32 = 22.0;
const STEP: f32 = 0.35;
const SENS: f32 = 0.0022;
const MAG: u32 = 30;
const START_RESERVE: u32 = 90;
const FIRE_DELAY: f32 = 0.11;
const RELOAD_TIME: f32 = 1.4;
const DAMAGE: f32 = 18.0;
const RANGE: f32 = 200.0;
const RAD_DECAY: f32 = 1.0;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Radiation>()
            .init_resource::<HealthHud>()
            .init_resource::<AmmoHud>()
            .init_resource::<Weapon>()
            .add_message::<DamageEnemy>()
            .add_message::<DamagePlayer>()
            .add_message::<PlaySfx>()
            .add_systems(OnEnter(AppState::Playing), spawn_player.in_set(SpawnSet::Entities))
            .add_systems(Update, cursor_grab)
            .add_systems(
                Update,
                (look, movement, weapon, viewmodel_anim, update_fx, damage_and_radiation, publish_hud)
                    .chain()
                    .run_if(in_state(AppState::Playing)),
            );
    }
}

// ---- components / resources ----
#[derive(Component, Default)]
struct PlayerBody {
    vel: Vec3,
    yaw: f32,
    pitch: f32,
    grounded: bool,
    bob: f32,
}
#[derive(Component)]
struct PlayerCamera;
#[derive(Component)]
struct ViewModel;
#[derive(Component)]
struct MuzzleFlash;

#[derive(Resource)]
struct Weapon {
    mag: u32,
    reserve: u32,
    cooldown: f32,
    reload: Option<f32>,
    kick: f32,   // 0..1 recoil amount, decays
    flash: f32,  // muzzle flash time left
    heat: f32,   // spread growth
}
impl Default for Weapon {
    fn default() -> Self {
        Self { mag: MAG, reserve: START_RESERVE, cooldown: 0.0, reload: None, kick: 0.0, flash: 0.0, heat: 0.0 }
    }
}

#[derive(Resource)]
struct FxAssets {
    tracer_mesh: Handle<Mesh>,
    tracer_mat: Handle<StandardMaterial>,
    spark_mesh: Handle<Mesh>,
    spark_mat: Handle<StandardMaterial>,
    blood_mat: Handle<StandardMaterial>,
}
#[derive(Component)]
struct Tracer {
    life: f32,
}
#[derive(Component)]
struct Particle {
    vel: Vec3,
    life: f32,
}

// ---- pure math (unit tested) ----
fn aabb_overlap(c1: Vec3, h1: Vec3, c2: Vec3, h2: Vec3) -> bool {
    (c1 - c2).abs().cmplt(h1 + h2 - Vec3::splat(1e-4)).all()
}

/// Resolve penetration of the mover against solids on a single axis after it has moved by `d` along it.
fn resolve_axis(center: &mut Vec3, half: Vec3, axis: usize, d: f32, solids: &[(Vec3, Vec3)]) -> bool {
    let mut hit = false;
    for &(sc, sh) in solids {
        if aabb_overlap(*center, half, sc, sh) {
            hit = true;
            if d > 0.0 {
                center[axis] = sc[axis] - sh[axis] - half[axis];
            } else if d < 0.0 {
                center[axis] = sc[axis] + sh[axis] + half[axis];
            } else {
                // already overlapping without motion: push out along shortest direction
                let side = if center[axis] >= sc[axis] { 1.0 } else { -1.0 };
                center[axis] = sc[axis] + side * (sh[axis] + half[axis]);
            }
        }
    }
    hit
}

fn overlaps_any(center: Vec3, half: Vec3, solids: &[(Vec3, Vec3)]) -> bool {
    solids.iter().any(|&(sc, sh)| aabb_overlap(center, half, sc, sh))
}

/// Swept, axis-separated move. `feet` is the feet position. Returns (new feet, grounded, hit ceiling).
fn move_and_collide(feet: Vec3, half: Vec3, delta: Vec3, solids: &[(Vec3, Vec3)]) -> (Vec3, bool, bool) {
    let mut c = feet + Vec3::Y * half.y;
    let mut grounded = false;
    let mut ceiling = false;
    // Sub-step so fast movement cannot tunnel through thin solids.
    let steps = ((delta.abs().max_element() / 0.25).ceil() as i32).clamp(1, 16);
    let d = delta / steps as f32;
    for _ in 0..steps {
        for axis in [0usize, 2] {
            if d[axis] == 0.0 {
                continue;
            }
            let before = c;
            c[axis] += d[axis];
            if resolve_axis(&mut c, half, axis, d[axis], solids) {
                // try stepping up small ledges
                let mut up = before;
                up[axis] += d[axis];
                up.y += STEP;
                if !overlaps_any(up, half, solids) {
                    c = up;
                }
            }
        }
        if d.y != 0.0 {
            c.y += d.y;
            if resolve_axis(&mut c, half, 1, d.y, solids) {
                if d.y < 0.0 {
                    grounded = true;
                } else {
                    ceiling = true;
                }
            }
        }
    }
    // Probe just below the feet for support (keeps grounded true while resting).
    if !grounded && overlaps_any(c - Vec3::Y * 0.02, half, solids) {
        grounded = true;
    }
    // Ground-plane fallback: y>=0 unless a Solid supports/occupies the footprint below.
    let feet_y = c.y - half.y;
    if feet_y <= 0.0 && !solid_below(c, half, feet_y, solids) {
        c.y = half.y;
        grounded = true;
    }
    (c - Vec3::Y * half.y, grounded, ceiling)
}

/// True if any solid's footprint lies under the mover with its top at or below `feet_y + STEP` (a real floor).
fn solid_below(c: Vec3, half: Vec3, feet_y: f32, solids: &[(Vec3, Vec3)]) -> bool {
    solids.iter().any(|&(sc, sh)| {
        (c.x - sc.x).abs() < half.x + sh.x && (c.z - sc.z).abs() < half.z + sh.z && sc.y + sh.y <= feet_y + STEP && sc.y + sh.y < 0.0
    })
}

fn wish_dir(yaw: f32, forward: f32, right: f32) -> Vec3 {
    let rot = Quat::from_rotation_y(yaw);
    let v = rot * Vec3::new(right, 0.0, -forward);
    if v.length_squared() > 1.0 { v.normalize() } else { v }
}

fn ray_sphere(o: Vec3, d: Vec3, c: Vec3, r: f32) -> Option<f32> {
    let oc = o - c;
    let b = oc.dot(d);
    let cc = oc.dot(oc) - r * r;
    let disc = b * b - cc;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    if t >= 0.0 {
        Some(t)
    } else if -b + disc.sqrt() >= 0.0 {
        Some(0.0)
    } else {
        None
    }
}

fn ray_aabb(o: Vec3, d: Vec3, c: Vec3, h: Vec3) -> Option<f32> {
    let (mut tmin, mut tmax) = (0.0f32, f32::MAX);
    for i in 0..3 {
        if d[i].abs() < 1e-8 {
            if (o[i] - c[i]).abs() > h[i] {
                return None;
            }
        } else {
            let inv = 1.0 / d[i];
            let (mut t1, mut t2) = ((c[i] - h[i] - o[i]) * inv, (c[i] + h[i] - o[i]) * inv);
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

fn view_rot(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

// ---- systems ----
fn spawn_player(
    mut commands: Commands,
    spec: Res<LevelSpec>,
    existing: Query<(), With<Player>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut weapon: ResMut<Weapon>,
    mut rad: ResMut<Radiation>,
) {
    if !existing.is_empty() {
        return;
    }
    *weapon = Weapon::default();
    rad.0 = 0.0;

    commands.insert_resource(FxAssets {
        tracer_mesh: meshes.add(Cuboid::new(0.015, 0.015, 1.0)),
        tracer_mat: mats.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.9, 0.3),
            emissive: crate::render::mats::glow(12.0, 9.0, 1.5),
            unlit: true,
            ..default()
        }),
        spark_mesh: meshes.add(Cuboid::new(0.05, 0.05, 0.05)),
        spark_mat: mats.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.8, 0.2),
            emissive: crate::render::mats::glow(8.0, 5.0, 0.5),
            unlit: true,
            ..default()
        }),
        blood_mat: mats.add(StandardMaterial {
            base_color: Color::srgb(0.7, 0.1, 0.05),
            emissive: crate::render::mats::glow(2.0, 0.2, 0.1),
            unlit: true,
            ..default()
        }),
    });

    use crate::render::procvm;
    let m = procvm::metal(&mut images, [0.16, 0.17, 0.19], 0.9);
    let metal = mats.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(m.color), normal_map_texture: Some(m.normal), metallic_roughness_texture: Some(m.mr),
        metallic: 1.0, perceptual_roughness: 1.0,
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(2.0, 2.0)),
        ..default()
    });
    let d = procvm::metal(&mut images, [0.012, 0.012, 0.014], 0.7);
    let dark = mats.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(d.color), normal_map_texture: Some(d.normal), metallic_roughness_texture: Some(d.mr),
        metallic: 0.8, perceptual_roughness: 0.9, clearcoat: 0.3, clearcoat_perceptual_roughness: 0.4,
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(2.0, 2.0)),
        ..default()
    });
    let cheese = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.8, 0.1),
        emissive: crate::render::mats::glow(7.0, 3.2, 0.1),
        perceptual_roughness: 0.2,
        ..default()
    });
    let f = procvm::fur(&mut images, [0.85, 0.5, 0.2]);
    let fur = mats.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(f.color), normal_map_texture: Some(f.normal), metallic_roughness_texture: Some(f.mr),
        perceptual_roughness: 1.0, reflectance: 0.2,
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(2.0, 2.0)),
        ..default()
    });
    let flash_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.9, 0.4),
        emissive: crate::render::mats::glow(30.0, 22.0, 4.0),
        unlit: true,
        ..default()
    });

    let player = commands
        .spawn((
            Player,
            PlayerBody::default(),
            Health { hp: 100.0, max: 100.0 },
            Transform::from_translation(spec.player_spawn),
            Visibility::default(),
            LevelEntity,
        ))
        .id();

    let cam = commands
        .spawn((
            PlayerCamera,
            Camera3d::default(),
            Projection::Perspective(PerspectiveProjection { fov: 80f32.to_radians(), near: 0.05, ..default() }),
            Transform::from_xyz(0.0, EYE_HEIGHT, 0.0),
            ChildOf(player),
        ))
        .id();

    // Viewmodel: blaster built from primitives.
    let vm = commands
        .spawn((ViewModel, Transform::from_xyz(0.26, -0.25, -0.55).with_scale(Vec3::splat(0.85)), Visibility::default(), ChildOf(cam)))
        .id();
    let mut part = |mesh: Mesh, mat: &Handle<StandardMaterial>, t: Transform| {
        let h = meshes.add(mesh);
        commands.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), t, ChildOf(vm)));
    };
    use std::f32::consts::FRAC_PI_2;
    let rx = Quat::from_rotation_x(FRAC_PI_2);
    let brass = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.62, 0.22), metallic: 1.0, perceptual_roughness: 0.28, ..default() });
    let rubber = mats.add(StandardMaterial { base_color: Color::srgb(0.035, 0.035, 0.04), perceptual_roughness: 0.92, ..default() });
    let glass = mats.add(StandardMaterial { base_color: Color::srgba(0.7, 0.9, 1.0, 0.22), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.04, reflectance: 0.7, ..default() });
    let gauge = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.8, 0.2), emissive: crate::render::mats::glow(0.3, 3.0, 0.4), ..default() });
    let wedge = mats.add(StandardMaterial { base_color: Color::srgb(0.9, 0.55, 0.05), perceptual_roughness: 0.5, ..default() });
    // receiver (two-part: lower body + upper slide) with top rail and ejection port
    part(Cuboid::new(0.075, 0.07, 0.36).into(), &metal, Transform::from_xyz(0.0, -0.02, 0.0));
    part(Cuboid::new(0.062, 0.05, 0.34).into(), &dark, Transform::from_xyz(0.0, 0.035, -0.01));
    part(Cuboid::new(0.02, 0.012, 0.30).into(), &metal, Transform::from_xyz(0.0, 0.066, -0.01)); // rail
    for i in 0..5 {
        part(Cuboid::new(0.066, 0.012, 0.012).into(), &dark, Transform::from_xyz(0.0, 0.0, 0.15 - i as f32 * 0.022)); // rear serrations
    }
    // barrel shroud + ribs + inner barrel + brass muzzle
    part(Cylinder::new(0.034, 0.30).mesh().resolution(48).build(), &metal, Transform::from_xyz(0.0, 0.01, -0.33).with_rotation(rx));
    for i in 0..4 {
        part(Cylinder::new(0.038, 0.014).mesh().resolution(40).build(), &dark, Transform::from_xyz(0.0, 0.01, -0.22 - i as f32 * 0.07).with_rotation(rx));
    }
    part(Cylinder::new(0.02, 0.12).mesh().resolution(32).build(), &dark, Transform::from_xyz(0.0, 0.01, -0.54).with_rotation(rx));
    part(Cylinder::new(0.03, 0.03).mesh().resolution(40).build(), &brass, Transform::from_xyz(0.0, 0.01, -0.6).with_rotation(rx));
    // cheese cell: glass tube on top, glowing core, brass end caps, wedge magazine below
    part(Cylinder::new(0.034, 0.20).mesh().resolution(48).build(), &glass, Transform::from_xyz(0.0, 0.1, -0.06).with_rotation(rx));
    part(Cylinder::new(0.022, 0.19).mesh().resolution(48).build(), &cheese, Transform::from_xyz(0.0, 0.1, -0.06).with_rotation(rx));
    for z in [0.045, -0.165] {
        part(Cylinder::new(0.038, 0.02).mesh().resolution(40).build(), &brass, Transform::from_xyz(0.0, 0.1, z).with_rotation(rx));
    }
    part(Cuboid::new(0.01, 0.04, 0.03).into(), &dark, Transform::from_xyz(0.0, 0.07, 0.0)); // cell bracket
    part(Cuboid::new(0.01, 0.04, 0.03).into(), &dark, Transform::from_xyz(0.0, 0.07, -0.12));
    part(Cylinder::new(0.055, 0.075).mesh().resolution(3).build(), &wedge, Transform::from_xyz(0.0, -0.095, -0.07).with_rotation(Quat::from_rotation_y(FRAC_PI_2) * Quat::from_rotation_z(0.0)));
    // pressure gauge on the side
    part(Cylinder::new(0.016, 0.01).into(), &gauge, Transform::from_xyz(0.04, 0.01, 0.06).with_rotation(Quat::from_rotation_z(FRAC_PI_2)));
    // grip, trigger guard, stock
    part(Cuboid::new(0.05, 0.15, 0.06).into(), &rubber, Transform::from_xyz(0.0, -0.13, 0.12).with_rotation(Quat::from_rotation_x(0.28)));
    part(Torus::new(0.012, 0.03).mesh().minor_resolution(16).major_resolution(32).build(), &metal, Transform::from_xyz(0.0, -0.075, 0.04).with_rotation(Quat::from_rotation_z(FRAC_PI_2)));
    part(Cuboid::new(0.05, 0.09, 0.14).into(), &rubber, Transform::from_xyz(0.0, -0.01, 0.24));
    // paws: ico-sphere palms + knuckle/finger spheres (fur texture)
    let ball = |r: f32| Sphere::new(r).mesh().ico(4).unwrap();
    part(ball(0.055), &fur, Transform::from_xyz(-0.005, -0.19, 0.115).with_scale(Vec3::new(1.0, 0.9, 1.2)));
    for i in 0..4 {
        part(ball(0.017), &fur, Transform::from_xyz(-0.03 + i as f32 * 0.02, -0.17 + (i as f32 - 1.5).abs() * -0.004, 0.065));
    }
    part(ball(0.05), &fur, Transform::from_xyz(-0.03, -0.045, -0.19).with_scale(Vec3::new(1.0, 0.8, 1.3)));
    for i in 0..4 {
        part(ball(0.016), &fur, Transform::from_xyz(-0.055 + i as f32 * 0.019, -0.05 + (i as f32 - 1.5).abs() * -0.004, -0.255));
    }
    part(ball(0.017), &fur, Transform::from_xyz(0.0, -0.06, -0.15)); // thumb
    part(ball(0.026), &fur, Transform::from_xyz(-0.01, -0.07, -0.01).with_scale(Vec3::new(1.0, 0.9, 2.0))); // forearm cuff
    // muzzle flash
    let flash_mesh = meshes.add(Sphere::new(0.07));
    commands.spawn((
        MuzzleFlash,
        Mesh3d(flash_mesh),
        MeshMaterial3d(flash_mat),
        Transform::from_xyz(0.0, 0.03, -0.6).with_scale(Vec3::new(1.0, 1.0, 1.8)),
        Visibility::Hidden,
        ChildOf(vm),
    ));
    commands.spawn((
        PointLight { intensity: 80_000.0, color: Color::srgb(1.0, 0.8, 0.4), range: 12.0, shadow_maps_enabled: false, ..default() },
        Transform::from_xyz(0.0, 0.03, -0.7),
        MuzzleLight,
        Visibility::Hidden,
        ChildOf(vm),
    ));
}

#[derive(Component)]
struct MuzzleLight;

fn cursor_grab(state: Res<State<AppState>>, mut cursor: Single<&mut CursorOptions>) {
    let grab = *state.get() == AppState::Playing;
    let mode = if grab { CursorGrabMode::Locked } else { CursorGrabMode::None };
    if cursor.grab_mode != mode {
        cursor.grab_mode = mode;
        cursor.visible = !grab;
    }
}

fn look(
    motion: Res<AccumulatedMouseMotion>,
    mut player: Query<(&mut PlayerBody, &mut Transform), With<Player>>,
    mut cam: Query<&mut Transform, (With<PlayerCamera>, Without<Player>)>,
    weapon: Res<Weapon>,
) {
    let Ok((mut body, mut tf)) = player.single_mut() else { return };
    body.yaw -= motion.delta.x * SENS;
    body.pitch = (body.pitch - motion.delta.y * SENS).clamp(-1.5, 1.5);
    tf.rotation = Quat::from_rotation_y(body.yaw);
    if let Ok(mut c) = cam.single_mut() {
        let pitch = (body.pitch + weapon.kick * 0.03).clamp(-1.55, 1.55);
        c.rotation = Quat::from_rotation_x(pitch);
    }
}

fn movement(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut player: Query<(&mut PlayerBody, &mut Transform), With<Player>>,
    solids: Query<(&GlobalTransform, &Solid)>,
    spec: Res<LevelSpec>,
) {
    let Ok((mut body, mut tf)) = player.single_mut() else { return };
    let dt = time.delta_secs().min(0.05);
    let axis = |p: KeyCode, n: KeyCode| keys.pressed(p) as i32 as f32 - keys.pressed(n) as i32 as f32;
    let (f, r) = (axis(KeyCode::KeyW, KeyCode::KeyS), axis(KeyCode::KeyD, KeyCode::KeyA));
    let sprint = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let speed = if sprint && f > 0.0 { SPRINT } else { WALK };
    let wish = wish_dir(body.yaw, f, r) * speed;

    // acceleration: snappy on ground, floaty in air
    let accel = if body.grounded { 14.0 } else { 3.5 };
    let k = (accel * dt).min(1.0);
    body.vel.x += (wish.x - body.vel.x) * k;
    body.vel.z += (wish.z - body.vel.z) * k;
    body.vel.y -= GRAVITY * dt;
    if body.grounded && keys.just_pressed(KeyCode::Space) {
        body.vel.y = JUMP_V;
        body.grounded = false;
    }

    let list: Vec<(Vec3, Vec3)> = solids.iter().map(|(g, s)| (g.translation(), s.half)).collect();
    let (pos, grounded, ceiling) = move_and_collide(tf.translation, HALF, body.vel * dt, &list);
    let moved = pos - tf.translation;
    tf.translation = pos;
    body.grounded = grounded;
    if grounded && body.vel.y < 0.0 {
        body.vel.y = 0.0;
    }
    if ceiling && body.vel.y > 0.0 {
        body.vel.y = 0.0;
    }
    // blocked horizontally -> kill that velocity component
    if moved.x.abs() < (body.vel.x * dt).abs() * 0.5 {
        body.vel.x = 0.0;
    }
    if moved.z.abs() < (body.vel.z * dt).abs() * 0.5 {
        body.vel.z = 0.0;
    }
    // keep inside level bounds if provided
    if spec.half_extent > 0.0 {
        let h = spec.half_extent - 0.5;
        tf.translation.x = tf.translation.x.clamp(-h, h);
        tf.translation.z = tf.translation.z.clamp(-h, h);
    }
    // safety net
    if tf.translation.y < -60.0 {
        tf.translation = spec.player_spawn;
        body.vel = Vec3::ZERO;
    }
    let hspeed = Vec2::new(body.vel.x, body.vel.z).length();
    if body.grounded {
        body.bob += hspeed * dt * 1.6;
    }
}

#[allow(clippy::too_many_arguments)]
fn weapon(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut weapon: ResMut<Weapon>,
    player: Query<(&PlayerBody, &Transform), With<Player>>,
    hostiles: Query<(Entity, &GlobalTransform, Option<&Boss>, Option<&Enemy>), With<Hostile>>,
    solids: Query<(&GlobalTransform, &Solid)>,
    fx: Option<Res<FxAssets>>,
    mut commands: Commands,
    mut dmg: MessageWriter<DamageEnemy>,
    mut sfx: MessageWriter<PlaySfx>,
) {
    let dt = time.delta_secs();
    weapon.cooldown = (weapon.cooldown - dt).max(0.0);
    weapon.kick = (weapon.kick - dt * 6.0).max(0.0);
    weapon.heat = (weapon.heat - dt * 1.5).max(0.0);
    weapon.flash = (weapon.flash - dt).max(0.0);

    // reload progress
    if let Some(t) = weapon.reload {
        let t = t - dt;
        if t <= 0.0 {
            let need = MAG - weapon.mag;
            let take = need.min(weapon.reserve);
            weapon.mag += take;
            weapon.reserve -= take;
            weapon.reload = None;
        } else {
            weapon.reload = Some(t);
        }
        return;
    }
    let want_reload = keys.just_pressed(KeyCode::KeyR) && weapon.mag < MAG && weapon.reserve > 0;
    if want_reload {
        weapon.reload = Some(RELOAD_TIME);
        return;
    }
    if !mouse.pressed(MouseButton::Left) || weapon.cooldown > 0.0 {
        return;
    }
    if weapon.mag == 0 {
        if weapon.reserve > 0 {
            weapon.reload = Some(RELOAD_TIME);
        }
        weapon.cooldown = 0.2;
        return;
    }
    let Ok((body, tf)) = player.single() else { return };
    let Some(fx) = fx else { return };

    weapon.mag -= 1;
    weapon.cooldown = FIRE_DELAY;
    weapon.kick = (weapon.kick + 0.5).min(1.5);
    weapon.heat = (weapon.heat + 0.25).min(1.0);
    weapon.flash = 0.05;
    sfx.write(PlaySfx(Sfx::Shot));

    let mut rng = rand::rng();
    let spread = 0.006 + 0.02 * weapon.heat + if body.grounded { 0.0 } else { 0.015 };
    let rot = view_rot(body.yaw, body.pitch);
    let local = Vec3::new(rng.random_range(-spread..spread), rng.random_range(-spread..spread), -1.0).normalize();
    let dir = rot * local;
    let origin = tf.translation + Vec3::Y * EYE_HEIGHT;
    let muzzle = origin + rot * Vec3::new(0.26, -0.22, -0.6);

    // nearest hit
    let mut best_t = RANGE;
    let mut hit_enemy: Option<Entity> = None;
    if dir.y < -1e-4 {
        let t = -origin.y / dir.y;
        if t > 0.0 && t < best_t {
            best_t = t;
        }
    }
    for (g, s) in solids.iter() {
        if let Some(t) = ray_aabb(origin, dir, g.translation(), s.half) {
            if t < best_t {
                best_t = t;
            }
        }
    }
    let solid_t = best_t;
    for (e, g, boss, enemy) in hostiles.iter() {
        let (up, r) = if boss.is_some() {
            (1.4, 1.7)
        } else {
            match enemy.map(|e| e.kind) {
                Some(EnemyKind::RatBrute) => (0.7, 1.0),
                Some(EnemyKind::Mouse) => (0.2, 0.45),
                _ => (0.35, 0.7),
            }
        };
        if let Some(t) = ray_sphere(origin, dir, g.translation() + Vec3::Y * up, r) {
            if t < best_t {
                best_t = t;
                hit_enemy = Some(e);
            }
        }
    }
    let end = origin + dir * best_t;
    let hit_something = best_t < RANGE;
    if let Some(e) = hit_enemy {
        dmg.write(DamageEnemy { target: e, amount: DAMAGE });
        sfx.write(PlaySfx(Sfx::Hit));
    }
    let _ = solid_t;

    // tracer
    let len = (end - muzzle).length().max(0.1);
    let mid = (end + muzzle) * 0.5;
    commands.spawn((
        Mesh3d(fx.tracer_mesh.clone()),
        MeshMaterial3d(fx.tracer_mat.clone()),
        Transform::from_translation(mid).looking_at(end, Vec3::Y).with_scale(Vec3::new(1.0, 1.0, len)),
        Tracer { life: 0.06 },
    ));
    // muzzle cheese-crumb spray + ejected crumb from the port
    for i in 0..6 {
        let side = rot * Vec3::X;
        let v = dir * rng.random_range(2.0..5.0) + side * rng.random_range(-0.8..0.8) + Vec3::Y * rng.random_range(0.0..1.2)
            + if i == 0 { side * 2.0 + Vec3::Y * 1.5 } else { Vec3::ZERO };
        commands.spawn((
            Mesh3d(fx.spark_mesh.clone()),
            MeshMaterial3d(fx.spark_mat.clone()),
            Transform::from_translation(if i == 0 { muzzle + rot * Vec3::new(0.0, 0.1, 0.5) } else { muzzle }),
            Particle { vel: v, life: rng.random_range(0.2..0.45) },
        ));
    }
    // impact particles
    if hit_something {
        let mat = if hit_enemy.is_some() { fx.blood_mat.clone() } else { fx.spark_mat.clone() };
        for _ in 0..8 {
            let v = Vec3::new(rng.random_range(-1.0..1.0), rng.random_range(0.2..1.5), rng.random_range(-1.0..1.0)) * 3.0 - dir * 1.5;
            commands.spawn((
                Mesh3d(fx.spark_mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(end - dir * 0.05),
                Particle { vel: v, life: rng.random_range(0.25..0.5) },
            ));
        }
    }
}

fn viewmodel_anim(
    time: Res<Time>,
    weapon: Res<Weapon>,
    motion: Res<AccumulatedMouseMotion>,
    player: Query<&PlayerBody, With<Player>>,
    mut vm: Query<&mut Transform, With<ViewModel>>,
    mut flash: Query<&mut Visibility, (With<MuzzleFlash>, Without<MuzzleLight>)>,
    mut light: Query<&mut Visibility, (With<MuzzleLight>, Without<MuzzleFlash>)>,
) {
    let Ok(body) = player.single() else { return };
    let t = time.elapsed_secs();
    let hspeed = Vec2::new(body.vel.x, body.vel.z).length();
    let amp = if body.grounded { (hspeed / WALK).min(1.6) } else { 0.0 };
    let bob = Vec3::new((body.bob).sin() * 0.012, (body.bob * 2.0).sin().abs() * 0.012, 0.0) * amp;
    let idle = Vec3::new(0.0, (t * 1.6).sin() * 0.002, 0.0);
    let sway = Vec3::new(-motion.delta.x * 0.0004, motion.delta.y * 0.0004, 0.0).clamp_length_max(0.03);
    let reload_dip = weapon.reload.map(|r| (r / RELOAD_TIME * std::f32::consts::PI).sin() * 0.18).unwrap_or(0.0);
    let kick = Vec3::new(0.0, 0.0, weapon.kick * 0.05);
    let sprint_tilt = if hspeed > WALK + 0.5 { 0.25 } else { 0.0 };
    if let Ok(mut tf) = vm.single_mut() {
        let target = Vec3::new(0.26, -0.25, -0.55) + bob + idle + sway + kick - Vec3::Y * reload_dip;
        tf.translation = tf.translation.lerp(target, 0.35);
        let rot = Quat::from_euler(EulerRot::XYZ, weapon.kick * 0.06 + reload_dip * 1.5 - sway.y * 1.2 + bob.y * 1.5, sprint_tilt * 0.3 - sway.x * 1.5, -sprint_tilt * 0.2 - sway.x * 1.2 + bob.x * 2.0);
        tf.rotation = tf.rotation.slerp(rot, 0.3);
    }
    let vis = if weapon.flash > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut flash {
        *v = vis;
    }
    for mut v in &mut light {
        *v = vis;
    }
}

fn update_fx(
    time: Res<Time>,
    mut commands: Commands,
    mut tracers: Query<(Entity, &mut Tracer)>,
    mut particles: Query<(Entity, &mut Particle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut t) in &mut tracers {
        t.life -= dt;
        if t.life <= 0.0 {
            commands.entity(e).despawn();
        }
    }
    for (e, mut p, mut tf) in &mut particles {
        p.life -= dt;
        if p.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        p.vel.y -= 9.8 * dt;
        tf.translation += p.vel * dt;
        if tf.translation.y < 0.02 {
            tf.translation.y = 0.02;
            p.vel = Vec3::ZERO;
        }
        tf.scale = Vec3::splat((p.life * 3.0).clamp(0.1, 1.0));
    }
}

fn damage_and_radiation(
    time: Res<Time>,
    mut hits: MessageReader<DamagePlayer>,
    mut sfx: MessageWriter<PlaySfx>,
    mut player: Query<(&mut Health, &Transform), With<Player>>,
    mut rad: ResMut<Radiation>,
    spec: Res<LevelSpec>,
    mut next: ResMut<NextState<AppState>>,
) {
    let Ok((mut hp, tf)) = player.single_mut() else {
        hits.clear();
        return;
    };
    for h in hits.read() {
        hp.hp -= h.amount;
        sfx.write(PlaySfx(Sfx::Hurt));
    }
    hp.hp = hp.hp.min(hp.max);
    // Slow decay outside radiation zones.
    let inside = spec.radiation_zones.iter().any(|(c, r)| c.distance(tf.translation) < *r);
    if !inside {
        rad.0 = (rad.0 - RAD_DECAY * time.delta_secs()).max(0.0);
    }
    if hp.hp <= 0.0 || rad.0 >= 100.0 {
        next.set(AppState::Lost);
    }
}

fn publish_hud(
    weapon: Res<Weapon>,
    player: Query<&Health, With<Player>>,
    mut hp_hud: ResMut<HealthHud>,
    mut ammo: ResMut<AmmoHud>,
) {
    ammo.mag = weapon.mag;
    ammo.reserve = weapon.reserve;
    if let Ok(h) = player.single() {
        hp_hud.hp = h.hp.max(0.0);
        hp_hud.max = h.max;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor() -> Vec<(Vec3, Vec3)> {
        vec![]
    }

    #[test]
    fn falls_to_ground_plane() {
        let (p, g, _) = move_and_collide(Vec3::new(0.0, 2.0, 0.0), HALF, Vec3::new(0.0, -5.0, 0.0), &floor());
        assert!(g && p.y.abs() < 1e-4);
    }

    #[test]
    fn wall_blocks_x() {
        let wall = vec![(Vec3::new(3.0, 1.0, 0.0), Vec3::new(0.5, 3.0, 5.0))];
        let (p, _, _) = move_and_collide(Vec3::ZERO, HALF, Vec3::new(5.0, 0.0, 0.0), &wall);
        assert!((p.x - (2.5 - HALF.x)).abs() < 1e-4, "x={}", p.x);
    }

    #[test]
    fn wall_slides_along_z() {
        let wall = vec![(Vec3::new(3.0, 1.0, 0.0), Vec3::new(0.5, 3.0, 5.0))];
        let (p, _, _) = move_and_collide(Vec3::ZERO, HALF, Vec3::new(5.0, 0.0, 2.0), &wall);
        assert!(p.z > 1.9);
    }

    #[test]
    fn lands_on_solid_floor() {
        // floor top at y = 3
        let fl = vec![(Vec3::new(0.0, 2.0, 0.0), Vec3::new(10.0, 1.0, 10.0))];
        let (p, g, _) = move_and_collide(Vec3::new(0.0, 5.0, 0.0), HALF, Vec3::new(0.0, -4.0, 0.0), &fl);
        assert!(g && (p.y - 3.0).abs() < 1e-3, "y={}", p.y);
    }

    #[test]
    fn sunken_floor_not_clamped_to_zero() {
        let fl = vec![(Vec3::new(0.0, -4.0, 0.0), Vec3::new(10.0, 1.0, 10.0))]; // top at -3
        let (p, g, _) = move_and_collide(Vec3::new(0.0, 0.0, 0.0), HALF, Vec3::new(0.0, -5.0, 0.0), &fl);
        assert!(g && (p.y + 3.0).abs() < 1e-3, "y={}", p.y);
    }

    #[test]
    fn ceiling_stops_jump() {
        let ceil = vec![(Vec3::new(0.0, 3.0, 0.0), Vec3::new(5.0, 0.5, 5.0))]; // bottom at 2.5
        let (p, _, c) = move_and_collide(Vec3::ZERO, HALF, Vec3::new(0.0, 3.0, 0.0), &ceil);
        assert!(c && (p.y + HALF.y * 2.0 - 2.5).abs() < 1e-3, "y={}", p.y);
    }

    #[test]
    fn steps_up_small_ledge() {
        let ledge = vec![(Vec3::new(2.0, 0.15, 0.0), Vec3::new(0.5, 0.15, 3.0))]; // 0.3 high
        let (p, _, _) = move_and_collide(Vec3::ZERO, HALF, Vec3::new(3.0, 0.0, 0.0), &ledge);
        assert!(p.x > 2.0);
    }

    #[test]
    fn no_tunnel_through_thin_wall() {
        let wall = vec![(Vec3::new(2.0, 1.0, 0.0), Vec3::new(0.05, 3.0, 5.0))];
        let (p, _, _) = move_and_collide(Vec3::ZERO, HALF, Vec3::new(6.0, 0.0, 0.0), &wall);
        assert!(p.x < 2.0);
    }

    #[test]
    fn wish_dir_forward_is_neg_z() {
        let d = wish_dir(0.0, 1.0, 0.0);
        assert!((d - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-5);
        let d = wish_dir(0.0, 1.0, 1.0);
        assert!((d.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn ray_sphere_hits_and_misses() {
        let t = ray_sphere(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(0.0, 0.0, -5.0), 1.0).unwrap();
        assert!((t - 4.0).abs() < 1e-4);
        assert!(ray_sphere(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(3.0, 0.0, -5.0), 1.0).is_none());
        assert!(ray_sphere(Vec3::ZERO, Vec3::Z, Vec3::new(0.0, 0.0, -5.0), 1.0).is_none());
    }

    #[test]
    fn ray_aabb_hits_and_misses() {
        let t = ray_aabb(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(0.0, 0.0, -5.0), Vec3::splat(1.0)).unwrap();
        assert!((t - 4.0).abs() < 1e-4);
        assert!(ray_aabb(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(5.0, 0.0, -5.0), Vec3::splat(1.0)).is_none());
        assert!(ray_aabb(Vec3::ZERO, Vec3::Z, Vec3::new(0.0, 0.0, -5.0), Vec3::splat(1.0)).is_none());
    }
}
