//! Rats, mice and RatBrutes: procedural models, AI, damage handling and a trickle wave spawner.
use bevy::prelude::*;
use crate::core::*;
use rand::Rng;

// ---------------- config ----------------
/// If the level lists fewer than this many enemy spawns, extra enemies trickle in at the edges.
pub const WAVE_MIN_SPAWNS: usize = 10;
/// Max simultaneously alive enemies the wave spawner will build up to.
pub const WAVE_CAP: usize = 16;
pub const WAVE_INTERVAL: f32 = 6.0;
pub const WAVE_MIN_PLAYER_DIST: f32 = 25.0;
const DYING_TIME: f32 = 3.0;
const SPLAT_LIFETIME: f32 = 20.0;

#[derive(Clone, Copy)]
pub struct Stats {
    pub hp: f32, pub speed: f32, pub damage: f32, pub attack_range: f32, pub cooldown: f32,
    pub notice: f32, pub scale: f32, pub radius: f32, pub leaps: bool,
}
pub fn stats(kind: EnemyKind) -> Stats {
    match kind {
        EnemyKind::Rat => Stats { hp: 30.0, speed: 3.6, damage: 8.0, attack_range: 1.3, cooldown: 1.0, notice: 18.0, scale: 1.0, radius: 0.3, leaps: false },
        EnemyKind::Mouse => Stats { hp: 10.0, speed: 6.2, damage: 4.0, attack_range: 3.2, cooldown: 1.6, notice: 15.0, scale: 0.6, radius: 0.2, leaps: true },
        EnemyKind::RatBrute => Stats { hp: 160.0, speed: 2.0, damage: 24.0, attack_range: 2.4, cooldown: 1.5, notice: 22.0, scale: 2.6, radius: 0.8, leaps: false },
    }
}

// ---------------- pure AI math ----------------
pub mod ai_math {
    use bevy::prelude::*;
    /// (center, half extents)
    pub type Box3 = (Vec3, Vec3);
    pub const STEP_HEIGHT: f32 = 0.3;
    pub const BODY_HEIGHT: f32 = 0.8;

    /// Does this solid obstruct a body whose feet are at `y`?
    pub fn relevant(b: &Box3, y: f32) -> bool {
        let top = b.0.y + b.1.y; let bottom = b.0.y - b.1.y;
        top >= y + STEP_HEIGHT && bottom <= y + BODY_HEIGHT
    }
    pub fn blocked(p: Vec3, radius: f32, solids: &[Box3]) -> bool {
        solids.iter().any(|b| relevant(b, p.y)
            && (p.x - b.0.x).abs() < b.1.x + radius && (p.z - b.0.z).abs() < b.1.z + radius)
    }
    /// Move by `delta` on XZ, sliding along obstacles (axis-separated).
    pub fn slide_move(pos: Vec3, delta: Vec3, radius: f32, solids: &[Box3]) -> Vec3 {
        let mut p = pos;
        let tx = Vec3::new(pos.x + delta.x, pos.y, pos.z);
        if !blocked(tx, radius, solids) { p.x = tx.x; }
        let tz = Vec3::new(p.x, pos.y, pos.z + delta.z);
        if !blocked(tz, radius, solids) { p.z = tz.z; }
        p
    }
    /// Pick a heading near `dir` (unit, XZ) that is not blocked `probe` metres ahead.
    pub fn steer(pos: Vec3, dir: Vec3, radius: f32, probe: f32, solids: &[Box3]) -> Vec3 {
        let dir = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        if dir == Vec3::ZERO { return dir; }
        for deg in [0.0f32, 35.0, -35.0, 70.0, -70.0, 110.0, -110.0, 160.0] {
            let d = Quat::from_rotation_y(deg.to_radians()) * dir;
            if !blocked(pos + d * probe, radius, solids) { return d; }
        }
        dir
    }
    /// Segment (XZ) against solids that matter at height `y`. True = clear line of sight.
    pub fn has_los(from: Vec3, to: Vec3, solids: &[Box3]) -> bool {
        let y = from.y;
        !solids.iter().any(|b| relevant(b, y - 0.3) && segment_hits_rect(from, to, b))
    }
    pub fn segment_hits_rect(a: Vec3, b: Vec3, bx: &Box3) -> bool {
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        let d = [b.x - a.x, b.z - a.z];
        let o = [a.x, a.z];
        let lo = [bx.0.x - bx.1.x, bx.0.z - bx.1.z];
        let hi = [bx.0.x + bx.1.x, bx.0.z + bx.1.z];
        for i in 0..2 {
            if d[i].abs() < 1e-6 {
                if o[i] < lo[i] || o[i] > hi[i] { return false; }
            } else {
                let (mut ta, mut tb) = ((lo[i] - o[i]) / d[i], (hi[i] - o[i]) / d[i]);
                if ta > tb { std::mem::swap(&mut ta, &mut tb); }
                t0 = t0.max(ta); t1 = t1.min(tb);
                if t0 > t1 { return false; }
            }
        }
        true
    }
    /// Yaw so that local -Z faces `dir`.
    pub fn yaw_for(dir: Vec3) -> f32 { (-dir.x).atan2(-dir.z) }
    /// Point on a square perimeter of half-size `half`, `t` in 0..1.
    pub fn perimeter_point(t: f32, half: f32) -> Vec2 {
        let t = t.rem_euclid(1.0) * 4.0;
        let (side, u) = (t.floor() as i32, t.fract() * 2.0 - 1.0);
        match side { 0 => Vec2::new(u * half, -half), 1 => Vec2::new(half, u * half), 2 => Vec2::new(-u * half, half), _ => Vec2::new(-half, -u * half) }
    }
    /// Weighted kind pick for wave spawns: r in 0..1.
    pub fn pick_kind(r: f32) -> crate::core::EnemyKind {
        use crate::core::EnemyKind::*;
        if r < 0.45 { Rat } else if r < 0.88 { Mouse } else { RatBrute }
    }
}
use ai_math::Box3;

