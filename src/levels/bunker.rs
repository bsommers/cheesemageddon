//! Vault 11-Brie: underground bunker level.
//!
//! The layout is generated from a 20x20 grid of 4 m cells (80x80 m). Walls are row-merged cuboids,
//! every wall/pillar/crate/rack/vat has a `Solid` AABB, floor sits at y=0.
//! Textures (optional): assets/textures/bunker/{concrete,floor,metal}_{color,normal,rough}.jpg.
use std::collections::VecDeque;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::VertexAttributeValues;
use bevy::light::{FogVolume, VolumetricLight};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::*;

pub struct BunkerPlugin;

impl Plugin for BunkerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelSpec>()
            .add_systems(OnEnter(AppState::Playing), build_bunker.in_set(SpawnSet::Level))
            .add_systems(
                Update,
                (flicker_lights, animate_doors, spin_fans).run_if(in_state(AppState::Playing)),
            );
    }
}

// ---------------------------------------------------------------- layout

pub const GRID: usize = 20;
pub const CELL: f32 = 4.0;
pub const WALL_H: f32 = 4.0;

/// Inclusive cell rectangle (x0,y0,x1,y1).
type Rect = (usize, usize, usize, usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Room { Entry, Barracks, Server, Control, Lab, Storage, Generator, Reactor }

const ROOMS: [(Room, Rect); 8] = [
    (Room::Entry, (1, 16, 4, 18)),
    (Room::Barracks, (7, 15, 11, 18)),
    (Room::Server, (14, 15, 18, 18)),
    (Room::Control, (14, 9, 18, 12)),
    (Room::Lab, (7, 9, 11, 12)),
    (Room::Storage, (1, 8, 4, 12)),
    (Room::Generator, (1, 2, 5, 5)),
    (Room::Reactor, (9, 1, 18, 6)),
];

const CORRIDORS: [Rect; 11] = [
    (5, 17, 6, 17),   // entry -> barracks
    (12, 17, 13, 17), // barracks -> server
    (16, 13, 16, 14), // server -> control
    (12, 10, 13, 10), // control -> lab
    (5, 10, 6, 10),   // lab -> storage
    (2, 6, 2, 7),     // storage -> generator
    (6, 3, 8, 3),     // generator -> reactor (blast door at cell 7,3)
    (9, 13, 9, 14),   // lab <-> barracks loop
    (16, 7, 16, 8),   // control <-> reactor loop
    (2, 13, 2, 15),   // storage -> entry loop (x2,y13..15)
    (3, 14, 5, 14),   // dead-end alcove off the loop
];

/// Grid of open cells (true = walkable). Index [y][x].
pub fn build_grid() -> [[bool; GRID]; GRID] {
    let mut g = [[false; GRID]; GRID];
    let mut carve = |r: Rect| {
        for y in r.1..=r.3 {
            for x in r.0..=r.2 {
                g[y][x] = true;
            }
        }
    };
    for (_, r) in ROOMS {
        carve(r);
    }
    for r in CORRIDORS {
        carve(r);
    }
    // the storage->entry loop passes (2,13..15); entry begins at y16
    g
}

fn cell_center(x: usize, y: usize) -> Vec3 {
    let o = GRID as f32 * CELL * 0.5;
    Vec3::new((x as f32 + 0.5) * CELL - o, 0.0, (y as f32 + 0.5) * CELL - o)
}
fn rect_center(r: Rect) -> Vec3 {
    let a = cell_center(r.0, r.1);
    let b = cell_center(r.2, r.3);
    (a + b) * 0.5
}
fn rect_size(r: Rect) -> Vec2 {
    Vec2::new((r.2 - r.0 + 1) as f32 * CELL, (r.3 - r.1 + 1) as f32 * CELL)
}
fn world_to_cell(p: Vec3) -> Option<(usize, usize)> {
    let o = GRID as f32 * CELL * 0.5;
    let (cx, cy) = (((p.x + o) / CELL).floor(), ((p.z + o) / CELL).floor());
    if cx < 0.0 || cy < 0.0 || cx >= GRID as f32 || cy >= GRID as f32 {
        None
    } else {
        Some((cx as usize, cy as usize))
    }
}

/// BFS reachability over open cells (4-neighbourhood). Returns visited grid.
pub fn flood(g: &[[bool; GRID]; GRID], start: (usize, usize)) -> [[bool; GRID]; GRID] {
    let mut seen = [[false; GRID]; GRID];
    let mut q = VecDeque::new();
    if g[start.1][start.0] {
        seen[start.1][start.0] = true;
        q.push_back(start);
    }
    while let Some((x, y)) = q.pop_front() {
        let n = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
        for (nx, ny) in n {
            if nx < GRID && ny < GRID && g[ny][nx] && !seen[ny][nx] {
                seen[ny][nx] = true;
                q.push_back((nx, ny));
            }
        }
    }
    seen
}

// ---------------------------------------------------------------- components

#[derive(Component)]
struct Flicker { base: f32, seed: f32, speed: f32, dead_chance: f32 }

#[derive(Component)]
struct Door {
    closed: Vec3,
    slide: Vec3,
    t: f32,
    /// None = opens automatically after `delay`, Some(r) = opens when player within r.
    proximity: Option<f32>,
    delay: f32,
    half: Vec3,
}

#[derive(Component)]
struct Fan(f32);

// ---------------------------------------------------------------- assets

struct Mats {
    concrete: Handle<StandardMaterial>,
    floor: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    dark_metal: Handle<StandardMaterial>,
    hazard: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    crack: Handle<StandardMaterial>,
    cot: Handle<StandardMaterial>,
    crate_m: Handle<StandardMaterial>,
    cheese_green: Handle<StandardMaterial>,
    vat_glass: Handle<StandardMaterial>,
    screen: Handle<StandardMaterial>,
    pipe: Handle<StandardMaterial>,
    bars: Handle<StandardMaterial>,
    amber: Handle<StandardMaterial>,
    strip: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
}

fn tex_exists(name: &str, kind: &str) -> bool {
    std::path::Path::new(&format!("assets/textures/bunker/{name}_{kind}.jpg")).exists()
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("assets/textures/bunker/{name}_{kind}.jpg")).exists()
}

