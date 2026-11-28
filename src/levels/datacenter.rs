//! Gouda-Mind Datacenter: a 96x96 m server hall ruled by the rogue AI (a giant glowing cheese wheel).
//!
//! Layout (x east, z south, floor y=0, ceiling y=9). Player starts at the south end looking north down the
//! main aisle. Rows of racks (back-to-back blocks with cold aisles between), CRAH cooling units on the
//! east/west walls, a UPS/battery room in the north-west, the Gouda-Mind core in the north-centre with Jesse's
//! cage beside it, and a radioactive coolant leak in the north-east.
//! All collision lives in `colliders()` (pure data, unit-tested) and is spawned as invisible `Solid` boxes.
//! Textures: assets/textures/bunker/* (Poly Haven, CC0) with repeat sampling, plus procedural rack-face and
//! sign images (with mip chains).
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{FRAC_PI_2, PI};

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{FogVolume, VolumetricLight};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::*;
use super::bunker::fx;

pub struct DatacenterPlugin;
impl Plugin for DatacenterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelSpec>()
            .add_systems(OnEnter(AppState::Playing), build_datacenter.in_set(SpawnSet::Level))
            .add_systems(
                Update,
                (flicker_lights, spin_things, animate_mats).run_if(in_state(AppState::Playing)).run_if(resource_exists::<Anim>),
            );
    }
}

// ---------------------------------------------------------------- layout (pure)

pub const HALF: f32 = 48.0;
pub const WALL_H: f32 = 9.0;
pub const RACK_D: f32 = 2.2;
pub const RACK_H: f32 = 2.6;
const CORE: Vec3 = Vec3::new(0.0, 0.0, -28.0);
const JESSE: Vec3 = Vec3::new(11.0, 0.0, -28.0);
const CAGE_W: f32 = 2.4;
const CAGE_H: f32 = 2.6;
const LEAK: Vec3 = Vec3::new(34.0, 0.0, -35.0);
const SPAWN: Vec3 = Vec3::new(0.0, 1.0, 44.0);

/// A back-to-back rack block: spans x0..x1 at depth-centre z.
#[derive(Clone, Copy, Debug)]
pub struct RackRun { pub x0: f32, pub x1: f32, pub z: f32 }
impl RackRun {
    pub fn len(&self) -> f32 { self.x1 - self.x0 }
    pub fn cx(&self) -> f32 { (self.x0 + self.x1) * 0.5 }
}

const SOUTH_ROWS: [f32; 5] = [34.0, 26.0, 18.0, 10.0, 2.0];
const COLD_AISLES: [f32; 4] = [30.0, 22.0, 14.0, 6.0];

pub fn rack_runs() -> Vec<RackRun> {
    let mut v = Vec::new();
    for z in SOUTH_ROWS {
        for (a, b) in [(-43.0, -28.0), (-25.0, -6.0), (6.0, 25.0), (28.0, 43.0)] {
            v.push(RackRun { x0: a, x1: b, z });
        }
    }
    for (a, b) in [(-43.0, -28.0), (-25.0, -12.0), (12.0, 25.0), (28.0, 43.0)] {
        v.push(RackRun { x0: a, x1: b, z: -8.0 });
    }
    v
}

/// Battery racks inside the UPS room.
pub fn battery_runs() -> Vec<RackRun> {
    vec![RackRun { x0: -45.0, x1: -32.0, z: -44.0 }, RackRun { x0: -45.0, x1: -32.0, z: -40.0 }]
}

/// CRAH cooling units along the east/west walls: (centre, half).
pub fn crah_units() -> Vec<(Vec3, Vec3)> {
    let mut v = Vec::new();
    for side in [-1.0f32, 1.0] {
        for z in [40.0f32, 34.0, 28.0, 22.0, 16.0, 10.0, 4.0] {
            v.push((Vec3::new(side * 46.4, 1.4, z), Vec3::new(0.8, 1.4, 1.5)));
        }
    }
    v
}

fn vats() -> [Vec3; 2] { [Vec3::new(26.0, 0.0, -28.0), Vec3::new(41.0, 0.0, -27.0)] }

fn cage_colliders(j: Vec3) -> Vec<(Vec3, Vec3)> {
    let (w, h) = (CAGE_W, CAGE_H);
    vec![
        (j + Vec3::new(w, h * 0.5, 0.0), Vec3::new(0.08, h * 0.5, w)),
        (j + Vec3::new(0.8, h * 0.5, w), Vec3::new(w - 0.8, h * 0.5, 0.08)),
        (j + Vec3::new(0.8, h * 0.5, -w), Vec3::new(w - 0.8, h * 0.5, 0.08)),
    ]
}

/// Every static AABB (centre, half) of the level, y from 0.
pub fn colliders() -> Vec<(Vec3, Vec3)> {
    let mut v: Vec<(Vec3, Vec3)> = Vec::new();
    let t = 0.5;
    // perimeter
    v.push((Vec3::new(0.0, WALL_H * 0.5, -HALF - t), Vec3::new(HALF + 1.0, WALL_H * 0.5, t)));
    v.push((Vec3::new(0.0, WALL_H * 0.5, HALF + t), Vec3::new(HALF + 1.0, WALL_H * 0.5, t)));
    v.push((Vec3::new(-HALF - t, WALL_H * 0.5, 0.0), Vec3::new(t, WALL_H * 0.5, HALF + 1.0)));
    v.push((Vec3::new(HALF + t, WALL_H * 0.5, 0.0), Vec3::new(t, WALL_H * 0.5, HALF + 1.0)));
    for r in rack_runs() {
        v.push((Vec3::new(r.cx(), RACK_H * 0.5, r.z), Vec3::new(r.len() * 0.5, RACK_H * 0.5, RACK_D * 0.5)));
    }
    for r in battery_runs() {
        v.push((Vec3::new(r.cx(), RACK_H * 0.5, r.z), Vec3::new(r.len() * 0.5, RACK_H * 0.5, 0.9)));
    }
    v.extend(crah_units());
    // UPS room walls (0.6 thick), doors 4 m wide: east wall gap z in [-40,-36], south wall gap x in [-38,-34].
    let wh = WALL_H * 0.5;
    v.push((Vec3::new(-28.0, wh, -43.0), Vec3::new(0.3, wh, 3.0)));
    v.push((Vec3::new(-28.0, wh, -33.0), Vec3::new(0.3, wh, 3.0)));
    v.push((Vec3::new(-42.0, wh, -30.0), Vec3::new(4.0, wh, 0.3)));
    v.push((Vec3::new(-31.0, wh, -30.0), Vec3::new(3.0, wh, 0.3)));
    // Gouda-Mind wheel + pedestal
    v.push((Vec3::new(CORE.x, 4.6, CORE.z), Vec3::new(3.7, 4.6, 1.4)));
    // coolant tank + vats at the leak
    v.push((Vec3::new(40.0, 2.5, -41.0), Vec3::new(2.2, 2.5, 2.2)));
    for p in vats() {
        v.push((p + Vec3::Y * 1.5, Vec3::new(1.1, 1.5, 1.1)));
    }
    // spare pillars flanking the core approach
    for x in [-16.0f32, 16.0] {
        v.push((Vec3::new(x, wh, -20.0), Vec3::new(0.5, wh, 0.5)));
    }
    v.extend(cage_colliders(JESSE));
    v
}

pub fn enemy_spawn_list() -> Vec<(Vec3, EnemyKind)> {
    use EnemyKind::*;
    let p = |x: f32, z: f32, k: EnemyKind| (Vec3::new(x, 0.5, z), k);
    vec![
        p(-35.0, 30.0, Mouse), p(-15.0, 30.0, Rat), p(15.0, 30.0, Mouse), p(35.0, 30.0, Rat),
        p(-35.0, 22.0, Mouse), p(-14.0, 22.0, Mouse), p(14.0, 22.0, Rat), p(35.0, 22.0, Mouse),
        p(-30.0, 14.0, Rat), p(-12.0, 14.0, Mouse), p(12.0, 14.0, Mouse), p(30.0, 14.0, Rat),
        p(-36.0, 6.0, Mouse), p(-15.0, 6.0, Rat), p(16.0, 6.0, Mouse), p(36.0, 6.0, Mouse),
        p(0.0, 18.0, Rat), p(0.0, 10.0, Mouse),
        p(-14.0, -14.0, Rat), p(-20.0, -26.0, Mouse), p(-10.0, -40.0, Rat), p(6.0, -14.0, Mouse),
        p(18.0, -22.0, Rat), p(16.0, -40.0, Mouse), p(0.0, -42.0, RatBrute), p(-9.0, -22.0, RatBrute),
        p(-38.0, -34.0, Mouse), p(-41.0, -37.0, Rat),
        p(30.0, -30.0, Rat), p(36.0, -26.0, RatBrute), p(26.0, -41.0, Mouse), p(44.0, -33.0, Mouse),
    ]
}

