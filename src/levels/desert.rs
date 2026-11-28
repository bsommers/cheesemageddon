//! Desert level: The Glowing Wastes. Procedural heightfield terrain, ruins, glowing cheese crater.
use bevy::{
    asset::RenderAssetUsages,
    light::{FogVolume, VolumetricLight},
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::render_resource::PrimitiveTopology,
};
use std::f32::consts::{PI, TAU};

use crate::core::*;

pub struct DesertPlugin;
impl Plugin for DesertPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), build_desert.in_set(SpawnSet::Level))
            .add_systems(Update, (spin_tumbleweeds, pulse_glow).run_if(in_state(AppState::Playing)));
    }
}

const SIZE: f32 = 400.0;
const GRID: usize = 200;
const JESSE: Vec3 = Vec3::new(0.0, 0.0, -150.0);

#[derive(Component)]
struct Tumbleweed {
    center: Vec3,
    phase: f32,
    radius: f32,
}
#[derive(Component)]
struct GlowPulse {
    base: f32,
    phase: f32,
}

// ---------- deterministic noise ----------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}
fn hash2(x: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (z as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}
fn vnoise(x: f32, z: f32) -> f32 {
    let (xi, zi) = (x.floor(), z.floor());
    let (fx, fz) = (x - xi, z - zi);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (xi, zi) = (xi as i32, zi as i32);
    let a = hash2(xi, zi);
    let b = hash2(xi + 1, zi);
    let c = hash2(xi, zi + 1);
    let d = hash2(xi + 1, zi + 1);
    (a + (b - a) * u) + ((c + (d - c) * u) - (a + (b - a) * u)) * v
}
fn fbm(x: f32, z: f32) -> f32 {
    let mut s = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    for _ in 0..4 {
        s += amp * vnoise(x * f, z * f);
        amp *= 0.5;
        f *= 2.0;
    }
    s
}

/// Terrain height. Playable box (|x|<95, -180<z<80) is near flat (<0.3); dunes grow outside.
fn height(x: f32, z: f32) -> f32 {
    let dx = (x.abs() - 95.0).max(0.0);
    let dz = if z > 80.0 { z - 80.0 } else if z < -180.0 { -180.0 - z } else { 0.0 };
    let d = (dx * dx + dz * dz).sqrt();
    let k = ((d - 4.0) / 40.0).clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    let ripple = (fbm(x * 0.05 + 11.0, z * 0.05) - 0.5) * 0.4; // |.|<=0.2
    let dune = (fbm(x * 0.018, z * 0.018) - 0.35).max(0.0) * 32.0 + ((x * 0.07 + fbm(x * 0.01, z * 0.01) * 6.0).sin() * 0.5 + 0.5) * 3.0;
    let r = (x * x + z * z).sqrt();
    let mesa = ((r - 175.0) / 15.0).clamp(0.0, 1.0) * (fbm(x * 0.03 + 50.0, z * 0.03) * 22.0);
    let edge = {
        let e = (x.abs().max(z.abs() * 0.8) - 175.0) / 22.0;
        1.0 - e.clamp(0.0, 1.0)
    };
    ripple + k * (dune + mesa) * edge
}

/// Cracked highway from the player spawn toward Jesse's crater, hugging the terrain.
fn road_x(z: f32) -> f32 { (z * 0.035).sin() * 14.0 + (z * 0.011).cos() * 8.0 }
fn build_road() -> Mesh {
    let (n, w) = (170usize, 5.5f32);
    let (mut pos, mut nor, mut uv, mut idx) = (vec![], vec![], vec![], vec![]);
    for i in 0..n {
        let z = 75.0 - i as f32 * 1.5;
        let cx = road_x(z);
        let ang = (road_x(z - 0.5) - road_x(z + 0.5)).atan2(1.0);
        let (dx, dz) = (ang.cos(), ang.sin());
        for s in [-1.0f32, 1.0] {
            let (x, zz) = (cx + s * w * dx, z + s * w * dz * 0.0);
            pos.push([x, height(x, zz) + 0.04, zz]);
            nor.push([0.0, 1.0, 0.0]);
            uv.push([(s + 1.0) * 0.5 * w * 2.0, -z]);
        }
    }
    for i in 0..n - 1 {
        let a = (i * 2) as u32;
        idx.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
}

fn build_terrain() -> Mesh {
    let n = GRID + 1;
    let step = SIZE / GRID as f32;
    let mut pos = Vec::with_capacity(n * n);
    let mut nor = Vec::with_capacity(n * n);
    let mut uv = Vec::with_capacity(n * n);
    let mut col = Vec::with_capacity(n * n);
    for iz in 0..n {
        for ix in 0..n {
            let x = -SIZE / 2.0 + ix as f32 * step;
            let z = -SIZE / 2.0 + iz as f32 * step;
            let h = height(x, z);
            let e = 0.5;
            let nv = Vec3::new(height(x - e, z) - height(x + e, z), 2.0 * e, height(x, z - e) - height(x, z + e)).normalize();
            pos.push([x, h, z]);
            nor.push(nv.to_array());
            uv.push([x, z]);
            let t = (h / 18.0).clamp(0.0, 1.0);
            let n2 = vnoise(x * 0.3, z * 0.3) * 0.12;
            let patch = fbm(x * 0.045 + 3.0, z * 0.045 - 8.0);
            let dirt = ((patch - 0.5) * 3.0).clamp(0.0, 1.0);
            let base = Vec3::splat(1.0).lerp(Vec3::new(0.62, 0.5, 0.4), dirt * 0.8).lerp(Vec3::new(0.55, 0.42, 0.34), t) * (0.9 + n2 * 1.2);
            col.push([base.x, base.y, base.z, 1.0]);
        }
    }
    let mut idx = Vec::with_capacity(GRID * GRID * 6);
    for iz in 0..GRID {
        for ix in 0..GRID {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

fn sky_dome() -> Mesh {
    let mut m: Mesh = Sphere::new(900.0).mesh().uv(32, 18);
    let cols: Vec<[f32; 4]> = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(p)) => p
            .iter()
            .map(|v| {
                let y = (v[1] / 900.0).clamp(-1.0, 1.0);
                let horizon = Vec3::new(1.0, 0.55, 0.22);
                let top = Vec3::new(0.10, 0.16, 0.34);
                let c = if y > 0.0 { horizon.lerp(top, y.powf(0.45)) } else { horizon * (1.0 + y * 0.6) };
                [c.x * 2.0, c.y * 2.0, c.z * 2.0, 1.0]
            })
            .collect(),
        _ => Vec::new(),
    };
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    m
}

// ---------- materials / textures ----------
/// `uv_scale` = texture tiles per metre (cuboids use metric UVs), 0.25 = 4 m tile.
fn pbr(assets: &AssetServer, names: &[&str], tint: Color, rough: f32, metal: f32, uv_scale: f32) -> StandardMaterial {
    for n in names {
        if std::path::Path::new("assets").join(format!("textures/desert/{n}_color.jpg")).exists() || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("assets/textures/desert/{n}_color.jpg")).exists() {
            return crate::render::mats::tex_pbr(assets, "desert", n, Vec2::splat(uv_scale), tint, rough, metal);
        }
    }
    StandardMaterial { base_color: tint, perceptual_roughness: rough, metallic: metal, ..default() }
}

struct Mats {
    rust: Handle<StandardMaterial>,
    rust2: Handle<StandardMaterial>,
    rock: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    concrete: Handle<StandardMaterial>,
    barrel: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
    cheese: Handle<StandardMaterial>,
    bars: Handle<StandardMaterial>,
    hay: Handle<StandardMaterial>,
    sign: Handle<StandardMaterial>,
    tyre: Handle<StandardMaterial>,
    scrub: Handle<StandardMaterial>,
}

#[derive(Clone, Copy)]
enum Kind {
    Box,
    Cyl,
    Rock,
}

struct B<'a, 'w, 's> {
    c: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    spec: &'a mut LevelSpec,
}
impl B<'_, '_, '_> {
    /// Spawn a prop; `solid` adds a Solid AABB (rotation-aware bound). Position is the base-centre.
    fn prop(&mut self, kind: Kind, mat: &Handle<StandardMaterial>, base: Vec3, size: Vec3, yaw: f32, solid: bool) -> Entity {
        let mesh = match kind {
            Kind::Box => self.meshes.add(crate::render::mats::metric_cuboid(size)),
            Kind::Rock => self.meshes.add(rock_mesh((base.x * 13.0 + base.z * 7.0) as u32, size)),
            Kind::Cyl => self.meshes.add(Cylinder::new(size.x * 0.5, size.y)),
        };
        let y = base.y + height(base.x, base.z).max(0.0) * 0.0 + size.y * 0.5;
        let pos = Vec3::new(base.x, y, base.z);
        let mut e = self.c.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)),
            LevelEntity,
        ));
        if solid {
            let (s, c) = (yaw.sin().abs(), yaw.cos().abs());
            let half = Vec3::new((size.x * c + size.z * s) * 0.5, size.y * 0.5, (size.x * s + size.z * c) * 0.5);
            e.insert(Solid { half });
        }
        e.id()
    }
}