// ---------------- components & resources ----------------
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AiState { Idle, Wander, Chase, Attack, Leap }

#[derive(Component)]
struct EnemyAi {
    state: AiState, timer: f32, wander_dir: Vec3, knock: Vec3, stagger: f32, cooldown: f32,
    move_amt: f32, anim_t: f32, leap_vy: f32, leap_dir: Vec3, hit_done: bool, ground_y: f32, squeak_cd: f32,
}
#[derive(Component)] struct Dying { t: f32 }
#[derive(Component)] struct Splat { t: f32 }
#[derive(Component)] struct Leg { owner: Entity, phase: f32 }
#[derive(Component)] struct TailSeg { owner: Entity, idx: u32 }

#[derive(Resource, Default)]
struct WaveState { timer: f32 }

#[derive(Resource)]
struct EnemyAssets {
    sphere: Handle<Mesh>, capsule: Handle<Mesh>, cuboid: Handle<Mesh>, cone: Handle<Mesh>, disc: Handle<Mesh>,
    fur: [Handle<StandardMaterial>; 3], skin: Handle<StandardMaterial>, eye: Handle<StandardMaterial>,
    tooth: Handle<StandardMaterial>, lump: Handle<StandardMaterial>, splat: Handle<StandardMaterial>,
    shells: [[Handle<StandardMaterial>; 4]; 3], whisker: Handle<StandardMaterial>, tail_skin: Handle<StandardMaterial>,
}

// ---------------- procedural fur textures ----------------
fn fur_hash(x: i32, y: i32, s: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ s.wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}
fn fur_mips(mut w: u32, mut h: u32, base: Vec<u8>) -> (Vec<u8>, u32) {
    let (mut out, mut prev, mut lv) = (base.clone(), base, 1);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh { for x in 0..nw { for c in 0..4usize {
            let mut sum = 0u32;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] { sum += prev[((((y * 2 + dy).min(h - 1)) * w + (x * 2 + dx).min(w - 1)) * 4) as usize + c] as u32; }
            next[((y * nw + x) * 4) as usize + c] = (sum / 4) as u8;
        } } }
        out.extend_from_slice(&next); prev = next; w = nw; h = nh; lv += 1;
    }
    (out, lv)
}
fn fur_image(w: u32, h: u32, data: Vec<u8>, srgb: bool) -> Image {
    use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let fmt = if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
    let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, data.clone(), fmt, bevy::asset::RenderAssetUsages::default());
    let (full, lv) = fur_mips(w, h, data);
    img.data = Some(full);
    img.texture_descriptor.mip_level_count = lv;
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear, min_filter: ImageFilterMode::Linear, mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8, ..default()
    });
    img
}
/// Strand height field, elongated along v (fur runs along the body).
fn strand(x: u32, y: u32, w: u32, h: u32, seed: u32) -> f32 {
    let (fx, fy) = (x as f32 / w as f32 * 48.0, y as f32 / h as f32 * 10.0);
    let (xi, yi) = (fx.floor() as i32, fy.floor() as i32);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let a = fur_hash(xi, yi, seed);
    let b = fur_hash(xi, yi + 1, seed);
    a + (b - a) * ty * ty * (3.0 - 2.0 * ty) + 0.0 * tx
}
/// (albedo-variation, normal, shell-mask) textures for fur.
fn fur_textures(images: &mut Assets<Image>) -> (Handle<Image>, Handle<Image>, Handle<Image>) {
    let (w, h) = (128u32, 128u32);
    let mut alb = vec![255u8; (w * h * 4) as usize];
    let mut nrm = vec![255u8; (w * h * 4) as usize];
    let mut msk = vec![255u8; (w * h * 4) as usize];
    let ht = |x: i32, y: i32| strand(x.rem_euclid(w as i32) as u32, y.rem_euclid(h as i32) as u32, w, h, 3);
    for y in 0..h { for x in 0..w {
        let i = ((y * w + x) * 4) as usize;
        let v = strand(x, y, w, h, 3);
        let patch = 0.75 + 0.5 * fur_hash((x / 20) as i32, (y / 24) as i32, 9);
        let k = (0.55 + 0.6 * v) * patch;
        let c = (k * 190.0).min(255.0) as u8;
        alb[i] = c; alb[i + 1] = (c as f32 * 0.96) as u8; alb[i + 2] = (c as f32 * 0.92) as u8;
        let (dx, dy) = ((ht(x as i32 + 1, y as i32) - ht(x as i32 - 1, y as i32)) * 2.2, (ht(x as i32, y as i32 + 1) - ht(x as i32, y as i32 - 1)) * 0.6);
        let n = Vec3::new(-dx, -dy, 1.0).normalize();
        nrm[i] = ((n.x * 0.5 + 0.5) * 255.0) as u8; nrm[i + 1] = ((n.y * 0.5 + 0.5) * 255.0) as u8; nrm[i + 2] = ((n.z * 0.5 + 0.5) * 255.0) as u8;
        // shell mask: strand height in alpha (tapered by cutoff per shell), colour = lit-from-tip gradient
        let s2 = strand(x, y, w, h, 7);
        msk[i] = 255; msk[i + 1] = 255; msk[i + 2] = 255;
        msk[i + 3] = (s2 * 255.0) as u8;
    } }
    (images.add(fur_image(w, h, alb, true)), images.add(fur_image(w, h, nrm, false)), images.add(fur_image(w, h, msk, true)))
}

