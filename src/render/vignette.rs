//! Cheap cinematic vignette: a full-screen radial alpha gradient above the world, below the HUD.
use bevy::{asset::RenderAssetUsages, image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor}, prelude::*, render::render_resource::{Extent3d, TextureDimension, TextureFormat}};

use crate::core::*;

#[derive(Component)]
pub struct Vignette;

pub struct VignettePlugin;
impl Plugin for VignettePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), (spawn_vignette, spawn_grain).in_set(SpawnSet::Post))
            .add_systems(Update, jitter_grain);
    }
}

fn spawn_vignette(mut commands: Commands, existing: Query<(), With<Vignette>>) {
    if !existing.is_empty() { return; }
    commands.spawn((
        Vignette,
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
        BackgroundGradient::from(RadialGradient::new(
            UiPosition::CENTER,
            RadialGradientShape::ClosestCorner,
            vec![
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.0), percent(52)),
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.25), percent(100)),
            ],
        )),
        GlobalZIndex(1),
        Pickable::IGNORE,
        LevelEntity,
    ));
}

#[derive(Component)]
pub struct Grain;

/// Film grain: a tiled monochrome noise tile (alpha-blended, display-referred) shifted randomly every frame.
fn spawn_grain(mut commands: Commands, mut images: ResMut<Assets<Image>>, existing: Query<(), With<Grain>>, preset: Res<super::LookPreset>) {
    if !existing.is_empty() || std::env::var_os("CHEESE_NOGRAIN").is_some() { return; }
    const N: u32 = 256;
    let mut seed = 0x9E3779B9u32;
    let mut data = Vec::with_capacity((N * N * 4) as usize);
    for _ in 0..N * N {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let a = (seed & 0xff) as f32 / 255.0;
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let b = (seed & 0xff) as f32 / 255.0;
        let g = ((a + b) * 0.5 - 0.5) * 2.0; // triangular-ish distribution in -1..1
        let v = if g > 0.0 { 255 } else { 0 };
        data.extend_from_slice(&[v, v, v, (g.abs() * 255.0 * preset.grain.clamp(0.0, 0.5) * if g > 0.0 { 0.35 } else { 1.0 }) as u8]);
    }
    let mut img = Image::new(Extent3d { width: N, height: N, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::Repeat, ..ImageSamplerDescriptor::nearest() });
    commands.spawn((
        Grain,
        Node { position_type: PositionType::Absolute, left: px(-(N as f32)), top: px(-(N as f32)), width: percent(100) , height: percent(100), margin: UiRect::all(px(N as f32)), ..default() },
        ImageNode { image: images.add(img), image_mode: NodeImageMode::Tiled { tile_x: true, tile_y: true, stretch_value: 1.0 }, ..default() },
        GlobalZIndex(2),
        Pickable::IGNORE,
        LevelEntity,
    ));
}

fn jitter_grain(mut q: Query<&mut Node, With<Grain>>, mut seed: Local<u32>) {
    for mut n in &mut q {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let (x, y) = ((*seed >> 8) % 256, (*seed >> 20) % 256);
        n.left = px(-(x as f32)); n.top = px(-(y as f32));
        n.margin = UiRect::ZERO;
        n.width = percent(130); n.height = percent(130);
    }
}