pub fn cheese_spawn_list() -> Vec<(Vec3, CheeseKind)> {
    use CheeseKind::*;
    let p = |x: f32, z: f32, k: CheeseKind| (Vec3::new(x, 0.5, z), k);
    vec![
        p(0.0, 40.0, Good), p(-20.0, 30.0, Good), p(20.0, 22.0, Good), p(-25.0, 14.0, Good),
        p(25.0, 6.0, Good), p(0.0, -8.0, Good), p(-15.0, -18.0, Good), p(8.0, -14.0, Good),
        p(-35.0, -34.0, Good), p(-6.0, -44.0, Good), p(10.0, -44.0, Good),
        p(30.0, -38.0, Radioactive), p(24.0, -33.0, Radioactive), p(38.0, -31.0, Radioactive),
        p(-36.0, -42.0, Radioactive), p(-8.0, -28.0, Radioactive), p(34.0, -46.0 + 2.0, Radioactive),
    ]
}

/// 1 m occupancy grid of the hall, blocked by colliders inflated by the player radius.
pub fn occupancy(radius: f32) -> Vec<Vec<bool>> {
    let n = (HALF * 2.0) as usize;
    let cols = colliders();
    let mut g = vec![vec![false; n]; n];
    for (zi, row) in g.iter_mut().enumerate() {
        for (xi, cell) in row.iter_mut().enumerate() {
            let (x, z) = (xi as f32 + 0.5 - HALF, zi as f32 + 0.5 - HALF);
            *cell = cols.iter().any(|(c, h)| (x - c.x).abs() < h.x + radius && (z - c.z).abs() < h.z + radius);
        }
    }
    g
}

pub fn flood(blocked: &[Vec<bool>], start: (usize, usize)) -> Vec<Vec<bool>> {
    let n = blocked.len();
    let mut seen = vec![vec![false; n]; n];
    let mut q = VecDeque::new();
    if !blocked[start.1][start.0] {
        seen[start.1][start.0] = true;
        q.push_back(start);
    }
    while let Some((x, y)) = q.pop_front() {
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < n && ny < n && !blocked[ny][nx] && !seen[ny][nx] {
                seen[ny][nx] = true;
                q.push_back((nx, ny));
            }
        }
    }
    seen
}

fn cell_of(p: Vec3) -> (usize, usize) { ((p.x + HALF).floor() as usize, (p.z + HALF).floor() as usize) }

// ---------------------------------------------------------------- procedural images

pub fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Box-filtered mip chain appended after the base level (RGBA8).
fn mipped(w: u32, h: u32, base: Vec<u8>, format: TextureFormat, sampler: ImageSamplerDescriptor) -> Image {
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
    let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, data[..(w * h * 4) as usize].to_vec(), format, RenderAssetUsages::default());
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = levels;
    img.sampler = ImageSampler::Descriptor(sampler);
    img
}

fn repeat_sampler() -> ImageSamplerDescriptor {
    ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mipmap_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    }
}

pub const RACK_PX: u32 = 96;
pub const RACK_TEX_RACKS: u32 = 4;
const LED_PALETTE: [[u8; 3]; 5] = [[40, 255, 90], [60, 140, 255], [255, 170, 30], [255, 50, 220], [60, 255, 255]];

/// (colour, emissive) RGBA pixels for a strip of `RACK_TEX_RACKS` racks, 1 U ~ 6 px.
pub fn rack_pixels(seed: u32) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (RACK_PX * RACK_TEX_RACKS, 256u32);
    let mut col = vec![255u8; (w * h * 4) as usize];
    let mut emi = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let lx = x % RACK_PX;
            let u = (y.saturating_sub(8)) / 5; // server unit index
            let in_rack = y >= 8 && y < h - 6 && (4..RACK_PX - 4).contains(&lx);
            let mut c = [14u8, 15, 18];
            if !in_rack {
                c = [8, 9, 11]; // frame
            } else {
                let uy = (y - 8) % 5;
                if uy == 0 { c = [34, 36, 42]; } // unit seam
                else if uy == 1 { c = [20, 21, 25]; }
                // vent grille on the left
                if lx < 40 && x % 3 == 0 && uy > 1 { c = [5, 5, 6]; }
                // drive-bay handles
                if (46..90).contains(&lx) && uy == 2 && (x / 6) % 2 == 0 { c = [50, 52, 58]; }
            }
            col[i..i + 3].copy_from_slice(&c);
            col[i + 3] = 255;
            // LEDs
            if in_rack && (y - 8) % 5 == 3 {
                let rack = x / RACK_PX;
                for k in 0..3u32 {
                    let lxk = 84 - k * 8;
                    if lx >= lxk && lx < lxk + 4 {
                        let hh = hash(seed.wrapping_mul(7919) ^ (u * 31 + rack * 977 + k * 131));
                        if hh > 0.18 {
                            let pc = LED_PALETTE[((hh * 97.0) as usize) % 5];
                            let pc = if hh > 0.55 { LED_PALETTE[0] } else { pc };
                            emi[i..i + 3].copy_from_slice(&pc);
                        }
                    }
                }
            }
            // status strip along the right edge of each rack
            if in_rack && (RACK_PX - 8..RACK_PX - 5).contains(&lx) {
                let hh = hash(seed ^ (u + 5000));
                let pc = if hh > 0.9 { [255, 60, 40] } else { [40, 150, 255] };
                emi[i..i + 3].copy_from_slice(&pc);
            }
            emi[i + 3] = 255;
        }
    }
    (col, emi)
}

fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        _ => [0; 7],
    }
}

/// Image size and white-on-black RGBA pixels for `text` (5x7 font, `scale` px per dot, 1 dot margin).
pub fn text_pixels(text: &str, scale: u32) -> (u32, u32, Vec<u8>) {
    let n = text.chars().count() as u32;
    let (w, h) = ((n * 6 + 1) * scale, 9 * scale);
    let mut px = vec![0u8; (w * h * 4) as usize];
    for i in 0..(w * h) as usize { px[i * 4 + 3] = 255; }
    for (ci, ch) in text.chars().enumerate() {
        let g = glyph(ch.to_ascii_uppercase());
        for (r, bits) in g.iter().enumerate() {
            for cbit in 0..5u32 {
                if bits & (1 << (4 - cbit)) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let x = (1 + ci as u32 * 6 + cbit) * scale + dx;
                            let y = (1 + r as u32) * scale + dy;
                            let i = ((y * w + x) * 4) as usize;
                            px[i..i + 3].copy_from_slice(&[255, 255, 255]);
                        }
                    }
                }
            }
        }
    }
    (w, h, px)
}

/// Turns hard 1-bit sign pixels into a soft neon tube look: blurred halo + bright core (white -> 0..255 grey).
fn soften_glow(w: u32, h: u32, px: &mut [u8]) {
    let (w, h) = (w as usize, h as usize);
    let src: Vec<f32> = (0..w * h).map(|i| px[i * 4] as f32 / 255.0).collect();
    let blur = |inp: &[f32], r: i32| -> Vec<f32> {
        let mut tmp = vec![0.0f32; w * h];
        let mut out = vec![0.0f32; w * h];
        for y in 0..h { for x in 0..w {
            let mut a = 0.0; for k in -r..=r { a += inp[y * w + (x as i32 + k).clamp(0, w as i32 - 1) as usize]; }
            tmp[y * w + x] = a / (2 * r + 1) as f32;
        } }
        for y in 0..h { for x in 0..w {
            let mut a = 0.0; for k in -r..=r { a += tmp[(y as i32 + k).clamp(0, h as i32 - 1) as usize * w + x]; }
            out[y * w + x] = a / (2 * r + 1) as f32;
        } }
        out
    };
    let core = blur(&src, 1);
    let halo = blur(&src, 5);
    for i in 0..w * h {
        let v = (core[i] * 1.3 + halo[i] * 1.1).clamp(0.0, 1.0);
        let g = (v * 255.0) as u8;
        px[i * 4] = g; px[i * 4 + 1] = g; px[i * 4 + 2] = g;
    }
}

// ---------------------------------------------------------------- components / resources

#[derive(Component)]
struct Flicker { base: f32, seed: f32, speed: f32, dead_chance: f32 }
#[derive(Component)]
struct Spin(f32);

/// Shared animated materials: rack blinkers (handle, phase, speed) and the pulsing core (handle, base emissive).
#[derive(Resource)]
struct Anim { racks: Vec<(Handle<StandardMaterial>, f32, f32)>, core: Vec<(Handle<StandardMaterial>, LinearRgba, f32)> }

// ---------------------------------------------------------------- materials

struct M {
    floor: Handle<StandardMaterial>,
    wall: Handle<StandardMaterial>,
    ceiling: Handle<StandardMaterial>,
    plate: Handle<StandardMaterial>,
    grate: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    truss: Handle<StandardMaterial>,
    rack_body: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    cyan: Handle<StandardMaterial>,
    cyan_dim: Handle<StandardMaterial>,
    magenta: Handle<StandardMaterial>,
    magenta_dim: Handle<StandardMaterial>,
    green: Handle<StandardMaterial>,
    green_glass: Handle<StandardMaterial>,
    amber: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
    panel: Handle<StandardMaterial>,
    hazard: Handle<StandardMaterial>,
    cheese: Handle<StandardMaterial>,
    cheese_rim: Handle<StandardMaterial>,
    hole: Handle<StandardMaterial>,
    eye: Handle<StandardMaterial>,
    cable: Handle<StandardMaterial>,
    rack_faces: Vec<Handle<StandardMaterial>>,
    plasma: Handle<StandardMaterial>,
}