pub struct EnemiesPlugin;
impl Plugin for EnemiesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DamageEnemy>().add_message::<DamagePlayer>().add_message::<EnemyKilled>().add_message::<PlaySfx>()
            .init_resource::<WaveState>()
            .add_systems(Startup, init_assets)
            .add_systems(OnEnter(AppState::Playing), spawn_initial.in_set(SpawnSet::Entities))
            .add_systems(Update, (apply_damage, enemy_ai, wave_spawner, animate, dying_update, splat_update)
                .chain().run_if(in_state(AppState::Playing)));
    }
}

fn init_assets(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>) {
    let (f_alb, f_nrm, f_msk) = fur_textures(&mut images);
    let fur_cols = [Color::srgb(0.46, 0.38, 0.3), Color::srgb(0.9, 0.8, 0.64), Color::srgb(0.34, 0.18, 0.14)];
    let fur = fur_cols.map(|c| mats.add(StandardMaterial {
        base_color: c, base_color_texture: Some(f_alb.clone()), normal_map_texture: Some(f_nrm.clone()),
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(3.0, 3.0)),
        perceptual_roughness: 0.82, reflectance: 0.3, ..default()
    }));
    // fur shells: translucent-cut strand layers, slightly bigger each, getting lighter at the tips (rim sheen)
    let shells = std::array::from_fn(|ci| std::array::from_fn(|si| {
        let t = (si + 1) as f32 / 4.0;
        let c = fur_cols[ci].to_linear();
        let tip = 0.8 + 0.7 * t;
        mats.add(StandardMaterial {
            base_color: Color::linear_rgb(c.red * tip, c.green * tip, c.blue * tip),
            base_color_texture: Some(f_msk.clone()),
            uv_transform: bevy::math::Affine2::from_scale(Vec2::new(5.0, 5.0)),
            alpha_mode: AlphaMode::Mask(0.18 + 0.2 * si as f32),
            perceptual_roughness: 0.8, reflectance: 0.3, cull_mode: None, ..default()
        })
    }));
    let whisker = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.85, 0.8), perceptual_roughness: 0.35, ..default() });
    let tail_skin = mats.add(StandardMaterial { base_color: Color::srgb(0.62, 0.4, 0.38), perceptual_roughness: 0.5, reflectance: 0.5, ..default() });
    let mut m = |c: Color, rough: f32, em: LinearRgba| mats.add(StandardMaterial { base_color: c, perceptual_roughness: rough, emissive: em, ..default() });
    let skin = m(Color::srgb(0.75, 0.45, 0.45), 0.32, LinearRgba::BLACK);
    let eye = m(Color::srgb(0.1, 1.0, 0.2), 0.05, crate::render::mats::glow(0.25, 2.6, 0.4));
    let tooth = m(Color::srgb(0.9, 0.88, 0.7), 0.4, LinearRgba::BLACK);
    let lump = m(Color::srgb(0.25, 0.6, 0.2), 0.5, crate::render::mats::glow(0.1, 0.9, 0.1));
    let splat = m(Color::srgb(0.12, 0.3, 0.08), 0.3, crate::render::mats::glow(0.02, 0.2, 0.02));
    commands.insert_resource(EnemyAssets {
        sphere: meshes.add(Sphere::new(0.5)), capsule: meshes.add(Capsule3d::new(0.5, 1.0)),
        cuboid: meshes.add(Cuboid::new(1.0, 1.0, 1.0)), cone: meshes.add(Cone { radius: 0.5, height: 1.0 }),
        disc: meshes.add(Circle::new(1.0)),
        fur, skin, eye, tooth, lump, splat, shells, whisker, tail_skin,
    });
}

