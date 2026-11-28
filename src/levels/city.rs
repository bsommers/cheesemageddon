//! Downtown Cheddar City: ruined megacity, avenues between skyscrapers, central plaza arena.
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{FogVolume, VolumetricLight};
use bevy::math::Affine2;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::prelude::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use crate::core::*;

pub struct CityPlugin;
impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), build_city.in_set(SpawnSet::Level));
    }
}

const PITCH: f32 = 70.0; // block pitch
const GRID: i32 = 3; // blocks -3..=3
const HALF: f32 = 262.0;
const ARENA_R: f32 = 20.0;

fn repeat_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..default()
    })
}

fn make_image(w: u32, h: u32, data: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = repeat_sampler();
    img
}

/// Window grid: returns (albedo, emissive) images. Lit windows are warm/neon.
fn window_textures(rng: &mut StdRng, wall: [u8; 3]) -> (Image, Image) {
    let (w, h) = (64u32, 64u32);
    let mut a = vec![0u8; (w * h * 4) as usize];
    let mut e = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            // 4x4 window cells of 16px, window = inner 10x8
            let (cx, cy) = (x % 16, y % 16);
            let win = (3..13).contains(&cx) && (4..12).contains(&cy);
            if win {
                a[i..i + 4].copy_from_slice(&[18, 26, 32, 255]);
            } else {
                let n = ((x * 7 + y * 13) % 9) as u8;
                a[i..i + 4].copy_from_slice(&[wall[0].saturating_add(n), wall[1].saturating_add(n), wall[2].saturating_add(n), 255]);
            }
            e[i + 3] = 255;
        }
    }
    for gy in 0..4u32 {
        for gx in 0..4u32 {
            if rng.random_bool(0.18) {
                let col: [u8; 3] = match rng.random_range(0..5) {
                    0 => [255, 170, 60],
                    1 => [255, 220, 140],
                    2 => [80, 255, 200],
                    3 => [255, 60, 160],
                    _ => [255, 200, 90],
                };
                for cy in 4..12 {
                    for cx in 3..13 {
                        let i = (((gy * 16 + cy) * w + gx * 16 + cx) * 4) as usize;
                        e[i..i + 3].copy_from_slice(&col);
                    }
                }
            }
        }
    }
    (make_image(w, h, a), make_image(w, h, e))
}

/// Alpha-masked window overlay: 4x4 cells of 32px (3 m x 3.6 m each). Wall area is transparent (the facade
/// PBR texture shows through); glass is dark and glossy so the HDRI sky reflects in it; some cells are lit.
fn window_overlay(rng: &mut StdRng) -> (Image, Image) {
    let (w, h, cell) = (128u32, 128u32, 32u32);
    let mut a = vec![0u8; (w * h * 4) as usize];
    let mut e = vec![0u8; (w * h * 4) as usize];
    for gy in 0..4u32 {
        for gx in 0..4u32 {
            let lit = rng.random_bool(0.16);
            let broken = rng.random_bool(0.12);
            let tone: u8 = rng.random_range(0..14);
            let col: [u8; 3] = match rng.random_range(0..6) {
                0 => [255, 170, 70],
                1 => [255, 215, 140],
                2 => [255, 200, 110],
                3 => [140, 255, 220],
                4 => [255, 90, 170],
                _ => [255, 190, 100],
            };
            for cy in 0..cell {
                for cx in 0..cell {
                    let i = (((gy * cell + cy) * w + gx * cell + cx) * 4) as usize;
                    let in_frame = (4..28).contains(&cx) && (5..28).contains(&cy);
                    if !in_frame { continue; }
                    let in_glass = (6..26).contains(&cx) && (7..26).contains(&cy);
                    let mullion = cx == 15 || cx == 16;
                    if in_glass && !mullion {
                        let g = (cy as f32 / 32.0 * 14.0) as u8;
                        if broken {
                            a[i..i + 4].copy_from_slice(&[6, 7, 8, 255]);
                        } else {
                            a[i..i + 4].copy_from_slice(&[10 + tone / 2 + g / 2, 16 + tone + g, 24 + tone + g, 255]);
                        }
                        if lit && !broken {
                            let k = 0.55 + 0.45 * (cy as f32 / 32.0);
                            e[i..i + 3].copy_from_slice(&[(col[0] as f32 * k) as u8, (col[1] as f32 * k) as u8, (col[2] as f32 * k) as u8]);
                        }
                    } else {
                        a[i..i + 4].copy_from_slice(&[58, 58, 60, 255]); // frame / sill
                    }
                }
            }
        }
    }
    for p in 0..(w * h) as usize { e[p * 4 + 3] = 255; }
    (make_image(w, h, a), make_image(w, h, e))
}

