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

#[path = "fx.rs"]
pub mod fx;

pub struct BunkerPlugin;

impl Plugin for BunkerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelSpec>()
            .add_systems(OnEnter(AppState::Playing), build_bunker.in_set(SpawnSet::Level))
            .add_systems(OnExit(AppState::Playing), reset_ambient)
            .add_systems(
                Update,
                (flicker_lights, animate_doors, spin_fans, fx::animate_steam).run_if(in_state(AppState::Playing)),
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
        m.base_color_texture = Some(server.load_builder().with_settings(repeat_settings).load(format!("textures/bunker/{name}_color.jpg")));
        if tex_exists(name, "normal") {
            m.normal_map_texture = Some(server.load_builder().with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                repeat_settings(s);
            }).load(format!("textures/bunker/{name}_normal.jpg")));
        }
        // Grayscale rough map: green channel = roughness, but blue = metallic, so only use it for dielectrics.
        if tex_exists(name, "rough") && metallic < 0.05 {
            m.metallic_roughness_texture = Some(server.load_builder().with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                repeat_settings(s);
            }).load(format!("textures/bunker/{name}_rough.jpg")));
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
        concrete: pbr(server, m, "concrete_wall", Color::srgb(0.62, 0.63, 0.62), 1.0, 0.0),
        floor: pbr(server, m, "concrete_floor", Color::srgb(0.5, 0.5, 0.52), 0.62, 0.0),
        metal: pbr(server, m, "metal_plate_riveted", Color::srgb(0.7, 0.75, 0.78), 0.4, 0.75),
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
        pipe: pbr(server, m, "rusty_pipe", Color::srgb(0.95, 0.85, 0.8), 0.9, 0.0),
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
    ucyl: Option<Handle<Mesh>>,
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
    /// Cylinder of radius scale.x, height scale.y from a shared unit mesh.
    fn unit_cyl(&mut self, c: Vec3, scale: Vec3, rot: Quat, mat: &Handle<StandardMaterial>) -> Entity {
        let mesh = self.ucyl.get_or_insert_with(|| self.meshes.add(Cylinder::new(1.0, 1.0))).clone();
        self.cmd.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), Transform::from_translation(c).with_rotation(rot).with_scale(scale), LevelEntity)).id()
    }
    /// Thin cable segment chain sagging between two points.
    fn cable(&mut self, a: Vec3, c: Vec3, sag: f32, r: f32, mat: &Handle<StandardMaterial>) {
        let pts = fx::sag_points(a, c, sag, 10);
        for w in pts.windows(2) {
            let d = w[1] - w[0];
            let rot = Quat::from_rotation_arc(Vec3::Y, d.normalize());
            self.unit_cyl((w[0] + w[1]) * 0.5, Vec3::new(r, d.length() * 1.05, r), rot, mat);
        }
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
    let mut b = B { cmd: &mut commands, meshes: &mut meshes, m, ucyl: None };
    let grid = build_grid();
    let span = GRID as f32 * CELL;

    // Ambient comes from LookPreset::bunker (applied by render::apply_look); `reset_ambient` restores defaults on exit.
    let _ = &mut ambient;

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

    let mut fxh = FxHandles::new(&mut b, &server, &mut materials, &mut images);

    // Per-room decor.
    let mut decor_n = 0u32;
    let mut vats: Vec<Vec3> = Vec::new();
    for (room, r) in ROOMS {
        let c = rect_center(r);
        let sz = rect_size(r);
        decor_room(&mut b, &mut fxh, room, c, sz, &mut vats, &mut decor_n);
        // Hazard-stripe floor border markings.
        let hz = b.m.hazard.clone();
        b.cube(Vec3::new(c.x, 0.012, c.z - sz.y * 0.5 + 0.35), Vec3::new(sz.x - 0.8, 0.02, 0.3), &hz, false);
        b.cube(Vec3::new(c.x, 0.012, c.z + sz.y * 0.5 - 0.35), Vec3::new(sz.x - 0.8, 0.02, 0.3), &hz, false);
    }

    // Corridors: pipe runs with flanges/brackets, hazard line, fluorescent fixtures with light cones, emergency lights.
    for (i, r) in CORRIDORS.iter().enumerate() {
        let c = rect_center(*r);
        let sz = rect_size(*r);
        let horiz = sz.x >= sz.y;
        let pipe = b.m.pipe.clone();
        let hz = b.m.hazard.clone();
        let rot = if horiz { Quat::from_rotation_z(std::f32::consts::FRAC_PI_2) } else { Quat::from_rotation_x(std::f32::consts::FRAC_PI_2) };
        let len = if horiz { sz.x } else { sz.y };
        let off = if horiz { Vec3::new(0.0, 0.0, 1.3) } else { Vec3::new(1.3, 0.0, 0.0) };
        let axis = if horiz { Vec3::X } else { Vec3::Z };
        b.cyl(c + off + Vec3::Y * 3.5, 0.14, len, rot, &pipe, false);
        b.cyl(c - off + Vec3::Y * 3.2, 0.09, len, rot, &pipe, false);
        // flanges + hanger brackets every 1.6 m
        let nfl = (len / 1.6) as i32;
        for k in 0..=nfl {
            let a = axis * (-len * 0.5 + 0.2 + k as f32 * (len - 0.4) / nfl.max(1) as f32);
            let flange = fxh.flange.clone();
            b.unit_cyl(c + off + a + Vec3::Y * 3.5, Vec3::new(0.2, 0.09, 0.2), rot, &flange);
            b.unit_cyl(c - off + a + Vec3::Y * 3.2, Vec3::new(0.135, 0.07, 0.135), rot, &flange);
            if k % 2 == 0 {
                let dm = b.m.dark_metal.clone();
                b.cube_rot(c + off + a + Vec3::Y * 3.75, Vec3::new(0.05, 0.5, 0.05) + if horiz { Vec3::new(0.0, 0.0, 0.0) } else { Vec3::ZERO }, Quat::IDENTITY, &dm);
            }
        }
        // painted gas line + cable tray on the opposite side
        let gas = fxh.gas.clone();
        b.cyl(c - off * 0.55 + Vec3::Y * 3.62, 0.05, len, rot, &gas, false);
        let cab = fxh.cable.clone();
        for (k, dy) in [0.0f32, 0.06, 0.12].iter().enumerate() {
            b.cyl(c + off * 0.45 + Vec3::Y * (3.7 + dy) + (if horiz { Vec3::new(0.0, 0.0, 0.05 * k as f32) } else { Vec3::new(0.05 * k as f32, 0.0, 0.0) }), 0.03, len, rot, &cab, false);
        }
        // steam leak on some pipe runs
        if i % 3 == 1 { fxh.steam_jet(&mut b, c + off + axis * (len * 0.2) + Vec3::Y * 3.4, i as f32); }
        let line = if horiz { Vec3::new(len, 0.02, 0.25) } else { Vec3::new(0.25, 0.02, len) };
        b.cube(c + Vec3::Y * 0.012, line, &hz, false);
        // fluorescent strips along the corridor (cool white, some dead/flickering)
        let strip_m = b.m.strip.clone();
        let nstrip = (len / 9.0).max(1.0) as i32;
        for k in 0..nstrip {
            let f = (k as f32 + 0.5) / nstrip as f32 - 0.5;
            let along = if horiz { Vec3::new(f * len, 0.0, 0.0) } else { Vec3::new(0.0, 0.0, f * len) };
            let sz = if horiz { Vec3::new(1.6, 0.06, 0.3) } else { Vec3::new(0.3, 0.06, 1.6) };
            let hs = if horiz { Vec3::new(1.75, 0.1, 0.42) } else { Vec3::new(0.42, 0.1, 1.75) };
            let dm = b.m.dark_metal.clone();
            b.cube(c + along + Vec3::Y * 3.96, hs, &dm, false);
            b.cube(c + along + Vec3::Y * 3.9, sz, &strip_m, false);
            let seed = i as f32 * 5.1 + k as f32 * 2.3;
            let flick = (i + k as usize) % 3 == 1;
            b.point(c + along + Vec3::Y * 3.5, Color::srgb(0.75, 0.9, 1.0), 70_000.0, 13.0, false,
                if flick { Some(Flicker { base: 70_000.0, seed, speed: 11.0, dead_chance: 0.35 }) } else { None });
            if !flick { fxh.cone(&mut b, c + along + Vec3::Y * 3.9, 0, 1.0); }
        }
        // emergency light in the corridor
        let amber = b.m.amber.clone();
        let dm = b.m.dark_metal.clone();
        b.cube(c + Vec3::Y * 3.9, Vec3::new(0.36, 0.1, 0.36), &dm, false);
        b.cube(c + Vec3::Y * 3.82, Vec3::new(0.26, 0.1, 0.26), &amber, false);
        let shadows = i % 3 == 0;
        b.point(
            c + Vec3::Y * 3.5,
            Color::srgb(1.0, 0.6, 0.25),
            80_000.0,
            12.0,
            shadows,
            Some(Flicker { base: 80_000.0, seed: i as f32 * 3.7, speed: 9.0, dead_chance: 0.15 }),
        );
    }
    dress(&mut b, &grid, &mut fxh);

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
                intensity: 150_000.0,
                range: 14.0,
                shadow_maps_enabled: true,
                outer_angle: 0.55,
                inner_angle: 0.3,
                ..default()
            },
            Transform::from_translation(*p + Vec3::new(1.0, WALL_H - 0.2, 1.0)).looking_at(*p + Vec3::new(-1.0, 0.0, -1.5), Vec3::Y),
            VolumetricLight,
            Flicker { base: 150_000.0, seed: 40.0 + i as f32 * 5.1, speed: 6.0, dead_chance: 0.08 },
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

