//! Downtown Cheddar City: ruined megacity, avenues between skyscrapers, central plaza arena.
//! Look: low sodium-orange sun vs cold blue shadow fill, wet asphalt, fires + smoke columns, gutted towers,
//! storefronts, litter and grime decals.
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{FogVolume, NotShadowCaster, VolumetricLight};
use bevy::math::Affine2;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::prelude::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use crate::core::*;
use crate::render::NoPostFx;

pub struct CityPlugin;
impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), build_city.in_set(SpawnSet::Level))
            .add_systems(Update, (billboards, flicker_fires, smoke_puffs).chain().run_if(in_state(AppState::Playing)));
    }
}

const PITCH: f32 = 70.0; // block pitch
const GRID: i32 = 3; // blocks -3..=3
const HALF: f32 = 262.0;
const ARENA_R: f32 = 20.0;

// ---------------------------------------------------------------- procedural texture helpers

fn h2(x: i32, y: i32, s: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ s.wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}
fn vnoise(x: f32, y: f32, s: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let g = |a: i32, b: i32| h2(xi as i32 + a, yi as i32 + b, s);
    let top = g(0, 0) + (g(1, 0) - g(0, 0)) * sx;
    let bot = g(0, 1) + (g(1, 1) - g(0, 1)) * sx;
    top + (bot - top) * sy
}
fn fbm(x: f32, y: f32, s: u32, oct: u32) -> f32 {
    let (mut a, mut f, mut t, mut n) = (0.5, 1.0, 0.0, 0.0);
    for o in 0..oct {
        t += a * vnoise(x * f, y * f, s + o * 17);
        n += a;
        a *= 0.5;
        f *= 2.0;
    }
    t / n
}
fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Box-filter mip chain (so procedural textures do not shimmer at distance).
fn mip_chain(mut w: u32, mut h: u32, base: Vec<u8>) -> (Vec<u8>, u32) {
    let mut out = base.clone();
    let mut prev = base;
    let mut levels = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4usize {
                    let mut s = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                        s += prev[((sy * w + sx) * 4) as usize + c] as u32;
                    }
                    next[((y * nw + x) * 4) as usize + c] = (s / 4) as u8;
                }
            }
        }
        out.extend_from_slice(&next);
        prev = next;
        w = nw;
        h = nh;
        levels += 1;
    }
    (out, levels)
}

fn make_image_ex(w: u32, h: u32, data: Vec<u8>, repeat: bool, srgb: bool) -> Image {
    let fmt = if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm };
    let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, data.clone(), fmt, RenderAssetUsages::default());
    let (full, levels) = mip_chain(w, h, data);
    img.data = Some(full);
    img.texture_descriptor.mip_level_count = levels;
    let m = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: m,
        address_mode_v: m,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    img
}
fn make_image(w: u32, h: u32, data: Vec<u8>) -> Image { make_image_ex(w, h, data, true, true) }

/// Grey LED-sign texture (multiplies the neon colour): bright frame, dim backing, rows of lit "text" bars as a dot matrix.
fn sign_tex() -> Image {
    let (w, h) = (128u32, 128u32);
    let mut d = vec![255u8; (w * h * 4) as usize];
    let rows = 5u32;
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let frame = 0.0f32;
            let (ry, rv) = ((v * rows as f32) as u32, (v * rows as f32).fract());
            let len = 0.4 + 0.55 * vnoise(ry as f32 * 3.7, 1.0, 11);
            let bar = (rv > 0.2 && rv < 0.8 && u > 0.05 && u < 0.05 + len * 0.9) as u8 as f32;
            let dot = if (x % 3 != 0) && (y % 3 != 0) { 1.0 } else { 0.55 };
            let k = (0.16 + 0.84 * bar * dot).max(frame * 0.95) * (0.9 + 0.1 * vnoise(u * 40.0, v * 40.0, 5));
            let c = (k.clamp(0.0, 1.0) * 255.0) as u8;
            put(&mut d, w, x, y, [c, c, c, 255]);
        }
    }
    make_image_ex(w, h, d, true, true)
}

fn put(buf: &mut [u8], w: u32, x: u32, y: u32, c: [u8; 4]) {
    let i = ((y * w + x) * 4) as usize;
    buf[i..i + 4].copy_from_slice(&c);
}

/// Alpha-masked window overlay: 4x4 cells of 64px (3 m x 3.6 m each). Wall area is transparent (facade PBR shows
/// through); each cell is one of: dark glass, broken, lit warm (blinds), lit cool (TV), curtained, boarded, neon, fire.
fn window_overlay(rng: &mut StdRng, seed: u32) -> (Image, Image) {
    let (w, h, cell) = (512u32, 512u32, 64u32);
    let mut a = vec![0u8; (w * h * 4) as usize];
    let mut e = vec![0u8; (w * h * 4) as usize];
    for p in 0..(w * h) as usize { e[p * 4 + 3] = 255; }
    // per-floor power bias: whole floors tend to be dark or lit (irregular but correlated)
    let floor_bias: Vec<f32> = (0..8).map(|_| rng.random_range(-0.25..0.25f32)).collect();
    for gy in 0..8u32 {
        for gx in 0..8u32 {
            let r: f32 = (rng.random::<f32>() + floor_bias[gy as usize]).clamp(0.0, 0.999);
            let state = if r < 0.50 { 0 } else if r < 0.555 { 1 } else if r < 0.70 { 2 } else if r < 0.75 { 3 } else if r < 0.83 { 4 } else if r < 0.89 { 5 } else if r < 0.93 { 6 } else if r < 0.955 { 7 } else { 0 };
            let tone: f32 = rng.random_range(0.0..1.0);
            let cs: u32 = rng.random();
            let warm: [f32; 3] = match rng.random_range(0..4) { 0 => [255.0, 175.0, 80.0], 1 => [255.0, 205.0, 130.0], 2 => [255.0, 150.0, 60.0], _ => [255.0, 220.0, 170.0] };
            let neon: [f32; 3] = match rng.random_range(0..3) { 0 => [255.0, 60.0, 170.0], 1 => [60.0, 230.0, 255.0], _ => [150.0, 255.0, 90.0] };
            let curtain: [f32; 3] = match rng.random_range(0..3) { 0 => [92.0, 44.0, 38.0], 1 => [58.0, 68.0, 84.0], _ => [104.0, 98.0, 80.0] };
            let cov = rng.random_range(0.35..0.95);
            let blind = rng.random_range(0.1..0.9);
            let (ix, iy) = (rng.random_range(0.15..0.85f32), rng.random_range(0.15..0.85f32)); // impact point (broken glass)
            let dim = rng.random_range(0.35..1.0f32); // lit intensity variation
            let dirt = rng.random_range(0.0..1.0f32);
            for cy in 0..cell {
                for cx in 0..cell {
                    let (px, py) = (gx * cell + cx, gy * cell + cy);
                    let n = h2(px as i32, py as i32, seed) ;
                    if cy >= 52 {
                        // spandrel band (opaque concrete panel) with sill highlight
                        let v = if cy == 52 { 118.0 } else if cy == 53 { 40.0 } else { 62.0 + n * 14.0 - (cy as f32 - 54.0) * 0.5 };
                        put(&mut a, w, px, py, [v as u8, (v * 0.97) as u8, (v * 0.93) as u8, 255]);
                        continue;
                    }
                    let in_frame = (7..57).contains(&cx) && (5..52).contains(&cy);
                    if !in_frame { continue; }
                    let in_glass = (10..54).contains(&cx) && (8..50).contains(&cy);
                    let mull = cx == 31 || cx == 32 || cy == 24;
                    if !in_glass || mull {
                        let bevel = if cx == 7 || cy == 5 { 92.0 } else if cx == 56 || cy == 51 { 34.0 } else { 54.0 };
                        put(&mut a, w, px, py, [bevel as u8, bevel as u8, (bevel + 2.0) as u8, 255]);
                        continue;
                    }
                    let (fx, fy) = ((cx as f32 - 10.0) / 44.0, (cy as f32 - 8.0) / 42.0);
                    let streak = (((fx * 0.9 + fy) - 0.85).abs() < 0.10) as u8 as f32 * 10.0;
                    // grime: dark streaks running down from the top of each pane + a dusty lower rim
                    let grime = smooth(0.4, 0.9, vnoise(fx * 9.0, fy * 0.8, cs)) * (1.0 - fy * 0.6) * dirt * 9.0;
                    let g = fy * 9.0 + streak + grime;
                    let glass = [(8.0 + tone * 6.0 + g * 0.6) as u8, (13.0 + tone * 8.0 + g * 0.8) as u8, (19.0 + tone * 10.0 + g) as u8, 255];
                    let mut alb = glass;
                    let mut em = [0.0f32; 3];
                    match state {
                        0 => {}
                        1 => {
                            // broken: dark void with a few shards left in the corners
                            // radial shatter around an impact point: irregular surviving shards + bright crack lines
                            let (dx, dy) = (fx - ix, fy - iy);
                            let ang = dy.atan2(dx) + (vnoise(fx * 5.0, fy * 5.0, cs) - 0.5) * 0.5;
                            let sec = (ang / (std::f32::consts::TAU / 9.0)).floor();
                            let rr = (dx * dx + dy * dy).sqrt();
                            let keep = h2(sec as i32, (cs & 255) as i32, seed) > 0.42 && rr > 0.12 + 0.35 * h2(sec as i32 + 7, (cs & 63) as i32, seed);
                            let fr = (ang / (std::f32::consts::TAU / 9.0)).fract().abs();
                            let crack = (fr < 0.035 || fr > 0.965) && rr < 0.9;
                            if crack { alb = [70, 78, 88, 255]; }
                            else if !keep { alb = [3, 3, 4, 255]; }
                        }
                        2 => {
                            let drop = if fy < blind { 0.25 } else { 1.0 };
                            let slat = if cy % 5 < 2 { 0.4 } else { 1.0 };
                            let k = (0.45 + 0.55 * fy) * drop * slat * (0.85 + 0.15 * n) * dim;
                            em = [warm[0] * k, warm[1] * k, warm[2] * k];
                        }
                        3 => {
                            let k = (0.55 + 0.45 * fy) * (0.8 + 0.2 * vnoise(cx as f32 * 0.4, cy as f32 * 0.4, cs)) * dim;
                            em = [90.0 * k, 150.0 * k, 255.0 * k];
                        }
                        4 => {
                            if fx < cov {
                                let fold = 0.75 + 0.25 * (fx * 60.0 + tone * 6.0).sin();
                                alb = [(curtain[0] * fold) as u8, (curtain[1] * fold) as u8, (curtain[2] * fold) as u8, 255];
                                if tone > 0.7 { em = [warm[0] * 0.25 * fold, warm[1] * 0.25 * fold, warm[2] * 0.25 * fold]; }
                            }
                        }
                        5 => {
                            let plank = (cy % 11) < 1;
                            let grain = 0.7 + 0.3 * vnoise(cx as f32 * 0.15, cy as f32 * 1.8, cs);
                            alb = if plank { [8, 6, 5, 255] } else { [(78.0 * grain) as u8, (56.0 * grain) as u8, (36.0 * grain) as u8, 255] };
                        }
                        6 => {
                            let k = 0.5 + 0.5 * fy;
                            em = [neon[0] * k, neon[1] * k, neon[2] * k];
                        }
                        _ => {
                            // fire glow inside
                            let k = (1.0 - fy * 0.7) * (0.55 + 0.45 * vnoise(cx as f32 * 0.3, cy as f32 * 0.3, cs));
                            em = [255.0 * k, 105.0 * k, 28.0 * k];
                            alb = [3, 3, 4, 255];
                        }
                    }
                    put(&mut a, w, px, py, alb);
                    let i = ((py * w + px) * 4) as usize;
                    e[i] = em[0] as u8;
                    e[i + 1] = em[1] as u8;
                    e[i + 2] = em[2] as u8;
                }
            }
        }
    }
    (make_image(w, h, a), make_image(w, h, e))
}