// ---------------- model building ----------------
fn part(c: &mut Commands, parent: Entity, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, pos: Vec3, rot: Quat, scale: Vec3) -> Entity {
    c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()),
        Transform { translation: pos, rotation: rot, scale }, ChildOf(parent))).id()
}

struct ModelCfg { fur: usize, ear: f32, lumps: u32, tusks: bool, tail_thick: f32, hunch: f32 }
fn model_cfg(kind: EnemyKind) -> ModelCfg {
    match kind {
        EnemyKind::Rat => ModelCfg { fur: 0, ear: 1.0, lumps: 2, tusks: false, tail_thick: 1.0, hunch: 0.0 },
        EnemyKind::Mouse => ModelCfg { fur: 1, ear: 1.8, lumps: 1, tusks: false, tail_thick: 0.6, hunch: 0.0 },
        EnemyKind::RatBrute => ModelCfg { fur: 2, ear: 0.8, lumps: 6, tusks: true, tail_thick: 1.6, hunch: 0.06 },
    }
}

fn build_model(c: &mut Commands, root: Entity, kind: EnemyKind, a: &EnemyAssets) {
    let cfg = model_cfg(kind);
    let fur = &a.fur[cfg.fur];
    let x90 = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    // body
    part(c, root, &a.capsule, fur, Vec3::new(0.0, 0.2 + cfg.hunch, 0.0), x90, Vec3::new(0.26, 0.20, 0.26 + cfg.hunch));
    for si in 0..4usize {
        let k = 1.0 + 0.035 * (si + 1) as f32;
        let sh = &a.shells[cfg.fur][si];
        let e = part(c, root, &a.capsule, sh, Vec3::new(0.0, 0.2 + cfg.hunch, 0.0), x90, Vec3::new(0.26 * k, 0.20 * k, (0.26 + cfg.hunch) * k));
        c.entity(e).insert(bevy::light::NotShadowCaster);
        let e = part(c, root, &a.sphere, sh, Vec3::new(0.0, 0.23, -0.27), Quat::IDENTITY, Vec3::new(0.2 * k, 0.18 * k, 0.26 * k));
        c.entity(e).insert(bevy::light::NotShadowCaster);
    }
    // whiskers
    for s in [-1.0f32, 1.0] {
        for (k, dy) in [-0.012f32, 0.0, 0.012].into_iter().enumerate() {
            part(c, root, &a.cuboid, &a.whisker, Vec3::new(0.07 * s, 0.205 + dy, -0.47),
                Quat::from_rotation_y(0.5 * s + 0.12 * (k as f32 - 1.0) * s) * Quat::from_rotation_z(0.08 * (k as f32 - 1.0)), Vec3::new(0.16, 0.002, 0.002));
        }
    }
    // head, snout, nose
    part(c, root, &a.sphere, fur, Vec3::new(0.0, 0.23, -0.27), Quat::IDENTITY, Vec3::new(0.2, 0.18, 0.26));
    part(c, root, &a.cone, fur, Vec3::new(0.0, 0.22, -0.43), Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2), Vec3::new(0.12, 0.14, 0.12));
    part(c, root, &a.sphere, &a.skin, Vec3::new(0.0, 0.22, -0.51), Quat::IDENTITY, Vec3::splat(0.05));
    // glowing radioactive eyes
    for s in [-1.0f32, 1.0] {
        part(c, root, &a.sphere, &a.eye, Vec3::new(0.07 * s, 0.28, -0.34), Quat::IDENTITY, Vec3::splat(0.055));
        // ears
        part(c, root, &a.sphere, &a.skin, Vec3::new(0.1 * s, 0.34, -0.2), Quat::from_rotation_z(0.4 * s),
            Vec3::new(0.11 * cfg.ear, 0.13 * cfg.ear, 0.025));
        // incisors
        part(c, root, &a.cuboid, &a.tooth, Vec3::new(0.018 * s, 0.17, -0.47), Quat::IDENTITY, Vec3::new(0.02, 0.06, 0.015));
        if cfg.tusks {
            part(c, root, &a.cone, &a.tooth, Vec3::new(0.08 * s, 0.17, -0.42), Quat::from_rotation_x(std::f32::consts::PI) * Quat::from_rotation_z(0.2 * s), Vec3::new(0.04, 0.16, 0.04));
        }
    }
    // mutation lumps along the back
    for i in 0..cfg.lumps {
        let f = i as f32;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let z = -0.12 + f * 0.07;
        part(c, root, &a.sphere, &a.lump, Vec3::new(0.08 * side, 0.3 + (f * 0.37).sin().abs() * 0.04 + cfg.hunch, z),
            Quat::IDENTITY, Vec3::splat(0.07 + 0.015 * (f % 3.0)));
    }
    // legs on hip pivots
    for (i, (sx, z)) in [(-1.0f32, -0.13f32), (1.0, -0.13), (-1.0, 0.14), (1.0, 0.14)].into_iter().enumerate() {
        let pivot = c.spawn((Transform::from_xyz(0.11 * sx, 0.17, z), Visibility::default(), ChildOf(root),
            Leg { owner: root, phase: if i % 3 == 0 { 0.0 } else { std::f32::consts::PI } })).id();
        part(c, pivot, &a.capsule, fur, Vec3::new(0.0, -0.08, 0.0), Quat::IDENTITY, Vec3::new(0.08, 0.1, 0.08));
        part(c, pivot, &a.cuboid, &a.skin, Vec3::new(0.0, -0.16, -0.03), Quat::IDENTITY, Vec3::new(0.07, 0.03, 0.1));
    }
    // segmented tail
    let mut parent = root;
    for i in 0..6u32 {
        let pos = if i == 0 { Vec3::new(0.0, 0.2, 0.24) } else { Vec3::new(0.0, 0.0, 0.12) };
        let seg = c.spawn((Transform::from_translation(pos), Visibility::default(), ChildOf(parent), TailSeg { owner: root, idx: i })).id();
        let t = cfg.tail_thick * (1.0 - i as f32 * 0.1);
        part(c, seg, &a.capsule, &a.tail_skin, Vec3::new(0.0, 0.0, 0.05), x90, Vec3::new(0.04 * t, 0.07, 0.04 * t));
        parent = seg;
    }
}

