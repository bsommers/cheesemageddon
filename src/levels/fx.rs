//! Procedural photoreal helpers shared by the bunker and datacenter: noise-built grime/rust/puddle decal
//! textures (alpha-blended quads), steam puffs, volumetric light-cone meshes (additive, vertex-colour falloff)
//! and sagging cable chains. All CPU-generated once at load; no external assets.
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

fn h2(x: i32, y: i32, s: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ s.wrapping_mul(0xC2B2_AE35);
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 12;
    n = n.wrapping_mul(0x297A_2D39);
    n ^= n >> 15;
    (n & 0xFFFF) as f32 / 65535.0
}

fn vnoise(x: f32, y: f32, s: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (xi, yi) = (xi as i32, yi as i32);
    let a = h2(xi, yi, s) * (1.0 - u) + h2(xi + 1, yi, s) * u;
    let b = h2(xi, yi + 1, s) * (1.0 - u) + h2(xi + 1, yi + 1, s) * u;
    a * (1.0 - v) + b * v
}

pub fn fbm(x: f32, y: f32, s: u32, oct: u32) -> f32 {
    let (mut a, mut f, mut sum, mut norm) = (0.5, 1.0, 0.0, 0.0);
    for o in 0..oct {
        sum += a * vnoise(x * f, y * f, s.wrapping_add(o * 17));
        norm += a;
        a *= 0.5;
        f *= 2.03;
    }
    sum / norm
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decal { Drip, Rust, Damp, Base, Puddle, Dirt, Steam, Dado }

/// Box-filtered mip chain (RGBA8), repeat sampling.
pub fn mipped(w: u32, h: u32, base: Vec<u8>, srgb: bool, repeat: bool) -> Image {
    let mut data = base.clone();
    let (mut cw, mut ch, mut cur) = (w, h, base);
    let mut levels = 1;
    while cw > 1 || ch > 1 {
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut s = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(cw - 1), (y * 2 + dy).min(ch - 1));
                        s += cur[((sy * cw + sx) * 4 + c) as usize] as u32;
                    }
                    next[((y * nw + x) * 4 + c) as usize] = (s / 4) as u8;
                }
            }
        }
        data.extend_from_slice(&next);
        cur = next;
        cw = nw;
        ch = nh;
        levels += 1;
    }
    let fmt = if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
    let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, data[..(w * h * 4) as usize].to_vec(), fmt, RenderAssetUsages::default());
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = levels;
    let am = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: am,
        address_mode_v: am,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..ImageSamplerDescriptor::linear()
    });
    img
}