/// Ground-floor storefront overlay: 256x128 = two 4 m x 4.5 m bays. Roller shutters, smashed glass, lit interiors.
fn storefront_overlay(rng: &mut StdRng, seed: u32) -> (Image, Image) {
    let (w, h) = (256u32, 128u32);
    let mut a = vec![0u8; (w * h * 4) as usize];
    let mut e = vec![0u8; (w * h * 4) as usize];
    for p in 0..(w * h) as usize { e[p * 4 + 3] = 255; }
    for bay in 0..2u32 {
        let kind = rng.random_range(0..5);
        let sign: [f32; 3] = match rng.random_range(0..4) { 0 => [255.0, 60.0, 160.0], 1 => [60.0, 240.0, 255.0], 2 => [255.0, 190.0, 50.0], _ => [120.0, 255.0, 80.0] };
        let sign_on = rng.random_bool(0.55);
        let shutter_h = rng.random_range(0.35..1.0f32);
        let tint: f32 = rng.random_range(0.7..1.2);
        let warm: [f32; 3] = [255.0, rng.random_range(150.0..210.0), rng.random_range(70.0..140.0)];
        for cy in 0..h {
            for cx in 0..128u32 {
                let (px, py) = (bay * 128 + cx, cy);
                let n = h2(px as i32, py as i32, seed ^ 0x55);
                if cy >= 112 {
                    put(&mut a, w, px, py, [(38.0 + n * 10.0) as u8, (36.0 + n * 10.0) as u8, (35.0 + n * 8.0) as u8, 255]);
                    continue;
                }
                if cy < 20 {
                    // signage band
                    if (6..122).contains(&cx) && (3..17).contains(&cy) {
                        let letters = ((cx / 5) % 3 != 2) && ((cy / 3) % 2 == 0 || (cx % 5) < 2);
                        put(&mut a, w, px, py, [20, 20, 22, 255]);
                        if sign_on && letters {
                            let i = ((py * w + px) * 4) as usize;
                            e[i] = sign[0] as u8; e[i + 1] = sign[1] as u8; e[i + 2] = sign[2] as u8;
                        }
                    }
                    continue;
                }
                if !(8..120).contains(&cx) { continue; } // pier: facade shows
                let (fx, fy) = ((cx as f32 - 8.0) / 112.0, (cy as f32 - 20.0) / 92.0);
                if cx < 11 || cx > 116 || cy < 23 {
                    put(&mut a, w, px, py, [46, 46, 48, 255]);
                    continue;
                }
                let shutter = match kind { 0 => fy < 1.0, 1 => fy < shutter_h, _ => false };
                if shutter {
                    let slat = cy % 6;
                    let v = (92.0 + n * 16.0) * tint * if slat == 0 { 0.55 } else if slat == 1 { 1.2 } else { 1.0 };
                    let graf = vnoise(cx as f32 * 0.06, cy as f32 * 0.06, seed) > 0.72;
                    let col = if graf { [(v * 0.4) as u8, (v * 0.9) as u8, (v * 0.8) as u8] } else { [v as u8, v as u8, (v * 1.02) as u8] };
                    put(&mut a, w, px, py, [col[0], col[1], col[2], 255]);
                    continue;
                }
                let streak = (((fx * 0.8 + fy) - 0.7).abs() < 0.07) as u8 as f32 * 9.0;
                let mut alb = [(8.0 + streak) as u8, (12.0 + streak) as u8, (16.0 + streak * 1.2) as u8, 255];
                let mut em = [0.0f32; 3];
                match kind {
                    2 => {
                        // smashed
                        let shard = (fx + fy < 0.35) || ((1.0 - fx) + fy < 0.2);
                        if !shard { alb = [3, 3, 3, 255]; }
                    }
                    3 => {
                        let shelf = (cy % 18) < 2;
                        let k = (0.6 + 0.4 * (1.0 - fy)) * if shelf { 0.35 } else { 1.0 };
                        em = [warm[0] * k, warm[1] * k, warm[2] * k];
                    }
                    _ => {}
                }
                put(&mut a, w, px, py, alb);
                let i = ((py * w + px) * 4) as usize;
                e[i] = em[0] as u8; e[i + 1] = em[1] as u8; e[i + 2] = em[2] as u8;
            }
        }
    }
    (make_image(w, h, a), make_image(w, h, e))
}

/// Ground decals (alpha blended): 0 stain, 1 puddle, 2 cracks, 3 litter, 4 scorch, 5 tyre-wear strip.
fn decal_tex(seed: u32, kind: u32) -> Image {
    let (w, h) = if kind == 5 { (64u32, 256u32) } else { (256u32, 256u32) };
    let mut d = vec![0u8; (w * h * 4) as usize];
    let mut rng = StdRng::seed_from_u64(seed as u64 * 977 + kind as u64);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let r = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() * 2.0;
            let rad = 1.0 - smooth(0.55, 1.0, r);
            let (col, al): ([u8; 3], f32) = match kind {
                0 => {
                    let n = fbm(u * 5.0, v * 5.0, seed, 5);
                    let fine = 0.7 + 0.3 * vnoise(u * 60.0, v * 60.0, seed + 3);
                    ([(26.0 * fine) as u8, (21.0 * fine) as u8, (17.0 * fine) as u8], smooth(0.42, 0.78, n) * 0.62 * rad)
                }
                1 => {
                    let n = fbm(u * 3.2, v * 3.2, seed, 4);
                    ([7, 8, 10], smooth(0.50, 0.545, n + rad * 0.25 - 0.12) * 0.94)
                }
                4 => {
                    let n = fbm(u * 6.0, v * 6.0, seed, 5);
                    let rr = r + (n - 0.5) * 0.7;
                    ([6, 5, 5], (1.0 - smooth(0.15, 0.85, rr)) * 0.9)
                }
                6 => {
                    // zebra crossing: 9 stripes across u, worn by noise
                    let stripe = ((u * 9.0).fract() < 0.55) as u8 as f32;
                    let edge = smooth(0.0, 0.06, v) * (1.0 - smooth(0.94, 1.0, v));
                    let wear = smooth(0.3, 0.62, fbm(u * 14.0, v * 14.0, seed, 4)) * (0.6 + 0.4 * vnoise(u * 90.0, v * 90.0, seed + 5));
                    ([170, 168, 160], stripe * edge * wear * 0.8)
                }
                8 => {
                    // painted arena ring: solid + dashed inner ring, worn
                    let a = (v - 0.5).atan2(u - 0.5);
                    let dashed = ((a * 14.0 / std::f32::consts::PI).floor() as i32).rem_euclid(2) == 0;
                    let ring = |c: f32, wd: f32| 1.0 - smooth(wd * 0.5, wd * 0.5 + 0.004, (r * 0.5 - c).abs());
                    let wear = smooth(0.25, 0.55, fbm(u * 20.0, v * 20.0, seed, 4));
                    ([210, 170, 30], (ring(0.465, 0.014).max(if dashed { ring(0.41, 0.01) } else { 0.0 })) * wear * 0.85)
                }
                7 => {
                    // asphalt repair patch: lighter, smoother, ragged edge
                    let rr = ((u - 0.5).abs().max((v - 0.5).abs() * 1.3)) * 2.0 + (fbm(u * 18.0, v * 18.0, seed, 3) - 0.5) * 0.12;
                    let n = 0.8 + 0.2 * vnoise(u * 80.0, v * 80.0, seed);
                    ([(46.0 * n) as u8, (46.0 * n) as u8, (49.0 * n) as u8], (1.0 - smooth(0.82, 0.9, rr)) * 0.9)
                }
                9 => {
                    // large asphalt mottling: darker oily/worn zones, soft edges (breaks up the flat road)
                    let n = fbm(u * 3.0, v * 3.0, seed, 5);
                    let fine = 0.8 + 0.2 * vnoise(u * 90.0, v * 90.0, seed + 9);
                    let lightpatch = smooth(0.62, 0.78, fbm(u * 5.0 + 7.0, v * 5.0, seed + 1, 4));
                    let (c, al) = if lightpatch > 0.01 { ([60.0 * fine, 58.0 * fine, 56.0 * fine], lightpatch * 0.35) } else { ([8.0 * fine, 8.0 * fine, 9.0 * fine], smooth(0.35, 0.65, n) * 0.5) };
                    ([c[0] as u8, c[1] as u8, c[2] as u8], al.max(lightpatch * 0.35) * rad)
                }
                10 => {
                    // manhole cover: ringed iron disc with a grid of ribs
                    let cov = r < 0.62;
                    let groove = (r > 0.55 && r < 0.62) || (r > 0.64 && r < 0.67);
                    let rib = ((u * 22.0).fract() < 0.18 || (v * 22.0).fract() < 0.18) as u8 as f32;
                    let wear = 0.7 + 0.5 * fbm(u * 30.0, v * 30.0, seed, 3);
                    let k = if groove { 8.0 } else { (30.0 + rib * 16.0) * wear };
                    ([(k * 1.1) as u8, k as u8, (k * 0.85) as u8], if cov || (r > 0.62 && r < 0.68) { 1.0 } else { 0.0 })
                }
                5 => {
                    let band = 1.0 - smooth(0.0, 0.5, (u - 0.5).abs() * 2.0);
                    let n = fbm(u * 6.0, v * 22.0, seed, 4);
                    ([14, 12, 11], band * smooth(0.25, 0.8, n) * 0.55)
                }
                _ => ([0, 0, 0], 0.0),
            };
            put(&mut d, w, x, y, [col[0], col[1], col[2], (al.clamp(0.0, 1.0) * 255.0) as u8]);
        }
    }
    if kind == 2 {
        for _ in 0..7 {
            let (mut x, mut y) = (rng.random_range(30.0..226.0f32), rng.random_range(30.0..226.0f32));
            let mut ang: f32 = rng.random_range(0.0..std::f32::consts::TAU);
            let len = rng.random_range(60..160);
            for s in 0..len {
                ang += rng.random_range(-0.45..0.45);
                x += ang.cos();
                y += ang.sin();
                if !(2.0..254.0).contains(&x) || !(2.0..254.0).contains(&y) { break; }
                let fade = 1.0 - s as f32 / len as f32;
                for (ox, oy, k) in [(0, 0, 1.0), (1, 0, 0.5), (0, 1, 0.5)] {
                    let (ix, iy) = (x as u32 + ox, y as u32 + oy);
                    put(&mut d, w, ix, iy, [5, 5, 5, ((200.0 * k) * (0.35 + 0.65 * fade)) as u8]);
                }
                if s % 14 == 0 && rng.random_bool(0.6) {
                    // short branch
                    let (mut bx, mut by, mut ba) = (x, y, ang + rng.random_range(-1.2..1.2));
                    for _ in 0..rng.random_range(8..26) {
                        ba += rng.random_range(-0.5..0.5);
                        bx += ba.cos(); by += ba.sin();
                        if !(2.0..254.0).contains(&bx) || !(2.0..254.0).contains(&by) { break; }
                        put(&mut d, w, bx as u32, by as u32, [5, 5, 5, 150]);
                    }
                }
            }
        }
    }
    if kind == 3 {
        let cols: [[u8; 3]; 6] = [[196, 190, 172], [88, 60, 42], [48, 66, 104], [42, 86, 50], [150, 40, 36], [210, 204, 190]];
        for _ in 0..170 {
            let (x, y) = (rng.random_range(8..244u32), rng.random_range(8..244u32));
            let (sw, sh) = (rng.random_range(2..8u32), rng.random_range(2..6u32));
            let c = cols[rng.random_range(0..cols.len())];
            let k = rng.random_range(0.7..1.0f32);
            for yy in 0..sh {
                for xx in 0..sw {
                    put(&mut d, w, x + xx + 1, y + yy + 1, [0, 0, 0, 90]);
                }
            }
            for yy in 0..sh {
                for xx in 0..sw {
                    put(&mut d, w, x + xx, y + yy, [(c[0] as f32 * k) as u8, (c[1] as f32 * k) as u8, (c[2] as f32 * k) as u8, 255]);
                }
            }
        }
    }
    make_image_ex(w, h, d, false, true)
}

/// 64x128 flame sprite: additive teardrop with noisy tongue edges, white-yellow core to deep red edges.
fn flame_tex() -> Image {
    let (w, h) = (64u32, 128u32);
    let mut d = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32 * 2.0 - 1.0, 1.0 - y as f32 / h as f32); // v: 0 bottom .. 1 top
            let width = 0.62 * (1.0 - v).powf(0.7) * smooth(0.0, 0.08, v + 0.02);
            let wob = (vnoise(v * 6.0, 0.0, 9) - 0.5) * 0.45 * v + (vnoise(u * 4.0 + v * 3.0, v * 8.0, 4) - 0.5) * 0.28 * v;
            let dist = ((u - wob).abs() / width.max(0.001)).min(2.0);
            let body = 1.0 - smooth(0.25, 1.0, dist);
            let tip = (1.0 - v).powf(0.55);
            let n = 0.65 + 0.35 * fbm(u * 3.0, v * 7.0, 31, 3);
            let inten = (body * tip * n).clamp(0.0, 1.0);
            let heat = (inten * 1.3).clamp(0.0, 1.0);
            let col = [255.0 * heat.powf(0.45), 255.0 * heat.powf(2.4) * 0.8 + 18.0 * heat, 255.0 * heat.powf(6.0) * 0.5];
            put(&mut d, w, x, y, [col[0] as u8, col[1] as u8, col[2] as u8, 255]);
            // additive: premultiply by intensity
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 { d[i + c] = (d[i + c] as f32 * inten) as u8; }
        }
    }
    make_image_ex(w, h, d, false, true)
}