fn spawn_enemy(c: &mut Commands, a: &EnemyAssets, pos: Vec3, kind: EnemyKind) {
    let st = stats(kind);
    let mut rng = rand::rng();
    let root = c.spawn((
        Transform { translation: pos, rotation: Quat::from_rotation_y(rng.random_range(0.0..std::f32::consts::TAU)), scale: Vec3::splat(st.scale) },
        Visibility::default(), LevelEntity, Enemy { kind }, Hostile, Health { hp: st.hp, max: st.hp },
        EnemyAi { state: AiState::Idle, timer: rng.random_range(0.5..3.0), wander_dir: Vec3::ZERO, knock: Vec3::ZERO, stagger: 0.0,
            cooldown: rng.random_range(0.0..1.0), move_amt: 0.0, anim_t: rng.random_range(0.0..6.0), leap_vy: 0.0, leap_dir: Vec3::ZERO,
            hit_done: false, ground_y: pos.y, squeak_cd: 0.0 },
    )).id();
    build_model(c, root, kind, a);
}

fn spawn_initial(mut commands: Commands, spec: Res<LevelSpec>, assets: Option<Res<EnemyAssets>>, mut wave: ResMut<WaveState>) {
    wave.timer = WAVE_INTERVAL;
    let Some(a) = assets else { return };
    for (p, k) in spec.enemy_spawns.iter() { spawn_enemy(&mut commands, &a, *p, *k); }
}

// ---------------- damage ----------------
#[allow(clippy::too_many_arguments)]
fn apply_damage(
    mut commands: Commands, mut reader: MessageReader<DamageEnemy>, mut killed: MessageWriter<EnemyKilled>, mut sfx: MessageWriter<PlaySfx>,
    parents: Query<&ChildOf>, mut enemies: Query<(&Enemy, &mut Health, &mut EnemyAi, &Transform), Without<Dying>>,
    player: Query<&Transform, (With<Player>, Without<Enemy>)>, mut score: ResMut<Score>, assets: Option<Res<EnemyAssets>>,
) {
    let ppos = player.single().map(|t| t.translation).ok();
    for ev in reader.read() {
        // resolve to the enemy root even if a child entity was hit
        let mut target = ev.target;
        for _ in 0..8 {
            if enemies.contains(target) { break; }
            match parents.get(target) { Ok(p) => target = p.parent(), Err(_) => break }
        }
        let Ok((enemy, mut hp, mut ai, tf)) = enemies.get_mut(target) else { continue };
        hp.hp -= ev.amount;
        sfx.write(PlaySfx(Sfx::Hit));
        let st = stats(enemy.kind);
        // stagger + knockback away from the player; brutes only flinch from big hits
        if enemy.kind != EnemyKind::RatBrute || ev.amount > 30.0 {
            ai.stagger = if enemy.kind == EnemyKind::RatBrute { 0.3 } else { 0.35 };
            if let Some(pp) = ppos {
                let away = Vec3::new(tf.translation.x - pp.x, 0.0, tf.translation.z - pp.z).normalize_or_zero();
                ai.knock = away * (2.0 + ev.amount * 0.08) / st.scale.max(1.0);
            }
        }
        if ai.state == AiState::Idle || ai.state == AiState::Wander { ai.state = AiState::Chase; }
        if hp.hp <= 0.0 {
            let pos = tf.translation;
            commands.entity(target).remove::<Hostile>().insert(Dying { t: 0.0 });
            killed.write(EnemyKilled { pos, kind: Some(enemy.kind), boss: false });
            sfx.write(PlaySfx(Sfx::RatSqueak));
            score.kills += 1;
            if let Some(a) = &assets {
                commands.spawn((Mesh3d(a.disc.clone()), MeshMaterial3d(a.splat.clone()),
                    Transform { translation: Vec3::new(pos.x, ai.ground_y + 0.02, pos.z), rotation: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                        scale: Vec3::splat(0.5 * st.scale + 0.2) },
                    Splat { t: 0.0 }, LevelEntity));
            }
        }
    }
}