/// Straight-alpha decal texture (v=0 top of the quad). Edges always fade to 0 so quads never show seams.
pub fn decal_image(kind: Decal, seed: u32) -> Image {
    const N: u32 = 256;
    let mut d = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            let edge = smooth(0.0, 0.08, u) * smooth(0.0, 0.08, 1.0 - u) * smooth(0.0, 0.08, v) * smooth(0.0, 0.08, 1.0 - v);
            let (rgb, a): ([f32; 3], f32) = match kind {
                Decal::Drip => {
                    let c = fbm(u * 12.0, 0.3, seed, 3);
                    let fine = 0.4 + 0.6 * fbm(u * 60.0, v * 4.0, seed + 3, 3);
                    let len = smooth(0.35, 0.75, c);
                    let fade = (1.0 - v).powf(1.0 + 2.0 * (1.0 - len));
                    let top = smooth(0.35, 0.0, v) * 0.5;
                    ([0.05, 0.045, 0.04], ((len * fade * fine * 0.85) + top * fine).min(0.9))
                }
                Decal::Rust => {
                    let c = fbm(u * 10.0, 0.2, seed, 3);
                    let len = smooth(0.4, 0.8, c);
                    let fade = (1.0 - v).powf(1.5);
                    let blot = smooth(0.55, 0.8, fbm(u * 5.0, v * 5.0, seed + 9, 4));
                    let k = fbm(u * 30.0, v * 30.0, seed + 5, 3);
                    ([0.30 + 0.2 * k, 0.12 + 0.08 * k, 0.04], ((len * fade * 0.8 + blot * 0.55) * (0.5 + k)).min(0.85))
                }
                Decal::Damp => {
                    let b = fbm(u * 3.5, v * 3.5, seed, 5);
                    let m = smooth(0.42, 0.8, b);
                    ([0.02, 0.028, 0.03], m * 0.5)
                }
                Decal::Base => {
                    let g = v.powf(2.5);
                    let n = fbm(u * 9.0, v * 6.0, seed, 4);
                    ([0.035, 0.032, 0.03], (g * (0.35 + 1.0 * n)).min(0.85))
                }
                Decal::Puddle => {
                    let (dx, dy) = (u - 0.5, v - 0.5);
                    let r = (dx * dx + dy * dy).sqrt() * 2.0;
                    let r = r + (fbm(u * 4.5, v * 4.5, seed, 4) - 0.5) * 0.85;
                    let core = 1.0 - smooth(0.42, 0.52, r);
                    let halo = (1.0 - smooth(0.4, 0.78, r)) * 0.45;
                    ([0.02, 0.024, 0.028], (core * 0.7 + halo).min(0.8))
                }
                Decal::Dirt => {
                    let b = fbm(u * 5.0, v * 5.0, seed, 5);
                    let f = fbm(u * 40.0, v * 40.0, seed + 1, 3);
                    let a = smooth(0.38, 0.72, b) * (0.45 + 0.55 * f) * 0.7;
                    ([0.04 + 0.03 * f, 0.035 + 0.02 * f, 0.03], a)
                }
                Decal::Dado => {
                    // institutional lower-wall paint with a chipped, wavy top edge and scuffs
                    let top = 0.2 + (fbm(u * 11.0, 2.0, seed, 4) - 0.5) * 0.14;
                    let chip = fbm(u * 22.0, v * 22.0, seed + 7, 3);
                    let paint = 1.0 - smooth(top - 0.012, top + 0.012, v);
                    let wear = 0.6 + 0.4 * smooth(0.8, 0.35, chip);
                    let scuff = 1.0 - 0.45 * smooth(0.7, 1.0, v) * fbm(u * 8.0, v * 20.0, seed + 3, 3);
                    let k = 0.85 + 0.3 * fbm(u * 6.0, v * 6.0, seed + 11, 3);
                    ([0.2 * k * scuff, 0.27 * k * scuff, 0.23 * k * scuff], paint * wear * 0.92)
                }
                Decal::Steam => {
                    let (dx, dy) = (u - 0.5, v - 0.5);
                    let r = (dx * dx + dy * dy).sqrt() * 2.0;
                    let n = fbm(u * 5.0, v * 5.0, seed, 5);
                    let a = (1.0 - smooth(0.1, 1.0, r + (n - 0.5) * 0.6)).powf(1.6);
                    ([0.85, 0.88, 0.9], a * 0.6)
                }
            };
            let e = if kind == Decal::Dado { smooth(0.0, 0.03, v) * smooth(0.0, 0.03, 1.0 - v) } else if kind == Decal::Steam || kind == Decal::Puddle { smooth(0.0, 0.03, u) * smooth(0.0, 0.03, 1.0 - u) * smooth(0.0, 0.03, v) * smooth(0.0, 0.03, 1.0 - v) } else { edge };
            let i = ((y * N + x) * 4) as usize;
            for k in 0..3 { d[i + k] = (rgb[k].clamp(0.0, 1.0) * 255.0) as u8; }
            d[i + 3] = (a * e * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
    mipped(N, N, d, true, false)
}

/// Blended decal material (non-lit by default is wrong for wet puddles, so these are lit PBR with given roughness).
pub fn decal_material(mats: &mut Assets<StandardMaterial>, img: Handle<Image>, rough: f32, reflectance: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(img),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: rough,
        reflectance,
        depth_bias: 2.0,
        double_sided: false,
        ..default()
    })
}

