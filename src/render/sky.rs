//! HDRI sky: equirectangular .hdr -> cubemap (CPU, once per level) -> `Skybox` + `GeneratedEnvironmentMapLight` (IBL).
//! Also derives the sun direction from the brightest region so the directional light matches the sky.
use bevy::{
    asset::RenderAssetUsages,
    camera::Exposure,
    light::{GeneratedEnvironmentMapLight, Skybox},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
};

use super::{LookPreset, NoPostFx};
use crate::core::*;

#[derive(Resource, Default)]
pub struct SkyState {
    level: Option<LevelId>,
    path: Option<&'static str>,
    hdr: Option<Handle<Image>>,
    cube: Option<Handle<Image>>,
}

pub struct SkyPlugin;
impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkyState>().add_systems(Update, (sky_load, sky_build, sky_apply).chain());
    }
}

fn sky_load(level: Res<LevelId>, state_s: Res<State<AppState>>, preset: Res<LookPreset>, server: Res<AssetServer>, mut sky: ResMut<SkyState>) {
    if !matches!(state_s.get(), AppState::Playing | AppState::Paused) { return; }
    if sky.level == Some(*level) { return; }
    sky.level = Some(*level);
    sky.cube = None;
    sky.hdr = None;
    sky.path = preset.sky_hdr;
    if let Some(p) = preset.sky_hdr { sky.hdr = Some(server.load(p)); }
}

fn f32_to_f16(v: f32) -> u16 {
    let b = v.clamp(0.0, 60000.0).to_bits();
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    if exp <= 0 { return 0; }
    if exp >= 31 { return 0x7bff; }
    (((exp as u32) << 10) | ((b >> 13) & 0x3ff)) as u16
}

fn sample(px: &[f32], w: usize, h: usize, d: Vec3) -> [f32; 3] {
    let u = d.x.atan2(-d.z) / std::f32::consts::TAU + 0.5;
    let v = d.y.clamp(-1.0, 1.0).acos() / std::f32::consts::PI;
    let (fx, fy) = (u * w as f32 - 0.5, (v * h as f32 - 0.5).clamp(0.0, h as f32 - 1.001));
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let at = |x: i32, y: i32| {
        let xi = x.rem_euclid(w as i32) as usize;
        let yi = (y.max(0) as usize).min(h - 1);
        let i = (yi * w + xi) * 4;
        [px[i], px[i + 1], px[i + 2]]
    };
    let (a, b, c, e) = (at(x0 as i32, y0 as i32), at(x0 as i32 + 1, y0 as i32), at(x0 as i32, y0 as i32 + 1), at(x0 as i32 + 1, y0 as i32 + 1));
    let mut out = [0.0; 3];
    for k in 0..3 {
        out[k] = (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + e[k] * tx) * ty;
    }
    out
}