// ---------------- AI ----------------
#[allow(clippy::too_many_arguments)]
fn enemy_ai(
    time: Res<Time>, spec: Res<LevelSpec>, mut dmg: MessageWriter<DamagePlayer>, mut sfx: MessageWriter<PlaySfx>,
    player: Query<&Transform, (With<Player>, Without<Enemy>)>, solids_q: Query<(&Transform, &Solid), (Without<Enemy>, Without<Player>)>,
    mut enemies: Query<(Entity, &Enemy, &mut Transform, &mut EnemyAi), Without<Dying>>,
) {
    let Ok(ptf) = player.single() else { return };
    let ppos = ptf.translation;
    let dt = time.delta_secs().min(0.05);
    let solids: Vec<Box3> = solids_q.iter().map(|(t, s)| (t.translation, s.half)).collect();
    let others: Vec<(Entity, Vec3)> = enemies.iter().map(|(e, _, t, _)| (e, t.translation)).collect();
    let mut rng = rand::rng();
    let half_ext = if spec.half_extent > 1.0 { spec.half_extent } else { f32::MAX };

    for (e, enemy, mut tf, mut ai) in enemies.iter_mut() {
        let st = stats(enemy.kind);
        ai.cooldown = (ai.cooldown - dt).max(0.0);
        ai.squeak_cd = (ai.squeak_cd - dt).max(0.0);
        let pos = tf.translation;
        let to_p = Vec3::new(ppos.x - pos.x, 0.0, ppos.z - pos.z);
        let dist = to_p.length();
        let dir_p = to_p.normalize_or_zero();
        let eye = pos + Vec3::Y * 0.4;
        let mut desired = Vec3::ZERO; // desired move direction (XZ)
        let mut speed = 0.0;
        let mut new_pos = pos;

        // knockback decays
        if ai.knock.length_squared() > 0.01 {
            let k = ai.knock * dt * 4.0;
            new_pos = ai_math::slide_move(new_pos, k, st.radius, &solids);
            let kn = ai.knock; ai.knock = kn * (1.0 - 6.0 * dt).max(0.0);
        }

        if ai.stagger > 0.0 {
            ai.stagger -= dt;
        } else {
            match ai.state {
                AiState::Idle => {
                    ai.timer -= dt;
                    if notice(dist, st.notice, eye, ppos + Vec3::Y * 0.4, &solids) { alert(&mut ai, &mut sfx); }
                    else if ai.timer <= 0.0 {
                        ai.state = AiState::Wander; ai.timer = rng.random_range(1.5..4.0);
                        let a: f32 = rng.random_range(0.0..std::f32::consts::TAU);
                        ai.wander_dir = Vec3::new(a.cos(), 0.0, a.sin());
                    }
                }
                AiState::Wander => {
                    ai.timer -= dt;
                    desired = ai.wander_dir; speed = st.speed * 0.3;
                    if notice(dist, st.notice, eye, ppos + Vec3::Y * 0.4, &solids) { alert(&mut ai, &mut sfx); }
                    else if ai.timer <= 0.0 { ai.state = AiState::Idle; ai.timer = rng.random_range(1.0..3.0); }
                }
                AiState::Chase => {
                    if dist > st.notice * 1.8 { ai.state = AiState::Idle; ai.timer = 1.0; }
                    else if dist <= st.attack_range && ai.cooldown <= 0.0 {
                        if st.leaps {
                            ai.state = AiState::Leap; ai.leap_vy = 3.5; ai.leap_dir = dir_p; ai.hit_done = false; ai.timer = 0.0;
                        } else { ai.state = AiState::Attack; ai.timer = 0.35; ai.hit_done = false; }
                    } else if dist > st.attack_range * 0.8 || st.leaps {
                        desired = dir_p; speed = st.speed;
                    }
                }
                AiState::Attack => {
                    ai.timer -= dt;
                    // lunge a little while winding up
                    desired = dir_p; speed = st.speed * 0.4;
                    if ai.timer <= 0.0 {
                        if dist <= st.attack_range * 1.4 { dmg.write(DamagePlayer { amount: st.damage }); }
                        ai.cooldown = st.cooldown; ai.state = AiState::Chase;
                    }
                }
                AiState::Leap => {
                    ai.timer += dt;
                    ai.leap_vy -= 14.0 * dt;
                    new_pos = ai_math::slide_move(new_pos, ai.leap_dir * st.speed * 1.5 * dt, st.radius, &solids);
                    new_pos.y += ai.leap_vy * dt;
                    if !ai.hit_done && dist < 1.0 && (ppos.y - new_pos.y).abs() < 2.0 {
                        dmg.write(DamagePlayer { amount: st.damage }); ai.hit_done = true;
                    }
                    if new_pos.y <= ai.ground_y && ai.timer > 0.05 {
                        new_pos.y = ai.ground_y; ai.cooldown = st.cooldown; ai.state = AiState::Chase;
                    }
                }
            }
        }

        // locomotion with steering + soft separation
        let mut moving = 0.0;
        if desired != Vec3::ZERO && speed > 0.0 {
            let mut dir = ai_math::steer(new_pos, desired, st.radius, st.radius + 0.6, &solids);
            for (oe, op) in &others {
                if *oe == e { continue; }
                let off = Vec3::new(new_pos.x - op.x, 0.0, new_pos.z - op.z);
                let d = off.length();
                let min = st.radius * 2.0;
                if d > 1e-3 && d < min { dir += off / d * (1.0 - d / min) * 1.5; }
            }
            let dir = dir.normalize_or_zero();
            new_pos = ai_math::slide_move(new_pos, dir * speed * dt, st.radius, &solids);
            moving = 1.0;
            if dir != Vec3::ZERO {
                let target = Quat::from_rotation_y(ai_math::yaw_for(dir));
                tf.rotation = tf.rotation.slerp(target, (dt * 8.0).min(1.0));
            }
        } else if ai.state == AiState::Attack || ai.state == AiState::Leap {
            let target = Quat::from_rotation_y(ai_math::yaw_for(dir_p));
            tf.rotation = tf.rotation.slerp(target, (dt * 10.0).min(1.0));
        }
        new_pos.x = new_pos.x.clamp(-half_ext, half_ext);
        new_pos.z = new_pos.z.clamp(-half_ext, half_ext);
        tf.translation = new_pos;
        ai.move_amt += (moving - ai.move_amt) * (dt * 8.0).min(1.0);
        ai.anim_t += dt * (4.0 + speed * 1.6) * ai.move_amt.max(0.15);
    }
}

