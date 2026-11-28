//! Reusable detailed props built from primitives: cars, jersey barriers, street lamps, dumpsters, rubble.
use bevy::{mesh::VertexAttributeValues, prelude::*};

use super::mats::metric_cuboid as cb;
use crate::core::*;

pub struct PropMats {
    pub glass: Handle<StandardMaterial>,
    pub tyre: Handle<StandardMaterial>,
    pub trim: Handle<StandardMaterial>,
    pub lamp: Handle<StandardMaterial>,
}

impl PropMats {
    pub fn new(m: &mut Assets<StandardMaterial>) -> Self {
        Self {
            glass: m.add(StandardMaterial { base_color: Color::srgb(0.03, 0.04, 0.05), metallic: 0.0, perceptual_roughness: 0.08, reflectance: 0.8, ..default() }),
            tyre: m.add(StandardMaterial { base_color: Color::srgb(0.025, 0.025, 0.025), perceptual_roughness: 0.92, ..default() }),
            trim: m.add(StandardMaterial { base_color: Color::srgb(0.12, 0.12, 0.13), metallic: 0.9, perceptual_roughness: 0.35, ..default() }),
            lamp: m.add(StandardMaterial { base_color: Color::srgb(1.0, 0.9, 0.7), emissive: super::mats::glow(5.0, 4.0, 2.4), ..default() }),
        }
    }
}

fn hash(n: f32) -> f32 { (n.sin() * 43758.5453).fract().abs() }
fn vn(x: f32, y: f32, z: f32) -> f32 {
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let (fx, fy, fz) = (x - xi, y - yi, z - zi);
    let h = |a: f32, b: f32, c: f32| hash(xi + a + (yi + b) * 57.0 + (zi + c) * 113.0);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * (t * t * (3.0 - 2.0 * t));
    l(l(l(h(0., 0., 0.), h(1., 0., 0.), fx), l(h(0., 1., 0.), h(1., 1., 0.), fx), fy), l(l(h(0., 0., 1.), h(1., 0., 1.), fx), l(h(0., 1., 1.), h(1., 1., 1.), fx), fy), fz)
}

/// Faceted displaced rock/rubble blob filling `size` (centred, flat-ish base).
pub fn rock_mesh(seed: f32, size: Vec3, flat_top: bool) -> Mesh {
    let mut m: Mesh = Sphere::new(1.0).mesh().ico(3).unwrap();
    m.duplicate_vertices();
    let half = size * 0.5;
    if let Some(VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let d = Vec3::from(*v);
            let n = vn(d.x * 2.0 + seed, d.y * 2.0, d.z * 2.0) - 0.5 + 0.4 * (vn(d.x * 5.0, d.y * 5.0 + seed, d.z * 5.0) - 0.5);
            let mut q = d * (1.0 + n * 0.8) * half;
            q.y = q.y.max(-half.y * 0.85);
            if flat_top { q.y = q.y.min(half.y * 0.6); }
            *v = q.to_array();
        }
    }
    m.compute_flat_normals();
    let uv: Vec<[f32; 2]> = match (m.attribute(Mesh::ATTRIBUTE_POSITION), m.attribute(Mesh::ATTRIBUTE_NORMAL)) {
        (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x3(n))) => p
            .iter()
            .zip(n.iter())
            .map(|(p, n)| if n[0].abs() > n[1].abs() && n[0].abs() > n[2].abs() { [p[2], -p[1]] } else if n[1].abs() > n[2].abs() { [p[0], p[2]] } else { [p[0], -p[1]] })
            .collect(),
        _ => Vec::new(),
    };
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m
}

fn part(c: &mut Commands, meshes: &mut Assets<Mesh>, parent: Entity, mesh: Mesh, mat: &Handle<StandardMaterial>, t: Transform) {
    c.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat.clone()), t, ChildOf(parent)));
}