fn repeat_settings(s: &mut ImageLoaderSettings) {
    s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
}

/// PBR material from the texture set `name` if the colour map exists on disk, else a flat fallback.
fn pbr(server: &AssetServer, mats: &mut Assets<StandardMaterial>, name: &str, fallback: Color, rough: f32, metallic: f32) -> Handle<StandardMaterial> {
    let mut m = StandardMaterial {
        base_color: fallback,
        perceptual_roughness: rough,
        metallic,
        ..default()
    };
    if tex_exists(name, "color") {
        m.base_color = Color::WHITE;
        m.base_color_texture = Some(server.load_builder().with_settings(repeat_settings).load(format!("textures/bunker/{name}_color.jpg")));
        if tex_exists(name, "normal") {
            m.normal_map_texture = Some(server.load_builder().with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                repeat_settings(s);
            }).load(format!("textures/bunker/{name}_normal.jpg")));
        }
        if tex_exists(name, "rough") {
            m.metallic_roughness_texture = None;
            m.perceptual_roughness = 1.0;
        }
    }
    mats.add(m)
}

fn hazard_image() -> Image {
    let n = 64usize;
    let mut data = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let stripe = ((x + y) / 8) % 2 == 0;
            let c: [u8; 4] = if stripe { [230, 190, 20, 255] } else { [25, 25, 25, 255] };
            data.extend_from_slice(&c);
        }
    }
    let mut img = Image::new(
        Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::nearest()
    });
    img
}

fn make_mats(server: &AssetServer, m: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) -> Mats {
    let hz = images.add(hazard_image());
    let solid = |c: Color, r: f32, me: f32| StandardMaterial { base_color: c, perceptual_roughness: r, metallic: me, ..default() };
    Mats {
        concrete: pbr(server, m, "concrete_wall", Color::srgb(0.75, 0.78, 0.76), 1.0, 0.0),
        floor: pbr(server, m, "concrete_floor", Color::srgb(0.7, 0.72, 0.7), 1.0, 0.0),
        metal: pbr(server, m, "metal_plate_riveted", Color::srgb(0.7, 0.75, 0.78), 0.45, 0.85),
        dark_metal: m.add(solid(Color::srgb(0.10, 0.11, 0.12), 0.5, 0.9)),
        hazard: m.add(StandardMaterial {
            base_color_texture: Some(hz),
            uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(0.5)),
            perceptual_roughness: 0.7,
            ..default()
        }),
        glass: m.add(StandardMaterial {
            base_color: Color::srgba(0.45, 0.65, 0.7, 0.18),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.05,
            reflectance: 0.6,
            ..default()
        }),
        crack: m.add(StandardMaterial {
            base_color: Color::srgba(0.9, 0.95, 1.0, 0.7),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
        cot: m.add(solid(Color::srgb(0.25, 0.30, 0.22), 0.9, 0.0)),
        crate_m: m.add(solid(Color::srgb(0.32, 0.24, 0.14), 0.85, 0.0)),
        cheese_green: m.add(StandardMaterial {
            base_color: Color::srgb(0.25, 0.9, 0.2),
            emissive: crate::render::mats::glow(0.8, 6.0, 0.5),
            perceptual_roughness: 0.3,
            ..default()
        }),
        vat_glass: m.add(StandardMaterial {
            base_color: Color::srgba(0.5, 0.8, 0.5, 0.25),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.05,
            ..default()
        }),
        screen: m.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: crate::render::mats::glow(0.1, 1.2, 0.3),
            ..default()
        }),
        pipe: pbr(server, m, "rusty_pipe", Color::srgb(0.9, 0.8, 0.75), 0.5, 0.7),
        bars: m.add(solid(Color::srgb(0.2, 0.2, 0.22), 0.5, 0.9)),
        strip: m.add(StandardMaterial { base_color: Color::srgb(0.85, 0.95, 1.0), emissive: crate::render::mats::glow(2.2, 2.5, 2.6), ..default() }),
        amber: m.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.5, 0.1),
            emissive: crate::render::mats::glow(8.0, 3.0, 0.3),
            ..default()
        }),
        red: m.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.1, 0.05),
            emissive: crate::render::mats::glow(10.0, 0.4, 0.2),
            ..default()
        }),
    }
}