fn notice(dist: f32, range: f32, from: Vec3, to: Vec3, solids: &[Box3]) -> bool {
    dist < range * 0.35 || (dist < range && ai_math::has_los(from, to, solids))
}
fn alert(ai: &mut EnemyAi, sfx: &mut MessageWriter<PlaySfx>) {
    ai.state = AiState::Chase;
    if ai.squeak_cd <= 0.0 { sfx.write(PlaySfx(Sfx::RatSqueak)); ai.squeak_cd = 4.0; }
}

// ---------------- wave spawner ----------------
fn wave_spawner(
    mut commands: Commands, time: Res<Time>, spec: Res<LevelSpec>, mut wave: ResMut<WaveState>, assets: Option<Res<EnemyAssets>>,
    alive: Query<(), (With<Enemy>, Without<Dying>)>, player: Query<&Transform, (With<Player>, Without<Enemy>)>,
    solids_q: Query<(&Transform, &Solid), (Without<Enemy>, Without<Player>)>,
) {
    if spec.enemy_spawns.len() >= WAVE_MIN_SPAWNS || spec.half_extent <= 5.0 { return; }
    let Some(a) = assets else { return };
    wave.timer -= time.delta_secs();
    if wave.timer > 0.0 { return; }
    wave.timer = WAVE_INTERVAL;
    if alive.iter().count() >= WAVE_CAP { return; }
    let Ok(ptf) = player.single() else { return };
    let solids: Vec<Box3> = solids_q.iter().map(|(t, s)| (t.translation, s.half)).collect();
    let ground = spec.enemy_spawns.first().map(|s| s.0.y).unwrap_or(spec.player_spawn.y - 0.9);
    let mut rng = rand::rng();
    let kind = ai_math::pick_kind(rng.random());
    let radius = stats(kind).radius;
    for _ in 0..12 {
        let p = ai_math::perimeter_point(rng.random(), spec.half_extent * 0.9);
        let pos = Vec3::new(p.x, ground, p.y);
        let far = Vec2::new(pos.x - ptf.translation.x, pos.z - ptf.translation.z).length() >= WAVE_MIN_PLAYER_DIST;
        if far && !ai_math::blocked(pos, radius, &solids) {
            spawn_enemy(&mut commands, &a, pos, kind);
            return;
        }
    }
}