/// Open cone (apex at origin, widening toward -Y) with vertex alpha falloff apex->base, for additive light shafts.
pub fn cone_mesh(radius: f32, height: f32, sides: usize, apex_alpha: f32) -> Mesh {
    let mut pos = vec![[0.0, 0.0, 0.0]];
    let mut col = vec![[1.0, 1.0, 1.0, apex_alpha]];
    // two rings: 55% height (alpha mid) and base (alpha 0)
    for (t, a) in [(0.55f32, apex_alpha * 0.45), (1.0, 0.0)] {
        for i in 0..sides {
            let ang = i as f32 / sides as f32 * std::f32::consts::TAU;
            pos.push([ang.cos() * radius * t, -height * t, ang.sin() * radius * t]);
            col.push([1.0, 1.0, 1.0, a]);
        }
    }
    let s = sides as u32;
    let mut idx = Vec::new();
    for i in 0..s {
        let n = (i + 1) % s;
        idx.extend_from_slice(&[0, 1 + i, 1 + n]);
        idx.extend_from_slice(&[1 + i, 1 + s + i, 1 + n]);
        idx.extend_from_slice(&[1 + n, 1 + s + i, 1 + s + n]);
    }
    let nrm = vec![[0.0, 1.0, 0.0]; pos.len()];
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m
}

pub fn cone_material(mats: &mut Assets<StandardMaterial>, tint: Color) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: tint,
        unlit: true,
        alpha_mode: AlphaMode::Add,
        double_sided: true,
        cull_mode: None,
        ..default()
    })
}

/// Points along a parabolic sag from `a` to `b` (n+1 points).
pub fn sag_points(a: Vec3, b: Vec3, sag: f32, n: usize) -> Vec<Vec3> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            a.lerp(b, t) - Vec3::Y * sag * 4.0 * t * (1.0 - t)
        })
        .collect()
}

/// Greyscale roiling-plasma emissive map (wraps horizontally) for reactor cores / liquids.
pub fn emissive_noise_image(seed: u32) -> Image {
    const N: u32 = 256;
    let mut d = vec![255u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            // periodic in u: blend noise sampled at u and u-1
            let n = |uu: f32| fbm(uu * 6.0, v * 10.0, seed, 5);
            let a = n(u) * (1.0 - u) + n(u - 1.0 + 1.0) * 0.0;
            let wrap = fbm((u - 1.0) * 6.0 + 0.0, v * 10.0, seed, 5);
            let k = a + wrap * u;
            let k = (0.25 + 0.95 * smooth(0.25, 0.75, k)).clamp(0.0, 1.0);
            let i = ((y * N + x) * 4) as usize;
            let g = (k * 255.0) as u8;
            d[i] = g;
            d[i + 1] = g;
            d[i + 2] = g;
        }
    }
    mipped(N, N, d, true, true)
}

/// Billboarded, fading, rising steam/mist puff (material alpha animated per puff).
#[derive(Component)]
pub struct Steam { pub base: Vec3, pub drift: Vec3, pub phase: f32, pub speed: f32, pub size: f32, pub mat: Handle<StandardMaterial>, pub tint: Vec3, pub peak: f32 }

pub fn animate_steam(
    time: Res<Time>,
    cam: Query<&Transform, (With<Camera3d>, Without<crate::render::NoPostFx>, Without<Steam>)>,
    mut q: Query<(&Steam, &mut Transform)>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    if q.is_empty() { return; }
    let rot = cam.iter().next().map(|t| t.rotation).unwrap_or(Quat::IDENTITY);
    let t = time.elapsed_secs();
    for (s, mut tf) in &mut q {
        let u = (t * s.speed + s.phase).fract();
        tf.translation = s.base + s.drift * (u * 4.0) + Vec3::Y * (-0.3 * (1.0 - u) + 0.2 * u);
        tf.scale = Vec3::splat(0.25 + s.size * u.sqrt());
        tf.rotation = rot;
        if let Some(mut m) = mats.get_mut(&s.mat) {
            m.base_color = Color::srgba(s.tint.x, s.tint.y, s.tint.z, (u * std::f32::consts::PI).sin().powf(0.8) * s.peak);
        }
    }
}

/// Soft additive light shaft: `layers` nested cones from `apex` down `h` metres with base radius `radius`.
pub fn spawn_cone<T: Bundle>(cmd: &mut Commands, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, apex: Vec3, h: f32, radius: f32, layers: u32, tag: impl Fn() -> T) {
    for i in 1..=layers {
        let f = i as f32 / layers as f32;
        cmd.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(apex).with_scale(Vec3::new(radius * f, h, radius * f)), bevy::light::NotShadowCaster, tag()));
    }
}