fn noise_texture(rng: &mut StdRng, base: [u8; 3], var: u8) -> Image {
    let (w, h) = (64u32, 64u32);
    let mut d = vec![255u8; (w * h * 4) as usize];
    for p in 0..(w * h) as usize {
        let n = rng.random_range(0..=var);
        for c in 0..3 {
            d[p * 4 + c] = base[c].saturating_add(n);
        }
    }
    // cracks
    for _ in 0..6 {
        let (mut x, mut y) = (rng.random_range(0..w as i32), rng.random_range(0..h as i32));
        for _ in 0..30 {
            x = (x + rng.random_range(-1..=1)).rem_euclid(w as i32);
            y = (y + rng.random_range(0..=1)).rem_euclid(h as i32);
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            d[i..i + 3].copy_from_slice(&[10, 10, 10]);
        }
    }
    make_image(w, h, d)
}

struct B<'a> {
    commands: Commands<'a, 'a>,
    meshes: &'a mut Assets<Mesh>,
}

impl B<'_> {
    /// Spawn a cuboid centered at `pos` (center). `solid` adds an AABB collider (rotation ignored).
    fn cube(&mut self, mat: &Handle<StandardMaterial>, pos: Vec3, size: Vec3, rot: Quat, solid: bool) {
        let mut e = self.commands.spawn((
            Mesh3d(self.meshes.add(crate::render::mats::metric_cuboid(size))),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(pos).with_rotation(rot),
            LevelEntity,
        ));
        if solid {
            e.insert(Solid { half: size * 0.5 });
        }
    }
}