/// 128x128 soft smoke puff with shaded volume (lit from upper left).
fn smoke_tex() -> Image {
    let (w, h) = (128u32, 128u32);
    let mut d = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let (dx, dy) = (u - 0.5, v - 0.5);
            let r = (dx * dx + dy * dy).sqrt() * 2.0;
            let n = fbm(u * 4.0, v * 4.0, 77, 5);
            let n2 = fbm(u * 9.0 + 3.0, v * 9.0, 78, 3);
            let dens = ((1.0 - r) * 1.5 + (n - 0.5) * 1.15 + (n2 - 0.5) * 0.4).clamp(0.0, 1.0);
            let a = smooth(0.0, 0.7, dens);
            let lit = (0.55 + 0.6 * (-(dx + dy) * 1.4)).clamp(0.2, 1.1) * (0.75 + 0.35 * n);
            let c = (255.0 * lit).min(255.0) as u8;
            put(&mut d, w, x, y, [c, c, c, (a * 255.0) as u8]);
        }
    }
    make_image_ex(w, h, d, false, true)
}

// ---------------------------------------------------------------- meshes

fn bump_hash(n: f32) -> f32 { (n.sin() * 43758.5453).fract().abs() }
fn bump3(x: f32, y: f32, z: f32) -> f32 {
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let (fx, fy, fz) = (x - xi, y - yi, z - zi);
    let h = |a: f32, b: f32, c: f32| bump_hash(xi + a + (yi + b) * 57.0 + (zi + c) * 113.0);
    let l = |a: f32, b: f32, t: f32| a + (b - a) * (t * t * (3.0 - 2.0 * t));
    l(l(l(h(0., 0., 0.), h(1., 0., 0.), fx), l(h(0., 1., 0.), h(1., 1., 0.), fx), fy), l(l(h(0., 0., 1.), h(1., 0., 1.), fx), l(h(0., 1., 1.), h(1., 1., 1.), fx), fy), fz)
}

/// Smooth-shaded displaced blob (rubble heap / garbage bag) with box-mapped metre UVs.
fn blob_mesh(seed: f32, size: Vec3, subdiv: u32, rough: f32, flat_base: bool) -> Mesh {
    let mut m: Mesh = Sphere::new(1.0).mesh().ico(subdiv).unwrap();
    let half = size * 0.5;
    let mut uv = Vec::new();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let d = Vec3::from(*v);
            let n = bump3(d.x * 1.6 + seed, d.y * 1.6, d.z * 1.6) - 0.5
                + 0.5 * (bump3(d.x * 4.0, d.y * 4.0 + seed, d.z * 4.0) - 0.5)
                + 0.08 * (bump3(d.x * 9.0, d.y * 9.0, d.z * 9.0 + seed) - 0.5);
            let mut q = d * (1.0 + n * rough) * half;
            if flat_base { q.y = q.y.max(-half.y * 0.8); }
            uv.push(if d.x.abs() > d.y.abs() && d.x.abs() > d.z.abs() { [q.z, -q.y] } else if d.y.abs() > d.z.abs() { [q.x, q.z] } else { [q.x, -q.y] });
            *v = q.to_array();
        }
    }
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.compute_smooth_normals();
    m.generate_tangents().ok();
    m
}

/// Lofted body along z: stations (z, half-width, y-bottom, y-top), superellipse cross-section (rounded, not boxy).
fn loft(st: &[(f32, f32, f32, f32)], expo: f32) -> Mesh {
    const M: usize = 20;
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut uv: Vec<[f32; 2]> = Vec::new();
    for &(z, hw, yb, yt) in st {
        let (cy, hh) = ((yb + yt) * 0.5, (yt - yb) * 0.5);
        for k in 0..M {
            let t = k as f32 / M as f32 * std::f32::consts::TAU;
            let (c, sn) = (t.cos(), t.sin());
            let x = hw * c.signum() * c.abs().powf(2.0 / expo);
            let y = hh * sn.signum() * sn.abs().powf(2.0 / expo);
            pos.push([x, cy + y, z]);
            uv.push([x, z]);
        }
    }
    let mut idx: Vec<u32> = Vec::new();
    for i in 0..st.len() - 1 {
        for k in 0..M {
            let (a, b, c, d) = ((i * M + k) as u32, (i * M + (k + 1) % M) as u32, ((i + 1) * M + k) as u32, ((i + 1) * M + (k + 1) % M) as u32);
            idx.extend([a, c, b, b, c, d]);
        }
    }
    // end caps (fan around station centre)
    for (si, flip) in [(0usize, true), (st.len() - 1, false)] {
        let (z, _, yb, yt) = st[si];
        let ci = pos.len() as u32;
        pos.push([0.0, (yb + yt) * 0.5, z]);
        uv.push([0.0, z]);
        for k in 0..M {
            let (a, b) = ((si * M + k) as u32, (si * M + (k + 1) % M) as u32);
            if flip { idx.extend([ci, b, a]); } else { idx.extend([ci, a, b]); }
        }
    }
    let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_indices(bevy::mesh::Indices::U32(idx));
    m.compute_smooth_normals();
    m
}

/// Car with a rounded lofted shell (hood/trunk slopes, tapered greenhouse), glass, wheels with arches, lights.
/// `style`: 0 intact, 1 burnt-out (no glass, charred), 2 rusty. `tilt` rolls the car (PI = overturned).
#[allow(clippy::too_many_arguments)]
fn car2(c: &mut Commands, meshes: &mut Assets<Mesh>, pm: &crate::render::props::PropMats, body: &Handle<StandardMaterial>, tail: &Handle<StandardMaterial>, pos: Vec3, yaw: f32, tilt: f32, variant: usize, missing_wheel: bool) {
    use crate::render::mats::metric_cuboid as cb;
    let flipped = tilt.abs() > 1.5;
    let root_pos = if flipped { pos + Vec3::Y * 1.45 } else { pos };
    let root = c.spawn((Transform::from_translation(root_pos).with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_z(tilt)), Visibility::default(), LevelEntity)).id();
    let len = [4.5f32, 4.9, 5.2][variant % 3];
    let mut part = |c: &mut Commands, mesh: Mesh, mat: &Handle<StandardMaterial>, t: Transform| {
        c.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat.clone()), t, ChildOf(root)));
    };
    let zf = len * 0.5;
    let z = |s: f32| zf - s * len;
    let (hood_s, cab_s0, cab_s1, roof) = match variant { 1 => (0.14f32, 0.17f32, 0.97f32, 1.72f32), 2 => (0.27, 0.30, 0.56, 1.5), _ => (0.28, 0.31, 0.70, 1.48) };
    // lower shell: nose, sloped hood, beltline, trunk deck, tail
    let trunk_top = if variant == 2 { 0.95 } else { 1.0 };
    let shell = [
        (z(0.0), 0.42, 0.44, 0.62), (z(0.02), 0.80, 0.34, 0.76), (z(0.07), 0.96, 0.30, 0.86), (z(hood_s), 1.0, 0.30, 0.96),
        (z(0.5), 1.0, 0.30, 0.97), (z(0.9), 1.0, 0.30, trunk_top), (z(0.975), 0.86, 0.32, trunk_top - 0.08), (z(1.0), 0.45, 0.42, 0.7),
    ].map(|(zz, w, yb, yt)| (zz, w * 0.93, yb, yt));
    part(c, loft(&shell, 3.2), body, Transform::IDENTITY);
    // greenhouse: glass, tapered with raked windscreen / rear window; roof skin in body colour
    let rk = if variant == 1 { 0.04 } else { 0.1 };
    let cab = [
        (z(cab_s0), 0.88, 0.94, 0.98), (z(cab_s0 + rk), 0.82, 0.94, roof - 0.06), (z(cab_s1 - rk * 0.9), 0.82, 0.94, roof - 0.06), (z(cab_s1), 0.88, 0.94, 0.98),
    ].map(|(zz, w, yb, yt)| (zz, w * 0.93, yb, yt));
    part(c, loft(&cab, 3.6), &pm.glass, Transform::IDENTITY);
    let roof_l = [(z(cab_s0 + rk * 0.9), 0.78, roof - 0.12, roof + 0.015), (z(cab_s0 + rk * 1.6), 0.8, roof - 0.12, roof + 0.03), (z(cab_s1 - rk * 1.4), 0.8, roof - 0.12, roof + 0.03), (z(cab_s1 - rk * 0.8), 0.78, roof - 0.12, roof + 0.015)]
        .map(|(zz, w, yb, yt)| (zz, w * 0.93, yb, yt));
    part(c, loft(&roof_l, 4.0), body, Transform::IDENTITY);
    // pillars (A/B/C) so the glass reads as separate windows
    let zc = (z(cab_s0) + z(cab_s1)) * 0.5;
    for sx in [-0.77f32, 0.77] {
        part(c, cb(Vec3::new(0.06, roof - 0.95, 0.08)), body, Transform::from_xyz(sx, (roof + 0.95) * 0.5, zc));
    }
    if variant == 2 {
        for sx in [-0.9f32, 0.9] { part(c, cb(Vec3::new(0.07, 0.38, 2.1)), body, Transform::from_xyz(sx, 1.12, -1.5)); }
        part(c, cb(Vec3::new(1.8, 0.38, 0.07)), body, Transform::from_xyz(0.0, 1.12, -2.55));
        part(c, cb(Vec3::new(1.7, 0.06, 2.0)), &pm.tyre, Transform::from_xyz(0.0, 0.96, -1.5));
    }
    // bumpers, grille, lights, plates
    for sz in [len * 0.5 + 0.02, -len * 0.5 - 0.02] { part(c, cb(Vec3::new(1.9, 0.14, 0.16)), &pm.trim, Transform::from_xyz(0.0, 0.42, sz)); }
    part(c, cb(Vec3::new(1.0, 0.18, 0.04)), &pm.tyre, Transform::from_xyz(0.0, 0.64, len * 0.5 - 0.02));
    for sx in [-0.68f32, 0.68] {
        part(c, cb(Vec3::new(0.34, 0.11, 0.05)), &pm.lamp, Transform::from_xyz(sx, 0.7, len * 0.5 - 0.06).with_rotation(Quat::from_rotation_y(-sx.signum() * 0.2)));
        part(c, cb(Vec3::new(0.3, 0.1, 0.05)), tail, Transform::from_xyz(sx, 0.78, -len * 0.5 + 0.04));
    }
    // wheels: tyre + hub
    for (k, (wx, wz)) in [(-0.93f32, len * 0.31), (0.93, len * 0.31), (-0.93, -len * 0.31), (0.93, -len * 0.31)].into_iter().enumerate() {
        if missing_wheel && k == 3 { continue; }
        let rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        part(c, Cylinder::new(0.36, 0.26).into(), &pm.tyre, Transform::from_xyz(wx, 0.36, wz).with_rotation(rot));
        part(c, Cylinder::new(0.2, 0.27).into(), &pm.trim, Transform::from_xyz(wx + wx.signum() * 0.01, 0.36, wz).with_rotation(rot));
    }
    let (sn, cs) = (yaw.sin().abs(), yaw.cos().abs());
    c.spawn((Transform::from_translation(pos + Vec3::Y * 0.9), Solid { half: Vec3::new((1.9 * cs + len * sn) * 0.5, 0.9, (1.9 * sn + len * cs) * 0.5) }, LevelEntity));
}

// ---------------------------------------------------------------- fx components & systems

#[derive(Component)] struct Billboard { spin: f32 }
#[derive(Component)] struct Fire { seed: f32, base: f32 }
#[derive(Component)] struct FlameQuad { phase: f32, w: f32, h: f32, ox: f32, oz: f32 }
#[derive(Component)]
struct SmokePuff { origin: Vec3, phase: f32, size: f32, rise: f32, wind: Vec3, life: f32, peak: f32, mat: Handle<StandardMaterial> }

fn billboards(
    cams: Query<(&GlobalTransform, &Camera), (With<Camera3d>, Without<NoPostFx>)>,
    mut q: Query<(&mut Transform, &Billboard), Without<SmokePuff>>,
) {
    let Some((g, _)) = cams.iter().filter(|(_, c)| c.is_active).max_by_key(|(_, c)| c.order) else { return };
    let rot = g.rotation();
    for (mut t, b) in &mut q { t.rotation = rot * Quat::from_rotation_z(b.spin); }
}