/// Cuboid mesh with UVs scaled so textures tile every ~2 m.
fn tiled_cuboid(size: Vec3) -> Mesh {
    let mut mesh: Mesh = Cuboid::new(size.x, size.y, size.z).into();
    let normals: Vec<[f32; 3]> = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        _ => return mesh,
    };
    if let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        for (uv, n) in uvs.iter_mut().zip(normals.iter()) {
            let (a, b) = if n[0].abs() > 0.5 {
                (size.z, size.y)
            } else if n[1].abs() > 0.5 {
                (size.x, size.z)
            } else {
                (size.x, size.y)
            };
            uv[0] *= a / 2.0;
            uv[1] *= b / 2.0;
        }
    }
    mesh
}

// ---------------------------------------------------------------- builder helper

struct B<'a, 'w, 's> {
    cmd: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    m: Mats,
}

impl B<'_, '_, '_> {
    /// Cuboid at `center` (world). `solid` adds a `Solid` AABB.
    fn cube(&mut self, center: Vec3, size: Vec3, mat: &Handle<StandardMaterial>, solid: bool) -> Entity {
        let mesh = self.meshes.add(tiled_cuboid(size));
        let mut e = self.cmd.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(center),
            LevelEntity,
        ));
        if solid {
            e.insert(Solid { half: size * 0.5 });
        }
        e.id()
    }
    fn cube_rot(&mut self, center: Vec3, size: Vec3, rot: Quat, mat: &Handle<StandardMaterial>) -> Entity {
        let mesh = self.meshes.add(Cuboid::new(size.x, size.y, size.z));
        self.cmd
            .spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), Transform::from_translation(center).with_rotation(rot), LevelEntity))
            .id()
    }
    fn cyl(&mut self, center: Vec3, radius: f32, height: f32, rot: Quat, mat: &Handle<StandardMaterial>, solid: bool) -> Entity {
        let mesh = self.meshes.add(Cylinder::new(radius, height));
        let mut e = self.cmd.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(center).with_rotation(rot),
            LevelEntity,
        ));
        if solid {
            e.insert(Solid { half: Vec3::new(radius, height * 0.5, radius) });
        }
        e.id()
    }
    fn point(&mut self, pos: Vec3, color: Color, intensity: f32, range: f32, shadows: bool, flicker: Option<Flicker>) {
        let mut e = self.cmd.spawn((
            PointLight { color, intensity, range, shadow_maps_enabled: shadows, ..default() },
            Transform::from_translation(pos),
            LevelEntity,
        ));
        if let Some(f) = flicker {
            e.insert(f);
        }
    }
}

// ---------------------------------------------------------------- build

fn rng_hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