fn repeat_settings(s: &mut ImageLoaderSettings) { s.sampler = ImageSampler::Descriptor(repeat_sampler()); }

fn tex_exists(name: &str, kind: &str) -> bool {
    std::path::Path::new(&format!("assets/textures/bunker/{name}_{kind}.jpg")).exists()
}

fn pbr(server: &AssetServer, mats: &mut Assets<StandardMaterial>, name: &str, tint: Color, rough: f32, metallic: f32) -> Handle<StandardMaterial> {
    let mut m = StandardMaterial { base_color: tint, perceptual_roughness: rough, metallic, ..default() };
    if tex_exists(name, "color") {
        m.base_color_texture = Some(server.load_builder().with_settings(repeat_settings).load(format!("textures/bunker/{name}_color.jpg")));
        if tex_exists(name, "normal") {
            m.normal_map_texture = Some(server.load_builder().with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                repeat_settings(s);
            }).load(format!("textures/bunker/{name}_normal.jpg")));
        }
        // grayscale rough map (G = roughness, B = metallic) is only safe for dielectrics
        if tex_exists(name, "rough") && metallic < 0.05 {
            m.metallic_roughness_texture = Some(server.load_builder().with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                repeat_settings(s);
            }).load(format!("textures/bunker/{name}_rough.jpg")));
        }
    }
    mats.add(m)
}

/// Glossy dark tile floor, alpha-blended so the mirrored scene beneath shows through as a planar reflection.
fn floor_mat(server: &AssetServer, mats: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    let h = pbr(server, mats, "tile_floor_dirty", Color::srgba(0.40, 0.44, 0.52, 0.86), 0.42, 0.0);
    if let Some(mut m) = mats.get_mut(&h) {
        m.alpha_mode = AlphaMode::Blend;
        m.depth_bias = -5000.0; // sort behind decals/cones
    }
    h
}

fn emissive(mats: &mut Assets<StandardMaterial>, base: Color, e: LinearRgba) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial { base_color: base, emissive: e, perceptual_roughness: 0.4, ..default() })
}

fn make_mats(server: &AssetServer, m: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) -> (M, Anim) {
    let solid = |c: Color, r: f32, me: f32| StandardMaterial { base_color: c, perceptual_roughness: r, metallic: me, ..default() };
    let stripes = {
        let n = 64usize;
        let mut d = Vec::with_capacity(n * n * 4);
        for y in 0..n {
            for x in 0..n {
                let on = ((x + y) / 8) % 2 == 0;
                d.extend_from_slice(if on { &[230u8, 190, 20, 255] } else { &[25u8, 25, 25, 255] });
            }
        }
        images.add(mipped(n as u32, n as u32, d, TextureFormat::Rgba8UnormSrgb, repeat_sampler()))
    };

    // Rack faces: 2 texture variants x 4 blink phases.
    let mut rack_faces = Vec::new();
    let mut anim = Anim { racks: Vec::new(), core: Vec::new() };
    for variant in 0..2u32 {
        let (cpx, epx) = rack_pixels(variant + 1);
        let (w, h) = (RACK_PX * RACK_TEX_RACKS, 256);
        let ci = images.add(mipped(w, h, cpx, TextureFormat::Rgba8UnormSrgb, repeat_sampler()));
        let ei = images.add(mipped(w, h, epx, TextureFormat::Rgba8UnormSrgb, repeat_sampler()));
        for phase in 0..4u32 {
            let hd = m.add(StandardMaterial {
                base_color_texture: Some(ci.clone()),
                emissive_texture: Some(ei.clone()),
                emissive: LinearRgba::rgb(4.0, 4.0, 4.0),
                perceptual_roughness: 0.45,
                metallic: 0.6,
                ..default()
            });
            anim.racks.push((hd.clone(), phase as f32 * 1.7 + variant as f32 * 0.9, 3.0 + phase as f32 * 1.3));
            rack_faces.push(hd);
        }
    }

    let cheese_e = LinearRgba::rgb(1.7, 0.55, 0.03);
    let cheese = m.add(StandardMaterial { base_color: Color::srgb(0.8, 0.5, 0.08), emissive: cheese_e, perceptual_roughness: 0.35, ..default() });
    let rim_e = LinearRgba::rgb(4.5, 1.1, 0.05);
    let cheese_rim = m.add(StandardMaterial { base_color: Color::srgb(0.9, 0.5, 0.05), emissive: rim_e, perceptual_roughness: 0.4, ..default() });
    let eye_e = LinearRgba::rgb(22.0, 2.0, 16.0);
    let eye = m.add(StandardMaterial { base_color: Color::srgb(1.0, 0.3, 0.9), emissive: eye_e, ..default() });
    anim.core.push((cheese.clone(), cheese_e, 0.0));
    anim.core.push((cheese_rim.clone(), rim_e, 1.0));
    anim.core.push((eye.clone(), eye_e, 2.0));

    let mats = M {
        floor: floor_mat(server, m),
        wall: pbr(server, m, "concrete_wall", Color::srgb(0.34, 0.37, 0.43), 1.0, 0.0),
        ceiling: pbr(server, m, "concrete_wall", Color::srgb(0.2, 0.22, 0.27), 0.9, 0.0),
        plate: pbr(server, m, "metal_plate_riveted", Color::srgb(0.55, 0.6, 0.66), 0.5, 0.85),
        grate: pbr(server, m, "grated_metal", Color::srgb(0.6, 0.65, 0.7), 0.5, 0.8),
        truss: m.add(solid(Color::srgb(0.03, 0.035, 0.045), 0.95, 0.0)),
        dark: m.add(solid(Color::srgb(0.07, 0.08, 0.1), 0.45, 0.9)),
        rack_body: m.add(solid(Color::srgb(0.05, 0.055, 0.07), 0.5, 0.85)),
        glass: m.add(StandardMaterial { base_color: Color::srgba(0.5, 0.75, 0.9, 0.15), alpha_mode: AlphaMode::Blend, perceptual_roughness: 0.05, reflectance: 0.6, ..default() }),
        cyan: emissive(m, Color::srgb(0.1, 0.6, 0.8), LinearRgba::rgb(0.4, 3.5, 7.0)),
        cyan_dim: emissive(m, Color::srgb(0.01, 0.03, 0.04), LinearRgba::rgb(0.02, 0.14, 0.32)),
        magenta: emissive(m, Color::srgb(0.8, 0.1, 0.6), LinearRgba::rgb(7.0, 0.5, 5.0)),
        magenta_dim: emissive(m, Color::srgb(0.04, 0.01, 0.03), LinearRgba::rgb(1.4, 0.1, 1.0)),
        green: emissive(m, Color::srgb(0.2, 0.9, 0.2), LinearRgba::rgb(0.8, 6.0, 0.5)),
        green_glass: m.add(StandardMaterial { base_color: Color::srgba(0.4, 0.9, 0.4, 0.3), alpha_mode: AlphaMode::Blend, emissive: LinearRgba::rgb(0.2, 1.2, 0.2), perceptual_roughness: 0.05, ..default() }),
        amber: emissive(m, Color::srgb(1.0, 0.5, 0.1), LinearRgba::rgb(6.0, 1.5, 0.08)),
        red: emissive(m, Color::srgb(1.0, 0.1, 0.05), LinearRgba::rgb(10.0, 0.4, 0.2)),
        panel: emissive(m, Color::srgb(0.05, 0.06, 0.08), LinearRgba::rgb(0.5, 0.75, 1.2)),
        hazard: m.add(StandardMaterial { base_color_texture: Some(stripes), uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(0.5)), perceptual_roughness: 0.7, ..default() }),
        cheese,
        cheese_rim,
        hole: m.add(StandardMaterial { base_color: Color::srgb(0.08, 0.04, 0.02), emissive: LinearRgba::rgb(0.3, 0.05, 0.3), perceptual_roughness: 0.8, ..default() }),
        eye,
        cable: m.add(solid(Color::srgb(0.03, 0.03, 0.035), 0.7, 0.1)),
        rack_faces,
        plasma: m.add(StandardMaterial { base_color: Color::BLACK, emissive: LinearRgba::rgb(0.9, 3.8, 0.8), emissive_texture: Some(images.add(fx::emissive_noise_image(3))), perceptual_roughness: 0.2, ..default() }),
    };
    (mats, anim)
}

// ---------------------------------------------------------------- builder

fn tiled_cuboid(size: Vec3, tile: f32) -> Mesh {
    let mut mesh: Mesh = Cuboid::new(size.x, size.y, size.z).into();
    let normals: Vec<[f32; 3]> = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        _ => return mesh,
    };
    if let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        for (uv, n) in uvs.iter_mut().zip(normals.iter()) {
            let (a, b) = if n[0].abs() > 0.5 { (size.z, size.y) } else if n[1].abs() > 0.5 { (size.x, size.z) } else { (size.x, size.y) };
            uv[0] *= a / tile;
            uv[1] *= b / tile;
        }
    }
    mesh
}