/// Displaced, faceted rock blob occupying `size` (centred at origin, flat base, optional mesa top).
fn rock_mesh(seed: u32, size: Vec3) -> Mesh {
    let mut m: Mesh = Sphere::new(1.0).mesh().ico(4).unwrap();
    m.duplicate_vertices();
    let s = seed as f32 * 0.37;
    let half = size * 0.5;
    if let Some(VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let d = Vec3::from(*v);
            let n1 = fbm(d.x * 2.2 + d.y * 1.3 + s, d.z * 2.2 + d.y * 2.1 + s) - 0.5;
            let n2 = vnoise(d.x * 7.0 + d.y * 3.0 + s, d.z * 7.0 + d.y * 5.0) - 0.5;
            let r = 1.0 + n1 * 0.9 + n2 * 0.18;
            let mut q = d * r * half;
            q.y = q.y.max(-half.y * 0.9);
            if size.y > 7.0 { q.y = q.y.min(half.y * 0.72 + n2 * 1.5); }
            *v = q.to_array();
        }
    }
    m.compute_flat_normals();
    let uv: Vec<[f32; 2]> = match (m.attribute(Mesh::ATTRIBUTE_POSITION), m.attribute(Mesh::ATTRIBUTE_NORMAL)) {
        (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x3(n))) => p
            .iter()
            .zip(n.iter())
            .map(|(p, n)| {
                if n[0].abs() > n[1].abs() && n[0].abs() > n[2].abs() { [p[2], -p[1]] } else if n[1].abs() > n[2].abs() { [p[0], p[2]] } else { [p[0], -p[1]] }
            })
            .collect(),
        _ => Vec::new(),
    };
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m
}