#[allow(clippy::too_many_arguments)]
fn build_bunker(
    level: Res<LevelId>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
    mut spec: ResMut<LevelSpec>,
    mut ambient: ResMut<GlobalAmbientLight>,
) {
    if *level != LevelId::Bunker {
        return;
    }
    let m = make_mats(&server, &mut materials, &mut images);
    let mut b = B { cmd: &mut commands, meshes: &mut meshes, m };
    let grid = build_grid();
    let span = GRID as f32 * CELL;

    // Dark ambient.
    ambient.color = Color::srgb(0.35, 0.42, 0.5);
    ambient.brightness = 3.0;

    // Floor (not solid) and ceiling slab.
    let (floor_m, conc_m) = (b.m.floor.clone(), b.m.concrete.clone());
    b.cube(Vec3::new(0.0, -0.25, 0.0), Vec3::new(span, 0.5, span), &floor_m, false);
    b.cube(Vec3::new(0.0, WALL_H + 0.25, 0.0), Vec3::new(span, 0.5, span), &conc_m, false);

    // Walls: merge horizontal runs of blocked cells per row.
    for y in 0..GRID {
        let mut x = 0;
        while x < GRID {
            if grid[y][x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < GRID && !grid[y][x] {
                x += 1;
            }
            let len = (x - start) as f32 * CELL;
            let c = (cell_center(start, y) + cell_center(x - 1, y)) * 0.5;
            b.cube(Vec3::new(c.x, WALL_H * 0.5, c.z), Vec3::new(len, WALL_H, CELL), &conc_m, true);
        }
    }

    // Per-room decor.
    let mut decor_n = 0u32;
    let mut vats: Vec<Vec3> = Vec::new();
    for (room, r) in ROOMS {
        let c = rect_center(r);
        let sz = rect_size(r);
        decor_room(&mut b, room, c, sz, &mut vats, &mut decor_n);
        // Hazard-stripe floor border markings.
        let hz = b.m.hazard.clone();
        b.cube(Vec3::new(c.x, 0.012, c.z - sz.y * 0.5 + 0.35), Vec3::new(sz.x - 0.8, 0.02, 0.3), &hz, false);
        b.cube(Vec3::new(c.x, 0.012, c.z + sz.y * 0.5 - 0.35), Vec3::new(sz.x - 0.8, 0.02, 0.3), &hz, false);
    }

    // Corridors: pipes along the ceiling, hazard line, emergency lights.
    for (i, r) in CORRIDORS.iter().enumerate() {
        let c = rect_center(*r);
        let sz = rect_size(*r);
        let horiz = sz.x >= sz.y;
        let pipe = b.m.pipe.clone();
        let hz = b.m.hazard.clone();
        let rot = if horiz { Quat::from_rotation_z(std::f32::consts::FRAC_PI_2) } else { Quat::from_rotation_x(std::f32::consts::FRAC_PI_2) };
        let len = if horiz { sz.x } else { sz.y };
        let off = if horiz { Vec3::new(0.0, 0.0, 1.3) } else { Vec3::new(1.3, 0.0, 0.0) };
        b.cyl(c + off + Vec3::Y * 3.5, 0.14, len, rot, &pipe, false);
        b.cyl(c - off + Vec3::Y * 3.2, 0.09, len, rot, &pipe, false);
        let line = if horiz { Vec3::new(len, 0.02, 0.25) } else { Vec3::new(0.25, 0.02, len) };
        b.cube(c + Vec3::Y * 0.012, line, &hz, false);
        // fluorescent strips along the corridor (cool white, some dead/flickering)
        let strip_m = b.m.strip.clone();
        let nstrip = (len / 9.0).max(1.0) as i32;
        for k in 0..nstrip {
            let f = (k as f32 + 0.5) / nstrip as f32 - 0.5;
            let along = if horiz { Vec3::new(f * len, 0.0, 0.0) } else { Vec3::new(0.0, 0.0, f * len) };
            let sz = if horiz { Vec3::new(1.6, 0.06, 0.3) } else { Vec3::new(0.3, 0.06, 1.6) };
            b.cube(c + along + Vec3::Y * 3.9, sz, &strip_m, false);
            let seed = i as f32 * 5.1 + k as f32 * 2.3;
            b.point(c + along + Vec3::Y * 3.5, Color::srgb(0.75, 0.9, 1.0), 70_000.0, 13.0, false,
                if (i + k as usize) % 3 == 1 { Some(Flicker { base: 70_000.0, seed, speed: 11.0, dead_chance: 0.35 }) } else { None });
        }
        // emergency light in the corridor
        let amber = b.m.amber.clone();
        b.cube(c + Vec3::Y * 3.85, Vec3::new(0.3, 0.12, 0.3), &amber, false);
        let shadows = i % 3 == 0;
        b.point(
            c + Vec3::Y * 3.5,
            Color::srgb(1.0, 0.55, 0.2),
            90_000.0,
            12.0,
            shadows,
            Some(Flicker { base: 90_000.0, seed: i as f32 * 3.7, speed: 9.0, dead_chance: 0.15 }),
        );
    }

    // Doors.
    let metal = b.m.dark_metal.clone();
    let hz = b.m.hazard.clone();
    // Entry vault door: slides up after the intro delay.
    let entry_cell = (5usize, 17usize);
    let door_pos = cell_center(entry_cell.0, entry_cell.1) + Vec3::new(CELL * 0.5 - 0.3, WALL_H * 0.5, 0.0);
    // Vault door at the corridor mouth between entry room and barracks corridor (cell 5,17 -> x edge).
    {
        let size = Vec3::new(0.6, WALL_H, CELL);
        let e = b.cube(door_pos - Vec3::X * 2.1, size, &metal, true);
        b.cmd.entity(e).insert(Door { closed: door_pos - Vec3::X * 2.1, slide: Vec3::Y * (WALL_H - 0.2), t: 0.0, proximity: None, delay: 3.0, half: size * 0.5 });
        // decorative wheel
        let wheel = b.cyl(Vec3::new(-0.35, 0.0, 0.0), 1.1, 0.15, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), &hz, false);
        b.cmd.entity(wheel).insert(ChildOf(e));
        let red = b.m.red.clone();
        let lamp = b.cube(Vec3::new(-0.35, 1.5, 0.0), Vec3::new(0.1, 0.3, 0.3), &red, false);
        b.cmd.entity(lamp).insert(ChildOf(e));
    }
    // Reactor blast door: opens on approach. Corridor cell (7,3).
    {
        let c = cell_center(7, 3);
        let size = Vec3::new(0.8, WALL_H, CELL);
        let pos = c + Vec3::Y * (WALL_H * 0.5);
        let e = b.cube(pos, size, &metal, true);
        b.cmd.entity(e).insert(Door { closed: pos, slide: Vec3::Y * (WALL_H - 0.2), t: 0.0, proximity: Some(7.0), delay: 0.0, half: size * 0.5 });
        let wheel = b.cyl(Vec3::new(-0.45, 0.0, 0.0), 1.0, 0.15, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), &hz, false);
        b.cmd.entity(wheel).insert(ChildOf(e));
    }

    // Spot-light shafts with volumetric lighting + fog volume.
    for (i, p) in [rect_center(ROOMS[7].1), rect_center(ROOMS[3].1), rect_center(ROOMS[0].1), rect_center(ROOMS[4].1)].iter().enumerate() {
        b.cmd.spawn((
            SpotLight {
                color: Color::srgb(0.75, 0.9, 1.0),
                intensity: 400_000.0,
                range: 14.0,
                shadow_maps_enabled: true,
                outer_angle: 0.55,
                inner_angle: 0.3,
                ..default()
            },
            Transform::from_translation(*p + Vec3::new(1.0, WALL_H - 0.2, 1.0)).looking_at(*p + Vec3::new(-1.0, 0.0, -1.5), Vec3::Y),
            VolumetricLight,
            Flicker { base: 400_000.0, seed: 40.0 + i as f32 * 5.1, speed: 6.0, dead_chance: 0.08 },
            LevelEntity,
        ));
    }
    b.cmd.spawn((
        FogVolume { fog_color: Color::srgb(0.45, 0.5, 0.52), density_factor: 0.035, absorption: 0.25, scattering: 0.3, ..default() },
        Transform::from_translation(Vec3::new(0.0, WALL_H * 0.5, 0.0)).with_scale(Vec3::new(span, WALL_H, span)),
        LevelEntity,
    ));

    // ---- LevelSpec ----
    spec.half_extent = span * 0.5;
    spec.player_spawn = rect_center(ROOMS[0].1) + Vec3::new(-2.0, 1.0, 0.0);
    let reactor = ROOMS[7].1;
    spec.jesse_pos = cell_center(reactor.2 - 1, reactor.1 + 1) + Vec3::new(0.0, 0.0, 0.0);
    spec.boss_pos = None;
    spec.enemy_spawns.clear();
    spec.cheese_spawns.clear();
    spec.radiation_zones.clear();

    // Jesse's cage (open on the -x side so she can be reached).
    build_cage(&mut b, spec.jesse_pos);

    for v in &vats {
        spec.radiation_zones.push((*v + Vec3::Y * 0.5, 4.5));
    }

    let at = |room: usize, dx: f32, dz: f32| rect_center(ROOMS[room].1) + Vec3::new(dx, 0.5, dz);
    use EnemyKind::*;
    let spawns: [(Vec3, EnemyKind); 16] = [
        (at(1, -3.0, -3.0), Mouse), (at(1, 3.0, 3.0), Mouse),
        (at(2, -3.0, 3.0), Mouse), (at(2, 4.0, -2.0), Rat),
        (at(3, 0.0, 3.0), Mouse), (at(3, 4.0, -3.0), Mouse),
        (at(4, -4.0, 3.0), Mouse), (at(4, 0.0, -3.0), Rat),
        (at(5, 0.0, 4.0), Mouse), (at(5, 1.0, -4.0), Rat),
        (at(6, 3.0, 3.0), Mouse), (at(6, -1.0, -3.0), Mouse),
        (at(7, -3.0, 0.0), Rat), (at(7, 2.0, 3.0), Mouse),
        (at(7, 5.0, -1.0), RatBrute), (at(7, 7.0, 3.0), Mouse),
    ];
    spec.enemy_spawns.extend(spawns);

    let cheese: [(Vec3, CheeseKind); 11] = [
        (at(0, 1.0, 3.0), CheeseKind::Good),
        (at(1, 0.0, 0.0), CheeseKind::Good),
        (at(2, 0.0, 0.0), CheeseKind::Good),
        (at(3, -3.0, 0.0), CheeseKind::Good),
        (at(5, -1.0, 1.0), CheeseKind::Good),
        (at(6, 0.0, 0.0), CheeseKind::Good),
        (at(7, -5.0, -1.0), CheeseKind::Good),
        (at(4, 3.0, -1.0), CheeseKind::Radioactive),
        (at(4, -3.0, 0.5), CheeseKind::Radioactive),
        (at(5, 1.5, 0.0), CheeseKind::Radioactive),
        (at(7, 0.0, 0.0), CheeseKind::Radioactive),
    ];
    spec.cheese_spawns.extend(cheese);
}