fn sky_build(mut sky: ResMut<SkyState>, mut images: ResMut<Assets<Image>>, mut preset: ResMut<LookPreset>) {
    if sky.cube.is_some() { return; }
    let Some(h) = sky.hdr.clone() else { return };
    let Some(img) = images.get(&h) else { return };
    let (w, hh) = (img.width() as usize, img.height() as usize);
    let Some(bytes) = img.data.as_ref() else { return };
    if img.texture_descriptor.format != TextureFormat::Rgba32Float { warn!("sky: unexpected hdr format"); sky.hdr = None; return; }
    let px: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();

    let yaw = Quat::from_rotation_y(preset.sky_yaw);
    // Sun: luminance-weighted centroid of the brightest pixels.
    let lum = |i: usize| 0.2126 * px[i * 4] + 0.7152 * px[i * 4 + 1] + 0.0722 * px[i * 4 + 2];
    let maxl = (0..w * hh).map(lum).fold(0.0f32, f32::max);
    let mut acc = Vec3::ZERO;
    for i in 0..w * hh {
        if lum(i) > maxl * 0.5 {
            let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
            let (az, pol) = ((x / w as f32 - 0.5) * std::f32::consts::TAU, y / hh as f32 * std::f32::consts::PI);
            acc += lum(i) * Vec3::new(az.sin() * pol.sin(), pol.cos(), -az.cos() * pol.sin());
        }
    }
    let sun_to = yaw * acc.normalize_or_zero();
    if preset.sun_from_sky && sun_to != Vec3::ZERO {
        let mut dir = -sun_to;
        if let Some(min_elev) = preset.sun_min_elev {
            // keep light from being too grazing / too high if the HDRI sun is extreme
            let el = (-dir.y).clamp(min_elev, 1.0);
            let hz = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
            dir = (hz * (1.0 - el * el).sqrt() + Vec3::NEG_Y * el).normalize();
        }
        preset.sun_dir = dir;
    }

    let sun_axis = if preset.sun_from_sky { sun_to } else { -preset.sun_dir };
    const N: usize = 512;
    let mut data: Vec<u8> = Vec::with_capacity(N * N * 6 * 8);
    let inv_yaw = yaw.inverse();
    for face in 0..6 {
        for y in 0..N {
            for x in 0..N {
                let s = 2.0 * (x as f32 + 0.5) / N as f32 - 1.0;
                let t = 2.0 * (y as f32 + 0.5) / N as f32 - 1.0;
                let d = match face {
                    0 => Vec3::new(1.0, -t, -s),
                    1 => Vec3::new(-1.0, -t, s),
                    2 => Vec3::new(s, 1.0, t),
                    3 => Vec3::new(s, -1.0, -t),
                    4 => Vec3::new(s, -t, 1.0),
                    _ => Vec3::new(-s, -t, -1.0),
                };
                let dw = Vec3::new(d.x, d.y, -d.z).normalize(); // Bevy cube sampling is mirrored in z vs world
                let mut c = sample(&px, w, hh, inv_yaw * dw);
                let hz = (-dw.y.max(0.0) * 6.0).exp();
                let tint = Vec3::ONE.lerp(preset.sky_tint, hz);
                for k in 0..3 { c[k] *= tint[k]; }
                if preset.sky_sun_gain > 0.0 {
                    let ang = dw.dot(sun_axis).clamp(-1.0, 1.0).acos();
                    let core = (-(ang / 0.04).powi(2)).exp() + 0.08 * (-(ang / 0.4)).exp() + 0.015 * (-(ang / 1.2)).exp();
                    let sc = preset.sun_color.to_linear();
                    c[0] += sc.red * preset.sky_sun_gain * core;
                    c[1] += sc.green * preset.sky_sun_gain * core;
                    c[2] += sc.blue * preset.sky_sun_gain * core;
                }
                let cl = preset.sky_clamp;
                for v in [c[0].min(cl), c[1].min(cl), c[2].min(cl), 1.0] {
                    data.extend_from_slice(&f32_to_f16(v).to_le_bytes());
                }
            }
        }
    }
    let mut cube = Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 6 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    cube.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    sky.cube = Some(images.add(cube));
    info!("sky: built cubemap from {:?}, sun dir {:?}", sky.path, sun_to);
}

fn sky_apply(
    sky: Res<SkyState>,
    preset: Res<LookPreset>,
    mut commands: Commands,
    cams: Query<(Entity, Option<&Skybox>, Option<&Exposure>), (With<Camera3d>, Without<NoPostFx>)>,
) {
    let Some(cube) = sky.cube.clone() else { return };
    for (e, sb, _) in &cams {
        if sb.is_some_and(|s| s.image.as_ref() == Some(&cube)) { continue; }
        commands.entity(e).insert((
            Skybox { image: Some(cube.clone()), brightness: preset.sky_brightness, rotation: Quat::IDENTITY },
            GeneratedEnvironmentMapLight { environment_map: cube.clone(), intensity: preset.env_intensity, rotation: Quat::IDENTITY, ..default() },
        ));
    }
}