impl B<'_, '_, '_> {
    fn part(&mut self, parent: Entity, mesh: Mesh, mat: &Handle<StandardMaterial>, t: Transform) {
        let h = self.meshes.add(mesh);
        self.c.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), t, ChildOf(parent)));
    }

    /// Wrecked car (shared prop), some tilted / missing a wheel.
    fn car(&mut self, m: &Mats, body: &Handle<StandardMaterial>, pos: Vec3, yaw: f32, i: usize) {
        let pm = crate::render::props::PropMats { glass: m.bars.clone(), tyre: m.tyre.clone(), trim: m.bars.clone(), lamp: m.sign.clone() };
        crate::render::props::car(self.c, self.meshes, &pm, body, pos, yaw, if i % 3 == 0 { 0.06 } else { 0.0 }, i % 3, i % 4 == 1);
    }

    fn branch(&mut self, parent: Entity, mat: &Handle<StandardMaterial>, from: Vec3, dir: Vec3, len: f32, r: f32, depth: u32, rng: &mut Rng) {
        let mid = from + dir * len * 0.5;
        self.part(parent, ConicalFrustum { radius_top: r * 0.45, radius_bottom: r, height: len }.mesh().build(), mat, Transform::from_translation(mid).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)));
        if depth == 0 { return; }
        let tip = from + dir * len;
        for _ in 0..2 {
            let side = Quat::from_rotation_y(rng.range(0.0, TAU)) * Vec3::X;
            let nd = (dir + side * rng.range(0.5, 1.0)).normalize();
            self.branch(parent, mat, tip - dir * len * 0.15, nd, len * rng.range(0.55, 0.75), r * 0.55, depth - 1, rng);
        }
    }

    fn tree(&mut self, mat: &Handle<StandardMaterial>, base: Vec3, h: f32, yaw: f32, rng: &mut Rng) {
        let root = self.c.spawn((Transform::from_translation(base).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default(), LevelEntity)).id();
        self.branch(root, mat, Vec3::ZERO, Vec3::new(0.04, 1.0, 0.02).normalize(), h * 0.6, 0.22, 0, rng);
        for k in 0..4 {
            let ang = k as f32 * 1.7 + rng.range(0.0, 1.0);
            let dir = Vec3::new(ang.cos() * 0.7, 1.0, ang.sin() * 0.7).normalize();
            self.branch(root, mat, Vec3::Y * h * (0.35 + 0.1 * k as f32), dir, h * rng.range(0.45, 0.65), 0.1, 2, rng);
        }
        self.c.spawn((Transform::from_translation(base + Vec3::Y * h * 0.3), Solid { half: Vec3::new(0.2, h * 0.3, 0.2) }, LevelEntity));
    }
}