fn build_cage(b: &mut B, jesse: Vec3) {
    let bars = b.m.bars.clone();
    let w = 2.4f32;
    let h = 2.6f32;
    // top, back (+x), sides (+-z) are bars; -x side is open.
    b.cube(jesse + Vec3::new(0.0, h, 0.0), Vec3::new(w * 2.0, 0.12, w * 2.0), &bars, false);
    for i in 0..=8 {
        let t = -w + i as f32 * (w * 2.0 / 8.0);
        b.cyl(jesse + Vec3::new(w, h * 0.5, t), 0.04, h, Quat::IDENTITY, &bars, false);
        if i > 3 {
            b.cyl(jesse + Vec3::new(t, h * 0.5, w), 0.04, h, Quat::IDENTITY, &bars, false);
            b.cyl(jesse + Vec3::new(t, h * 0.5, -w), 0.04, h, Quat::IDENTITY, &bars, false);
        }
    }
    // Solid frames so the player cannot walk through the bars.
    b.cmd.spawn((Transform::from_translation(jesse + Vec3::new(w, h * 0.5, 0.0)), Solid { half: Vec3::new(0.08, h * 0.5, w) }, LevelEntity));
    b.cmd.spawn((Transform::from_translation(jesse + Vec3::new(0.8, h * 0.5, w)), Solid { half: Vec3::new(w - 0.8, h * 0.5, 0.08) }, LevelEntity));
    b.cmd.spawn((Transform::from_translation(jesse + Vec3::new(0.8, h * 0.5, -w)), Solid { half: Vec3::new(w - 0.8, h * 0.5, 0.08) }, LevelEntity));
    b.point(jesse + Vec3::new(0.0, 2.2, 0.0), Color::srgb(1.0, 0.85, 0.5), 120_000.0, 9.0, false, None);
}