/// Rectangle facing +z with the u coordinate repeated `ru` times.
fn face_mesh(w: f32, h: f32, ru: f32) -> Mesh {
    let mut mesh: Mesh = Rectangle::new(w, h).into();
    if let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        for uv in uvs.iter_mut() { uv[0] *= ru; }
    }
    mesh
}

type Mat = Handle<StandardMaterial>;
type MeshKey = (u8, [u32; 3]);

struct B<'a, 'w, 's> {
    cmd: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    cache: HashMap<MeshKey, Handle<Mesh>>,
    ucyl: Option<Handle<Mesh>>,
    /// When set, every spawned mesh also gets a y-mirrored twin below the (semi-transparent) floor = planar reflection.
    mirror: bool,
}

impl B<'_, '_, '_> {
    fn spawn(&mut self, mesh: Handle<Mesh>, mat: &Mat, tf: Transform) -> Entity {
        if self.mirror {
            let q = tf.rotation;
            self.cmd.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform { translation: Vec3::new(tf.translation.x, -tf.translation.y, tf.translation.z), rotation: Quat::from_xyzw(-q.x, q.y, -q.z, q.w), scale: Vec3::new(tf.scale.x, -tf.scale.y, tf.scale.z) },
                bevy::light::NotShadowCaster,
                LevelEntity,
            ));
        }
        self.cmd.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), tf, LevelEntity)).id()
    }
    fn cube(&mut self, c: Vec3, s: Vec3, mat: &Mat) -> Entity {
        self.cube_rot(c, s, Quat::IDENTITY, mat, 2.0)
    }
    fn cube_rot(&mut self, c: Vec3, s: Vec3, rot: Quat, mat: &Mat, tile: f32) -> Entity {
        let key = (0u8, [s.x.to_bits(), s.y.to_bits(), s.z.to_bits() ^ tile.to_bits().rotate_left(7)]);
        let mesh = self.cache.entry(key).or_insert_with(|| self.meshes.add(tiled_cuboid(s, tile))).clone();
        self.spawn(mesh, mat, Transform::from_translation(c).with_rotation(rot))
    }
    fn cyl(&mut self, c: Vec3, r: f32, h: f32, rot: Quat, mat: &Mat) -> Entity {
        let key = (1u8, [r.to_bits(), h.to_bits(), 0]);
        let mesh = self.cache.entry(key).or_insert_with(|| self.meshes.add(Cylinder::new(r, h))).clone();
        self.spawn(mesh, mat, Transform::from_translation(c).with_rotation(rot))
    }
    fn torus(&mut self, c: Vec3, r: f32, thick: f32, rot: Quat, mat: &Mat) -> Entity {
        let key = (2u8, [r.to_bits(), thick.to_bits(), 0]);
        let mesh = self.cache.entry(key).or_insert_with(|| self.meshes.add(Torus::new(r - thick, r + thick))).clone();
        self.spawn(mesh, mat, Transform::from_translation(c).with_rotation(rot))
    }
    fn sphere(&mut self, c: Vec3, r: f32, mat: &Mat) -> Entity {
        let key = (3u8, [r.to_bits(), 0, 0]);
        let mesh = self.cache.entry(key).or_insert_with(|| self.meshes.add(Sphere::new(r))).clone();
        self.spawn(mesh, mat, Transform::from_translation(c))
    }
    fn point(&mut self, pos: Vec3, color: Color, intensity: f32, range: f32, shadows: bool, f: Option<Flicker>) {
        let mut e = self.cmd.spawn((
            PointLight { color, intensity, range, shadow_maps_enabled: shadows, ..default() },
            Transform::from_translation(pos),
            LevelEntity,
        ));
        if let Some(f) = f { e.insert(f); }
    }
    /// Cylinder of radius scale.x, height scale.y from one shared unit mesh.
    fn unit_cyl(&mut self, c: Vec3, scale: Vec3, rot: Quat, mat: &Mat) -> Entity {
        let mesh = self.ucyl.get_or_insert_with(|| self.meshes.add(Cylinder::new(1.0, 1.0))).clone();
        self.spawn(mesh, mat, Transform::from_translation(c).with_rotation(rot).with_scale(scale))
    }
    /// Sagging cable made of short cylinder segments.
    fn cable(&mut self, a: Vec3, c: Vec3, sag: f32, r: f32, mat: &Mat) {
        let pts = fx::sag_points(a, c, sag, 8);
        for w in pts.windows(2) {
            let d = w[1] - w[0];
            self.unit_cyl((w[0] + w[1]) * 0.5, Vec3::new(r, d.length() * 1.06, r), Quat::from_rotation_arc(Vec3::Y, d.normalize()), mat);
        }
    }
    fn solid(&mut self, c: Vec3, half: Vec3) {
        self.cmd.spawn((Transform::from_translation(c), Solid { half }, LevelEntity));
    }
    /// Glowing text sign (quad facing +z rotated by `rot`) on a dark backing panel.
    fn sign(&mut self, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>, text: &str, c: Vec3, height: f32, rot: Quat, glow: LinearRgba, dark: &Mat) {
        let (w, h, mut px) = text_pixels(text, 6);
        soften_glow(w, h, &mut px);
        let img = images.add(mipped(w, h, px, TextureFormat::Rgba8UnormSrgb, ImageSamplerDescriptor { mipmap_filter: ImageFilterMode::Linear, ..ImageSamplerDescriptor::linear() }));
        let width = height * w as f32 / h as f32;
        let mat = mats.add(StandardMaterial { base_color: Color::BLACK, emissive: glow, emissive_texture: Some(img), perceptual_roughness: 0.6, ..default() });
        let mesh = self.meshes.add(Rectangle::new(width, height));
        self.cmd.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_translation(c + rot * Vec3::Z * 0.06).with_rotation(rot), LevelEntity));
        self.cube_rot(c, Vec3::new(width + 0.3, height + 0.3, 0.08), rot, dark, 2.0);
    }
    /// Spinning fan facing along local y of `rot` (blade cross + hub inside a housing ring).
    fn fan(&mut self, c: Vec3, r: f32, rot: Quat, m: &M) {
        let blade = self.cube_rot(c, Vec3::new(r * 2.0 - 0.1, 0.03, r * 0.28), rot, &m.plate, 2.0);
        self.cmd.entity(blade).insert(Spin(5.0 + (c.x + c.z).abs() % 3.0));
        let b2 = self.cube_rot(Vec3::ZERO, Vec3::new(r * 2.0 - 0.1, 0.03, r * 0.28), Quat::from_rotation_y(FRAC_PI_2), &m.plate, 2.0);
        self.cmd.entity(b2).insert(ChildOf(blade));
        let hub = self.cyl(Vec3::ZERO, r * 0.18, 0.08, Quat::IDENTITY, &m.dark);
        self.cmd.entity(hub).insert(ChildOf(blade));
        self.torus(c, r + 0.05, 0.05, rot, &m.cyan_dim);
        self.cyl(c - rot * Vec3::Y * 0.03, r + 0.12, 0.02, rot, &m.dark);
    }
}

fn spawn_override() -> Vec3 {
    if let Ok(s) = std::env::var("CHEESE_DC_SPAWN") {
        let v: Vec<f32> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if v.len() == 2 { return Vec3::new(v[0], 1.0, v[1]); }
    }
    SPAWN
}