/// Car with body/cabin/glass/wheels. `variant` 0 sedan, 1 van-ish (taller), 2 pickup. Adds a Solid AABB.
#[allow(clippy::too_many_arguments)]
pub fn car(c: &mut Commands, meshes: &mut Assets<Mesh>, pm: &PropMats, body: &Handle<StandardMaterial>, pos: Vec3, yaw: f32, tilt: f32, variant: usize, missing_wheel: bool) {
    let root = c
        .spawn((Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_z(tilt)), Visibility::default(), LevelEntity))
        .id();
    let (len, cab_h, cab_len, cab_z) = match variant { 1 => (4.9, 0.95, 3.6, -0.3), 2 => (5.2, 0.62, 1.7, 0.5), _ => (4.5, 0.55, 2.0, -0.1) };
    part(c, meshes, root, cb(Vec3::new(1.9, 0.62, len)), body, Transform::from_xyz(0.0, 0.62, 0.0));
    if variant != 1 {
        part(c, meshes, root, cb(Vec3::new(1.86, 0.18, 1.3)), body, Transform::from_xyz(0.0, 0.98, len * 0.5 - 0.8)); // hood
    }
    if variant == 0 {
        part(c, meshes, root, cb(Vec3::new(1.86, 0.2, 1.0)), body, Transform::from_xyz(0.0, 0.98, -len * 0.5 + 0.5));
    }
    if variant == 2 {
        // open bed with walls
        for s in [-1.0f32, 1.0] { part(c, meshes, root, cb(Vec3::new(0.08, 0.35, 2.0)), body, Transform::from_xyz(s * 0.9, 1.1, -1.4)); }
        part(c, meshes, root, cb(Vec3::new(1.8, 0.35, 0.08)), body, Transform::from_xyz(0.0, 1.1, -2.4));
    }
    part(c, meshes, root, cb(Vec3::new(1.72, cab_h, cab_len)), body, Transform::from_xyz(0.0, 0.93 + cab_h * 0.5, cab_z));
    part(c, meshes, root, cb(Vec3::new(1.76, cab_h * 0.65, cab_len - 0.15)), &pm.glass, Transform::from_xyz(0.0, 0.98 + cab_h * 0.55, cab_z));
    part(c, meshes, root, cb(Vec3::new(1.5, 0.08, cab_len - 0.1)), body, Transform::from_xyz(0.0, 0.93 + cab_h + 0.02, cab_z));
    for z in [len * 0.5 + 0.03, -len * 0.5 - 0.03] {
        part(c, meshes, root, cb(Vec3::new(1.98, 0.14, 0.2)), &pm.trim, Transform::from_xyz(0.0, 0.42, z));
    }
    for (k, (wx, wz)) in [(-0.95, len * 0.3), (0.95, len * 0.3), (-0.95, -len * 0.3), (0.95, -len * 0.3)].into_iter().enumerate() {
        if missing_wheel && k == 3 { continue; }
        part(c, meshes, root, Cylinder::new(0.34, 0.26).into(), &pm.tyre, Transform::from_xyz(wx, 0.34, wz).with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)));
    }
    let (s, co) = (yaw.sin().abs(), yaw.cos().abs());
    c.spawn((Transform::from_translation(pos + Vec3::Y * 0.9), Solid { half: Vec3::new((1.9 * co + len * s) * 0.5, 0.9, (1.9 * s + len * co) * 0.5) }, LevelEntity));
}

/// Jersey barrier segment, 3 m long (solid).
pub fn barrier(c: &mut Commands, meshes: &mut Assets<Mesh>, mat: &Handle<StandardMaterial>, pos: Vec3, yaw: f32) {
    let root = c.spawn((Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default(), LevelEntity)).id();
    part(c, meshes, root, cb(Vec3::new(0.6, 0.25, 3.0)), mat, Transform::from_xyz(0.0, 0.125, 0.0));
    part(c, meshes, root, cb(Vec3::new(0.38, 0.6, 3.0)), mat, Transform::from_xyz(0.0, 0.55, 0.0));
    part(c, meshes, root, cb(Vec3::new(0.24, 0.2, 3.0)), mat, Transform::from_xyz(0.0, 0.95, 0.0));
    let (s, co) = (yaw.sin().abs(), yaw.cos().abs());
    c.spawn((Transform::from_translation(pos + Vec3::Y * 0.5), Solid { half: Vec3::new((0.6 * co + 3.0 * s) * 0.5, 0.5, (0.6 * s + 3.0 * co) * 0.5) }, LevelEntity));
}

/// Street lamp with emissive head; optional real light (no shadows).
pub fn street_lamp(c: &mut Commands, meshes: &mut Assets<Mesh>, pm: &PropMats, pole: &Handle<StandardMaterial>, pos: Vec3, yaw: f32, light: Option<(Color, f32)>) {
    let root = c.spawn((Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default(), LevelEntity)).id();
    part(c, meshes, root, Cylinder::new(0.09, 7.0).into(), pole, Transform::from_xyz(0.0, 3.5, 0.0));
    part(c, meshes, root, Cylinder::new(0.15, 0.5).into(), pole, Transform::from_xyz(0.0, 0.25, 0.0));
    part(c, meshes, root, cb(Vec3::new(0.07, 0.07, 1.6)), pole, Transform::from_xyz(0.0, 7.0, 0.7));
    part(c, meshes, root, cb(Vec3::new(0.35, 0.08, 0.7)), &pm.lamp, Transform::from_xyz(0.0, 6.92, 1.35));
    if let Some((col, lm)) = light {
        c.spawn((
            SpotLight { color: col, intensity: lm, range: 22.0, outer_angle: 0.9, inner_angle: 0.5, shadow_maps_enabled: false, ..default() },
            Transform::from_xyz(0.0, 6.85, 1.35).looking_to(Vec3::NEG_Y, Vec3::Z),
            ChildOf(root),
        ));
    }
}

pub fn dumpster(c: &mut Commands, meshes: &mut Assets<Mesh>, mat: &Handle<StandardMaterial>, pos: Vec3, yaw: f32) {
    let root = c.spawn((Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default(), LevelEntity)).id();
    part(c, meshes, root, cb(Vec3::new(1.8, 1.1, 1.0)), mat, Transform::from_xyz(0.0, 0.75, 0.0));
    part(c, meshes, root, cb(Vec3::new(1.9, 0.08, 1.1)), mat, Transform::from_xyz(0.0, 1.34, 0.0).with_rotation(Quat::from_rotation_x(-0.15)));
    for x in [-0.8f32, 0.8] { part(c, meshes, root, Cylinder::new(0.07, 0.1).into(), mat, Transform::from_xyz(x, 0.12, 0.4).with_rotation(Quat::from_rotation_z(1.57))); }
    let (s, co) = (yaw.sin().abs(), yaw.cos().abs());
    c.spawn((Transform::from_translation(pos + Vec3::Y * 0.7), Solid { half: Vec3::new((1.8 * co + 1.0 * s) * 0.5, 0.7, (1.8 * s + 1.0 * co) * 0.5) }, LevelEntity));
}
