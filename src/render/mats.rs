//! Shared PBR texture helpers: Poly Haven sets (`assets/textures/<dir>/<name>_{color,normal,rough}.jpg`)
//! loaded with repeat sampling + anisotropic filtering, ready for per-surface tiling via `uv_transform`.
use bevy::{
    image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    math::Affine2,
    prelude::*,
};

fn tex(server: &AssetServer, dir: &str, name: &str, kind: &str, srgb: bool) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.is_srgb = srgb;
            s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                anisotropy_clamp: 16,
                ..default()
            });
        })
        .load(format!("textures/{dir}/{name}_{kind}.jpg"))
}

/// Textured PBR material. `tiles_per_uv` multiplies the mesh UVs (so tile size = uv_extent / tiles_per_uv).
/// Metals skip the grayscale roughness map (it would feed the blue/metallic channel) and use `rough` as a scalar.
pub fn tex_pbr(server: &AssetServer, dir: &str, name: &str, tiles_per_uv: Vec2, tint: Color, rough: f32, metallic: f32) -> StandardMaterial {
    let use_rough_map = metallic < 0.05;
    StandardMaterial {
        base_color: tint,
        base_color_texture: Some(tex(server, dir, name, "color", true)),
        normal_map_texture: Some(tex(server, dir, name, "normal", false)),
        metallic_roughness_texture: use_rough_map.then(|| tex(server, dir, name, "rough", false)),
        perceptual_roughness: if use_rough_map { rough.max(0.0) } else { rough },
        metallic,
        uv_transform: Affine2::from_scale(tiles_per_uv),
        ..default()
    }
}

/// Cuboid whose UVs are in metres (1 uv unit = 1 m on every face) so `uv_transform` scale = 1 / tile_size_m.
pub fn metric_cuboid(size: Vec3) -> Mesh {
    let mut m: Mesh = Cuboid::new(size.x, size.y, size.z).into();
    let n = match m.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => v.clone(),
        _ => return m,
    };
    let uv: Vec<[f32; 2]> = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) => p
            .iter()
            .zip(n.iter())
            .map(|(p, n)| {
                if n[0].abs() > 0.5 { [p[2], -p[1]] } else if n[1].abs() > 0.5 { [p[0], p[2]] } else { [p[0], -p[1]] }
            })
            .collect(),
        _ => return m,
    };
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m
}

use std::sync::atomic::{AtomicU32, Ordering};
static GLOW_SCALE: AtomicU32 = AtomicU32::new(0x3f800000); // 1.0

/// StandardMaterial emissive has `emissive_exposure_weight = 0` by default, i.e. it is NOT divided by camera
/// exposure: values are display-referred (1 ~ bright, 6+ blooms). Kept as a hook in case that changes.
pub fn set_glow_ev(_ev100: f32) { GLOW_SCALE.store(1.0f32.to_bits(), Ordering::Relaxed); }

/// Emissive colour in display units: 1.0 ~ mid-bright, 6+ blooms. Independent of the level's exposure.
pub fn glow(r: f32, g: f32, b: f32) -> LinearRgba {
    let s = f32::from_bits(GLOW_SCALE.load(Ordering::Relaxed));
    LinearRgba::rgb(r * s, g * s, b * s)
}