fn decor_room(b: &mut B, fxh: &mut FxHandles, room: Room, c: Vec3, sz: Vec2, vats: &mut Vec<Vec3>, n: &mut u32) {
    let metal = b.m.metal.clone();
    let dmetal = b.m.dark_metal.clone();
    let crate_m = b.m.crate_m.clone();
    let pipe = b.m.pipe.clone();
    let hx = sz.x * 0.5;
    let hz = sz.y * 0.5;
    *n += 1;
    let seed = *n as f32;
    // main light for every room (flickering emergency light).
    let (col, inten, cone_kind) = match room {
        Room::Lab => (Color::srgb(0.3, 1.0, 0.35), 80_000.0, 2),
        Room::Reactor => (Color::srgb(0.4, 1.0, 0.5), 140_000.0, 2),
        Room::Control => (Color::srgb(0.5, 0.8, 1.0), 90_000.0, 0),
        Room::Server => (Color::srgb(0.55, 0.75, 1.0), 100_000.0, 0),
        Room::Generator => (Color::srgb(1.0, 0.55, 0.2), 110_000.0, 1),
        _ => (Color::srgb(1.0, 0.68, 0.42), 95_000.0, 1),
    };
    b.point(c + Vec3::Y * 3.4, col, inten, 18.0, true, Some(Flicker { base: inten, seed, speed: 8.0, dead_chance: 0.2 }));
    // caged industrial lamp fixture + light shaft
    {
        let dmx = b.m.dark_metal.clone();
        let bulb = match room { Room::Lab | Room::Reactor => b.m.cheese_green.clone(), Room::Control | Room::Server => b.m.strip.clone(), _ => b.m.amber.clone() };
        b.unit_cyl(c + Vec3::Y * 3.92, Vec3::new(0.32, 0.16, 0.32), Quat::IDENTITY, &dmx);
        b.cmd.spawn((Mesh3d(b.meshes.add(Sphere::new(0.17))), MeshMaterial3d(bulb), Transform::from_translation(c + Vec3::Y * 3.72), LevelEntity));
        for k in 0..6 {
            let a = k as f32 / 6.0 * std::f32::consts::TAU;
            b.unit_cyl(c + Vec3::new(a.cos() * 0.22, 3.72, a.sin() * 0.22), Vec3::new(0.012, 0.36, 0.012), Quat::IDENTITY, &dmx);
        }
        fxh.cone(b, c + Vec3::Y * 3.72, cone_kind, 1.8);
    }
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
                spawn_vat(b, fxh, p);
                vats.push(p);
                let _ = i;
            }
            for k in 0..3 {
                b.cube(c + Vec3::new(-hx + 1.0, 0.5, -hz + 1.8 + k as f32 * 1.4), Vec3::new(1.0, 1.0, 1.0), &metal, true);
            }
        }
        Room::Storage => {
            spawn_vat(b, fxh, c + Vec3::new(0.0, 0.0, -hz + 2.0));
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
            // Reactor core: glass containment tube around a roiling emissive plasma column, struts, rings, caps.
            let col = c + Vec3::new(-2.0, 0.0, 0.0);
            let glass = b.m.vat_glass.clone();
            let core = fxh.core.clone();
            b.cmd.spawn((Transform::from_translation(col + Vec3::Y * 2.0), Solid { half: Vec3::new(1.75, 2.0, 1.75) }, LevelEntity));
            b.unit_cyl(col + Vec3::Y * 0.25, Vec3::new(1.85, 0.5, 1.85), Quat::IDENTITY, &metal);
            b.unit_cyl(col + Vec3::Y * 0.55, Vec3::new(1.6, 0.12, 1.6), Quat::IDENTITY, &dmetal);
            b.unit_cyl(col + Vec3::Y * 3.8, Vec3::new(1.85, 0.4, 1.85), Quat::IDENTITY, &metal);
            b.unit_cyl(col + Vec3::Y * 4.4, Vec3::new(0.6, 0.8, 0.6), Quat::IDENTITY, &pipe);
            b.unit_cyl(col + Vec3::Y * 2.2, Vec3::new(1.5, 3.25, 1.5), Quat::IDENTITY, &glass);
            b.unit_cyl(col + Vec3::Y * 2.2, Vec3::new(1.2, 3.2, 1.2), Quat::IDENTITY, &core);
            for k in 0..6 {
                let a = k as f32 / 6.0 * std::f32::consts::TAU + 0.3;
                b.unit_cyl(col + Vec3::new(a.cos() * 1.62, 2.2, a.sin() * 1.62), Vec3::new(0.07, 3.3, 0.07), Quat::IDENTITY, &dmetal);
            }
            let ring = b.meshes.add(Torus::new(1.55, 1.7));
            for ry in [1.0f32, 2.2, 3.4] {
                b.cmd.spawn((Mesh3d(ring.clone()), MeshMaterial3d(metal.clone()), Transform::from_translation(col + Vec3::Y * ry), LevelEntity));
            }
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

fn spawn_vat(b: &mut B, fxh: &FxHandles, p: Vec3) {
    let metal = b.m.metal.clone();
    let glass = b.m.vat_glass.clone();
    let green = b.m.cheese_green.clone();
    b.cyl(p + Vec3::Y * 0.15, 1.1, 0.3, Quat::IDENTITY, &metal, true);
    b.cyl(p + Vec3::Y * 1.5, 1.0, 2.4, Quat::IDENTITY, &glass, true);
    let core = fxh.core.clone();
    b.cyl(p + Vec3::Y * 1.2, 0.9, 1.7, Quat::IDENTITY, &core, false);
    b.cyl(p + Vec3::Y * 2.85, 1.1, 0.3, Quat::IDENTITY, &metal, false);
    // leak puddle
    let mesh = b.meshes.add(Cylinder::new(1.8, 0.02));
    b.cmd.spawn((Mesh3d(mesh), MeshMaterial3d(green), Transform::from_translation(p + Vec3::Y * 0.015), LevelEntity));
    b.point(p + Vec3::Y * 1.5, Color::srgb(0.2, 1.0, 0.25), 100_000.0, 10.0, false, Some(Flicker { base: 100_000.0, seed: p.x + p.z, speed: 4.0, dead_chance: 0.0 }));
}

// ---------------------------------------------------------------- photoreal dressing

/// Shared handles for decals, props, light cones and steam.
struct FxHandles {
    flange: Handle<StandardMaterial>,
    gas: Handle<StandardMaterial>,
    cable: Handle<StandardMaterial>,
    ext: Handle<StandardMaterial>,
    conduit: Handle<StandardMaterial>,
    drums: Vec<Handle<StandardMaterial>>,
    drip: Vec<Handle<StandardMaterial>>,
    rust: Vec<Handle<StandardMaterial>>,
    damp: Vec<Handle<StandardMaterial>>,
    base: Vec<Handle<StandardMaterial>>,
    dado: Vec<Handle<StandardMaterial>>,
    puddle: Vec<Handle<StandardMaterial>>,
    dirt: Vec<Handle<StandardMaterial>>,
    steam_pool: Vec<Handle<StandardMaterial>>,
    steam_next: usize,
    core: Handle<StandardMaterial>,
    cone: Handle<Mesh>,
    cones: Vec<Handle<StandardMaterial>>,
    quad: Handle<Mesh>,
}

impl FxHandles {
    fn new(b: &mut B, server: &AssetServer, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) -> Self {
        let solid = |c: Color, r: f32, me: f32| StandardMaterial { base_color: c, perceptual_roughness: r, metallic: me, ..default() };
        let mut mk = |kind: fx::Decal, seeds: &[u32], rough: f32, refl: f32, mats: &mut Assets<StandardMaterial>| -> Vec<Handle<StandardMaterial>> {
            seeds.iter().map(|s| { let img = images.add(fx::decal_image(kind, *s)); fx::decal_material(mats, img, rough, refl) }).collect()
        };
        let drip = mk(fx::Decal::Drip, &[1, 2, 3, 4], 0.85, 0.2, mats);
        let rust = mk(fx::Decal::Rust, &[11, 12, 13], 0.8, 0.2, mats);
        let damp = mk(fx::Decal::Damp, &[21, 22, 23], 0.35, 0.5, mats);
        let base = mk(fx::Decal::Base, &[31, 32], 0.9, 0.2, mats);
        let dado = mk(fx::Decal::Dado, &[71, 72, 73], 0.55, 0.35, mats);
        let puddle = mk(fx::Decal::Puddle, &[41, 42, 43, 44], 0.03, 0.55, mats);
        let dirt = mk(fx::Decal::Dirt, &[51, 52, 53], 0.85, 0.2, mats);
        let steam_img = images.add(fx::decal_image(fx::Decal::Steam, 61));
        let steam_pool = (0..40)
            .map(|_| mats.add(StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
                base_color_texture: Some(steam_img.clone()),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                double_sided: true,
                cull_mode: None,
                ..default()
            }))
            .collect();
        let cones = vec![
            fx::cone_material(mats, Color::srgba(0.7, 0.85, 1.0, 0.009)),
            fx::cone_material(mats, Color::srgba(1.0, 0.62, 0.3, 0.011)),
            fx::cone_material(mats, Color::srgba(0.3, 1.0, 0.4, 0.011)),
        ];
        let drums = vec![
            pbr(server, mats, "rusty_pipe", Color::srgb(0.3, 0.42, 0.62), 0.8, 0.0),
            pbr(server, mats, "rusty_pipe", Color::srgb(0.35, 0.45, 0.25), 0.8, 0.0),
            pbr(server, mats, "rusty_pipe", Color::srgb(0.75, 0.55, 0.45), 0.8, 0.0),
        ];
        let core_img = images.add(fx::emissive_noise_image(7));
        let core = mats.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(0.6, 3.4, 0.7),
            emissive_texture: Some(core_img),
            perceptual_roughness: 0.2,
            ..default()
        });
        Self {
            flange: mats.add(solid(Color::srgb(0.16, 0.16, 0.17), 0.5, 0.8)),
            gas: mats.add(solid(Color::srgb(0.75, 0.58, 0.1), 0.42, 0.25)),
            cable: mats.add(solid(Color::srgb(0.02, 0.02, 0.022), 0.55, 0.0)),
            ext: mats.add(solid(Color::srgb(0.65, 0.04, 0.03), 0.3, 0.3)),
            conduit: mats.add(solid(Color::srgb(0.35, 0.37, 0.38), 0.45, 0.8)),
            drums, drip, rust, damp, base, dado, puddle, dirt, steam_pool, steam_next: 0,
            core,
            cone: b.meshes.add(fx::cone_mesh(1.0, 1.0, 32, 1.0)),
            cones,
            quad: b.meshes.add(Rectangle::new(1.0, 1.0)),
        }
    }

    /// Additive light shaft from `apex` down to the floor: 5 nested translucent cones give a soft radial falloff
    /// (no hard silhouette edge). kind: 0 cool white, 1 amber, 2 green.
    fn cone(&self, b: &mut B, apex: Vec3, kind: usize, k: f32) {
        let h = apex.y.max(1.0);
        for f in [0.2f32, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0] {
            b.cmd.spawn((
                Mesh3d(self.cone.clone()),
                MeshMaterial3d(self.cones[kind].clone()),
                Transform::from_translation(apex).with_scale(Vec3::new(2.3 * k * f, h, 2.3 * k * f)),
                bevy::light::NotShadowCaster,
                LevelEntity,
            ));
        }
    }

    /// Billboarded steam plume (4 staggered puffs) from `pos`.
    fn steam_jet(&mut self, b: &mut B, pos: Vec3, seed: f32) {
        let dir = Vec3::new(rng_hash((seed * 7.0) as u32) - 0.5, 0.0, rng_hash((seed * 13.0) as u32 + 3) - 0.5).normalize_or_zero() * 0.5;
        for k in 0..4 {
            let mat = self.steam_pool[self.steam_next % self.steam_pool.len()].clone();
            self.steam_next += 1;
            b.cmd.spawn((
                Mesh3d(self.quad.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(pos).with_scale(Vec3::splat(0.3)),
                fx::Steam { base: pos, drift: dir + Vec3::Y * 0.2, phase: k as f32 / 4.0, speed: 0.22, size: 1.3, mat, tint: Vec3::ONE, peak: 0.5 },
                bevy::light::NotShadowCaster,
                LevelEntity,
            ));
        }
    }
}