// ---------------- animation ----------------
fn animate(
    time: Res<Time>, ais: Query<&EnemyAi>, mut legs: Query<(&Leg, &mut Transform), Without<TailSeg>>,
    mut tails: Query<(&TailSeg, &mut Transform), Without<Leg>>,
) {
    for (leg, mut tf) in legs.iter_mut() {
        let Ok(ai) = ais.get(leg.owner) else { continue };
        let swing = (ai.anim_t * 2.0 + leg.phase).sin() * 0.9 * ai.move_amt;
        tf.rotation = Quat::from_rotation_x(swing);
    }
    let t = time.elapsed_secs();
    for (seg, mut tf) in tails.iter_mut() {
        let Ok(ai) = ais.get(seg.owner) else { continue };
        let amp = 0.18 + 0.12 * ai.move_amt;
        let yaw = (t * (2.0 + 3.0 * ai.move_amt) - seg.idx as f32 * 0.7).sin() * amp;
        let pitch = if seg.idx == 0 { -0.5 } else { 0.1 };
        tf.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
    }
}

fn dying_update(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Dying, &mut Transform, &EnemyAi, &Enemy)>) {
    let dt = time.delta_secs();
    for (e, mut d, mut tf, ai, enemy) in q.iter_mut() {
        d.t += dt;
        let s = stats(enemy.kind).scale;
        // ragdoll-ish tilt onto the side, then sink and shrink
        let k = (d.t / 0.35).min(1.0);
        let yaw = tf.rotation.to_euler(EulerRot::YXZ).0;
        tf.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(k * 1.45);
        tf.translation.y = ai.ground_y + 0.08 * s * k - (d.t - 2.0).max(0.0) * 0.1 * s;
        if d.t > 2.0 { tf.scale = Vec3::splat(s * (1.0 - (d.t - 2.0) / (DYING_TIME - 2.0)).max(0.01)); }
        if d.t >= DYING_TIME { commands.entity(e).despawn(); }
    }
}

fn splat_update(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Splat, &mut Transform)>) {
    for (e, mut s, mut tf) in q.iter_mut() {
        s.t += time.delta_secs();
        if s.t < 0.3 { tf.scale *= 1.0 + time.delta_secs() * 2.0; }
        if s.t > SPLAT_LIFETIME { commands.entity(e).despawn(); }
    }
}

#[cfg(test)]
mod tests {
    use super::ai_math::*;
    use bevy::prelude::*;

    fn wall() -> Vec<Box3> { vec![(Vec3::new(5.0, 1.0, 0.0), Vec3::new(0.5, 1.0, 5.0))] }

    #[test]
    fn slide_blocked_by_wall() {
        let p = slide_move(Vec3::new(4.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.5), 0.3, &wall());
        assert!(p.x < 4.3); // x blocked
        assert!((p.z - 0.5).abs() < 1e-5); // z slides
    }
    #[test]
    fn floor_slab_ignored() {
        let floor = vec![(Vec3::new(0.0, -0.5, 0.0), Vec3::new(50.0, 0.5, 50.0))];
        assert!(!blocked(Vec3::ZERO, 0.3, &floor));
    }
    #[test]
    fn los_blocked_and_clear() {
        let from = Vec3::new(0.0, 0.4, 0.0);
        assert!(!has_los(from, Vec3::new(10.0, 0.4, 0.0), &wall()));
        assert!(has_los(from, Vec3::new(0.0, 0.4, 10.0), &wall()));
        assert!(has_los(from, Vec3::new(3.0, 0.4, 0.0), &wall()));
    }
    #[test]
    fn steer_avoids_obstacle() {
        let d = steer(Vec3::new(4.0, 0.0, 0.0), Vec3::X, 0.3, 0.9, &wall());
        assert!(d.x < 0.95 && d.length() > 0.99);
        assert!(!blocked(Vec3::new(4.0, 0.0, 0.0) + d * 0.9, 0.3, &wall()));
    }
    #[test]
    fn yaw_faces_direction() {
        let q = Quat::from_rotation_y(yaw_for(Vec3::X));
        assert!((q * Vec3::NEG_Z).distance(Vec3::X) < 1e-4);
        let q = Quat::from_rotation_y(yaw_for(Vec3::NEG_Z));
        assert!((q * Vec3::NEG_Z).distance(Vec3::NEG_Z) < 1e-4);
    }
    #[test]
    fn perimeter_on_edge() {
        for i in 0..40 {
            let p = perimeter_point(i as f32 / 40.0, 10.0);
            assert!((p.x.abs().max(p.y.abs()) - 10.0).abs() < 1e-3);
        }
    }
    #[test]
    fn kinds_weighted() {
        use crate::core::EnemyKind::*;
        assert_eq!(pick_kind(0.1), Rat); assert_eq!(pick_kind(0.6), Mouse); assert_eq!(pick_kind(0.95), RatBrute);
    }
}