fn flicker_fires(
    time: Res<Time>,
    mut lights: Query<(&Fire, &mut PointLight)>,
    mut flames: Query<(&FlameQuad, &mut Transform)>,
) {
    let t = time.elapsed_secs();
    for (f, mut l) in &mut lights {
        let n = vnoise(t * 7.0 + f.seed * 13.0, f.seed, 5) * 0.55 + vnoise(t * 19.0 + f.seed, 3.0, 8) * 0.3 + 0.15 * (t * 33.0 + f.seed * 9.0).sin().abs();
        l.intensity = f.base * (0.45 + 0.9 * n);
        l.color = Color::srgb(1.0, 0.42 + 0.14 * n, 0.12 + 0.05 * n);
    }
    for (q, mut tf) in &mut flames {
        let s = 1.0 + 0.16 * (t * (9.0 + q.phase * 3.0) + q.phase * 6.0).sin() + 0.1 * (t * 21.0 + q.phase * 2.0).sin();
        let wv = 1.0 + 0.12 * (t * 13.0 + q.phase * 4.0).sin();
        tf.scale = Vec3::new(q.w * wv, q.h * s, 1.0);
        tf.translation.y = q.h * s * 0.5;
        tf.translation.x = q.ox + 0.06 * q.w * (t * 5.0 + q.phase * 9.0).sin();
        tf.translation.z = q.oz;
    }
}

fn smoke_puffs(
    time: Res<Time>,
    cams: Query<(&GlobalTransform, &Camera), (With<Camera3d>, Without<NoPostFx>)>,
    mut q: Query<(&mut Transform, &SmokePuff, &Billboard)>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let Some((g, _)) = cams.iter().filter(|(_, c)| c.is_active).max_by_key(|(_, c)| c.order) else { return };
    let rot = g.rotation();
    let t = time.elapsed_secs();
    for (mut tf, p, b) in &mut q {
        let f = (t / p.life + p.phase).fract();
        let age = f * p.life;
        tf.translation = p.origin + p.wind * age + Vec3::Y * (p.rise * age);
        tf.rotation = rot * Quat::from_rotation_z(b.spin + t * 0.04);
        tf.scale = Vec3::splat(p.size * (0.3 + f * 1.9));
        let a = p.peak * smooth(0.0, 0.08, f) * (1.0 - f).powf(0.9);
        if let Some(mut m) = mats.get_mut(&p.mat) {
            let hot = (1.0 - smooth(0.0, 0.35, f)).powi(2);
            let c = Vec3::new(0.035, 0.034, 0.037).lerp(Vec3::new(0.5, 0.2, 0.07), hot * 0.5).lerp(Vec3::new(0.2, 0.19, 0.2), smooth(0.5, 1.0, f) * 0.6);
            let want = Color::srgba(c.x, c.y, c.z, a);
            if m.base_color != want { m.base_color = want; }
        }
    }
}