#[allow(clippy::too_many_arguments)]
fn build_datacenter(
    level: Res<LevelId>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
    mut spec: ResMut<LevelSpec>,
) {
    if *level != LevelId::Datacenter { return; }
    let (m, anim) = make_mats(&server, &mut materials, &mut images);
    let mut b = B { cmd: &mut commands, meshes: &mut meshes, cache: HashMap::new(), ucyl: None, mirror: false };
    let span = HALF * 2.0;

    // ---- shell: floor, ceiling, walls
    b.cube_rot(Vec3::new(0.0, -0.25, 0.0), Vec3::new(span + 2.0, 0.5, span + 2.0), Quat::IDENTITY, &m.floor, 3.0);
    b.cube(Vec3::new(0.0, WALL_H + 0.25, 0.0), Vec3::new(span + 2.0, 0.5, span + 2.0), &m.ceiling);
    for (c, h) in colliders().into_iter().take(4) {
        b.cube_rot(c, h * 2.0, Quat::IDENTITY, &m.wall, 3.0);
    }

    // ---- collision (invisible)
    for (c, h) in colliders() { b.solid(c, h); }

    b.mirror = true;
    // ---- ceiling truss + light panels + coolant pipes
    for z in (-44..=44).step_by(8) {
        b.cube(Vec3::new(0.0, WALL_H - 0.5, z as f32), Vec3::new(span, 0.35, 0.5), &m.truss);
    }
    for x in (-40..=40).step_by(20) {
        b.cube(Vec3::new(x as f32, WALL_H - 0.9, 0.0), Vec3::new(0.5, 0.35, span), &m.truss);
    }
    for z in COLD_AISLES {
        for xi in 0..11 {
            let x = -40.0 + xi as f32 * 8.0;
            if x.abs() < 7.0 && z < 10.0 { continue; }
            b.cube(Vec3::new(x, WALL_H - 0.02, z), Vec3::new(3.6, 0.06, 0.4), &m.panel);
        }
    }
    let horiz = Quat::from_rotation_z(FRAC_PI_2);
    for (z, mat) in [(36.0f32, &m.cyan), (30.0, &m.cyan), (14.0, &m.magenta), (-3.0, &m.magenta), (22.0, &m.cyan)] {
        let y = 7.7 + (z.abs() % 3.0) * 0.1;
        b.cyl(Vec3::new(0.0, y, z), 0.22, span - 2.0, horiz, &m.truss);
        b.cyl(Vec3::new(0.0, y - 0.1, z + 0.2), 0.035, span - 2.0, horiz, mat);
        b.cyl(Vec3::new(0.0, y - 0.1, z - 0.2), 0.035, span - 2.0, horiz, mat);
        for xi in 0..16 {
            b.cyl(Vec3::new(-45.0 + xi as f32 * 6.0, y, z), 0.34, 0.35, horiz, &m.dark);
        }
    }
    // pipe risers into the CRAH row
    for side in [-1.0f32, 1.0] {
        b.cyl(Vec3::new(side * 47.2, 4.5, 36.0), 0.25, 8.0, Quat::IDENTITY, &m.cyan);
        b.cyl(Vec3::new(side * 47.5, 4.5, 14.0), 0.2, 8.0, Quat::IDENTITY, &m.magenta);
    }

    // ---- floor markings: cold-aisle LED lines and hazard stripes
    for z in COLD_AISLES {
        for sgn in [-1.0f32, 1.0] {
            b.cube(Vec3::new(0.0, 0.015, z + sgn * 2.7), Vec3::new(86.0, 0.02, 0.1), &m.cyan);
        }
    }
    b.cube(Vec3::new(0.0, 0.012, 20.0), Vec3::new(0.25, 0.02, 48.0), &m.hazard);

    // ---- racks
    let n_faces = m.rack_faces.len();
    for (ri, r) in rack_runs().iter().enumerate() {
        let c = Vec3::new(r.cx(), RACK_H * 0.5, r.z);
        b.cube_rot(c, Vec3::new(r.len(), RACK_H, RACK_D), Quat::IDENTITY, &m.rack_body, 2.0);
        let face_mat = &m.rack_faces[(ri * 3 + (r.x0 as i32).unsigned_abs() as usize) % n_faces];
        let mesh = b.meshes.add(face_mesh(r.len(), RACK_H - 0.1, r.len() / RACK_TEX_RACKS as f32));
        for sgn in [1.0f32, -1.0] {
            let rot = if sgn > 0.0 { Quat::IDENTITY } else { Quat::from_rotation_y(PI) };
            b.spawn(mesh.clone(), face_mat, Transform::from_xyz(c.x, c.y - 0.02, c.z + sgn * (RACK_D * 0.5 + 0.01)).with_rotation(rot));
        }
        // cable tray above with bundled cables
        b.cube(Vec3::new(c.x, RACK_H + 0.5, r.z), Vec3::new(r.len(), 0.08, 0.7), &m.grate);
        b.cube(Vec3::new(c.x, RACK_H + 0.65, r.z - 0.25), Vec3::new(r.len(), 0.06, 0.06), &m.cyan_dim);
        b.cyl(Vec3::new(c.x, RACK_H + 0.65, r.z + 0.1), 0.07, r.len(), horiz, &m.cable);
        b.cyl(Vec3::new(c.x, RACK_H + 0.7, r.z + 0.25), 0.05, r.len(), horiz, &m.amber);
        // hangers
        for k in 0..(r.len() / 5.0) as i32 {
            b.cube(Vec3::new(r.x0 + 2.5 + k as f32 * 5.0, (RACK_H + 0.5 + WALL_H) * 0.5, r.z), Vec3::new(0.06, WALL_H - RACK_H - 0.5, 0.06), &m.dark);
        }
    }

    b.mirror = false;
    // ---- CRAH cooling units
    for (c, h) in crah_units() {
        let inward = if c.x < 0.0 { 1.0 } else { -1.0 };
        b.cube_rot(c, h * 2.0, Quat::IDENTITY, &m.plate, 2.0);
        b.cube(c + Vec3::new(inward * (h.x + 0.01), 0.1, 0.0), Vec3::new(0.04, 2.0, 2.6), &m.dark);
        for k in 0..6 {
            b.cube(c + Vec3::new(inward * (h.x + 0.04), -0.8 + k as f32 * 0.32, 0.0), Vec3::new(0.03, 0.03, 2.4), &m.cyan_dim);
        }
        b.cube(c + Vec3::new(inward * (h.x + 0.03), 0.9, 1.1), Vec3::new(0.03, 0.08, 0.08), &m.green);
        b.fan(c + Vec3::Y * (h.y + 0.1), 0.62, Quat::IDENTITY, &m);
        b.cube(c + Vec3::Y * (h.y + 0.04), Vec3::new(1.5, 0.08, 1.5), &m.dark);
    }
    // big wall exhaust fans on the north wall
    for x in [-36.0f32, -12.0, 12.0, 36.0] {
        b.fan(Vec3::new(x, 6.2, -HALF + 0.3), 1.6, Quat::from_rotation_x(FRAC_PI_2), &m);
    }

    // ---- UPS / battery room
    for x in [-46.0f32, -28.5] {
        let _ = x;
    }
    b.cube(Vec3::new(-37.0, WALL_H - 0.1, -38.0), Vec3::new(18.4, 0.2, 16.4), &m.dark); // low roof for the room look
    for r in battery_runs() {
        let c = Vec3::new(r.cx(), RACK_H * 0.5, r.z);
        b.cube(c, Vec3::new(r.len(), RACK_H, 1.8), &m.rack_body);
        for sgn in [-1.0f32, 1.0] {
            for k in 0..(r.len() as i32) {
                b.cube(Vec3::new(r.x0 + 0.5 + k as f32, 1.0 + (k % 3) as f32 * 0.6, r.z + sgn * 0.91), Vec3::new(0.7, 0.45, 0.03), &m.green);
            }
            b.cube(Vec3::new(c.x, 0.15, r.z + sgn * 0.91), Vec3::new(r.len(), 0.12, 0.03), &m.hazard);
        }
    }
    b.cube(Vec3::new(-28.0, 3.2, -38.0), Vec3::new(0.7, 0.4, 4.4), &m.dark);
    b.point(Vec3::new(-37.0, 5.0, -36.0), Color::srgb(1.0, 0.25, 0.2), 120_000.0, 14.0, false, Some(Flicker { base: 120_000.0, seed: 3.0, speed: 7.0, dead_chance: 0.12 }));
    b.point(Vec3::new(-38.0, 5.0, -43.0), Color::srgb(0.3, 1.0, 0.4), 300_000.0, 14.0, false, None);
    b.point(Vec3::new(-37.0, 4.0, -35.0), Color::srgb(0.6, 0.8, 1.0), 450_000.0, 16.0, false, None);
    for x in [-44.0f32, -34.0] {
        b.cube(Vec3::new(x, 8.7, -35.0), Vec3::new(2.6, 0.08, 0.3), &m.red);
    }

    b.mirror = true;
    // ---- Gouda-Mind core
    build_core(&mut b, &m, &mut materials, &mut images);

    // ---- Jesse's cage
    build_cage(&mut b, &m, JESSE);

    b.mirror = false;
    // ---- catwalks
    catwalk(&mut b, &m, Vec3::new(-3.0, 5.0, -44.0), 46.0, 0.0);
    catwalk(&mut b, &m, Vec3::new(0.0, 5.2, 22.0), 14.0, FRAC_PI_2);

    b.mirror = true;
    // ---- coolant leak area
    build_leak(&mut b, &m);

    // ---- signs
    let cy = LinearRgba::rgb(1.0, 6.0, 9.0);
    let am = LinearRgba::rgb(6.0, 1.7, 0.08);
    let gn = LinearRgba::rgb(1.5, 9.0, 1.5);
    b.sign(&mut materials, &mut images, "MAIN HALL", Vec3::new(0.0, 7.0, 47.2), 1.2, Quat::from_rotation_y(PI), cy, &m.dark);
    b.sign(&mut materials, &mut images, "GOUDA-MIND", Vec3::new(0.0, 7.7, -18.0), 1.3, Quat::IDENTITY, am, &m.dark);
    for sx in [-3.5f32, 3.5] { b.cube(Vec3::new(sx, 8.4, -18.0), Vec3::new(0.05, 1.3, 0.05), &m.dark); }
    for (i, z) in COLD_AISLES.iter().enumerate() {
        b.sign(&mut materials, &mut images, "COLD AISLE", Vec3::new(-6.0 - 0.4, 3.7, *z), 0.5, Quat::from_rotation_y(FRAC_PI_2), cy, &m.dark);
        b.sign(&mut materials, &mut images, "COLD AISLE", Vec3::new(6.0 + 0.4, 3.7, *z), 0.5, Quat::from_rotation_y(-FRAC_PI_2), cy, &m.dark);
        let _ = i;
    }
    b.sign(&mut materials, &mut images, "HOT AISLE", Vec3::new(-43.7, 3.5, 6.0 - 4.0), 0.5, Quat::from_rotation_y(FRAC_PI_2), am, &m.dark);
    b.sign(&mut materials, &mut images, "UPS ROOM", Vec3::new(-27.6, 4.6, -38.0), 0.7, Quat::from_rotation_y(FRAC_PI_2), gn, &m.dark);
    b.sign(&mut materials, &mut images, "DANGER", Vec3::new(22.0, 3.0, -23.5), 0.9, Quat::IDENTITY, am, &m.dark);
    b.sign(&mut materials, &mut images, "COOLANT LEAK", Vec3::new(34.0, 7.0, -47.3), 1.4, Quat::IDENTITY, gn, &m.dark);
    b.sign(&mut materials, &mut images, "RADIATION", Vec3::new(48.0 - 0.6, 5.0, -30.0), 1.0, Quat::from_rotation_y(-FRAC_PI_2), gn, &m.dark);

    b.mirror = false;
    // ---- practical lights (no shadows except a few)
    let cold = Color::srgb(0.45, 0.65, 1.0);
    let mag = Color::srgb(0.85, 0.4, 1.0);
    for (i, z) in COLD_AISLES.iter().enumerate() {
        for x in [-32.0f32, -14.0, 14.0, 32.0] {
            let col = if i == 2 { mag } else { cold };
            b.point(Vec3::new(x, 4.8, *z), col, 300_000.0, 22.0, false, None);
        }
        b.point(Vec3::new(0.0, 6.5, *z + 2.0), cold, 260_000.0, 22.0, i == 0, None);
    }
    b.point(Vec3::new(0.0, 6.5, 42.0), Color::srgb(0.6, 0.8, 1.0), 200_000.0, 20.0, false, None);
    for (x, z) in [(-30.0f32, -15.0f32), (30.0, -12.0), (-5.0, -42.0), (10.0, -40.0), (-16.0, -34.0), (18.0, -12.0), (-16.0, -22.0), (0.0, -14.0)] {
        b.point(Vec3::new(x, 5.0, z), cold, 450_000.0, 24.0, false, None);
    }

    // haze
    b.cmd.spawn((
        FogVolume { fog_color: Color::srgb(0.35, 0.45, 0.7), density_factor: 0.02, absorption: 0.2, scattering: 0.3, ..default() },
        Transform::from_translation(Vec3::new(0.0, WALL_H * 0.5, 0.0)).with_scale(Vec3::new(span, WALL_H, span)),
        LevelEntity,
    ));

    dress_dc(&mut b, &m, &mut materials, &mut images);
    b.cmd.insert_resource(anim);

    // ---- LevelSpec
    spec.half_extent = HALF;
    spec.player_spawn = spawn_override();
    spec.jesse_pos = JESSE;
    spec.boss_pos = None;
    spec.enemy_spawns = enemy_spawn_list();
    spec.cheese_spawns = cheese_spawn_list();
    spec.radiation_zones = vec![
        (LEAK + Vec3::Y * 0.5, 8.0),
        (vats()[0] + Vec3::Y * 0.5, 4.5),
        (vats()[1] + Vec3::Y * 0.5, 4.5),
    ];
}