fn smooth_ground(x: f32, z: f32) -> f32 {
    height(x, z)
}

fn build_desert(
    level: Res<LevelId>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
) {
    if *level != LevelId::Desert {
        return;
    }
    let mut rng = Rng(0xC0FFEE_u64);
    let a = &*assets;

    // Ground: sand with vertex-colour dirt/rock variation, a cracked highway, and a far plane to the horizon.
    let ground = materials.add(pbr(a, &["sand_dune"], Color::srgb(1.0, 0.9, 0.8), 1.0, 0.0, 1.0 / 5.0));
    commands.spawn((Mesh3d(meshes.add(build_terrain())), MeshMaterial3d(ground.clone()), Transform::default(), LevelEntity));
    let far_mat = {
        let mut g = materials.get(&ground).cloned().unwrap_or_default();
        g.base_color = Color::srgb(0.8, 0.72, 0.62);
        g.uv_transform = bevy::math::Affine2::from_scale(Vec2::splat(6000.0 / 5.0));
        materials.add(g)
    };
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(6000.0, 6000.0))),
        MeshMaterial3d(far_mat),
        Transform::from_xyz(0.0, -0.35, 0.0),
        bevy::light::NotShadowCaster,
        LevelEntity,
    ));
    let road_mat = materials.add(pbr(a, &["asphalt_cracked"], Color::srgb(0.75, 0.72, 0.7), 1.0, 0.0, 1.0));
    commands.spawn((Mesh3d(meshes.add(build_road())), MeshMaterial3d(road_mat), Transform::default(), bevy::light::NotShadowCaster, LevelEntity));

    let m = Mats {
        rust: materials.add(pbr(a, &["rusty_car_body_metal"], Color::srgb(0.85, 0.72, 0.65), 0.6, 0.4, 0.4)),
        rust2: materials.add(pbr(a, &["rusted_corrugated_metal"], Color::srgb(0.8, 0.75, 0.7), 0.7, 0.45, 0.35)),
        rock: materials.add(pbr(a, &["rock_cliff"], Color::srgb(0.95, 0.8, 0.7), 1.0, 0.0, 0.18)),
        wood: materials.add(pbr(a, &["cracked_dry_earth"], Color::srgb(0.38, 0.32, 0.28), 1.0, 0.0, 0.5)),
        concrete: materials.add(pbr(a, &["asphalt_cracked"], Color::srgb(1.1, 1.05, 0.95), 1.0, 0.0, 0.25)),
        barrel: materials.add(StandardMaterial { base_color: Color::srgb(0.25, 0.28, 0.2), perceptual_roughness: 0.6, metallic: 0.7, ..default() }),
        glow: materials.add(StandardMaterial {
            base_color: Color::srgb(0.2, 0.9, 0.2),
            emissive: crate::render::mats::glow(1.0, 6.0, 0.6),
            perceptual_roughness: 0.3,
            ..default()
        }),
        cheese: materials.add(StandardMaterial {
            base_color: Color::srgb(0.7, 0.9, 0.15),
            emissive: crate::render::mats::glow(0.3, 1.3, 0.04),
            perceptual_roughness: 0.4,
            ..default()
        }),
        bars: materials.add(StandardMaterial { base_color: Color::srgb(0.2, 0.2, 0.22), metallic: 0.9, perceptual_roughness: 0.4, ..default() }),
        hay: materials.add(StandardMaterial { base_color: Color::srgb(0.55, 0.42, 0.2), perceptual_roughness: 1.0, ..default() }),
        scrub: materials.add(pbr(a, &["cracked_dry_earth"], Color::srgb(0.42, 0.36, 0.22), 1.0, 0.0, 1.5)),
        tyre: materials.add(StandardMaterial { base_color: Color::srgb(0.03, 0.03, 0.03), perceptual_roughness: 0.9, ..default() }),
        sign: materials.add(StandardMaterial {
            base_color: Color::srgb(0.9, 0.75, 0.1),
            emissive: crate::render::mats::glow(0.6, 0.45, 0.0),
            perceptual_roughness: 0.6,
            ..default()
        }),
    };

    // ---- lighting: sun + sky come from the HDRI (render/sky.rs); the sun direction is derived from it ----
    let sun_dir = Vec3::new(-0.6, -0.3, -0.55).normalize();
    commands.spawn((
        DirectionalLight { illuminance: 60_000.0, shadow_maps_enabled: true, ..default() },
        Transform::default().looking_to(sun_dir, Vec3::Y),
        VolumetricLight,
        LevelEntity,
    ));
    // dust haze
    commands.spawn((
        FogVolume { fog_color: Color::srgb(0.95, 0.65, 0.4), density_factor: 0.003, scattering: 0.4, ..default() },
        Transform::from_scale(Vec3::new(400.0, 14.0, 400.0)).with_translation(Vec3::Y * 6.0),
        LevelEntity,
    ));

    let mut spec = LevelSpec { player_spawn: Vec3::new(0.0, 0.1, 55.0), jesse_pos: JESSE, boss_pos: None, half_extent: 190.0, ..default() };
    let mut b = B { c: &mut commands, meshes: &mut meshes, spec: &mut spec };

    // ---- giant cheese crater (far end) ----
    let rim_h = 1.2;
    for i in 0..28 {
        let ang = i as f32 / 28.0 * TAU;
        let p = JESSE + Vec3::new(ang.cos() * 17.0, 0.0, ang.sin() * 17.0);
        let id = b.prop(Kind::Rock, &m.rock, p, Vec3::new(5.5, rim_h * 2.0 + rng.range(0.5, 2.6), 3.6), -ang, false);
        b.c.entity(id).insert(Solid { half: Vec3::new(2.8, 1.0, 2.8) });
    }
    // glowing wheel (flat so floor stays y=0) with wedge cuts
    b.prop(Kind::Cyl, &m.cheese, Vec3::new(JESSE.x, 0.0, JESSE.z), Vec3::new(30.0, 0.35, 30.0), 0.0, false);
    for i in 0..6 {
        let ang = i as f32 / 6.0 * TAU + 0.3;
        let p = JESSE + Vec3::new(ang.cos() * 9.0, 0.0, ang.sin() * 9.0);
        b.prop(Kind::Cyl, &m.glow, p, Vec3::new(2.2, 0.55, 2.2), 0.0, false);
    }
    let glow_light = b.c.spawn((
        PointLight { color: Color::srgb(0.4, 1.0, 0.3), intensity: 600_000.0, range: 60.0, shadow_maps_enabled: false, ..default() },
        Transform::from_translation(JESSE + Vec3::Y * 6.0),
        GlowPulse { base: 600_000.0, phase: 0.0 },
        LevelEntity,
    )).id();
    let _ = glow_light;
    // Jesse's cage (open-front bars so she can be reached; no Solid)
    for i in 0..12 {
        let ang = i as f32 / 12.0 * TAU;
        if ang.sin() > 0.6 { continue; } // gap on the +z (player) side
        let p = JESSE + Vec3::new(ang.cos() * 2.2, 0.0, ang.sin() * 2.2);
        b.prop(Kind::Cyl, &m.bars, p, Vec3::new(0.12, 3.0, 0.12), 0.0, false);
    }
    b.prop(Kind::Cyl, &m.bars, JESSE + Vec3::new(0.0, 3.0, 0.0), Vec3::new(4.6, 0.12, 4.6), 0.0, false);

    // ---- gas station ruin (-45, -60) ----
    let gs = Vec3::new(-45.0, 0.0, -60.0);
    b.prop(Kind::Box, &m.concrete, gs + Vec3::new(0.0, 0.0, -6.0), Vec3::new(14.0, 3.4, 0.5), 0.0, true);
    b.prop(Kind::Box, &m.concrete, gs + Vec3::new(-7.0, 0.0, 0.0), Vec3::new(0.5, 3.4, 12.0), 0.0, true);
    b.prop(Kind::Box, &m.concrete, gs + Vec3::new(7.0, 0.0, 2.0), Vec3::new(0.5, 2.2, 8.0), 0.0, true);
    b.prop(Kind::Box, &m.rust2, gs + Vec3::new(0.0, 4.6, 8.0), Vec3::new(16.0, 0.4, 10.0), 0.05, false); // canopy
    for px in [-6.5, 6.5] {
        for pz in [4.0, 12.0] {
            b.prop(Kind::Cyl, &m.concrete, gs + Vec3::new(px, 0.0, pz), Vec3::new(0.6, 4.6, 0.6), 0.0, true);
        }
    }
    for px in [-3.0, 3.0] {
        b.prop(Kind::Box, &m.rust, gs + Vec3::new(px, 0.0, 8.0), Vec3::new(0.9, 1.6, 0.9), 0.0, true); // pumps
    }
    // billboards
    for (p, yaw) in [(Vec3::new(40.0, 0.0, -20.0), 0.4), (Vec3::new(-70.0, 0.0, 10.0), -0.3), (Vec3::new(60.0, 0.0, -110.0), 2.8)] {
        b.prop(Kind::Cyl, &m.rust2, p, Vec3::new(0.5, 9.0, 0.5), 0.0, true);
        b.prop(Kind::Cyl, &m.rust2, p + Vec3::new(3.0, 0.0, 0.0), Vec3::new(0.5, 9.0, 0.5), 0.0, true);
        b.prop(Kind::Box, &m.sign, p + Vec3::new(1.5, 7.0, 0.0), Vec3::new(8.0, 4.0, 0.3), yaw * 0.0, false);
    }
    // crashed bus (corrugated shell, window band, flat tyres)
    let bus = Vec3::new(35.0, 0.0, -75.0);
    b.prop(Kind::Box, &m.rust2, bus + Vec3::Y * 0.5, Vec3::new(2.6, 2.3, 11.0), 0.5, true);
    b.prop(Kind::Box, &m.bars, bus + Vec3::Y * 1.5, Vec3::new(2.64, 0.7, 10.2), 0.5, false);
    b.prop(Kind::Box, &m.rust, bus + Vec3::new(0.0, 2.8, 0.0), Vec3::new(2.5, 0.2, 10.8), 0.5, false);

    // wrecked cars
    let car_pts = [(-20.0, 30.0), (22.0, 18.0), (-60.0, -15.0), (10.0, -40.0), (-35.0, -110.0), (55.0, -140.0), (-80.0, -90.0), (70.0, 45.0), (road_x(10.0) + 7.0, 10.0), (road_x(-60.0) - 6.0, -60.0), (road_x(-100.0) + 2.5, -100.0)];
    for (i, (x, z)) in car_pts.iter().enumerate() {
        let yaw = rng.range(0.0, PI);
        let mat = if i % 2 == 0 { &m.rust } else { &m.rust2 };
        b.car(&m, mat, Vec3::new(*x, 0.0, *z), yaw, i);
    }

    // dead trees (tapered trunks, forked branches)
    for _ in 0..30 {
        let (x, z) = (rng.range(-90.0, 90.0), rng.range(-170.0, 75.0));
        if (x * x + (z + 150.0).powi(2)) < 600.0 || (x * x + (z - 55.0).powi(2)) < 100.0 || (x - road_x(z)).abs() < 7.0 { continue; }
        let h = rng.range(3.5, 7.0);
        b.tree(&m.wood, Vec3::new(x, 0.0, z), h, rng.range(0.0, TAU), &mut rng);
    }

    // power-line poles along x=-80 and spanning
    for i in 0..9 {
        let z = 60.0 - i as f32 * 28.0;
        let x = 78.0;
        b.prop(Kind::Cyl, &m.wood, Vec3::new(x, 0.0, z), Vec3::new(0.4, 11.0, 0.4), 0.0, true);
        b.prop(Kind::Box, &m.wood, Vec3::new(x, 10.0, z), Vec3::new(3.0, 0.2, 0.2), 0.0, false);
        if i < 8 {
            let wire = b.meshes.add(Cuboid::new(0.04, 0.04, 28.0));
            b.c.spawn((Mesh3d(wire), MeshMaterial3d(m.bars.clone()), Transform::from_xyz(x + 1.2, 10.0, z - 14.0), LevelEntity));
        }
    }

    // rock arches in the outer ring (solid pillars + lintel)
    for (c, yaw) in [(Vec3::new(-120.0, 0.0, -30.0), 0.0), (Vec3::new(125.0, 0.0, -100.0), 1.2), (Vec3::new(-100.0, 0.0, -150.0), 0.7)] {
        let q = Quat::from_rotation_y(yaw);
        for s in [-1.0, 1.0] {
            let p = c + q * Vec3::new(s * 7.0, 0.0, 0.0);
            b.prop(Kind::Box, &m.rock, p, Vec3::new(4.0, 12.0, 5.0), yaw, true);
        }
        b.prop(Kind::Box, &m.rock, c + Vec3::new(0.0, 12.0, 0.0), Vec3::new(18.0, 3.0, 5.0), yaw, true);
    }
    // mesas / big rocks in outer ring (Solid AABBs)
    for i in 0..14 {
        let ang = i as f32 / 14.0 * TAU + rng.range(-0.15, 0.15);
        let r = rng.range(112.0, 150.0);
        let p = Vec3::new(ang.cos() * r * 0.85, 0.0, -50.0 + ang.sin() * r * 1.25);
        if p.z > 85.0 || p.z < -178.0 { continue; }
        let sz = Vec3::new(rng.range(8.0, 22.0), rng.range(8.0, 26.0), rng.range(8.0, 22.0));
        b.prop(Kind::Rock, &m.rock, p, sz, rng.range(0.0, PI), true);
    }
    // scattered boulders inside the arena
    for _ in 0..22 {
        let (x, z) = (rng.range(-85.0, 85.0), rng.range(-170.0, 70.0));
        if (x * x + (z + 150.0).powi(2)) < 900.0 || (x * x + (z - 55.0).powi(2)) < 225.0 { continue; }
        let s = rng.range(1.2, 3.5);
        b.prop(Kind::Rock, &m.rock, Vec3::new(x, 0.0, z), Vec3::new(s * 1.6, s * 1.1, s * 1.3), rng.range(0.0, PI), true);
        if rng.next() < 0.5 { b.prop(Kind::Rock, &m.rock, Vec3::new(x + s, 0.0, z + 0.6 * s), Vec3::new(s * 0.7, s * 0.5, s * 0.6), rng.range(0.0, PI), false); }
    }

    // ground clutter: shared small rocks and dry scrub clumps scattered across the arena (batched by handle)
    let pebble_meshes: Vec<Handle<Mesh>> = (0..6).map(|i| b.meshes.add(rock_mesh(100 + i * 7, Vec3::new(1.0, 0.7, 0.9)))).collect();
    for i in 0..420 {
        let (x, z) = (rng.range(-90.0, 90.0), rng.range(-175.0, 78.0));
        if (x - road_x(z)).abs() < 5.0 && rng.next() < 0.9 { continue; }
        let s = rng.range(0.15, 0.9) * if rng.next() < 0.12 { 2.5 } else { 1.0 };
        b.c.spawn((
            Mesh3d(pebble_meshes[i % 6].clone()),
            MeshMaterial3d(m.rock.clone()),
            Transform::from_xyz(x, s * 0.2, z).with_rotation(Quat::from_rotation_y(rng.range(0.0, TAU))).with_scale(Vec3::new(s * 1.3, s, s)),
            LevelEntity,
        ));
    }
    let bush_mesh = b.meshes.add(rock_mesh(900, Vec3::new(1.0, 0.8, 1.0)));
    for _ in 0..140 {
        let (x, z) = (rng.range(-90.0, 90.0), rng.range(-175.0, 78.0));
        let s = rng.range(0.4, 1.1);
        b.c.spawn((
            Mesh3d(bush_mesh.clone()),
            MeshMaterial3d(m.scrub.clone()),
            Transform::from_xyz(x, s * 0.3, z).with_rotation(Quat::from_rotation_y(rng.range(0.0, TAU))).with_scale(Vec3::new(s, s * 0.7, s)),
            LevelEntity,
        ));
    }

    // tumbleweeds
    for _ in 0..10 {
        let c = Vec3::new(rng.range(-80.0, 80.0), 0.6, rng.range(-150.0, 60.0));
        let e = b.c.spawn((
            Mesh3d(b.meshes.add(Sphere::new(0.6))),
            MeshMaterial3d(m.hay.clone()),
            Transform::from_translation(c),
            Tumbleweed { center: c, phase: rng.range(0.0, TAU), radius: rng.range(6.0, 16.0) },
            LevelEntity,
        )).id();
        let _ = e;
    }

    // radioactive barrels (glowing green), clustered; 3 radiation zones
    let clusters = [Vec3::new(-45.0, 0.0, -48.0), Vec3::new(40.0, 0.0, -100.0), Vec3::new(0.0, 0.0, -128.0)];
    for c in clusters {
        for _ in 0..5 {
            let p = c + Vec3::new(rng.range(-4.0, 4.0), 0.0, rng.range(-4.0, 4.0));
            b.prop(Kind::Cyl, &m.barrel, p, Vec3::new(0.8, 1.1, 0.8), 0.0, true);
            b.prop(Kind::Cyl, &m.glow, p + Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.7, 0.08, 0.7), 0.0, false);
        }
        b.c.spawn((
            PointLight { color: Color::srgb(0.3, 1.0, 0.3), intensity: 300_000.0, range: 18.0, ..default() },
            Transform::from_translation(c + Vec3::Y * 2.0),
            GlowPulse { base: 300_000.0, phase: c.x },
            LevelEntity,
        ));
        b.spec.radiation_zones.push((c, 9.0));
        b.spec.cheese_spawns.push((c + Vec3::new(7.0, 0.5, 5.0), CheeseKind::Radioactive));
    }
    b.spec.radiation_zones.push((JESSE, 18.0));
    b.spec.radiation_zones.truncate(3);
    b.spec.radiation_zones[2] = (JESSE, 18.0);

    // good cheese along the route
    for p in [(-15.0, 35.0), (20.0, 5.0), (-30.0, -30.0), (30.0, -55.0), (-55.0, -80.0), (15.0, -105.0), (-25.0, -125.0), (50.0, -135.0)] {
        b.spec.cheese_spawns.push((Vec3::new(p.0, 0.5, p.1), CheeseKind::Good));
    }

    // enemy spawns clustered at ruins (~14)
    let mut enemies: Vec<(Vec3, EnemyKind)> = Vec::new();
    let hot = [(gs, 4), (bus, 3), (Vec3::new(40.0, 0.0, -100.0), 3), (Vec3::new(-10.0, 0.0, -125.0), 4)];
    for (c, n) in hot {
        for i in 0..n {
            let ang = i as f32 / n as f32 * TAU;
            let p = c + Vec3::new(ang.cos() * 7.0, 0.0, ang.sin() * 7.0 + 6.0);
            let kind = match i % 3 { 0 => EnemyKind::Rat, 1 => EnemyKind::Mouse, _ => EnemyKind::Rat };
            enemies.push((p, kind));
        }
    }
    if let Some(e) = enemies.get_mut(13) { e.1 = EnemyKind::RatBrute; }
    enemies.truncate(14);
    b.spec.enemy_spawns = enemies;

    let _ = smooth_ground;
    commands.insert_resource(spec);
}

fn spin_tumbleweeds(time: Res<Time>, mut q: Query<(&mut Transform, &Tumbleweed)>) {
    let t = time.elapsed_secs();
    for (mut tr, w) in &mut q {
        let a = t * 0.25 + w.phase;
        let p = w.center + Vec3::new(a.cos() * w.radius, 0.0, a.sin() * w.radius);
        tr.translation = Vec3::new(p.x, 0.6, p.z);
        tr.rotate_local_x(time.delta_secs() * 3.0);
    }
}

fn pulse_glow(time: Res<Time>, mut q: Query<(&mut PointLight, &GlowPulse)>) {
    let t = time.elapsed_secs();
    for (mut l, g) in &mut q {
        l.intensity = g.base * (0.85 + 0.15 * (t * 2.0 + g.phase).sin());
    }
}