struct Fx {
    quad: Handle<Mesh>,
    flame: [Handle<StandardMaterial>; 3],
    halo: Handle<StandardMaterial>,
    smoke_tex: Handle<Image>,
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
    fn cube_ns(&mut self, mat: &Handle<StandardMaterial>, pos: Vec3, size: Vec3, rot: Quat) {
        self.commands.spawn((
            Mesh3d(self.meshes.add(crate::render::mats::metric_cuboid(size))),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(pos).with_rotation(rot),
            NotShadowCaster,
            LevelEntity,
        ));
    }
    /// Fire: flickering light + billboard flame tongues. `s` ~ 1.0 for a barrel fire, 4+ for a burning storey.
    fn fire(&mut self, fx: &Fx, pos: Vec3, s: f32, rng: &mut StdRng, light: bool) {
        let seed = rng.random_range(0.0..50.0f32);
        let mut e = self.commands.spawn((Transform::from_translation(pos), Visibility::default(), LevelEntity));
        if light {
            e.insert((Fire { seed, base: 1_400_000.0 * s * s.sqrt() }, PointLight { color: Color::srgb(1.0, 0.5, 0.15), intensity: 1_400_000.0 * s, range: 16.0 + 8.0 * s, shadow_maps_enabled: false, ..default() }));
        }
        let id = e.id();
        // layered flames: 5 tongues (back to front, varying size/lean) + 2 white-hot core quads + soft additive halo
        for k in 0..7 {
            let f = k as f32;
            let core = k >= 5;
            let (w, h) = if core { (0.7 - (f - 5.0) * 0.15, 1.5 + (f - 5.0) * 0.4) } else { (2.1 - f * 0.2, 2.4 + f * 0.55) };
            self.commands.spawn((
                Mesh3d(fx.quad.clone()),
                MeshMaterial3d(fx.flame[if core { 2 } else { (k % 2) as usize }].clone()),
                Transform::from_xyz(0.0, 0.5 * s, 0.0),
                Billboard { spin: (f - 3.0) * 0.1 },
                FlameQuad { phase: seed + f * 1.37, w: w * s, h: h * s, ox: (f * 2.4).sin() * 0.45 * s, oz: (f * 1.7).cos() * 0.45 * s },
                NotShadowCaster,
                ChildOf(id),
            ));
        }
        self.commands.spawn((
            Mesh3d(fx.quad.clone()),
            MeshMaterial3d(fx.halo.clone()),
            Transform::from_xyz(0.0, 1.0 * s, 0.0).with_scale(Vec3::splat(3.6 * s)),
            Billboard { spin: 0.0 },
            NotShadowCaster,
            ChildOf(id),
        ));
    }
    fn smoke(&mut self, mats: &mut Assets<StandardMaterial>, fx: &Fx, origin: Vec3, n: usize, size: f32, rise: f32, peak: f32, rng: &mut StdRng) {
        let wind = Vec3::new(2.2, 0.0, 0.9);
        let life = 24.0f32;
        for k in 0..n {
            let mat = mats.add(StandardMaterial {
                base_color: Color::srgba(0.1, 0.1, 0.1, 0.0),
                base_color_texture: Some(fx.smoke_tex.clone()),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                cull_mode: None,
                ..default()
            });
            self.commands.spawn((
                Mesh3d(fx.quad.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(origin),
                Billboard { spin: rng.random_range(0.0..std::f32::consts::TAU) },
                SmokePuff { origin, phase: (k as f32 + rng.random_range(0.0..0.6)) / n as f32, size: size * rng.random_range(0.8..1.2), rise, wind, life, peak, mat },
                NotShadowCaster,
                LevelEntity,
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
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
    let tau = std::f32::consts::TAU;
    let pi = std::f32::consts::PI;

    // ---- light / fog (sky + IBL come from the HDRI in render/sky.rs) ----
    b.commands.spawn((
        DirectionalLight { illuminance: 30_000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(-120.0, 90.0, 80.0).looking_at(Vec3::ZERO, Vec3::Y),
        VolumetricLight,
        LevelEntity,
    ));
    // upper warm haze (sun shafts) + low cold ground fog hugging the streets
    b.commands.spawn((
        FogVolume { fog_color: Color::srgb(0.75, 0.58, 0.5), density_factor: 0.0032, absorption: 0.04, scattering: 0.35, ..default() },
        Transform::from_scale(Vec3::new(HALF * 2.2, 140.0, HALF * 2.2)).with_translation(Vec3::new(0.0, 60.0, 0.0)),
        LevelEntity,
    ));
    b.commands.spawn((
        FogVolume { fog_color: Color::srgb(0.55, 0.6, 0.7), density_factor: 0.012, absorption: 0.02, scattering: 0.5, ..default() },
        Transform::from_scale(Vec3::new(HALF * 2.2, 9.0, HALF * 2.2)).with_translation(Vec3::new(0.0, 4.0, 0.0)),
        LevelEntity,
    ));

    // ---- fx assets ----
    let flame_t = images.add(flame_tex());
    let mk_flame = |mats: &mut Assets<StandardMaterial>, g: f32| mats.add(StandardMaterial {
        base_color: Color::linear_rgb(2.6 * g, 2.2 * g, 1.9 * g),
        base_color_texture: Some(flame_t.clone()),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    let smoke_t = images.add(smoke_tex());
    let fx = Fx {
        quad: b.meshes.add(Rectangle::new(1.0, 1.0)),
        flame: [mk_flame(&mut mats, 1.0), mk_flame(&mut mats, 0.7), mk_flame(&mut mats, 1.6)],
        halo: mats.add(StandardMaterial {
            base_color: Color::linear_rgba(1.1, 0.34, 0.07, 1.0),
            base_color_texture: Some(smoke_t.clone()),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            cull_mode: None,
            ..default()
        }),
        smoke_tex: smoke_t,
    };

    // ---- materials ----
    let tp = |s: &AssetServer, n: &str, tile: f32, tint: Color, rough: f32| crate::render::mats::tex_pbr(s, "city", n, Vec2::splat(1.0 / tile), tint, rough, 0.0);
    let ground = mats.add({
        let mut g = tp(&server, "asphalt_cracked2", 1.0, Color::srgb(0.3, 0.3, 0.33), 1.0);
        g.uv_transform = Affine2::from_scale(Vec2::splat(HALF * 4.0 / 6.0));
        g.perceptual_roughness = 0.7; // damp asphalt: sky/neon reflections in the roughness-map lows
        g
    });
    let concrete = mats.add(tp(&server, "concrete_facade", 4.0, Color::srgb(0.7, 0.68, 0.64), 1.0));
    let sidewalk = mats.add(tp(&server, "sidewalk_slabs", 3.0, Color::srgb(0.8, 0.88, 1.0), 1.0));
    // facade variants: 4 textures x 3 tints, each with its own UV offset so neighbouring towers never line up
    let mut facades: Vec<Handle<StandardMaterial>> = Vec::new();
    for (name, tile, rough, tints) in [
        ("facade_precast", 4.0f32, 1.0f32, [(0.8, 0.78, 0.76), (0.62, 0.6, 0.6), (0.9, 0.84, 0.76)]),
        ("brick_worn", 3.0, 1.0, [(0.85, 0.72, 0.66), (0.66, 0.58, 0.55), (0.78, 0.68, 0.6)]),
        ("metal_panel_facade", 4.0, 0.7, [(0.6, 0.64, 0.7), (0.45, 0.5, 0.56), (0.55, 0.58, 0.6)]),
        ("facade_plaster", 4.0, 1.0, [(0.62, 0.6, 0.58), (0.5, 0.52, 0.56), (0.72, 0.66, 0.6)]),
    ] {
        for (r, g, bl) in tints {
            let mut m = tp(&server, name, tile, Color::srgb(r, g, bl), rough);
            m.uv_transform = Affine2::from_scale_angle_translation(Vec2::splat(1.0 / tile), 0.0, Vec2::new(rng.random_range(0.0..1.0), rng.random_range(0.0..1.0)));
            facades.push(mats.add(m));
        }
    }
    let window_mats: Vec<Handle<StandardMaterial>> = (0..8)
        .map(|k| {
            let (alb, emi) = window_overlay(&mut rng, 100 + k);
            mats.add(StandardMaterial {
                base_color_texture: Some(images.add(alb)),
                emissive_texture: Some(images.add(emi)),
                emissive: crate::render::mats::glow(2.6, 2.6, 2.6),
                alpha_mode: AlphaMode::Mask(0.5),
                uv_transform: Affine2::from_scale_angle_translation(Vec2::new(1.0 / 24.0, 1.0 / 28.8), 0.0, Vec2::new(k as f32 * 0.137, k as f32 * 0.291)),
                perceptual_roughness: 0.14,
                reflectance: 0.7,
                ..default()
            })
        })
        .collect();
    let store_mats: Vec<Handle<StandardMaterial>> = (0..4)
        .map(|k| {
            let (alb, emi) = storefront_overlay(&mut rng, 200 + k);
            mats.add(StandardMaterial {
                base_color_texture: Some(images.add(alb)),
                emissive_texture: Some(images.add(emi)),
                emissive: crate::render::mats::glow(2.4, 2.4, 2.4),
                alpha_mode: AlphaMode::Mask(0.5),
                uv_transform: Affine2::from_scale_angle_translation(Vec2::new(1.0 / 8.0, 1.0 / 4.5), 0.0, Vec2::new(k as f32 * 0.31, 0.5)),
                perceptual_roughness: 0.3,
                reflectance: 0.6,
                ..default()
            })
        })
        .collect();
    let pm = crate::render::props::PropMats::new(&mut mats);
    let lamp_pole = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.11, 0.12), metallic: 0.8, perceptual_roughness: 0.5, ..default() });
    let dumpster_m = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.2, 0.12), metallic: 0.4, perceptual_roughness: 0.62, ..default() });
    let rubble = mats.add(tp(&server, "concrete_facade", 2.5, Color::srgb(0.42, 0.40, 0.38), 1.0));
    let slab_m = mats.add(tp(&server, "concrete_facade", 3.0, Color::srgb(0.55, 0.53, 0.5), 1.0));
    let line = mats.add(StandardMaterial { base_color: Color::srgb(0.7, 0.55, 0.08), perceptual_roughness: 0.75, ..default() });
    let rust = mats.add(tp(&server, "rusty_steel_beam", 2.0, Color::srgb(0.7, 0.45, 0.32), 0.7));
    let rebar_m = mats.add(StandardMaterial { base_color: Color::srgb(0.28, 0.14, 0.08), metallic: 0.85, perceptual_roughness: 0.6, ..default() });
    let carcols: Vec<Handle<StandardMaterial>> = [(0.35, 0.08, 0.06), (0.14, 0.2, 0.28), (0.26, 0.28, 0.2), (0.08, 0.08, 0.09), (0.4, 0.34, 0.24), (0.55, 0.52, 0.5), (0.08, 0.22, 0.2), (0.3, 0.18, 0.05), (0.32, 0.15, 0.08), (0.28, 0.2, 0.14)]
        .iter()
        .map(|&(r, g, bl)| mats.add(StandardMaterial { base_color: Color::srgb(r, g, bl), metallic: 0.3, perceptual_roughness: 0.4, reflectance: 0.4, clearcoat: 0.45, clearcoat_perceptual_roughness: 0.25, ..default() }))
        .collect();
    let tail_m = mats.add(StandardMaterial { base_color: Color::srgb(0.3, 0.02, 0.02), emissive: crate::render::mats::glow(0.6, 0.0, 0.0), ..default() });
    let burnt = mats.add(StandardMaterial { base_color: Color::srgb(0.045, 0.04, 0.04), metallic: 0.3, perceptual_roughness: 0.85, ..default() });
    let glass = mats.add(StandardMaterial { base_color: Color::srgb(0.05, 0.07, 0.09), metallic: 0.3, perceptual_roughness: 0.15, ..default() });
    let skyline = mats.add(StandardMaterial { base_color: Color::srgb(0.30, 0.31, 0.36), unlit: true, fog_enabled: true, ..default() });
    let void_m = mats.add(StandardMaterial { base_color: Color::srgb(0.008, 0.008, 0.01), perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
    let cornice_m = mats.add(tp(&server, "concrete_facade", 3.0, Color::srgb(0.32, 0.31, 0.3), 1.0));
    let tank_m = mats.add(StandardMaterial { base_color: Color::srgb(0.22, 0.14, 0.09), perceptual_roughness: 0.9, ..default() });
    let ac_m = mats.add(StandardMaterial { base_color: Color::srgb(0.38, 0.4, 0.4), metallic: 0.6, perceptual_roughness: 0.55, ..default() });
    let red_m = mats.add(StandardMaterial { base_color: Color::srgb(0.5, 0.0, 0.0), emissive: crate::render::mats::glow(14.0, 0.3, 0.2), ..default() });
    let bag_m = mats.add(StandardMaterial { base_color: Color::srgb(0.02, 0.022, 0.025), perceptual_roughness: 0.28, reflectance: 0.6, clearcoat: 0.4, clearcoat_perceptual_roughness: 0.2, ..default() });
    let bag_m2 = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.16, 0.2), perceptual_roughness: 0.3, reflectance: 0.6, ..default() });
    let cardboard = mats.add(StandardMaterial { base_color: Color::srgb(0.32, 0.22, 0.12), perceptual_roughness: 0.95, ..default() });
    let tyre_m = mats.add(StandardMaterial { base_color: Color::srgb(0.02, 0.02, 0.02), perceptual_roughness: 0.9, ..default() });
    let cone_m = mats.add(StandardMaterial { base_color: Color::srgb(0.8, 0.22, 0.03), perceptual_roughness: 0.5, ..default() });
    let barrel_m = mats.add(StandardMaterial { base_color: Color::srgb(0.3, 0.1, 0.05), metallic: 0.7, perceptual_roughness: 0.55, ..default() });
    let barrel_blue = mats.add(StandardMaterial { base_color: Color::srgb(0.06, 0.14, 0.3), metallic: 0.5, perceptual_roughness: 0.5, ..default() });
    let sign_t = images.add(sign_tex());
    let neons: Vec<Handle<StandardMaterial>> = [(1.0, 0.1, 0.6), (0.1, 1.0, 0.9), (1.0, 0.75, 0.1), (0.4, 1.0, 0.2)]
        .iter()
        .map(|&(r, g, bl)| {
            mats.add(StandardMaterial {
                base_color: Color::srgb(r * 0.3, g * 0.3, bl * 0.3),
                emissive: crate::render::mats::glow(r * 4.5, g * 4.5, bl * 4.5),
                emissive_texture: Some(sign_t.clone()),
                uv_transform: Affine2::from_scale(Vec2::splat(0.5)),
                ..default()
            })
        })
        .collect();
    let neon_cols = [Color::srgb(1.0, 0.15, 0.6), Color::srgb(0.1, 1.0, 0.9), Color::srgb(1.0, 0.75, 0.1), Color::srgb(0.4, 1.0, 0.2)];
    let rad_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.3, 1.0, 0.2),
        emissive: crate::render::mats::glow(0.6, 4.0, 0.3),
        perceptual_roughness: 0.3,
        ..default()
    });
    let tanker_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.5, 0.5, 0.46), metallic: 0.8, perceptual_roughness: 0.4, ..default() });
    let cheese_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.75, 0.1),
        emissive: crate::render::mats::glow(1.2, 0.7, 0.05),
        perceptual_roughness: 0.5,
        ..default()
    });
    // decal materials
    let decal_mat = |mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>, kind: u32, rough: f32, bias: f32| {
        mats.add(StandardMaterial {
            base_color_texture: Some(images.add(decal_tex(11 + kind * 7, kind))),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: rough,
            reflectance: if kind == 1 { 0.9 } else { 0.4 },
            depth_bias: bias,
            ..default()
        })
    };
    let dm_stain = decal_mat(&mut mats, &mut images, 0, 0.95, 0.0);
    let dm_puddle = decal_mat(&mut mats, &mut images, 1, 0.035, 3.0);
    let dm_crack = decal_mat(&mut mats, &mut images, 2, 0.9, 1.0);
    let dm_litter = decal_mat(&mut mats, &mut images, 3, 0.85, 4.0);
    let dm_scorch = decal_mat(&mut mats, &mut images, 4, 0.9, 2.0);
    let dm_wear = decal_mat(&mut mats, &mut images, 5, 0.8, -1.0);
    let dm_zebra = decal_mat(&mut mats, &mut images, 6, 0.7, 5.0);
    let dm_ring = decal_mat(&mut mats, &mut images, 8, 0.7, 6.0);
    let dm_patch = decal_mat(&mut mats, &mut images, 7, 0.6, 1.5);
    let dm_mottle = decal_mat(&mut mats, &mut images, 9, 0.55, -2.0);
    let dm_manhole = mats.add(StandardMaterial {
        base_color_texture: Some(images.add(decal_tex(97, 10))),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 0.45,
        metallic: 0.6,
        depth_bias: 7.0,
        ..default()
    });
    let decal_plane = b.meshes.add(Plane3d::default().mesh().size(1.0, 1.0));

    // ---- ground ----
    let ground_mesh = b.meshes.add(Plane3d::default().mesh().size(HALF * 4.0, HALF * 4.0));
    b.commands.spawn((Mesh3d(ground_mesh), MeshMaterial3d(ground), Transform::default(), NotShadowCaster, LevelEntity));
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

    // ---- lane markings along avenues (broken, worn) ----
    for k in -GRID..GRID {
        let c = (k as f32 + 0.5) * PITCH;
        let mut t = -HALF + 6.0;
        while t < HALF - 6.0 {
            if rng.random_bool(0.82) {
                let len = rng.random_range(2.6..4.0);
                b.cube(&line, Vec3::new(c, 0.03, t), Vec3::new(0.35, 0.05, len), Quat::IDENTITY, false);
                b.cube(&line, Vec3::new(t, 0.03, c), Vec3::new(len, 0.05, 0.35), Quat::IDENTITY, false);
            }
            t += 10.0;
        }
        // tyre-wear strips along each lane
        for off in [-3.0f32, 3.0] {
            b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_wear.clone()), Transform::from_xyz(c + off, 0.005, 0.0).with_scale(Vec3::new(2.4, 1.0, HALF * 2.0)), NotShadowCaster, LevelEntity));
            b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_wear.clone()), Transform::from_xyz(0.0, 0.0052, c + off).with_rotation(Quat::from_rotation_y(pi * 0.5)).with_scale(Vec3::new(2.4, 1.0, HALF * 2.0)), NotShadowCaster, LevelEntity));
        }
    }

    // zebra crossings on all four arms of every intersection
    for ki in -GRID..GRID {
        for kj in -GRID..GRID {
            let (cx, cz) = ((ki as f32 + 0.5) * PITCH, (kj as f32 + 0.5) * PITCH);
            if (cx * cx + cz * cz).sqrt() < ARENA_R + 14.0 { continue; }
            for (dx, dz, yaw) in [(0.0f32, 12.5f32, 0.0f32), (0.0, -12.5, 0.0), (12.5, 0.0, pi * 0.5), (-12.5, 0.0, pi * 0.5)] {
                if rng.random_bool(0.85) {
                    b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_zebra.clone()),
                        Transform::from_xyz(cx + dx, 0.016, cz + dz).with_rotation(Quat::from_rotation_y(yaw)).with_scale(Vec3::new(18.0, 1.0, 4.0)), NotShadowCaster, LevelEntity));
                }
            }
        }
    }
    for _ in 0..40 {
        let k = rng.random_range(-GRID..GRID) as f32 + 0.5;
        let t = rng.random_range(-HALF + 15.0..HALF - 15.0);
        let off = rng.random_range(-7.0..7.0);
        let p = if rng.random_bool(0.5) { Vec3::new(k * PITCH + off, 0.014, t) } else { Vec3::new(t, 0.014, k * PITCH + off) };
        if p.xz().length() < ARENA_R + 6.0 { continue; }
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_patch.clone()), Transform::from_translation(p).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..tau))).with_scale(Vec3::new(rng.random_range(2.0..7.0), 1.0, rng.random_range(1.5..4.0))), NotShadowCaster, LevelEntity));
    }

    // ---- skyscrapers ----
    let mut towers: Vec<(Vec3, Vec3)> = Vec::new();
    let mut fires: Vec<(Vec3, f32)> = Vec::new(); // (pos, scale) tower fires needing smoke
    for i in -GRID..=GRID {
        for j in -GRID..=GRID {
            if i == 0 && j == 0 {
                continue; // plaza
            }
            let (cx, cz) = (i as f32 * PITCH, j as f32 * PITCH);
            if i == 0 && j == -1 {
                continue; // cheese factory tower built separately
            }
            // sidewalk pad with raised kerb
            b.cube(&sidewalk, Vec3::new(cx, 0.15, cz), Vec3::new(PITCH - 22.0 + 4.0, 0.3, PITCH - 22.0 + 4.0), Quat::IDENTITY, false);
            let w = rng.random_range(32.0..44.0);
            let d = rng.random_range(32.0..44.0);
            let hr: f32 = rng.random();
            let h = if hr < 0.22 { rng.random_range(26.0..50.0) } else if hr < 0.78 { rng.random_range(50.0..115.0) } else { rng.random_range(115.0..190.0) };
            let mat = facades[rng.random_range(0..facades.len())].clone();
            let damaged = rng.random_bool(0.5);
            let lean = !damaged && rng.random_bool(0.1);
            let rot = if lean { Quat::from_rotation_z(rng.random_range(-0.05..0.05)) } else { Quat::IDENTITY };
            b.cube(&mat, Vec3::new(cx, h * 0.5, cz), Vec3::new(w, h, d), rot, true);
            // window skin: slightly proud of the facade, above the storefront band
            let wm = window_mats[rng.random_range(0..window_mats.len())].clone();
            let skin_h = h - 4.5;
            b.cube_ns(&wm, Vec3::new(cx, 4.5 + skin_h * 0.5, cz), Vec3::new(w + 0.3, skin_h, d + 0.3), rot);
            // storefront skin (ground floor, 4.5 m)
            let sm = store_mats[rng.random_range(0..store_mats.len())].clone();
            b.cube_ns(&sm, Vec3::new(cx, 2.25, cz), Vec3::new(w + 0.5, 4.5, d + 0.5), Quat::IDENTITY);
            // cornice / parapet
            b.cube(&cornice_m, Vec3::new(cx, h - 0.6, cz), Vec3::new(w + 1.2, 1.4, d + 1.2), rot, false);
            towers.push((Vec3::new(cx, h, cz), Vec3::new(w, h, d)));
            let mut roof_y = h;
            let mut roof_w = (w, d);
            // setback tier
            if h > 45.0 && rng.random_bool(0.55) {
                let (tw, td, th) = (w * rng.random_range(0.55..0.75), d * rng.random_range(0.55..0.75), rng.random_range(12.0..38.0));
                let off = Vec3::new(rng.random_range(-3.0..3.0), 0.0, rng.random_range(-3.0..3.0));
                let tm = facades[rng.random_range(0..facades.len())].clone();
                b.cube(&tm, Vec3::new(cx, h + th * 0.5, cz) + off, Vec3::new(tw, th, td), Quat::IDENTITY, false);
                let wm2 = window_mats[rng.random_range(0..window_mats.len())].clone();
                b.cube_ns(&wm2, Vec3::new(cx, h + th * 0.5, cz) + off, Vec3::new(tw + 0.3, th - 1.0, td + 0.3), Quat::IDENTITY);
                b.cube(&cornice_m, Vec3::new(cx, h + th - 0.5, cz) + off, Vec3::new(tw + 1.0, 1.2, td + 1.0), Quat::IDENTITY, false);
                roof_y = h + th;
                roof_w = (tw, td);
                if rng.random_bool(0.4) {
                    // spire / mast
                    let mh = rng.random_range(10.0..26.0);
                    let mast = b.meshes.add(Cylinder::new(0.18, mh));
                    b.commands.spawn((Mesh3d(mast), MeshMaterial3d(lamp_pole.clone()), Transform::from_translation(Vec3::new(cx + off.x, roof_y + mh * 0.5, cz + off.z)), LevelEntity));
                    b.commands.spawn((Mesh3d(b.meshes.add(Sphere::new(0.5))), MeshMaterial3d(red_m.clone()), Transform::from_translation(Vec3::new(cx + off.x, roof_y + mh, cz + off.z)), NotShadowCaster, LevelEntity));
                }
            }
            // rooftop clutter: AC units, water tank
            for _ in 0..rng.random_range(2..6) {
                let (ax, az) = (rng.random_range(-roof_w.0 * 0.4..roof_w.0 * 0.4), rng.random_range(-roof_w.1 * 0.4..roof_w.1 * 0.4));
                let s = Vec3::new(rng.random_range(2.0..5.0), rng.random_range(1.2..2.6), rng.random_range(2.0..4.0));
                b.cube(&ac_m, Vec3::new(cx + ax, roof_y + s.y * 0.5, cz + az), s, Quat::from_rotation_y(rng.random_range(0.0..3.0)), false);
            }
            if rng.random_bool(0.35) {
                let (ax, az) = (rng.random_range(-roof_w.0 * 0.3..roof_w.0 * 0.3), rng.random_range(-roof_w.1 * 0.3..roof_w.1 * 0.3));
                b.commands.spawn((Mesh3d(b.meshes.add(Cylinder::new(2.2, 3.6))), MeshMaterial3d(tank_m.clone()), Transform::from_translation(Vec3::new(cx + ax, roof_y + 4.8, cz + az)), LevelEntity));
                b.commands.spawn((Mesh3d(b.meshes.add(Cone { radius: 2.4, height: 1.2 })), MeshMaterial3d(tank_m.clone()), Transform::from_translation(Vec3::new(cx + ax, roof_y + 7.2, cz + az)), LevelEntity));
                for (lx, lz) in [(-1.6f32, -1.6f32), (1.6, -1.6), (-1.6, 1.6), (1.6, 1.6)] {
                    b.cube(&rebar_m, Vec3::new(cx + ax + lx, roof_y + 1.5, cz + az + lz), Vec3::new(0.2, 3.0, 0.2), Quat::IDENTITY, false);
                }
            }
            // broken top: jagged slabs + rebar
            if damaged || rng.random_bool(0.4) {
                for _ in 0..rng.random_range(2..5) {
                    let sx = roof_w.0 * rng.random_range(0.15..0.4);
                    let sz = roof_w.1 * rng.random_range(0.15..0.4);
                    let sh = rng.random_range(1.5..7.0);
                    b.cube(&rubble, Vec3::new(cx + rng.random_range(-roof_w.0 * 0.35..roof_w.0 * 0.35), roof_y + sh * 0.4, cz + rng.random_range(-roof_w.1 * 0.35..roof_w.1 * 0.35)), Vec3::new(sx, sh, sz),
                        Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.35..0.35), rng.random_range(0.0..3.0), rng.random_range(-0.35..0.35)), false);
                }
                for _ in 0..rng.random_range(3..8) {
                    let rl = rng.random_range(2.0..6.0);
                    b.commands.spawn((Mesh3d(b.meshes.add(Cylinder::new(0.04, rl))), MeshMaterial3d(rebar_m.clone()),
                        Transform::from_translation(Vec3::new(cx + rng.random_range(-roof_w.0 * 0.45..roof_w.0 * 0.45), roof_y + rl * 0.45, cz + rng.random_range(-roof_w.1 * 0.45..roof_w.1 * 0.45)))
                            .with_rotation(Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.5..0.5), 0.0, rng.random_range(-0.5..0.5))), LevelEntity));
                }
            }
            // gutted storeys: dark openings with hanging slabs, rebar, fire glow
            if damaged {
                for _ in 0..rng.random_range(1..3) {
                    let f = rng.random_range(0..4);
                    let (dir, half, fw) = match f { 0 => (Vec3::Z, d * 0.5, w), 1 => (Vec3::NEG_Z, d * 0.5, w), 2 => (Vec3::X, w * 0.5, d), _ => (Vec3::NEG_X, w * 0.5, d) };
                    let tang = if f < 2 { Vec3::X } else { Vec3::Z };
                    let (vw, vh) = (rng.random_range(7.0..15.0), rng.random_range(6.0..12.0));
                    let vy = rng.random_range(7.0..(h - vh - 3.0).max(8.0));
                    let off = rng.random_range(-(fw * 0.5 - vw * 0.5 - 1.0)..(fw * 0.5 - vw * 0.5 - 1.0)).clamp(-fw * 0.4, fw * 0.4);
                    let c = Vec3::new(cx, vy + vh * 0.5, cz) + dir * (half + 0.22) + tang * off;
                    let sz = if f < 2 { Vec3::new(vw, vh, 0.12) } else { Vec3::new(0.12, vh, vw) };
                    b.cube_ns(&void_m, c, sz, Quat::IDENTITY);
                    // jagged edge slabs around the opening
                    for _ in 0..rng.random_range(4..8) {
                        let side = rng.random_range(0.0..1.0f32);
                        let along = (rng.random_range(-0.5..0.5f32)) * vw;
                        let (px, py) = if side < 0.4 { (along, -vh * 0.5) } else if side < 0.6 { (along, vh * 0.5) } else { ((if side < 0.8 { -1.0 } else { 1.0 }) * vw * 0.5, rng.random_range(-0.5..0.5) * vh) };
                        let piece = Vec3::new(rng.random_range(0.5..1.6), rng.random_range(0.4..1.2), rng.random_range(0.3..0.9));
                        let pos = c + tang * px + Vec3::Y * py + dir * 0.1;
                        let sc = if f < 2 { piece } else { Vec3::new(piece.z, piece.y, piece.x) };
                        b.cube(&slab_m, pos, sc, Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.4..0.4), rng.random_range(-0.4..0.4), rng.random_range(-0.5..0.5)), false);
                    }
                    // hanging floor slab
                    let tilt = rng.random_range(0.1..0.3);
                    let slab = if f < 2 { Vec3::new(vw * 0.95, 0.35, 2.6) } else { Vec3::new(2.6, 0.35, vw * 0.95) };
                    let rq = if f < 2 { Quat::from_rotation_x(tilt * dir.z.signum()) } else { Quat::from_rotation_z(-tilt * dir.x.signum()) };
                    b.cube(&slab_m, c - Vec3::Y * (vh * 0.5 - 0.2) + dir * 1.1, slab, rq, false);
                    // rebar sprouting out
                    for _ in 0..rng.random_range(3..7) {
                        let rl = rng.random_range(1.8..4.5);
                        let q = Quat::from_rotation_arc(Vec3::Y, (dir + Vec3::new(rng.random_range(-0.4..0.4), rng.random_range(-0.5..0.2), rng.random_range(-0.4..0.4))).normalize());
                        b.commands.spawn((Mesh3d(b.meshes.add(Cylinder::new(0.035, rl))), MeshMaterial3d(rebar_m.clone()),
                            Transform::from_translation(c + tang * rng.random_range(-0.5..0.5) * vw - Vec3::Y * (vh * 0.5 - 0.1) + dir * rl * 0.5).with_rotation(q), LevelEntity));
                    }
                    // fire inside some of them
                    if rng.random_bool(0.55) {
                        let fs = rng.random_range(2.5..5.0);
                        let fp = c - Vec3::Y * (vh * 0.5 - 0.5) + dir * 0.55;
                        b.fire(&fx, fp, fs, &mut rng, towers.len() % 2 == 0);
                        fires.push((fp, fs));
                    }
                }
            }
            // neon sign (some with light), tall blade signs
            if rng.random_bool(0.6) {
                let ni = rng.random_range(0..neons.len());
                let m = neons[ni].clone();
                let sy = rng.random_range(8.0..28.0);
                let face = rng.random_range(0..4);
                let (off, sz) = match face {
                    0 => (Vec3::new(0.0, 0.0, d * 0.5 + 0.3), Vec3::new(10.0, 3.0, 0.4)),
                    1 => (Vec3::new(0.0, 0.0, -d * 0.5 - 0.3), Vec3::new(10.0, 3.0, 0.4)),
                    2 => (Vec3::new(w * 0.5 + 0.3, 0.0, 0.0), Vec3::new(0.4, 3.0, 10.0)),
                    _ => (Vec3::new(-w * 0.5 - 0.3, 0.0, 0.0), Vec3::new(0.4, 3.0, 10.0)),
                };
                b.cube(&m, Vec3::new(cx, sy, cz) + off, sz, Quat::IDENTITY, false);
                if rng.random_bool(0.5) {
                    let n = off.normalize_or_zero();
                    b.commands.spawn((PointLight { color: neon_cols[ni], intensity: 1_200_000.0, range: 30.0, shadow_maps_enabled: false, ..default() },
                        Transform::from_translation(Vec3::new(cx, sy, cz) + off + n * 3.0), LevelEntity));
                }
            }
            if rng.random_bool(0.3) {
                let ni = rng.random_range(0..neons.len());
                let (cxo, czo, big) = (w * 0.5 + 0.9, d * 0.5 + 0.9, rng.random_range(8.0..14.0));
                b.cube(&neons[ni], Vec3::new(cx + cxo * if rng.random_bool(0.5) { 1.0 } else { -1.0 }, 9.0 + big * 0.5, cz + czo), Vec3::new(0.5, big, 1.6), Quat::IDENTITY, false);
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
    let factory = mats.add(StandardMaterial { base_color: Color::srgb(0.62, 0.42, 0.1), perceptual_roughness: 0.75, metallic: 0.25, ..default() });
    let fz = -PITCH;
    b.cube(&factory, Vec3::new(0.0, 45.0, fz), Vec3::new(36.0, 90.0, 36.0), Quat::IDENTITY, true);
    b.cube(&factory, Vec3::new(-4.0, 100.0, fz), Vec3::new(24.0, 22.0, 24.0), Quat::from_rotation_z(0.07), false);
    b.cube(&rubble, Vec3::new(14.0, 70.0, fz + 19.0), Vec3::new(10.0, 8.0, 6.0), Quat::from_rotation_x(0.4), false);
    b.cube_ns(&window_mats[0], Vec3::new(0.0, 47.0, fz), Vec3::new(36.3, 85.0, 36.3), Quat::IDENTITY);
    for k in 0..3 {
        b.cube(&neons[2], Vec3::new(-10.0 + k as f32 * 10.0, 30.0, fz + 18.3), Vec3::new(8.0, 14.0, 0.4), Quat::IDENTITY, false);
    }
    b.cube(&cheese_mat, Vec3::new(0.0, 60.0, fz + 18.4), Vec3::new(26.0, 6.0, 0.5), Quat::IDENTITY, false);
    b.commands.spawn((PointLight { color: Color::srgb(1.0, 0.7, 0.2), intensity: 6_000_000.0, range: 60.0, shadow_maps_enabled: false, ..default() }, Transform::from_xyz(0.0, 40.0, fz + 26.0), LevelEntity));
    for sx in [-12.0f32, 12.0] {
        let m = b.meshes.add(Cylinder::new(2.5, 30.0));
        b.commands.spawn((Mesh3d(m), MeshMaterial3d(rust.clone()), Transform::from_xyz(sx, 105.0, fz - 8.0), LevelEntity));
        b.smoke(&mut mats, &fx, Vec3::new(sx, 121.0, fz - 8.0), 30, 14.0, 4.5, 0.5, &mut rng);
    }

    // ---- arena: ring of wrecked cars / barriers / fire barrels (gaps at the cardinal directions) ----
    let segs = 28;
    for s in 0..segs {
        let a = s as f32 / segs as f32 * tau;
        let (sa, ca) = a.sin_cos();
        let gap = ((a / std::f32::consts::FRAC_PI_2) % 1.0 - 0.0).abs();
        if gap < 0.07 || gap > 0.93 {
            continue;
        }
        let p = Vec3::new(ca * ARENA_R, 0.0, sa * ARENA_R);
        if s % 2 == 0 {
            let m = if s % 4 == 0 { burnt.clone() } else { carcols[s % carcols.len()].clone() };
            car2(&mut b.commands, b.meshes, &pm, &m, &tail_m, p, -a + if s % 3 == 0 { pi } else { 0.0 } + rng.random_range(-0.25..0.25), rng.random_range(-0.06..0.06), s % 3, s % 6 == 0);
        } else {
            for k in 0..2 {
                let tang = Vec3::new(-sa, 0.0, ca);
                crate::render::props::barrier(&mut b.commands, b.meshes, &concrete, p + tang * (k as f32 * 3.0 - 1.5), -a);
            }
            // sandbags / barrel
            if s % 4 == 1 {
                let bm = barrel_m.clone();
                let bp = p + Vec3::new(ca, 0.0, sa) * 1.3;
                b.commands.spawn((Mesh3d(b.meshes.add(Cylinder::new(0.3, 0.9))), MeshMaterial3d(bm), Transform::from_translation(bp + Vec3::Y * 0.45), LevelEntity));
                b.fire(&fx, bp + Vec3::Y * 0.95, 0.9, &mut rng, true);
            } else {
                for k in 0..4 {
                    b.commands.spawn((Mesh3d(b.meshes.add(blob_mesh(s as f32 + k as f32, Vec3::new(0.9, 0.4, 0.5), 2, 0.25, true))), MeshMaterial3d(cardboard.clone()),
                        Transform::from_translation(p + Vec3::new(ca, 0.0, sa) * 1.2 + Vec3::new(-sa, 0.0, ca) * (k as f32 * 0.8 - 1.2) + Vec3::Y * 0.2).with_rotation(Quat::from_rotation_y(-a + 0.2 * k as f32)), LevelEntity));
                }
            }
        }
    }
    // scorched, cracked arena floor
    b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_scorch.clone()), Transform::from_xyz(0.0, 0.008, 2.0).with_scale(Vec3::new(36.0, 1.0, 36.0)), NotShadowCaster, LevelEntity));
    b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_ring.clone()), Transform::from_xyz(0.0, 0.02, 0.0).with_scale(Vec3::new(ARENA_R * 2.0 + 4.0, 1.0, ARENA_R * 2.0 + 4.0)), NotShadowCaster, LevelEntity));
    for k in 0..5 {
        let a = k as f32 * 1.3;
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_crack.clone()), Transform::from_xyz(a.cos() * 8.0, 0.009, 2.0 + a.sin() * 8.0).with_rotation(Quat::from_rotation_y(a * 2.0)).with_scale(Vec3::new(14.0, 1.0, 14.0)), NotShadowCaster, LevelEntity));
    }
    // rim lights behind Pete (cold blue-white, from the far side) + sodium floods on poles at the cardinal gaps
    for (x, z, col, lm) in [(-9.0f32, -16.0f32, Color::srgb(0.55, 0.72, 1.0), 4_000_000.0f32), (9.0, -16.0, Color::srgb(0.55, 0.72, 1.0), 4_000_000.0), (0.0, -10.0, Color::srgb(0.7, 0.8, 1.0), 2_500_000.0)] {
        b.commands.spawn((
            SpotLight { color: col, intensity: lm, range: 40.0, outer_angle: 0.5, inner_angle: 0.25, shadow_maps_enabled: false, ..default() },
            Transform::from_xyz(x, 9.0, z).looking_at(Vec3::new(0.0, 2.2, 3.0), Vec3::Y),
            LevelEntity,
        ));
    }
    for (x, z) in [(-22.0f32, 22.0f32), (22.0, 22.0), (-22.0, -8.0), (22.0, -8.0)] {
        crate::render::props::street_lamp(&mut b.commands, b.meshes, &pm, &lamp_pole, Vec3::new(x, 0.0, z), (-x).atan2(-z), Some((Color::srgb(1.0, 0.55, 0.2), 1_400_000.0)));
    }
    // Jesse's platform + cage at arena far side (north, -z)
    let jp = Vec3::new(0.0, 0.0, -ARENA_R + 3.0);
    let plat_m = mats.add(tp(&server, "concrete_facade", 3.0, Color::srgb(0.36, 0.35, 0.34), 1.0));
    b.cube(&plat_m, jp + Vec3::Y * 1.5, Vec3::new(9.0, 3.0, 9.0), Quat::IDENTITY, true);
    b.cube(&cornice_m, jp + Vec3::Y * 3.05, Vec3::new(9.4, 0.14, 9.4), Quat::IDENTITY, false);
    for (dx, dz) in [(-3.5f32, -3.5f32), (3.5, -3.5), (-3.5, 3.5), (3.5, 3.5)] {
        b.cube(&rust, jp + Vec3::new(dx, 5.0, dz), Vec3::new(0.3, 4.0, 0.3), Quat::IDENTITY, false);
    }
    b.cube(&rust, jp + Vec3::new(0.0, 7.1, 0.0), Vec3::new(7.6, 0.3, 7.6), Quat::IDENTITY, false);
    for (mat, y, sc, rot) in [(&dm_stain, 3.012f32, 8.0f32, 0.3f32), (&dm_crack, 3.015, 7.0, 1.2), (&dm_litter, 3.02, 8.0, 2.0), (&dm_scorch, 3.01, 6.0, 0.0)] {
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(jp + Vec3::new(rot * 0.3 - 0.4, y, rot * 0.2 - 0.3)).with_rotation(Quat::from_rotation_y(rot)).with_scale(Vec3::new(sc, 1.0, sc)), NotShadowCaster, LevelEntity));
    }
    let jesse_pos = jp + Vec3::new(0.0, 3.0, 0.0);

    // ---- avenue clutter ----
    let mut clear: Vec<Vec3> = vec![Vec3::new(35.0, 0.0, 200.0)];
    let avenue_pos = |rng: &mut StdRng| -> Vec3 {
        let k = rng.random_range(-GRID..GRID) as f32 + 0.5;
        let t = rng.random_range(-HALF + 15.0..HALF - 15.0);
        let off = rng.random_range(-8.0..8.0);
        if rng.random_bool(0.5) { Vec3::new(k * PITCH + off, 0.0, t) } else { Vec3::new(t, 0.0, k * PITCH + off) }
    };
    // street-wide position incl. kerbs (|off| up to 15)
    let street_pos = |rng: &mut StdRng| -> Vec3 {
        let k = rng.random_range(-GRID..GRID) as f32 + 0.5;
        let t = rng.random_range(-HALF + 15.0..HALF - 15.0);
        let side = if rng.random_bool(0.5) { 1.0 } else { -1.0 };
        let off = if rng.random_bool(0.6) { side * rng.random_range(8.0..14.0) } else { rng.random_range(-8.0..8.0) };
        if rng.random_bool(0.5) { Vec3::new(k * PITCH + off, 0.0, t) } else { Vec3::new(t, 0.0, k * PITCH + off) }
    };
    let near_clear = |p: Vec3, clear: &Vec<Vec3>| clear.iter().any(|c| c.distance(p) < 12.0) || p.xz().length() < ARENA_R + 6.0;

    // ground decals: stains, cracks, puddles, litter, scorch
    let mut n = 0u32;
    for (mat, count, smin, smax, y0, stretch) in [
        (&dm_stain, 110, 8.0f32, 26.0f32, 0.006f32, 1.0f32),
        (&dm_crack, 60, 7.0, 14.0, 0.008, 1.0),
        (&dm_puddle, 120, 3.5, 11.0, 0.012, 1.8),
        (&dm_litter, 55, 7.0, 11.0, 0.010, 1.0),
    ] {
        for _ in 0..count {
            let p = street_pos(&mut rng);
            let s = rng.random_range(smin..smax);
            n += 1;
            b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(mat.clone()),
                Transform::from_translation(p + Vec3::Y * (y0 + (n % 9) as f32 * 0.0004)).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..tau))).with_scale(Vec3::new(s * stretch, 1.0, s)),
                NotShadowCaster, LevelEntity));
        }
    }

    // cars (some burnt, some on fire)
    let mut n = 0;
    while n < 80 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let burn = rng.random_bool(0.22);
        let m = if burn { burnt.clone() } else { carcols[rng.random_range(0..carcols.len())].clone() };
        let tilt = if rng.random_bool(0.25) { rng.random_range(-0.07..0.07) } else { 0.0 };
        car2(&mut b.commands, b.meshes, &pm, &m, &tail_m, p, rng.random_range(0.0..tau), tilt, n % 3, rng.random_bool(0.25));
        if burn && n % 2 == 0 {
            let lit = n % 4 == 0;
            b.fire(&fx, p + Vec3::Y * 1.3, 1.6, &mut rng, lit);
            b.smoke(&mut mats, &fx, p + Vec3::Y * 2.0, 16, 2.8, 2.0, 0.55, &mut rng);
            b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_scorch.clone()), Transform::from_translation(p + Vec3::Y * 0.009).with_scale(Vec3::new(9.0, 1.0, 9.0)), NotShadowCaster, LevelEntity));
        }
        n += 1;
    }

    // overturned wrecks (roof-down, burnt), charred
    for k in 0..5 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        car2(&mut b.commands, b.meshes, &pm, &burnt, &tail_m, p, rng.random_range(0.0..tau), pi + rng.random_range(-0.12..0.12), k % 3, true);
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_scorch.clone()), Transform::from_translation(p + Vec3::Y * 0.0095).with_scale(Vec3::new(8.0, 1.0, 8.0)), NotShadowCaster, LevelEntity));
    }

    // asphalt realism: large mottling, manholes, tyres + planks, drips of sheen near wrecks
    for _ in 0..70 {
        let p = street_pos(&mut rng);
        if p.xz().length() < ARENA_R + 4.0 { continue; }
        let sc = rng.random_range(18.0..42.0);
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_mottle.clone()), Transform::from_translation(p.with_y(0.0035 + rng.random_range(0.0..0.001))).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..tau))).with_scale(Vec3::new(sc, 1.0, sc)), NotShadowCaster, LevelEntity));
    }
    for _ in 0..46 {
        let p = avenue_pos(&mut rng);
        if p.xz().length() < ARENA_R + 6.0 { continue; }
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_manhole.clone()), Transform::from_translation(p.with_y(0.021)).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..tau))).with_scale(Vec3::splat(1.15)), NotShadowCaster, LevelEntity));
    }
    let tyre_mesh = b.meshes.add(Torus::new(0.14, 0.34));
    let plank_mesh = b.meshes.add(crate::render::mats::metric_cuboid(Vec3::new(1.8, 0.05, 0.14)));
    for _ in 0..60 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        if rng.random_bool(0.5) {
            let tilt = if rng.random_bool(0.3) { rng.random_range(0.1..0.5) } else { 0.0 };
            b.commands.spawn((Mesh3d(tyre_mesh.clone()), MeshMaterial3d(tyre_m.clone()), Transform::from_translation(p + Vec3::Y * (0.14 + tilt * 0.3)).with_rotation(Quat::from_euler(EulerRot::YXZ, rng.random_range(0.0..tau), tilt, 0.0)), LevelEntity));
        } else {
            for q in 0..rng.random_range(2..5) {
                b.commands.spawn((Mesh3d(plank_mesh.clone()), MeshMaterial3d(cardboard.clone()), Transform::from_translation(p + Vec3::new(q as f32 * 0.4, 0.04 + q as f32 * 0.04, rng.random_range(-0.3..0.3))).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..tau))), NotShadowCaster, LevelEntity));
            }
        }
    }

    // sagging power / telecom cables across the avenues (cheap: 8 shared-mesh segments each) + a few dangling ends
    let cyl = b.meshes.add(Cylinder::new(0.03, 1.0));
    for _ in 0..26 {
        let k = rng.random_range(-GRID..GRID) as f32 + 0.5;
        let t = rng.random_range(-HALF + 30.0..HALF - 30.0);
        let (y0, y1) = (rng.random_range(8.0..16.0f32), rng.random_range(8.0..16.0f32));
        let half = rng.random_range(10.0..13.0f32);
        let sag = rng.random_range(0.6..1.8f32);
        let along_x = rng.random_bool(0.5);
        let pt = |u: f32| -> Vec3 {
            let off = (u - 0.5) * 2.0 * half;
            let y = y0 + (y1 - y0) * u - sag * 4.0 * u * (1.0 - u);
            if along_x { Vec3::new(k * PITCH + off, y, t) } else { Vec3::new(t, y, k * PITCH + off) }
        };
        if pt(0.5).xz().length() < ARENA_R + 8.0 { continue; }
        for wire in 0..2 {
            let lat = wire as f32 * 0.35;
            for sgm in 0..8 {
                let (a, bb) = (pt(sgm as f32 / 8.0), pt((sgm + 1) as f32 / 8.0));
                let (a, bb) = if along_x { (a + Vec3::Z * lat, bb + Vec3::Z * lat) } else { (a + Vec3::X * lat, bb + Vec3::X * lat) };
                let d = bb - a;
                b.commands.spawn((Mesh3d(cyl.clone()), MeshMaterial3d(lamp_pole.clone()), Transform::from_translation((a + bb) * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, d.normalize())).with_scale(Vec3::new(1.0, d.length(), 1.0)), NotShadowCaster, LevelEntity));
            }
        }
    }
    // street lamps: sodium-orange (some flickering-dead), cold fluorescent at corners
    for k in 0..46 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let lit = match k % 4 {
            0 | 2 => Some((Color::srgb(1.0, 0.56, 0.22), 1_100_000.0)),
            1 => Some((Color::srgb(0.62, 0.78, 1.0), 800_000.0)),
            _ => None,
        };
        crate::render::props::street_lamp(&mut b.commands, b.meshes, &pm, &lamp_pole, p + Vec3::new(9.0, 0.0, 0.0), rng.random_range(0.0..6.28), lit);
    }
    for _ in 0..16 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        crate::render::props::dumpster(&mut b.commands, b.meshes, &dumpster_m, p + Vec3::new(8.0, 0.0, 0.0), rng.random_range(0.0..6.28));
        // overflowing bags around it
        for k in 0..rng.random_range(3..7) {
            let q = p + Vec3::new(8.0, 0.0, 0.0) + Vec3::new(rng.random_range(-1.8..1.8), 0.0, rng.random_range(-1.6..1.6));
            let sz = Vec3::new(rng.random_range(0.5..0.9), rng.random_range(0.35..0.6), rng.random_range(0.5..0.8));
            let mm = if k % 3 == 0 { bag_m2.clone() } else { bag_m.clone() };
            b.commands.spawn((Mesh3d(b.meshes.add(blob_mesh(k as f32 * 3.1, sz, 2, 0.55, true))), MeshMaterial3d(mm), Transform::from_translation(q + Vec3::Y * sz.y * 0.4).with_rotation(Quat::from_rotation_y(rng.random_range(0.0..tau))), LevelEntity));
        }
    }
    // rubble heaps: smooth core + angular chunks + slabs + rebar
    let chunk_meshes: Vec<Handle<Mesh>> = [(0.9, 0.5, 0.7), (0.5, 0.4, 1.0), (1.2, 0.35, 0.8), (0.6, 0.6, 0.6), (0.4, 0.9, 0.5), (1.0, 0.25, 1.0)].iter().map(|&(x, y, z)| b.meshes.add(crate::render::mats::metric_cuboid(Vec3::new(x, y, z)))).collect();
    let mut n = 0;
    while n < 70 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let s = rng.random_range(1.6..4.4);
        let rm = b.meshes.add(blob_mesh(n as f32 * 1.7, Vec3::new(s * 1.8, s * 0.9, s * 1.4), 4, 0.7, true));
        let yaw = rng.random_range(0.0..3.0);
        b.commands.spawn((Mesh3d(rm), MeshMaterial3d(rubble.clone()), Transform::from_translation(p + Vec3::Y * s * 0.3).with_rotation(Quat::from_rotation_y(yaw)), LevelEntity));
        b.commands.spawn((Transform::from_translation(p + Vec3::Y * s * 0.4), Solid { half: Vec3::new(s * 0.9, s * 0.4, s * 0.9) }, LevelEntity));
        for _ in 0..(10 + (s * 3.0) as i32) {
            let ang = rng.random_range(0.0..tau);
            let r = rng.random_range(0.0..1.0f32).sqrt() * s * 1.1;
            let sc = rng.random_range(0.5..1.7) * (1.3 - r / (s * 1.2)).max(0.35);
            let mesh = chunk_meshes[rng.random_range(0..chunk_meshes.len())].clone();
            b.commands.spawn((Mesh3d(mesh), MeshMaterial3d(if rng.random_bool(0.3) { slab_m.clone() } else { rubble.clone() }),
                Transform::from_translation(p + Vec3::new(ang.cos() * r, sc * 0.3 + (1.0 - r / (s * 1.1)).max(0.0) * s * 0.55, ang.sin() * r))
                    .with_rotation(Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.8..0.8), rng.random_range(0.0..tau), rng.random_range(-0.8..0.8))).with_scale(Vec3::splat(sc)), LevelEntity));
        }
        for _ in 0..rng.random_range(3..7) {
            let sz = Vec3::new(rng.random_range(0.5..1.8) * s * 0.5, rng.random_range(0.12..0.3), rng.random_range(0.5..1.5) * s * 0.5);
            let q = p + Vec3::new(rng.random_range(-1.0..1.0) * s, rng.random_range(0.2..0.9) * s, rng.random_range(-1.0..1.0) * s);
            b.cube(&slab_m, q, sz, Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.9..0.9), rng.random_range(0.0..3.0), rng.random_range(-0.9..0.9)), false);
        }
        for _ in 0..rng.random_range(1..4) {
            let rl = rng.random_range(1.2..3.0);
            b.commands.spawn((Mesh3d(b.meshes.add(Cylinder::new(0.03, rl))), MeshMaterial3d(rebar_m.clone()),
                Transform::from_translation(p + Vec3::new(rng.random_range(-0.7..0.7) * s, s * 0.9, rng.random_range(-0.7..0.7) * s))
                    .with_rotation(Quat::from_euler(EulerRot::XYZ, rng.random_range(-1.0..1.0), 0.0, rng.random_range(-1.0..1.0))), LevelEntity));
        }
        n += 1;
    }
    // trash scatter: bags, boxes, tyres, cones, oil drums
    let bag_meshes: Vec<Handle<Mesh>> = (0..4).map(|k| b.meshes.add(blob_mesh(k as f32 * 5.3, Vec3::new(0.7, 0.45, 0.6), 3, 0.5, true))).collect();
    let tyre_mesh = b.meshes.add(Torus::new(0.14, 0.36));
    let cone_mesh = b.meshes.add(Cone { radius: 0.16, height: 0.7 });
    let drum_mesh = b.meshes.add(Cylinder::new(0.3, 0.9));
    for k in 0..260 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        let yaw = Quat::from_rotation_y(rng.random_range(0.0..tau));
        match k % 6 {
            0 | 1 => {
                for _ in 0..rng.random_range(1..4) {
                    let q = p + Vec3::new(rng.random_range(-1.0..1.0), 0.0, rng.random_range(-1.0..1.0));
                    b.commands.spawn((Mesh3d(bag_meshes[rng.random_range(0..4)].clone()), MeshMaterial3d(if rng.random_bool(0.25) { bag_m2.clone() } else { bag_m.clone() }),
                        Transform::from_translation(q + Vec3::Y * 0.17).with_rotation(yaw), LevelEntity));
                }
            }
            2 => {
                let sz = Vec3::new(rng.random_range(0.4..0.9), rng.random_range(0.3..0.6), rng.random_range(0.4..0.8));
                b.cube(&cardboard, p + Vec3::Y * sz.y * 0.5, sz, Quat::from_euler(EulerRot::XYZ, rng.random_range(-0.1..0.1), rng.random_range(0.0..tau), rng.random_range(-0.1..0.1)), false);
            }
            3 => {
                b.commands.spawn((Mesh3d(tyre_mesh.clone()), MeshMaterial3d(tyre_m.clone()), Transform::from_translation(p + Vec3::Y * 0.14).with_rotation(yaw), LevelEntity));
                if rng.random_bool(0.4) {
                    b.commands.spawn((Mesh3d(tyre_mesh.clone()), MeshMaterial3d(tyre_m.clone()), Transform::from_translation(p + Vec3::Y * 0.42).with_rotation(yaw), LevelEntity));
                }
            }
            4 => {
                for q in 0..rng.random_range(1..4) {
                    b.commands.spawn((Mesh3d(cone_mesh.clone()), MeshMaterial3d(cone_m.clone()), Transform::from_translation(p + Vec3::new(q as f32 * 1.3, 0.35, 0.0)).with_rotation(Quat::from_rotation_z(if q == 1 { 1.4 } else { 0.0 })), LevelEntity));
                }
            }
            _ => {
                let bm = if rng.random_bool(0.5) { barrel_m.clone() } else { barrel_blue.clone() };
                let tipped = rng.random_bool(0.3);
                let (q, y) = if tipped { (Quat::from_rotation_z(1.57) * yaw, 0.3) } else { (yaw, 0.45) };
                b.commands.spawn((Mesh3d(drum_mesh.clone()), MeshMaterial3d(bm), Transform::from_translation(p + Vec3::Y * y).with_rotation(q), LevelEntity));
            }
        }
    }
    // barrel fires in the streets (warm pools against the cold fog)
    for _ in 0..9 {
        let p = street_pos(&mut rng);
        if near_clear(p, &clear) { continue; }
        for k in 0..3 {
            let q = p + Vec3::new(k as f32 * 0.7 - 0.7, 0.0, (k % 2) as f32 * 0.6);
            b.commands.spawn((Mesh3d(drum_mesh.clone()), MeshMaterial3d(barrel_m.clone()), Transform::from_translation(q + Vec3::Y * 0.45), LevelEntity));
        }
        b.fire(&fx, p + Vec3::new(0.0, 1.0, 0.3), 1.0, &mut rng, true);
        b.smoke(&mut mats, &fx, p + Vec3::Y * 1.8, 12, 1.9, 1.5, 0.5, &mut rng);
        b.commands.spawn((Mesh3d(decal_plane.clone()), MeshMaterial3d(dm_scorch.clone()), Transform::from_translation(p + Vec3::Y * 0.009).with_scale(Vec3::new(7.0, 1.0, 7.0)), NotShadowCaster, LevelEntity));
    }
    // tower fires: smoke columns rising above the skyline
    for (fp, fs) in fires.iter().take(8) { info!("city: tower fire at {fp:?} scale {fs}"); }
    for (k, (fp, fs)) in fires.iter().enumerate() {
        if k % 2 == 0 {
            b.smoke(&mut mats, &fx, *fp + Vec3::Y * 2.0, 28, 29.0 + fs * 2.4, 5.5, 0.9, &mut rng);
        }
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
        let yaw = rng.random_range(0.0..3.14);
        b.cube(&rust, p + Vec3::Y * 6.0, Vec3::new(0.6, 12.0, 0.6), Quat::IDENTITY, true);
        b.cube(&lamp_pole, p + Vec3::Y * 13.0, Vec3::new(10.6, 5.6, 0.3), Quat::from_rotation_y(yaw), false);
        b.cube(&m, p + Vec3::Y * 13.0 + Quat::from_rotation_y(yaw) * Vec3::Z * 0.25, Vec3::new(10.0, 5.0, 0.3), Quat::from_rotation_y(yaw), false);
        b.commands.spawn((PointLight { color: neon_cols[k % 4], intensity: 1_500_000.0, range: 28.0, shadow_maps_enabled: false, ..default() }, Transform::from_translation(p + Vec3::Y * 11.0 + Quat::from_rotation_y(yaw) * Vec3::Z * 2.5), LevelEntity));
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
        cheese_spawns.push((*tp + Vec3::new(4.0, 0.5, 4.0), CheeseKind::Radioactive));
        cheese_spawns.push((*tp + Vec3::new(1.0, 0.5, 6.0), CheeseKind::Radioactive));
    }
    for k in 0..5 {
        b.cube(&cheese_mat, Vec3::new(-8.0 + k as f32 * 4.0, 0.6, fz + 24.0), Vec3::new(1.6, 1.2, 1.6), Quat::from_rotation_y(k as f32), false);
    }

    // ---- distant skyline ring (hazy silhouettes) + far smoke columns ----
    for k in 0..90 {
        let a = k as f32 / 90.0 * tau + rng.random_range(-0.02..0.02);
        let r = rng.random_range(330.0..470.0);
        let (w, h, d) = (rng.random_range(25.0..60.0), rng.random_range(60.0..230.0), rng.random_range(25.0..60.0));
        b.cube(&skyline, Vec3::new(a.cos() * r, h * 0.5, a.sin() * r), Vec3::new(w, h, d), Quat::from_rotation_y(a), false);
    }
    for k in 0..5 {
        let a = k as f32 / 5.0 * tau + 0.4;
        let r = rng.random_range(300.0..420.0);
        b.smoke(&mut mats, &fx, Vec3::new(a.cos() * r, 40.0, a.sin() * r), 16, 78.0, 7.0, 0.5, &mut rng);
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