/// Photoreal dressing: floor grime + coolant sheen decals, cable swags on rack fronts, cold mist, light shafts.
fn dress_dc(b: &mut B, m: &M, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) {
    let mut mk = |kind: fx::Decal, seeds: &[u32], rough: f32, refl: f32, mats: &mut Assets<StandardMaterial>| -> Vec<Mat> {
        seeds.iter().map(|s| { let img = images.add(fx::decal_image(kind, *s)); fx::decal_material(mats, img, rough, refl) }).collect()
    };
    let dirt = mk(fx::Decal::Dirt, &[101, 102, 103], 0.8, 0.2, mats);
    let puddle = mk(fx::Decal::Puddle, &[111, 112, 113], 0.04, 0.6, mats);
    let steam_img = images.add(fx::decal_image(fx::Decal::Steam, 121));
    let pool: Vec<Mat> = (0..48).map(|_| mats.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.0), base_color_texture: Some(steam_img.clone()), alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0, reflectance: 0.0, double_sided: true, cull_mode: None, ..default() })).collect();
    let quad = b.meshes.add(Rectangle::new(1.0, 1.0));
    let flat = Quat::from_rotation_x(-FRAC_PI_2);
    let cols = colliders();
    let pick = |v: &Vec<Mat>, r: f32| v[((r * v.len() as f32) as usize).min(v.len() - 1)].clone();

    // floor decals on a jittered 6 m grid, skipped under racks
    let mut n = 0u32;
    for gz in -7..=7 {
        for gx in -7..=7 {
            n += 1;
            let r = |k: u32| hash(n.wrapping_mul(131).wrapping_add(k * 977));
            let p = Vec3::new(gx as f32 * 6.0 + (r(1) - 0.5) * 4.0, 0.004, gz as f32 * 6.0 + (r(2) - 0.5) * 4.0);
            if p.x.abs() > HALF - 1.0 || p.z.abs() > HALF - 1.0 { continue; }
            if cols.iter().any(|(c, h)| (p.x - c.x).abs() < h.x && (p.z - c.z).abs() < h.z) { continue; }
            let yaw = Quat::from_rotation_y(r(3) * 6.28) * flat;
            if r(4) < 0.6 {
                let s = 3.0 + r(5) * 4.0;
                b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(pick(&dirt, r(6))), Transform::from_translation(p).with_rotation(yaw).with_scale(Vec3::new(s, s, 1.0)), bevy::light::NotShadowCaster, LevelEntity));
            }
            if r(7) < 0.22 {
                let s = 1.5 + r(8) * 2.5;
                b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(pick(&puddle, r(9))), Transform::from_translation(p + Vec3::Y * 0.006).with_rotation(yaw).with_scale(Vec3::new(s, s * (0.6 + 0.4 * r(10)), 1.0)), bevy::light::NotShadowCaster, LevelEntity));
            }
        }
    }

    // coloured patch-cable swags draped on rack fronts
    let cable_cols: Vec<Mat> = [[0.05, 0.2, 0.9], [0.9, 0.7, 0.05], [0.02, 0.02, 0.025], [0.1, 0.6, 0.15], [0.7, 0.1, 0.1]]
        .iter().map(|c| mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: 0.45, ..default() })).collect();
    for (ri, r) in rack_runs().iter().enumerate() {
        for sgn in [1.0f32, -1.0] {
            let nsw = (r.len() / 6.0) as i32;
            for k in 0..nsw {
                let rr = hash((ri as u32) * 977 + (k as u32) * 31 + if sgn > 0.0 { 7 } else { 1 });
                let x0 = r.x0 + 1.0 + k as f32 * 6.0 + rr * 2.0;
                let z = r.z + sgn * (RACK_D * 0.5 + 0.07);
                let y0 = 2.3 - rr * 0.5;
                let cm = &cable_cols[((rr * 97.0) as usize + ri) % cable_cols.len()];
                b.cable(Vec3::new(x0, y0, z), Vec3::new(x0 + 0.9 + rr * 0.6, y0 - 0.2, z), 0.55 + rr * 0.4, 0.02, cm);
                b.cable(Vec3::new(x0 + 0.04, y0, z + sgn * 0.02), Vec3::new(x0 + 1.0 + rr * 0.6, y0 - 0.2, z + sgn * 0.02), 0.5 + rr * 0.4, 0.02, &cable_cols[(((rr * 53.0) as usize) + ri + 2) % cable_cols.len()]);
            }
        }
    }
    // heavy cable bundles hanging from the truss at the ends of aisles
    for (i, z) in COLD_AISLES.iter().enumerate() {
        for sx in [-1.0f32, 1.0] {
            let x = sx * (7.0 + i as f32 * 0.3);
            b.cable(Vec3::new(x, WALL_H - 0.6, *z - 2.0), Vec3::new(x + sx * 3.0, WALL_H - 0.6, *z + 2.0), 0.9, 0.06, &m.cable);
            b.cable(Vec3::new(x, WALL_H - 0.7, *z - 2.0), Vec3::new(x + sx * 3.0, WALL_H - 0.7, *z + 2.0), 0.8, 0.045, &cable_cols[i % 5]);
        }
    }

    // cold-aisle mist from CRAH tops + green coolant vapour at the leak
    let mut jet = 0usize;
    let mut puffs = |b: &mut B, pos: Vec3, tint: Vec3, peak: f32, seed: f32, size: f32| {
        for k in 0..4 {
            let mat = pool[jet % pool.len()].clone();
            jet += 1;
            b.cmd.spawn((
                Mesh3d(quad.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(pos).with_scale(Vec3::splat(0.3)),
                fx::Steam { base: pos, drift: Vec3::new(0.0, 0.25, 0.0), phase: k as f32 / 4.0 + seed * 0.13, speed: 0.15, size, mat, tint, peak },
                bevy::light::NotShadowCaster, LevelEntity,
            ));
        }
    };
    for (i, z) in [40.0f32, 28.0, 16.0, 4.0].iter().enumerate() {
        for side in [-1.0f32, 1.0] {
            puffs(b, Vec3::new(side * 45.0, 3.0, *z), Vec3::new(0.75, 0.85, 1.0), 0.28, i as f32 + side, 2.2);
        }
    }
    for (i, off) in [Vec3::new(2.0, 0.4, 1.0), Vec3::new(-3.0, 0.4, -1.0)].iter().enumerate() {
        puffs(b, LEAK + *off, Vec3::new(0.5, 1.0, 0.55), 0.3, 9.0 + i as f32, 2.4);
    }

    // soft additive light shafts under selected aisle panels
    let cone = b.meshes.add(fx::cone_mesh(1.0, 1.0, 28, 1.0));
    let cone_mat = fx::cone_material(mats, Color::srgba(0.6, 0.78, 1.0, 0.0075));
    let mag_mat = fx::cone_material(mats, Color::srgba(0.85, 0.5, 1.0, 0.0075));
    for (i, z) in COLD_AISLES.iter().enumerate() {
        for xi in [-4i32, -2, 2, 4] {
            let x = xi as f32 * 8.0;
            if x.abs() < 7.0 && *z < 10.0 { continue; }
            fx::spawn_cone(b.cmd, &cone, if i == 2 { &mag_mat } else { &cone_mat }, Vec3::new(x, WALL_H - 0.05, *z), WALL_H - 0.1, 3.2, 6, || LevelEntity);
        }
    }
}

