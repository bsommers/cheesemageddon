//! Procedural PBR detail textures for the viewmodel (no asset files needed): brushed/worn metal and fur.
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ s.wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}
/// Tileable value noise on a `period` lattice.
fn vnoise(u: f32, v: f32, period: i32, s: u32) -> f32 {
    let (x, y) = (u.floor() as i32, v.floor() as i32);
    let (fx, fy) = (u - x as f32, v - y as f32);
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |dx: i32, dy: i32| hash((x + dx).rem_euclid(period), (y + dy).rem_euclid(period), s);
    let a = h(0, 0) + (h(1, 0) - h(0, 0)) * fx;
    let b = h(0, 1) + (h(1, 1) - h(0, 1)) * fx;
    a + (b - a) * fy
}
fn fbm(u: f32, v: f32, base: i32, oct: u32, s: u32) -> f32 {
    let (mut a, mut sum, mut norm, mut p) = (0.5, 0.0, 0.0, base);
    for o in 0..oct {
        sum += a * vnoise(u * p as f32, v * p as f32, p, s + o);
        norm += a; a *= 0.5; p *= 2;
    }
    sum / norm
}

fn make(n: u32, srgb: bool, f: impl Fn(f32, f32) -> [u8; 4]) -> Image {
    let mut d = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n { for x in 0..n { d.extend_from_slice(&f(x as f32 / n as f32, y as f32 / n as f32)); } }
    let mut img = Image::new(Extent3d { width: n, height: n, depth_or_array_layers: 1 }, TextureDimension::D2, d,
        if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm }, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat, anisotropy_clamp: 8, ..ImageSamplerDescriptor::linear() });
    img
}

/// Tangent-space normal map from a height function (central differences).
fn normal_from(n: u32, strength: f32, h: impl Fn(f32, f32) -> f32) -> Image {
    let e = 1.0 / n as f32;
    make(n, false, |u, v| {
        let dx = h(u + e, v) - h(u - e, v);
        let dy = h(u, v + e) - h(u, v - e);
        let nv = Vec3::new(-dx * strength, -dy * strength, 1.0).normalize();
        [((nv.x * 0.5 + 0.5) * 255.0) as u8, ((nv.y * 0.5 + 0.5) * 255.0) as u8, ((nv.z * 0.5 + 0.5) * 255.0) as u8, 255]
    })
}

pub struct PbrSet { pub color: Handle<Image>, pub normal: Handle<Image>, pub mr: Handle<Image> }

/// Brushed gunmetal: streaks along U, scratches, edge-wear speckle in roughness. `metallic` baked into B.
pub fn metal(images: &mut Assets<Image>, base: [f32; 3], metallic: f32) -> PbrSet {
    let streak = |u: f32, v: f32| fbm(u * 1.0, v * 0.04 + 0.0, 4, 1, 7) * 0.5 + fbm(u, v, 32, 3, 3) * 0.5;
    let scratch = |u: f32, v: f32| { let l = vnoise(u * 3.0, v * 90.0, 90, 11); if l > 0.93 { (l - 0.93) * 14.0 } else { 0.0 } };
    let color = make(256, true, |u, v| {
        let k = 0.88 + 0.25 * fbm(u, v, 8, 4, 1) + scratch(u, v) * 0.25;
        let c = |b: f32| ((b * k).clamp(0.0, 1.0) * 255.0) as u8;
        // linear->sRGB approx by sqrt for storage
        [c(base[0].sqrt()), c(base[1].sqrt()), c(base[2].sqrt()), 255]
    });
    let mr = make(256, false, |u, v| {
        let r = (0.4 + 0.15 * streak(u, v) + 0.35 * fbm(u, v, 16, 3, 5).powi(3) + scratch(u, v) * 0.3).clamp(0.12, 0.95);
        [255, (r * 255.0) as u8, (metallic * 255.0) as u8, 255]
    });
    let normal = normal_from(256, 2.5, |u, v| streak(u, v) * 0.12 + fbm(u, v, 32, 2, 9) * 0.2 - scratch(u, v) * 0.5);
    PbrSet { color: images.add(color), normal: images.add(normal), mr: images.add(mr) }
}

/// Fur: dense strands (stretched noise) with light/dark banding and a strong fine normal map.
pub fn fur(images: &mut Assets<Image>, base: [f32; 3]) -> PbrSet {
    let strand = |u: f32, v: f32| vnoise(u * 160.0, v * 14.0, 160, 21) * 0.6 + vnoise(u * 320.0, v * 28.0, 320, 22) * 0.4;
    let color = make(256, true, |u, v| {
        let s = strand(u, v);
        let band = fbm(u, v, 6, 3, 31);
        let k = 0.45 + 0.9 * s * (0.7 + 0.6 * band);
        let tip = [1.0, 0.92, 0.8];
        let c = |i: usize| (((base[i] * k * (0.85 + 0.25 * s * tip[i])).clamp(0.0, 1.0)).sqrt() * 255.0) as u8;
        [c(0), c(1), c(2), 255]
    });
    let normal = normal_from(256, 5.0, |u, v| strand(u, v));
    let mr = make(256, false, |u, v| { let s = strand(u, v); [255, ((0.7 + 0.25 * s) * 255.0) as u8, 0, 255] });
    PbrSet { color: images.add(color), normal: images.add(normal), mr: images.add(mr) }
}