fn decor_room(b: &mut B, room: Room, c: Vec3, sz: Vec2, vats: &mut Vec<Vec3>, n: &mut u32) {
    let metal = b.m.metal.clone();
    let dmetal = b.m.dark_metal.clone();
    let crate_m = b.m.crate_m.clone();
    let pipe = b.m.pipe.clone();
    let hx = sz.x * 0.5;
    let hz = sz.y * 0.5;
    *n += 1;
    let seed = *n as f32;
    // main light for every room (flickering emergency light).
    let (col, inten) = match room {
        Room::Lab => (Color::srgb(0.3, 1.0, 0.3), 80_000.0),
        Room::Reactor => (Color::srgb(0.4, 1.0, 0.5), 140_000.0),
        Room::Control => (Color::srgb(0.5, 0.8, 1.0), 90_000.0),
        _ => (Color::srgb(1.0, 0.35, 0.2), 110_000.0),
    };
    b.point(c + Vec3::Y * 3.4, col, inten, 18.0, true, Some(Flicker { base: inten, seed, speed: 8.0, dead_chance: 0.2 }));
    // ceiling pipes across each room
    b.cyl(c + Vec3::new(0.0, 3.6, hz * 0.6), 0.16, sz.x - 0.4, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), &pipe, false);
    b.cyl(c + Vec3::new(-hx * 0.6, 3.3, 0.0), 0.11, sz.y - 0.4, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), &pipe, false);
    let red = b.m.red.clone();
    b.cube(c + Vec3::new(0.0, 3.9, 0.0), Vec3::new(0.4, 0.1, 0.4), &red, false);

    match room {
        Room::Entry => {
            for dz in [-3.0f32, 0.0, 3.0] {
                b.cube(c + Vec3::new(hx - 1.0, 0.5, dz), Vec3::new(1.0, 1.0, 1.0), &crate_m, true);
            }
            b.cube(c + Vec3::new(-hx + 0.4, 1.5, 0.0), Vec3::new(0.3, 3.0, 0.3), &dmetal, true);
        }
        Room::Barracks => {
            // rows of cots
            for i in 0..3 {
                for j in 0..2 {
                    let p = c + Vec3::new(-hx + 2.0 + i as f32 * 2.8, 0.0, -hz + 1.6 + j as f32 * 5.0);
                    let cot = b.m.cot.clone();
                    b.cube(p + Vec3::Y * 0.4, Vec3::new(1.0, 0.18, 2.0), &cot, true);
                    b.cube(p + Vec3::Y * 0.2, Vec3::new(0.9, 0.4, 1.9), &metal, false);
                }
            }
            b.cube(c + Vec3::new(hx - 1.0, 1.0, 0.0), Vec3::new(0.8, 2.0, 1.6), &metal, true); // locker bank
        }
        Room::Server => {
            let screen = b.m.screen.clone();
            for i in 0..4 {
                for side in [-1.0f32, 1.0] {
                    let p = c + Vec3::new(-hx + 2.0 + i as f32 * 2.4, 1.1, side * (hz - 1.2));
                    b.cube(p, Vec3::new(1.0, 2.2, 0.9), &dmetal, true);
                    b.cube(p + Vec3::new(0.0, 0.4, -side * 0.46), Vec3::new(0.7, 0.5, 0.03), &screen, false);
                }
            }
            b.point(c + Vec3::new(0.0, 1.5, 0.0), Color::srgb(0.2, 1.0, 0.4), 15_000.0, 6.0, false, Some(Flicker { base: 15_000.0, seed: seed + 9.0, speed: 14.0, dead_chance: 0.1 }));
        }
        Room::Control => {
            let screen = b.m.screen.clone();
            let glass = b.m.glass.clone();
            let crack = b.m.crack.clone();
            // consoles
            for i in 0..3 {
                let p = c + Vec3::new(-2.0 + i as f32 * 2.0, 0.55, hz - 2.2);
                b.cube(p, Vec3::new(1.6, 1.1, 0.8), &dmetal, true);
                b.cube(p + Vec3::new(0.0, 0.6, -0.1), Vec3::new(1.4, 0.05, 0.5), &screen, false);
            }
            // cracked glass pane across the room (not solid walls but a Solid so it blocks)
            let gp = c + Vec3::new(0.0, 1.4, -hz + 3.0);
            b.cube(gp, Vec3::new(sz.x - 3.0, 2.8, 0.08), &glass, true);
            for k in 0..9 {
                let a = rng_hash(k * 13 + 5) * 3.14;
                let off = Vec3::new((rng_hash(k * 7 + 1) - 0.5) * (sz.x - 4.5), (rng_hash(k * 3 + 9) - 0.5) * 2.0, 0.06);
                b.cube_rot(gp + off, Vec3::new(0.9 + rng_hash(k) * 1.2, 0.02, 0.01), Quat::from_rotation_z(a), &crack);
            }
            b.cube(c + Vec3::new(hx - 1.0, 1.0, -hz + 1.5), Vec3::new(1.0, 2.0, 1.0), &crate_m, true);
        }
        Room::Lab => {
            for (i, (dx, dz)) in [(-2.5f32, -2.5f32), (2.5, 2.5)].iter().enumerate() {
                let p = c + Vec3::new(*dx, 0.0, *dz);
                spawn_vat(b, p);
                vats.push(p);
                let _ = i;
            }
            for k in 0..3 {
                b.cube(c + Vec3::new(-hx + 1.0, 0.5, -hz + 1.8 + k as f32 * 1.4), Vec3::new(1.0, 1.0, 1.0), &metal, true);
            }
        }
        Room::Storage => {
            spawn_vat(b, c + Vec3::new(0.0, 0.0, -hz + 2.0));
            vats.push(c + Vec3::new(0.0, 0.0, -hz + 2.0));
            for i in 0..4 {
                let p = c + Vec3::new(-hx + 1.0, 0.6 + (i % 2) as f32 * 1.0, -1.0 + i as f32 * 1.3);
                b.cube(Vec3::new(p.x, 0.6 + (i % 2) as f32 * 1.0 * 0.0, p.z), Vec3::new(1.0, 1.2, 1.0), &crate_m, true);
            }
            b.cube(c + Vec3::new(hx - 0.8, 2.0, hz - 2.0), Vec3::new(0.3, 4.0, 0.3), &dmetal, true);
        }
        Room::Generator => {
            // big generators + fan
            b.cube(c + Vec3::new(-hx + 2.0, 1.0, 0.0), Vec3::new(2.4, 2.0, 3.0), &dmetal, true);
            b.cyl(c + Vec3::new(hx - 1.6, 1.0, 0.0), 1.0, 2.0, Quat::IDENTITY, &metal, true);
            let fan = b.cube(c + Vec3::new(0.0, 3.3, 0.0), Vec3::new(2.2, 0.05, 0.25), &dmetal, false);
            b.cmd.entity(fan).insert(Fan(3.0));
            b.cube(c + Vec3::new(0.0, 0.5, hz - 1.0), Vec3::new(1.0, 1.0, 1.0), &crate_m, true);
        }
        Room::Reactor => {
            // Reactor core (cheese cave): central glowing column, pillars, catwalk.
            let col = c + Vec3::new(-2.0, 0.0, 0.0);
            let green = b.m.cheese_green.clone();
            b.cyl(col + Vec3::Y * 2.0, 1.5, 4.0, Quat::IDENTITY, &metal, true);
            b.cyl(col + Vec3::Y * 2.0, 1.2, 4.05, Quat::IDENTITY, &green, false);
            b.point(col + Vec3::Y * 2.0, Color::srgb(0.3, 1.0, 0.4), 250_000.0, 20.0, true, Some(Flicker { base: 250_000.0, seed: 77.0, speed: 5.0, dead_chance: 0.05 }));
            vats.push(col);
            for (px, pz) in [(-hx + 1.5, -hz + 1.0), (-hx + 1.5, hz - 1.0), (hx - 4.5, -hz + 1.0), (hx - 4.5, hz - 1.0)] {
                b.cube(c + Vec3::new(px, 2.0, pz), Vec3::new(0.8, 4.0, 0.8), &metal, true);
            }
            // grated catwalk overhead (decor)
            let bars = b.m.bars.clone();
            for k in 0..9 {
                b.cube(c + Vec3::new(-hx + 2.0 + k as f32 * 0.9, 3.0, -hz + 1.5), Vec3::new(0.06, 0.06, 4.0), &bars, false);
            }
            b.cube(c + Vec3::new(0.0, 3.0, -hz + 1.5), Vec3::new(sz.x - 3.0, 0.05, 0.1), &bars, false);
            b.cube(c + Vec3::new(0.0, 3.0, -hz + 3.4), Vec3::new(sz.x - 3.0, 0.05, 0.1), &bars, false);
            b.cube(c + Vec3::new(2.0, 0.6, 2.5), Vec3::new(1.2, 1.2, 1.2), &crate_m, true);
            b.cube(c + Vec3::new(0.0, 0.6, -1.0), Vec3::new(1.2, 1.2, 1.2), &crate_m, true);
            // hazard ring around core
            let hzm = b.m.hazard.clone();
            b.cube(col + Vec3::new(0.0, 0.012, 2.4), Vec3::new(5.0, 0.02, 0.3), &hzm, false);
            b.cube(col + Vec3::new(0.0, 0.012, -2.4), Vec3::new(5.0, 0.02, 0.3), &hzm, false);
        }
    }
}