fn reset_ambient(level: Option<Res<LevelId>>, mut ambient: ResMut<GlobalAmbientLight>) {
    if level.is_some_and(|l| *l == LevelId::Bunker) {
        *ambient = GlobalAmbientLight::default();
    }
}

/// Wall/floor grime decals, wall-mounted props, ceiling beams and clutter.
fn dress(b: &mut B, grid: &[[bool; GRID]; GRID], fxh: &mut FxHandles) {
    let dirs: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let dm = b.m.dark_metal.clone();
    let metal = b.m.metal.clone();
    let hazard = b.m.hazard.clone();
    let crate_m = b.m.crate_m.clone();
    let red = b.m.red.clone();
    let green = b.m.cheese_green.clone();
    let conc = b.m.concrete.clone();
    let pick = |v: &Vec<Handle<StandardMaterial>>, r: f32| v[((r * v.len() as f32) as usize).min(v.len() - 1)].clone();
    let tors = b.meshes.add(Torus::new(0.27, 0.3));
    let wheel_m = b.meshes.add(Torus::new(0.17, 0.2));
    let quad = fxh.quad.clone();
    let spawn_quad = |b: &mut B, mat: Handle<StandardMaterial>, pos: Vec3, rot: Quat, sx: f32, sy: f32| {
        b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(mat), Transform::from_translation(pos).with_rotation(rot).with_scale(Vec3::new(sx, sy, 1.0)), bevy::light::NotShadowCaster, LevelEntity));
    };
    for y in 0..GRID {
        for x in 0..GRID {
            if !grid[y][x] { continue; }
            let cc = cell_center(x, y);
            let in_room = ROOMS.iter().any(|(_, r)| x >= r.0 && x <= r.2 && y >= r.1 && y <= r.3);
            // ceiling beams every other column
            if x % 2 == 0 {
                b.cube(cc + Vec3::Y * (WALL_H - 0.22), Vec3::new(0.5, 0.45, CELL), &conc, false);
            }
            for (di, (dx, dz)) in dirs.iter().enumerate() {
                let (nx, ny) = (x as i32 + dx, y as i32 + dz);
                if nx < 0 || ny < 0 || nx >= GRID as i32 || ny >= GRID as i32 || grid[ny as usize][nx as usize] { continue; }
                let id = ((y * GRID + x) * 4 + di) as u32;
                let r = |k: u32| rng_hash(id.wrapping_mul(31).wrapping_add(k * 977));
                let toward = Vec3::new(-*dx as f32, 0.0, -*dz as f32);
                let wall = cc + Vec3::new(*dx as f32, 0.0, *dz as f32) * (CELL * 0.5);
                let rot = Quat::from_rotation_y(toward.x.atan2(toward.z));
                let tan = rot * Vec3::X;
                let flip = if r(1) > 0.5 { -1.0 } else { 1.0 };
                // --- grime decals
                let sc = 0.85 + r(2) * 0.3;
                spawn_quad(b, pick(&fxh.base, r(3)), wall + toward * 0.006 + Vec3::Y * (2.2 * sc * 0.5), rot, 4.4 * flip, 2.2 * sc);
                if r(30) < if in_room { 0.45 } else { 0.8 } {
                    spawn_quad(b, pick(&fxh.dado, r(31)), wall + toward * 0.003 + Vec3::Y * 0.75, rot, 4.02 * flip, 1.5);
                }
                if r(4) < 0.65 {
                    spawn_quad(b, pick(&fxh.drip, r(5)), wall + toward * 0.010 + tan * ((r(6) - 0.5) * 1.2) + Vec3::Y * (WALL_H - 2.0), rot, 3.2 * flip, 4.0);
                }
                if r(7) < 0.22 {
                    spawn_quad(b, pick(&fxh.rust, r(8)), wall + toward * 0.014 + tan * ((r(9) - 0.5) * 1.0) + Vec3::Y * (WALL_H - 2.0), rot, 2.6 * flip, 4.0);
                }
                if r(10) < 0.28 {
                    let s = 2.0 + r(11) * 2.4;
                    spawn_quad(b, pick(&fxh.damp, r(12)), wall + toward * 0.018 + tan * ((r(13) - 0.5) * 1.5) + Vec3::Y * (0.8 + r(14) * 2.0), rot, s * flip, s);
                }
                // --- wall props
                let u = r(20);
                let along = tan * ((r(21) - 0.5) * 2.4);
                if u < 0.13 {
                    // electrical panel + conduit + status LED
                    let p = wall + toward * 0.1 + along + Vec3::Y * 1.5;
                    b.cube_rot(p, Vec3::new(0.7, 0.9, 0.2), rot, &dm);
                    b.cube_rot(p + toward * 0.11 + tan * 0.22 + Vec3::Y * 0.3, Vec3::new(0.06, 0.06, 0.03), rot, if r(22) > 0.5 { &red } else { &green });
                    b.cube_rot(p + toward * 0.11 - Vec3::Y * 0.1, Vec3::new(0.5, 0.45, 0.02), rot, &metal);
                    b.unit_cyl(wall + toward * 0.06 + along + Vec3::Y * (1.95 + (WALL_H - 1.95) * 0.5), Vec3::new(0.04, WALL_H - 1.95, 0.04), Quat::IDENTITY, &fxh.conduit);
                } else if u < 0.21 {
                    // wall vent
                    let p = wall + toward * 0.06 + along + Vec3::Y * 2.5;
                    b.cube_rot(p, Vec3::new(1.0, 0.6, 0.1), rot, &dm);
                    for k in 0..5 {
                        b.cube_rot(p + toward * 0.045 + Vec3::Y * (-0.22 + k as f32 * 0.11), Vec3::new(0.94, 0.03, 0.06), rot * Quat::from_rotation_x(0.5), &metal);
                    }
                } else if u < 0.29 {
                    // fire extinguisher
                    let p = wall + toward * 0.13 + along + Vec3::Y * 1.15;
                    b.unit_cyl(p, Vec3::new(0.085, 0.45, 0.085), Quat::IDENTITY, &fxh.ext);
                    b.unit_cyl(p + Vec3::Y * 0.25, Vec3::new(0.035, 0.1, 0.035), Quat::IDENTITY, &dm);
                    b.cube_rot(p - toward * 0.07 + Vec3::Y * 0.1, Vec3::new(0.12, 0.06, 0.04), rot, &dm);
                } else if u < 0.42 {
                    // horizontal conduit + cable bundle with clamps
                    let axis = Quat::from_rotation_arc(Vec3::Y, tan);
                    let yy = 2.5 + r(23) * 0.5;
                    b.unit_cyl(wall + toward * 0.08 + Vec3::Y * yy, Vec3::new(0.04, CELL * 0.98, 0.04), axis, &fxh.conduit);
                    for (k, dy) in [0.0f32, 0.07, 0.13].iter().enumerate() {
                        b.unit_cyl(wall + toward * (0.07 + 0.05 * k as f32) + Vec3::Y * (yy + 0.1 + dy), Vec3::new(0.028, CELL * 0.98, 0.028), axis, &fxh.cable);
                    }
                    for k in 0..4 {
                        b.cube_rot(wall + toward * 0.06 + tan * (-1.5 + k as f32 * 1.0) + Vec3::Y * (yy + 0.06), Vec3::new(0.06, 0.34, 0.07), rot, &dm);
                    }
                } else if u < 0.48 {
                    // vertical painted pipe with valve wheel
                    let p = wall + toward * 0.22 + along;
                    b.unit_cyl(p + Vec3::Y * (WALL_H * 0.5), Vec3::new(0.07, WALL_H, 0.07), Quat::IDENTITY, &fxh.gas);
                    b.unit_cyl(p + Vec3::Y * 1.3, Vec3::new(0.13, 0.28, 0.13), Quat::IDENTITY, &dm);
                    b.cmd.spawn((Mesh3d(wheel_m.clone()), MeshMaterial3d(red.clone()), Transform::from_translation(p + Vec3::Y * 1.5), LevelEntity));
                } else if in_room && u < 0.58 {
                    // oil-drum cluster (solid)
                    for k in 0..(1 + (r(24) * 3.0) as i32) {
                        let p = wall + toward * 0.5 + tan * ((r(21) - 0.5) * 1.6 + k as f32 * 0.62) + Vec3::Y * 0.44;
                        let dmat = pick(&fxh.drums, r(25 + k as u32));
                        b.unit_cyl(p, Vec3::new(0.29, 0.88, 0.29), Quat::IDENTITY, &dmat);
                        for ry in [-0.3f32, 0.0, 0.3] {
                            b.cmd.spawn((Mesh3d(tors.clone()), MeshMaterial3d(dmat.clone()), Transform::from_translation(p + Vec3::Y * ry), LevelEntity));
                        }
                        b.cmd.spawn((Transform::from_translation(p), Solid { half: Vec3::new(0.3, 0.44, 0.3) }, LevelEntity));
                    }
                } else if in_room && u < 0.66 {
                    // stacked crates
                    let p = wall + toward * 0.6 + tan * ((r(21) - 0.5) * 1.2);
                    let yaw = Quat::from_rotation_y((r(26) - 0.5) * 0.4) * rot;
                    b.cube_rot(p + Vec3::Y * 0.4, Vec3::new(1.0, 0.8, 1.0), yaw, &crate_m);
                    b.cmd.spawn((Transform::from_translation(p + Vec3::Y * 0.4), Solid { half: Vec3::new(0.55, 0.4, 0.55) }, LevelEntity));
                    b.cube_rot(p + Vec3::new(0.0, 1.05, 0.0), Vec3::new(0.8, 0.5, 0.8), Quat::from_rotation_y((r(27) - 0.5) * 0.8) * rot, &crate_m);
                    b.cube_rot(p + Vec3::Y * 0.4 + toward * 0.51, Vec3::new(0.7, 0.1, 0.01), rot, &hazard);
                }
            }
            // --- floor: puddles and dirt
            let c0 = Vec3::new(cc.x, 0.0, cc.z);
            let rr = |k: u32| rng_hash(((y * GRID + x) as u32).wrapping_mul(53).wrapping_add(k * 331));
            let flat = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            if rr(1) < 0.55 {
                let s = 2.2 + rr(2) * 2.6;
                spawn_quad(b, pick(&fxh.dirt, rr(3)), c0 + Vec3::new((rr(4) - 0.5) * 2.0, 0.003, (rr(5) - 0.5) * 2.0), Quat::from_rotation_y(rr(6) * 6.28) * flat, s, s);
            }
            if rr(7) < 0.4 {
                let s = 1.3 + rr(8) * 2.4;
                spawn_quad(b, pick(&fxh.puddle, rr(9)), c0 + Vec3::new((rr(10) - 0.5) * 2.2, 0.008, (rr(11) - 0.5) * 2.2), Quat::from_rotation_y(rr(12) * 6.28) * flat, s, s * (0.6 + rr(13) * 0.4));
            }
        }
    }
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