fn build_core(b: &mut B, m: &M, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) {
    let _ = (mats, images);
    let rx = Quat::from_rotation_x(FRAC_PI_2);
    // platform + glowing rings
    b.cyl(CORE + Vec3::Y * 0.06, 8.0, 0.12, Quat::IDENTITY, &m.dark);
    for (r, mat) in [(8.0f32, &m.cyan), (6.6, &m.magenta), (5.2, &m.cyan_dim)] {
        b.torus(CORE + Vec3::Y * 0.14, r, 0.07, Quat::IDENTITY, mat);
    }
    // pedestal
    b.cube(CORE + Vec3::new(0.0, 0.7, 0.0), Vec3::new(3.0, 1.4, 2.0), &m.plate);
    b.cube(CORE + Vec3::new(0.0, 1.45, 0.0), Vec3::new(2.4, 0.1, 1.6), &m.cyan);
    // the wheel
    let wc = CORE + Vec3::new(0.0, 4.7, 0.0);
    b.cyl(wc, 3.6, 2.2, rx, &m.cheese);
    for dz in [1.1f32, -1.1] {
        b.torus(wc + Vec3::Z * dz * 1.0, 3.55, 0.12, rx, &m.cheese_rim);
    }
    let holes: [(f32, f32, f32); 7] = [(-1.8, 1.0, 0.55), (1.8, -0.4, 0.7), (-0.8, -2.2, 0.4), (2.3, 2.0, 0.38), (-2.5, -1.2, 0.32), (0.9, 2.5, 0.3), (-1.2, 2.4, 0.25)];
    for (dx, dy, r) in holes {
        b.cyl(wc + Vec3::new(dx, dy, 1.11), r, 0.04, rx, &m.hole);
        b.torus(wc + Vec3::new(dx, dy, 1.12), r, 0.04, rx, &m.magenta);
    }
    // eye
    b.sphere(wc + Vec3::new(0.0, 0.0, 1.3), 0.9, &m.eye);
    b.torus(wc + Vec3::new(0.0, 0.0, 1.15), 1.25, 0.07, rx, &m.cyan);
    // orbiting rings
    for (i, (r, mat)) in [(4.3f32, &m.cyan), (4.7, &m.magenta), (5.1, &m.cyan_dim)].into_iter().enumerate() {
        let tilt = Quat::from_rotation_z(0.25 * i as f32 - 0.25) * rx;
        let e = b.torus(wc + Vec3::new(0.0, 0.0, 1.6 + i as f32 * 0.15), r, 0.06, tilt, mat);
        b.cmd.entity(e).insert(Spin(if i % 2 == 0 { 0.6 } else { -0.45 }));
    }
    // central data spire through the ceiling
    b.cyl(CORE + Vec3::new(0.0, WALL_H * 0.5, -2.2), 0.45, WALL_H, Quat::IDENTITY, &m.cyan_dim);
    b.cyl(CORE + Vec3::new(0.0, 8.7, -2.2), 1.0, 0.5, Quat::IDENTITY, &m.dark);
    // data cables from the ceiling into the platform
    for i in 0..8 {
        let a = i as f32 / 8.0 * 2.0 * PI + 0.2;
        let top = CORE + Vec3::new(a.cos() * 10.0, WALL_H - 0.3, a.sin() * 10.0);
        let bot = CORE + Vec3::new(a.cos() * 6.4, 0.3, a.sin() * 6.4);
        let d = top - bot;
        let rot = Quat::from_rotation_arc(Vec3::Y, d.normalize());
        b.cyl((top + bot) * 0.5, 0.13, d.length(), rot, &m.cable);
        let mat = if i % 2 == 0 { &m.cyan } else { &m.magenta };
        b.cyl((top + bot) * 0.5 + Vec3::new(a.cos(), 0.0, a.sin()) * 0.0, 0.04, d.length(), rot, mat);
    }
    // lights: pulsing magenta/gold/cyan around the wheel
    let l = |base: f32, seed: f32| Some(Flicker { base, seed, speed: 2.0, dead_chance: 0.0 });
    b.point(wc + Vec3::new(0.0, 0.0, 4.0), Color::srgb(1.0, 0.35, 0.9), 900_000.0, 28.0, true, l(900_000.0, 0.0));
    b.point(wc + Vec3::new(-5.0, 2.5, 2.0), Color::srgb(1.0, 0.75, 0.25), 500_000.0, 20.0, false, l(500_000.0, 2.0));
    b.point(wc + Vec3::new(5.0, -1.0, 3.0), Color::srgb(0.3, 0.85, 1.0), 500_000.0, 20.0, false, l(500_000.0, 4.0));
    b.point(CORE + Vec3::new(0.0, 7.5, 3.0), Color::srgb(1.0, 0.8, 0.5), 400_000.0, 18.0, false, None);
    // volumetric shafts from the ceiling
    for (i, x) in [-4.5f32, 4.5].into_iter().enumerate() {
        b.cmd.spawn((
            SpotLight { color: Color::srgb(0.6, 0.7, 1.0), intensity: 3_000_000.0, range: 24.0, shadow_maps_enabled: i == 0, outer_angle: 0.5, inner_angle: 0.25, ..default() },
            Transform::from_translation(CORE + Vec3::new(x * 1.6, WALL_H - 0.3, 8.0)).looking_at(CORE + Vec3::new(x * 0.4, 2.0, 0.5), Vec3::Y),
            VolumetricLight,
            LevelEntity,
        ));
    }
}

fn build_cage(b: &mut B, m: &M, j: Vec3) {
    let (w, h) = (CAGE_W, CAGE_H);
    b.cube(j + Vec3::new(0.0, h, 0.0), Vec3::new(w * 2.0, 0.12, w * 2.0), &m.dark);
    for i in 0..=8 {
        let t = -w + i as f32 * (w * 2.0 / 8.0);
        b.cyl(j + Vec3::new(w, h * 0.5, t), 0.04, h, Quat::IDENTITY, &m.dark);
        if i > 3 {
            b.cyl(j + Vec3::new(t, h * 0.5, w), 0.04, h, Quat::IDENTITY, &m.dark);
            b.cyl(j + Vec3::new(t, h * 0.5, -w), 0.04, h, Quat::IDENTITY, &m.dark);
        }
    }
    b.cube(j + Vec3::new(0.0, 0.05, 0.0), Vec3::new(w * 2.0, 0.1, w * 2.0), &m.grate);
    b.cube(j + Vec3::new(w, h - 0.15, 0.0), Vec3::new(0.1, 0.1, w * 2.0), &m.amber);
    b.point(j + Vec3::new(0.0, 2.2, 0.0), Color::srgb(1.0, 0.85, 0.5), 160_000.0, 9.0, false, None);
}

fn catwalk(b: &mut B, m: &M, c: Vec3, len: f32, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    let at = |x: f32, y: f32, z: f32| c + rot * Vec3::new(x, y, z);
    b.cube_rot(c, Vec3::new(len, 0.12, 2.2), rot, &m.grate, 1.5);
    b.cube_rot(at(0.0, -0.2, 1.0), Vec3::new(len, 0.2, 0.12), rot, &m.dark, 2.0);
    b.cube_rot(at(0.0, -0.2, -1.0), Vec3::new(len, 0.2, 0.12), rot, &m.dark, 2.0);
    for sgn in [-1.0f32, 1.0] {
        b.cube_rot(at(0.0, 1.05, sgn * 1.08), Vec3::new(len, 0.06, 0.06), rot, &m.dark, 2.0);
        b.cube_rot(at(0.0, 1.12, sgn * 1.08), Vec3::new(len, 0.02, 0.03), rot, &m.cyan, 2.0);
        b.cube_rot(at(0.0, 0.55, sgn * 1.08), Vec3::new(len, 0.04, 0.04), rot, &m.dark, 2.0);
        for k in 0..=(len / 3.0) as i32 {
            b.cube_rot(at(-len * 0.5 + k as f32 * 3.0, 0.55, sgn * 1.08), Vec3::new(0.06, 1.1, 0.06), rot, &m.dark, 2.0);
        }
    }
    for k in 0..=(len / 8.0) as i32 {
        let p = at(-len * 0.5 + k as f32 * 8.0, 0.0, 0.0);
        b.cube(Vec3::new(p.x, (p.y + WALL_H) * 0.5, p.z), Vec3::new(0.08, WALL_H - p.y, 0.08), &m.dark);
    }
}