fn spawn_vat(b: &mut B, p: Vec3) {
    let metal = b.m.metal.clone();
    let glass = b.m.vat_glass.clone();
    let green = b.m.cheese_green.clone();
    b.cyl(p + Vec3::Y * 0.15, 1.1, 0.3, Quat::IDENTITY, &metal, true);
    b.cyl(p + Vec3::Y * 1.5, 1.0, 2.4, Quat::IDENTITY, &glass, true);
    b.cyl(p + Vec3::Y * 1.2, 0.9, 1.7, Quat::IDENTITY, &green, false);
    b.cyl(p + Vec3::Y * 2.85, 1.1, 0.3, Quat::IDENTITY, &metal, false);
    // leak puddle
    let mesh = b.meshes.add(Cylinder::new(1.8, 0.02));
    b.cmd.spawn((Mesh3d(mesh), MeshMaterial3d(green), Transform::from_translation(p + Vec3::Y * 0.015), LevelEntity));
    b.point(p + Vec3::Y * 1.5, Color::srgb(0.2, 1.0, 0.25), 100_000.0, 10.0, false, Some(Flicker { base: 100_000.0, seed: p.x + p.z, speed: 4.0, dead_chance: 0.0 }));
}

// ---------------------------------------------------------------- systems

fn flicker_lights(time: Res<Time>, mut q: Query<(&Flicker, Option<&mut PointLight>, Option<&mut SpotLight>)>) {
    let t = time.elapsed_secs();
    for (f, p, s) in &mut q {
        let w = (t * f.speed + f.seed).sin() * 0.5 + 0.5;
        let noise = rng_hash(((t * f.speed * 3.0) as u32).wrapping_add(f.seed as u32 * 97));
        let dead = f.dead_chance > 0.0 && noise < f.dead_chance;
        let k = if dead { 0.05 } else { 0.65 + 0.35 * w * (0.8 + 0.2 * noise) };
        if let Some(mut p) = p {
            p.intensity = f.base * k;
        }
        if let Some(mut s) = s {
            s.intensity = f.base * k;
        }
    }
}