fn build_city(
    commands: Commands,
    level: Res<LevelId>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
) {
    if *level != LevelId::City {
        return;
    }
    let mut rng = StdRng::seed_from_u64(0xC11E_5E);
    let mut b = B { commands, meshes: &mut meshes };

    // ---- light / fog (sky + IBL come from the HDRI in render/sky.rs) ----
    b.commands.spawn((
        DirectionalLight { illuminance: 30_000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(-120.0, 90.0, 80.0).looking_at(Vec3::ZERO, Vec3::Y),
        VolumetricLight,
        LevelEntity,
    ));
    b.commands.spawn((
        FogVolume { fog_color: Color::srgb(0.85, 0.6, 0.45), density_factor: 0.004, absorption: 0.03, scattering: 0.3, ..default() },
        Transform::from_scale(Vec3::new(HALF * 2.2, 140.0, HALF * 2.2)).with_translation(Vec3::new(0.0, 60.0, 0.0)),
        LevelEntity,
    ));

    // ---- materials ----
    let tp = |s: &AssetServer, n: &str, tile: f32, tint: Color, rough: f32| crate::render::mats::tex_pbr(s, "city", n, Vec2::splat(1.0 / tile), tint, rough, 0.0);
    let ground = mats.add({
        let mut g = tp(&server, "asphalt_road", 1.0, Color::srgb(0.85, 0.85, 0.88), 1.0);
        g.uv_transform = Affine2::from_scale(Vec2::splat(HALF * 4.0 / 6.0));
        g
    });
    let concrete = mats.add(tp(&server, "concrete_facade", 4.0, Color::srgb(0.8, 0.78, 0.74), 1.0));
    let sidewalk = mats.add(tp(&server, "sidewalk_paving", 3.0, Color::srgb(0.85, 0.83, 0.8), 1.0));
    let facades: Vec<Handle<StandardMaterial>> = vec![
        mats.add(tp(&server, "concrete_facade", 4.0, Color::srgb(0.75, 0.72, 0.7), 1.0)),
        mats.add(tp(&server, "brick_wall", 3.0, Color::srgb(0.85, 0.7, 0.62), 1.0)),
        mats.add(tp(&server, "metal_panel_facade", 4.0, Color::srgb(0.7, 0.72, 0.76), 0.7)),
        mats.add(tp(&server, "concrete_facade", 4.0, Color::srgb(0.55, 0.52, 0.5), 1.0)),
    ];
    let window_mats: Vec<Handle<StandardMaterial>> = (0..4)
        .map(|_| {
            let (alb, emi) = window_overlay(&mut rng);
            mats.add(StandardMaterial {
                base_color_texture: Some(images.add(alb)),
                emissive_texture: Some(images.add(emi)),
                emissive: crate::render::mats::glow(3.2, 3.2, 3.2),
                alpha_mode: AlphaMode::Mask(0.5),
                uv_transform: Affine2::from_scale(Vec2::new(1.0 / 12.0, 1.0 / 14.4)),
                perceptual_roughness: 0.12,
                reflectance: 0.9,
                ..default()
            })
        })
        .collect();
    let pm = crate::render::props::PropMats::new(&mut mats);
    let lamp_pole = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.11, 0.12), metallic: 0.8, perceptual_roughness: 0.5, ..default() });
    let dumpster_m = mats.add(StandardMaterial { base_color: Color::srgb(0.12, 0.25, 0.14), metallic: 0.5, perceptual_roughness: 0.6, ..default() });
    let rubble = mats.add(tp(&server, "concrete_facade", 2.5, Color::srgb(0.5, 0.47, 0.45), 1.0));
    let line = mats.add(StandardMaterial { base_color: Color::srgb(0.8, 0.65, 0.1), perceptual_roughness: 0.7, ..default() });
    let rust = mats.add(StandardMaterial { base_color: Color::srgb(0.38, 0.17, 0.08), metallic: 0.6, perceptual_roughness: 0.7, ..default() });
    let carcols: Vec<Handle<StandardMaterial>> = [(0.35, 0.1, 0.08), (0.2, 0.25, 0.3), (0.3, 0.3, 0.2), (0.12, 0.12, 0.13), (0.45, 0.4, 0.3)]
        .iter()
        .map(|&(r, g, bl)| mats.add(StandardMaterial { base_color: Color::srgb(r * 1.6, g * 1.6, bl * 1.6), metallic: 0.6, perceptual_roughness: 0.4, clearcoat: 0.6, clearcoat_perceptual_roughness: 0.15, ..default() }))
        .collect();
    let glass = mats.add(StandardMaterial { base_color: Color::srgb(0.05, 0.07, 0.09), metallic: 0.3, perceptual_roughness: 0.15, ..default() });
    let skyline = mats.add(StandardMaterial { base_color: Color::srgb(0.36, 0.30, 0.30), unlit: true, fog_enabled: false, ..default() });
    let smoke = mats.add(StandardMaterial {
        base_color: Color::srgba(0.08, 0.07, 0.07, 0.35),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let neons: Vec<Handle<StandardMaterial>> = [(1.0, 0.1, 0.6), (0.1, 1.0, 0.9), (1.0, 0.75, 0.1), (0.4, 1.0, 0.2)]
        .iter()
        .map(|&(r, g, bl)| {
            mats.add(StandardMaterial {
                base_color: Color::srgb(r * 0.3, g * 0.3, bl * 0.3),
                emissive: crate::render::mats::glow(r * 6.0, g * 6.0, bl * 6.0),
                ..default()
            })
        })
        .collect();
    let rad_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.3, 1.0, 0.2),
        emissive: crate::render::mats::glow(0.6, 4.0, 0.3),
        perceptual_roughness: 0.3,
        ..default()
    });
    let tanker_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.55, 0.55, 0.5), metallic: 0.8, perceptual_roughness: 0.4, ..default() });
    let cheese_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.75, 0.1),
        emissive: crate::render::mats::glow(1.2, 0.7, 0.05),
        perceptual_roughness: 0.5,
        ..default()
    });

    // ---- ground ----
    let ground_mesh = b.meshes.add(Plane3d::default().mesh().size(HALF * 4.0, HALF * 4.0));
    b.commands.spawn((Mesh3d(ground_mesh), MeshMaterial3d(ground), Transform::default(), bevy::light::NotShadowCaster, LevelEntity));
    // floor collider is the y=0 plane by contract; thin slab for safety
    b.commands.spawn((Transform::from_xyz(0.0, -1.0, 0.0), Solid { half: Vec3::new(HALF * 2.0, 1.0, HALF * 2.0) }, LevelEntity));
    // boundary walls
    for (p, s) in [
        (Vec3::new(HALF + 2.0, 30.0, 0.0), Vec3::new(4.0, 60.0, HALF * 2.0)),
        (Vec3::new(-HALF - 2.0, 30.0, 0.0), Vec3::new(4.0, 60.0, HALF * 2.0)),
        (Vec3::new(0.0, 30.0, HALF + 2.0), Vec3::new(HALF * 2.0, 60.0, 4.0)),
        (Vec3::new(0.0, 30.0, -HALF - 2.0), Vec3::new(HALF * 2.0, 60.0, 4.0)),
    ] {
        b.cube(&concrete, p, s, Quat::IDENTITY, true);
    }

    // ---- lane markings along avenues ----
    for k in -GRID..GRID {
        let c = (k as f32 + 0.5) * PITCH;
        let mut t = -HALF + 6.0;
        while t < HALF - 6.0 {
            b.cube(&line, Vec3::new(c, 0.03, t), Vec3::new(0.4, 0.05, 4.0), Quat::IDENTITY, false);
            b.cube(&line, Vec3::new(t, 0.03, c), Vec3::new(4.0, 0.05, 0.4), Quat::IDENTITY, false);
            t += 10.0;
        }
    }

    // ---- skyscrapers ----
    let mut towers: Vec<(Vec3, Vec3)> = Vec::new(); // (center, size) of full buildings for skybridges
    for i in -GRID..=GRID {
        for j in -GRID..=GRID {
            if i == 0 && j == 0 {
                continue; // plaza
            }
            let (cx, cz) = (i as f32 * PITCH, j as f32 * PITCH);
            if i == 0 && j == -1 {
                continue; // cheese factory tower built separately
            }
            // sidewalk pad
            b.cube(&sidewalk, Vec3::new(cx, 0.15, cz), Vec3::new(PITCH - 22.0 + 4.0, 0.3, PITCH - 22.0 + 4.0), Quat::IDENTITY, false);
            let w = rng.random_range(34.0..44.0);
            let d = rng.random_range(34.0..44.0);
            let h = rng.random_range(45.0..150.0);
            let mat = facades[rng.random_range(0..facades.len())].clone();
            let lean = rng.random_bool(0.12);
            let rot = if lean { Quat::from_rotation_z(rng.random_range(-0.05..0.05)) } else { Quat::IDENTITY };
            b.cube(&mat, Vec3::new(cx, h * 0.5, cz), Vec3::new(w, h, d), rot, true);
            // window skin: slightly proud of the facade, starts above the ground floor
            let wm = window_mats[rng.random_range(0..window_mats.len())].clone();
            let skin_h = h - 5.0;
            let id = b.commands.spawn((
                Mesh3d(b.meshes.add(crate::render::mats::metric_cuboid(Vec3::new(w + 0.3, skin_h, d + 0.3)))),
                MeshMaterial3d(wm),
                Transform::from_translation(Vec3::new(cx, 5.0 + skin_h * 0.5, cz)).with_rotation(rot),
                bevy::light::NotShadowCaster,
                LevelEntity,
            )).id();
            let _ = id;
            // ground-floor storefront band + awning
            b.cube(&concrete, Vec3::new(cx, 2.5, cz), Vec3::new(w + 0.5, 5.0, d + 0.5), Quat::IDENTITY, false);
            towers.push((Vec3::new(cx, h, cz), Vec3::new(w, h, d)));
            // broken top
            if rng.random_bool(0.6) {
                let sx = w * rng.random_range(0.3..0.6);
                let sz = d * rng.random_range(0.3..0.6);
                let sh = rng.random_range(3.0..9.0);
                b.cube(&rubble, Vec3::new(cx + rng.random_range(-6.0..6.0), h + sh * 0.4, cz + rng.random_range(-6.0..6.0)), Vec3::new(sx, sh, sz),
                    Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.3..0.3), rng.random_range(0.0..3.0), rng.random_range(-0.3..0.3)), false);
            }
            // neon sign
            if rng.random_bool(0.55) {
                let m = neons[rng.random_range(0..neons.len())].clone();
                let sy = rng.random_range(8.0..28.0);
                let face = rng.random_range(0..4);
                let (off, sz) = match face {
                    0 => (Vec3::new(0.0, 0.0, d * 0.5 + 0.3), Vec3::new(10.0, 3.0, 0.4)),
                    1 => (Vec3::new(0.0, 0.0, -d * 0.5 - 0.3), Vec3::new(10.0, 3.0, 0.4)),
                    2 => (Vec3::new(w * 0.5 + 0.3, 0.0, 0.0), Vec3::new(0.4, 3.0, 10.0)),
                    _ => (Vec3::new(-w * 0.5 - 0.3, 0.0, 0.0), Vec3::new(0.4, 3.0, 10.0)),
                };
                b.cube(&m, Vec3::new(cx, sy, cz) + off, sz, Quat::IDENTITY, false);
            }
        }
    }

    // ---- skybridges between east-west neighbours ----
    for i in -GRID..GRID {
        for j in -GRID..=GRID {
            if (i == 0 || i + 1 == 0) && j == 0 { continue; }
            if (i == 0 && j == -1) || (i + 1 == 0 && j == -1) { continue; }
            if rng.random_bool(0.14) {
                let y = rng.random_range(24.0..40.0);
                b.cube(&glass, Vec3::new((i as f32 + 0.5) * PITCH, y, j as f32 * PITCH), Vec3::new(PITCH - 36.0, 4.0, 5.0), Quat::IDENTITY, true);
            }
        }
    }

    // ---- cheese factory tower (block 0,-1) ----
    let factory = mats.add(StandardMaterial { base_color: Color::srgb(0.75, 0.55, 0.12), perceptual_roughness: 0.8, metallic: 0.2, ..default() });
    let fz = -PITCH;
    b.cube(&factory, Vec3::new(0.0, 45.0, fz), Vec3::new(36.0, 90.0, 36.0), Quat::IDENTITY, true);
    b.cube(&factory, Vec3::new(-4.0, 100.0, fz), Vec3::new(24.0, 22.0, 24.0), Quat::from_rotation_z(0.07), false);
    b.cube(&rubble, Vec3::new(14.0, 70.0, fz + 19.0), Vec3::new(10.0, 8.0, 6.0), Quat::from_rotation_x(0.4), false);
    for k in 0..3 {
        b.cube(&neons[2], Vec3::new(-10.0 + k as f32 * 10.0, 30.0, fz + 18.3), Vec3::new(8.0, 14.0, 0.4), Quat::IDENTITY, false);
    }
    b.cube(&cheese_mat, Vec3::new(0.0, 60.0, fz + 18.4), Vec3::new(26.0, 6.0, 0.5), Quat::IDENTITY, false);
    // smokestacks
    for sx in [-12.0f32, 12.0] {
        let m = b.meshes.add(Cylinder::new(2.5, 30.0));
        b.commands.spawn((Mesh3d(m), MeshMaterial3d(rust.clone()), Transform::from_xyz(sx, 105.0, fz - 8.0), LevelEntity));
    }

    // ---- arena: ring of wrecked cars / barriers (gaps at the cardinal directions) ----
    let segs = 28;
    for s in 0..segs {
        let a = s as f32 / segs as f32 * std::f32::consts::TAU;
        let (sa, ca) = a.sin_cos();
        // leave 4 gaps
        let gap = ((a / std::f32::consts::FRAC_PI_2) % 1.0 - 0.0).abs();
        if gap < 0.07 || gap > 0.93 {
            continue;
        }
        let p = Vec3::new(ca * ARENA_R, 0.0, sa * ARENA_R);
        let rot = Quat::from_rotation_y(-a + std::f32::consts::FRAC_PI_2);
        if s % 2 == 0 {
            let m = carcols[s % carcols.len()].clone();
            b.cube(&m, p + Vec3::Y * 0.8, Vec3::new(4.4, 1.6, 1.9), rot, false);
            b.cube(&glass, p + Vec3::Y * 1.9, Vec3::new(2.4, 1.0, 1.7), rot, false);
            b.commands.spawn((Transform::from_translation(p + Vec3::Y * 1.2), Solid { half: Vec3::new(2.3, 1.2, 2.3) }, LevelEntity));
        } else {
            b.cube(&concrete, p + Vec3::Y * 0.9, Vec3::new(4.4, 1.8, 1.0), rot, false);
            b.commands.spawn((Transform::from_translation(p + Vec3::Y * 0.9), Solid { half: Vec3::new(2.2, 0.9, 2.2) }, LevelEntity));
        }
    }
    // Jesse's platform + cage at arena far side (north, -z)
    let jp = Vec3::new(0.0, 0.0, -ARENA_R + 3.0);
    b.cube(&concrete, jp + Vec3::Y * 1.5, Vec3::new(9.0, 3.0, 9.0), Quat::IDENTITY, true);
    for (dx, dz) in [(-3.5f32, -3.5f32), (3.5, -3.5), (-3.5, 3.5), (3.5, 3.5)] {
        b.cube(&rust, jp + Vec3::new(dx, 5.0, dz), Vec3::new(0.3, 4.0, 0.3), Quat::IDENTITY, false);
    }
    b.cube(&rust, jp + Vec3::new(0.0, 7.1, 0.0), Vec3::new(7.6, 0.3, 7.6), Quat::IDENTITY, false);
    let jesse_pos = jp + Vec3::new(0.0, 3.0, 0.0);

    // ---- avenue clutter ----
    let mut clear: Vec<Vec3> = vec![Vec3::new(35.0, 0.0, 200.0)];
    let avenue_pos = |rng: &mut StdRng| -> Vec3 {
        let k = rng.random_range(-GRID..GRID) as f32 + 0.5;
        let t = rng.random_range(-HALF + 15.0..HALF - 15.0);
        let off = rng.random_range(-8.0..8.0);
        if rng.random_bool(0.5) { Vec3::new(k * PITCH + off, 0.0, t) } else { Vec3::new(t, 0.0, k * PITCH + off) }
    };
    let near_clear = |p: Vec3, clear: &Vec<Vec3>| clear.iter().any(|c| c.distance(p) < 12.0) || p.xz().length() < ARENA_R + 6.0;
    // cars
    let mut n = 0;
    while n < 70 {
        let p = avenue_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let m = if rng.random_bool(0.3) { rust.clone() } else { carcols[rng.random_range(0..carcols.len())].clone() };
        let tilt = if rng.random_bool(0.25) { rng.random_range(-0.07..0.07) } else { 0.0 };
        crate::render::props::car(&mut b.commands, b.meshes, &pm, &m, p, rng.random_range(0.0..std::f32::consts::TAU), tilt, n % 3, rng.random_bool(0.2));
        n += 1;
    }
    // street lamps along avenue edges, some lit
    for k in 0..40 {
        let p = avenue_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let lit = if k % 3 == 0 { Some((Color::srgb(1.0, 0.82, 0.55), 150_000.0)) } else { None };
        crate::render::props::street_lamp(&mut b.commands, b.meshes, &pm, &lamp_pole, p + Vec3::new(9.0, 0.0, 0.0), rng.random_range(0.0..6.28), lit);
    }
    for _ in 0..14 {
        let p = avenue_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        crate::render::props::dumpster(&mut b.commands, b.meshes, &dumpster_m, p + Vec3::new(8.0, 0.0, 0.0), rng.random_range(0.0..6.28));
    }
    // rubble piles
    let mut n = 0;
    while n < 60 {
        let p = avenue_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let s = rng.random_range(1.5..4.0);
        let rm = b.meshes.add(crate::render::props::rock_mesh(n as f32 * 1.7, Vec3::new(s * 2.4, s * 1.3, s * 1.8), false));
        b.commands.spawn((Mesh3d(rm), MeshMaterial3d(rubble.clone()), Transform::from_translation(p + Vec3::Y * s * 0.55).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..3.0))), LevelEntity));
        b.commands.spawn((Transform::from_translation(p + Vec3::Y * s * 0.4), Solid { half: Vec3::new(s * 0.9, s * 0.4, s * 0.9) }, LevelEntity));
        n += 1;
    }
    // barricades: rows of jersey barriers
    let mut n = 0;
    while n < 30 {
        let p = avenue_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let yaw = if rng.random_bool(0.5) { 0.0 } else { std::f32::consts::FRAC_PI_2 };
        for k in 0..2 {
            let off = if yaw == 0.0 { Vec3::new(k as f32 * 3.1, 0.0, 0.0) } else { Vec3::new(0.0, 0.0, k as f32 * 3.1) };
            crate::render::props::barrier(&mut b.commands, b.meshes, &concrete, p + off, yaw + std::f32::consts::FRAC_PI_2);
        }
        n += 1;
    }

    // ---- billboards on poles in avenues ----
    for k in 0..8 {
        let p = avenue_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let m = neons[k % neons.len()].clone();
        b.cube(&rust, p + Vec3::Y * 6.0, Vec3::new(0.6, 12.0, 0.6), Quat::IDENTITY, true);
        b.cube(&m, p + Vec3::Y * 13.0, Vec3::new(10.0, 5.0, 0.5), Quat::from_rotation_y(rng.random_range(0.0..3.14)), false);
    }

    // ---- tanker trucks leaking radiation ----
    let mut radiation_zones = Vec::new();
    let mut cheese_spawns: Vec<(Vec3, CheeseKind)> = Vec::new();
    let tanker_spots = [Vec3::new(-35.0, 0.0, 105.0), Vec3::new(105.0, 0.0, -35.0), Vec3::new(-105.0, 0.0, -140.0), Vec3::new(35.0, 0.0, -175.0)];
    for (n, tp) in tanker_spots.iter().enumerate() {
        let yaw = if n % 2 == 0 { 0.0 } else { std::f32::consts::FRAC_PI_2 };
        let q = Quat::from_rotation_y(yaw);
        let cyl = b.meshes.add(Cylinder::new(1.4, 9.0));
        b.commands.spawn((
            Mesh3d(cyl),
            MeshMaterial3d(tanker_mat.clone()),
            Transform::from_translation(*tp + Vec3::Y * 2.0).with_rotation(q * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            LevelEntity,
        ));
        let half = if yaw == 0.0 { Vec3::new(1.5, 1.8, 4.6) } else { Vec3::new(4.6, 1.8, 1.5) };
        b.commands.spawn((Transform::from_translation(*tp + Vec3::Y * 2.0), Solid { half }, LevelEntity));
        // glowing puddle
        let pud = b.meshes.add(Cylinder::new(7.0, 0.05));
        b.commands.spawn((Mesh3d(pud), MeshMaterial3d(rad_mat.clone()), Transform::from_translation(*tp + Vec3::new(3.0, 0.04, 3.0)), LevelEntity));
        b.commands.spawn((
            PointLight { color: Color::srgb(0.3, 1.0, 0.3), intensity: 400_000.0, range: 30.0, ..default() },
            Transform::from_translation(*tp + Vec3::new(3.0, 3.0, 3.0)),
            LevelEntity,
        ));
        radiation_zones.push((*tp + Vec3::new(3.0, 0.0, 3.0), 9.0));
        clear.push(*tp);
        // bait: radioactive cheese in puddle
        cheese_spawns.push((*tp + Vec3::new(4.0, 0.5, 4.0), CheeseKind::Radioactive));
        cheese_spawns.push((*tp + Vec3::new(1.0, 0.5, 6.0), CheeseKind::Radioactive));
    }
    // visible wedges of cheese (decor) next to the factory
    for k in 0..5 {
        b.cube(&cheese_mat, Vec3::new(-8.0 + k as f32 * 4.0, 0.6, fz + 24.0), Vec3::new(1.6, 1.2, 1.6), Quat::from_rotation_y(k as f32), false);
    }

    // ---- distant skyline ring ----
    for k in 0..90 {
        let a = k as f32 / 90.0 * std::f32::consts::TAU + rng.random_range(-0.02..0.02);
        let r = rng.random_range(330.0..470.0);
        let (w, h, d) = (rng.random_range(25.0..60.0), rng.random_range(60.0..230.0), rng.random_range(25.0..60.0));
        b.cube(&skyline, Vec3::new(a.cos() * r, h * 0.5, a.sin() * r), Vec3::new(w, h, d), Quat::from_rotation_y(a), false);
    }

    // ---- spawns ----
    let mut enemy_spawns: Vec<(Vec3, EnemyKind)> = Vec::new();
    let mut tries = 0;
    while enemy_spawns.len() < 18 && tries < 2000 {
        tries += 1;
        let p = avenue_pos(&mut rng);
        if p.distance(Vec3::new(35.0, 0.0, 200.0)) < 50.0 || p.xz().length() < ARENA_R + 8.0 { continue; }
        if enemy_spawns.iter().any(|(q, _)| q.distance(p) < 20.0) { continue; }
        let n = enemy_spawns.len();
        let kind = if n % 6 == 5 { EnemyKind::RatBrute } else if n % 2 == 0 { EnemyKind::Rat } else { EnemyKind::Mouse };
        enemy_spawns.push((p + Vec3::Y * 0.5, kind));
    }
    let mut tries = 0;
    let mut good = 0;
    while good < 14 && tries < 2000 {
        tries += 1;
        let p = avenue_pos(&mut rng);
        if p.xz().length() < ARENA_R + 4.0 && good < 3 { continue; }
        cheese_spawns.push((p + Vec3::Y * 0.5, CheeseKind::Good));
        good += 1;
    }
    // a few good cheeses inside the arena for the boss fight
    for (x, z) in [(-12.0f32, 8.0f32), (12.0, 8.0), (0.0, 14.0)] {
        cheese_spawns.push((Vec3::new(x, 0.5, z), CheeseKind::Good));
    }

    b.commands.insert_resource(LevelSpec {
        player_spawn: Vec3::new(35.0, 1.7, 200.0),
        jesse_pos,
        boss_pos: Some(Vec3::new(0.0, 0.0, 2.0)),
        enemy_spawns,
        cheese_spawns,
        radiation_zones,
        half_extent: HALF,
    });
}