fn build_leak(b: &mut B, m: &M) {
    // the puddle spreads across the floor
    for (r, y) in [(8.0f32, 0.012), (5.5, 0.016), (3.0, 0.02)] {
        b.cyl(LEAK + Vec3::new(0.0, y, 0.0), r, 0.02, Quat::IDENTITY, &m.green_glass);
    }
    b.cyl(LEAK + Vec3::new(0.0, 0.03, 0.0), 2.4, 0.02, Quat::IDENTITY, &m.green);
    // broken ceiling pipe pouring coolant
    b.cyl(LEAK + Vec3::new(0.0, 7.5, 0.0), 0.5, 3.0, Quat::from_rotation_z(0.25), &m.dark);
    b.cyl(LEAK + Vec3::new(0.0, 3.2, 0.0), 0.12, 6.3, Quat::IDENTITY, &m.green);
    b.cyl(LEAK + Vec3::new(-6.0, 7.9, 0.0), 0.32, 12.0, Quat::from_rotation_z(FRAC_PI_2), &m.green);
    b.point(LEAK + Vec3::new(0.0, 2.5, 0.0), Color::srgb(0.3, 1.0, 0.35), 700_000.0, 20.0, true, Some(Flicker { base: 700_000.0, seed: 11.0, speed: 3.0, dead_chance: 0.0 }));
    // leaking tank
    let tank = Vec3::new(40.0, 0.0, -41.0);
    b.cyl(tank + Vec3::Y * 2.5, 2.2, 5.0, Quat::IDENTITY, &m.plate);
    b.cyl(tank + Vec3::Y * 2.5, 2.25, 0.2, Quat::IDENTITY, &m.hazard);
    b.cyl(tank + Vec3::Y * 1.0, 2.25, 0.2, Quat::IDENTITY, &m.hazard);
    b.cyl(tank + Vec3::new(-2.3, 3.0, 0.0), 0.35, 0.4, FRAC_PI_2_Q(), &m.green);
    // vats
    for p in vats() {
        b.cyl(p + Vec3::Y * 0.15, 1.15, 0.3, Quat::IDENTITY, &m.plate);
        b.cyl(p + Vec3::Y * 1.5, 1.05, 2.4, Quat::IDENTITY, &m.glass);
        b.cyl(p + Vec3::Y * 1.2, 0.92, 1.7, Quat::IDENTITY, &m.plasma);
        b.cyl(p + Vec3::Y * 2.85, 1.15, 0.3, Quat::IDENTITY, &m.plate);
        b.point(p + Vec3::Y * 1.5, Color::srgb(0.3, 1.0, 0.3), 220_000.0, 11.0, false, None);
    }
    // hazard tape posts
    for (i, x) in (22..=46).step_by(4).enumerate() {
        b.cube(Vec3::new(x as f32, 0.5, -23.0), Vec3::new(0.08, 1.0, 0.08), &m.hazard);
        let _ = i;
    }
    b.cube(Vec3::new(34.0, 0.9, -23.0), Vec3::new(24.0, 0.08, 0.02), &m.hazard);
}

#[allow(non_snake_case)]
fn FRAC_PI_2_Q() -> Quat { Quat::from_rotation_z(FRAC_PI_2) }

// ---------------------------------------------------------------- systems

fn flicker_lights(time: Res<Time>, mut q: Query<(&Flicker, Option<&mut PointLight>)>) {
    let t = time.elapsed_secs();
    for (f, p) in &mut q {
        let w = (t * f.speed + f.seed).sin() * 0.5 + 0.5;
        let noise = hash(((t * f.speed * 3.0) as u32).wrapping_add(f.seed as u32 * 97));
        let dead = f.dead_chance > 0.0 && noise < f.dead_chance;
        let k = if dead { 0.05 } else { 0.65 + 0.35 * w * (0.8 + 0.2 * noise) };
        if let Some(mut p) = p { p.intensity = f.base * k; }
    }
}

fn spin_things(time: Res<Time>, mut q: Query<(&Spin, &mut Transform)>) {
    for (s, mut t) in &mut q { t.rotate_local_y(s.0 * time.delta_secs()); }
}

fn animate_mats(time: Res<Time>, anim: Res<Anim>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let t = time.elapsed_secs();
    for (h, phase, speed) in &anim.racks {
        let step = hash(((t * speed + phase) as u32).wrapping_mul(31).wrapping_add((*phase * 100.0) as u32));
        let k = 2.2 + 5.5 * step * step + 0.8 * (t * 2.0 + phase).sin();
        if let Some(mut m) = mats.get_mut(h) { m.emissive = LinearRgba::rgb(k, k, k); }
    }
    for (h, base, phase) in &anim.core {
        let k = 0.75 + 0.25 * (t * 2.0 + phase).sin();
        if let Some(mut m) = mats.get_mut(h) { m.emissive = LinearRgba::new(base.red * k, base.green * k, base.blue * k, 1.0); }
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(p: Vec3, pad: f32) -> bool {
        colliders().iter().any(|(c, h)| (p.x - c.x).abs() < h.x + pad && (p.z - c.z).abs() < h.z + pad)
    }

    #[test]
    fn rack_runs_are_integer_racks_and_inside_hall() {
        for r in rack_runs() {
            assert!((r.len() - r.len().round()).abs() < 1e-4, "{r:?}");
            assert!(r.x0 > -HALF && r.x1 < HALF);
        }
        assert!(rack_runs().len() >= 20);
    }

    #[test]
    fn rack_blocks_do_not_overlap() {
        let runs = rack_runs();
        for (i, a) in runs.iter().enumerate() {
            for b in &runs[i + 1..] {
                let overlap = a.x0 < b.x1 && b.x0 < a.x1 && (a.z - b.z).abs() < RACK_D;
                assert!(!overlap, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn spawns_are_clear_of_colliders() {
        assert!(!inside(SPAWN, 0.5));
        assert!(!inside(JESSE, 0.0));
        for (p, k) in enemy_spawn_list() { assert!(!inside(p, 0.3), "enemy {k:?} at {p} in a collider"); assert!(p.x.abs() < HALF && p.z.abs() < HALF); }
        for (p, k) in cheese_spawn_list() { assert!(!inside(p, 0.3), "cheese {k:?} at {p} in a collider"); }
    }

    #[test]
    fn counts_are_sensible() {
        assert!((20..=40).contains(&enemy_spawn_list().len()));
        let c = cheese_spawn_list();
        assert!(c.iter().any(|(_, k)| *k == CheeseKind::Good) && c.iter().any(|(_, k)| *k == CheeseKind::Radioactive));
    }

    #[test]
    fn everything_reachable_from_spawn() {
        let g = occupancy(0.4);
        let seen = flood(&g, cell_of(SPAWN));
        let must = |p: Vec3, what: &str| { let c = cell_of(p); assert!(seen[c.1][c.0], "{what} at {p} unreachable"); };
        must(JESSE + Vec3::new(-1.0, 0.0, 0.0), "Jesse (open side)");
        for (p, _) in enemy_spawn_list() { must(p, "enemy"); }
        for (p, _) in cheese_spawn_list() { must(p, "cheese"); }
        must(LEAK, "leak");
        must(Vec3::new(-38.0, 0.0, -34.0), "UPS room");
        // all open cells are one connected region (no sealed pockets bigger than a cell of slack)
        let open: usize = g.iter().flatten().filter(|b| !**b).count();
        let reach: usize = seen.iter().flatten().filter(|b| **b).count();
        assert!(open - reach < 40, "{} open cells unreachable", open - reach);
    }

    #[test]
    fn rack_texture_and_text_buffers_are_well_formed() {
        let (c, e) = rack_pixels(1);
        assert_eq!(c.len(), (RACK_PX * RACK_TEX_RACKS * 256 * 4) as usize);
        assert_eq!(c.len(), e.len());
        assert!(e.chunks(4).any(|p| p[0] > 100 || p[1] > 100), "no LEDs drawn");
        let (w, h, px) = text_pixels("GOUDA-MIND", 4);
        assert_eq!(px.len(), (w * h * 4) as usize);
        assert!(px.chunks(4).any(|p| p[0] == 255));
        assert_eq!(glyph('?'), [0; 7]);
    }

    #[test]
    fn mip_chain_has_expected_size() {
        let img = mipped(8, 4, vec![128; 8 * 4 * 4], TextureFormat::Rgba8UnormSrgb, repeat_sampler());
        // 8x4 + 4x2 + 2x1 + 1x1
        assert_eq!(img.data.as_ref().unwrap().len(), (32 + 8 + 2 + 1) * 4);
        assert_eq!(img.texture_descriptor.mip_level_count, 4);
    }
}