fn animate_doors(
    time: Res<Time>,
    player: Query<&Transform, (With<Player>, Without<Door>)>,
    mut doors: Query<(Entity, &mut Door, &mut Transform, Option<&Solid>)>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    let ppos = player.single().ok().map(|t| t.translation);
    for (e, mut d, mut tf, solid) in &mut doors {
        let open = match d.proximity {
            Some(r) => ppos.is_some_and(|p| (p - d.closed).xz().length() < r),
            None => {
                d.delay -= dt;
                d.delay <= 0.0
            }
        };
        let target = if open { 1.0 } else { 0.0 };
        d.t = (d.t + (target - d.t).signum() * dt * 0.5).clamp(0.0, 1.0);
        if (d.t - target).abs() < 0.01 {
            d.t = target;
        }
        tf.translation = d.closed + d.slide * d.t;
        let raised = d.t > 0.5;
        match (raised, solid.is_some()) {
            (true, true) => {
                commands.entity(e).remove::<Solid>();
            }
            (false, false) => {
                commands.entity(e).insert(Solid { half: d.half });
            }
            _ => {}
        }
    }
}

fn spin_fans(time: Res<Time>, mut q: Query<(&Fan, &mut Transform)>) {
    for (f, mut t) in &mut q {
        t.rotate_y(f.0 * time.delta_secs());
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_connected() {
        let g = build_grid();
        let entry = world_to_cell(rect_center(ROOMS[0].1)).unwrap();
        let seen = flood(&g, entry);
        for y in 0..GRID {
            for x in 0..GRID {
                assert_eq!(g[y][x], seen[y][x], "open cell ({x},{y}) unreachable from entry");
            }
        }
        let jesse = world_to_cell(cell_center(ROOMS[7].1 .2 - 1, ROOMS[7].1 .1 + 1)).unwrap();
        assert!(seen[jesse.1][jesse.0], "Jesse unreachable");
    }

    #[test]
    fn border_is_closed() {
        let g = build_grid();
        for i in 0..GRID {
            assert!(!g[0][i] && !g[GRID - 1][i] && !g[i][0] && !g[i][GRID - 1]);
        }
    }
}
