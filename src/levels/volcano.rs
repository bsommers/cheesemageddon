//! Mouldor: Mount Cheddoom, the finale. The cheese volcano of the Dark Lord of Munster, Lord Saurind.
//!
//! Layout (x east, z south, ground y=0). A 260x260 m scorched plain of black volcanic rock, glowing cracks and molten-cheese
//! craters. The player starts in the south and fights north across four rivers of molten cheese (cheddar, swiss, red
//! leicester) using ruined stone bridges, past orc-rat outposts and barricades, to the ruined gatehouse at the foot of the
//! volcano (z=-100) where Perring Parkway Pete guards the dais with Jesse's cage. The volcano itself (a 120 m cone, centre
//! z=-270) is a backdrop mesh; Saurind's tower and burning slit-eye crown the crater rim.
//!
//! Hazard: touching molten cheese (rivers or craters, except on bridge decks) damages the player via `DamagePlayer`.
//! All geometry that matters (collision, hazards, spawns) is pure data in this file and unit-tested (spawns clear, reachable,
//! rivers only crossable over bridges).
use std::sync::OnceLock;

use bevy::light::{FogVolume, NotShadowCaster, VolumetricLight};
use bevy::math::Affine2;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use rand::{Rng, SeedableRng, rngs::StdRng};

use super::bunker::fx;
use super::terrain_lava as tl;
use super::volcano_gfx as gfx;
use crate::core::*;
use crate::render::mats::{glow, metric_cuboid, tex_pbr};

pub struct VolcanoPlugin;
impl Plugin for VolcanoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LevelSpec>()
            .add_systems(OnEnter(AppState::Playing), build_volcano.in_set(SpawnSet::Level))
            .add_systems(
                Update,
                (animate_lava, flames, pepper_rain, embers, eye_pulse, hazard_damage, fx::animate_steam, bob_chunks, bubbles, edge_embers)
                    .run_if(in_state(AppState::Playing))
                    .run_if(|l: Res<LevelId>| *l == LevelId::Volcano)
                    .run_if(resource_exists::<Anim>),
            );
    }
}

// ---------------------------------------------------------------- layout constants (pure)

pub const HALF: f32 = 130.0;
/// Volcano centre (x, z), foot radius, summit height, crater rim radius.
const VC: Vec2 = Vec2::new(0.0, -280.0);
const V_R: f32 = 150.0;
const V_H: f32 = 185.0;
const V_RIM: f32 = 24.0;
const SPAWN: Vec3 = Vec3::new(0.0, 0.5, 118.0);
const DAIS_TOP: f32 = 0.96;
const JESSE: Vec3 = Vec3::new(0.0, DAIS_TOP, -119.0);
const BOSS: Vec3 = Vec3::new(-24.0, 0.0, -88.0);
const TOWER_BASE: Vec3 = Vec3::new(0.0, V_H - 3.0, VC.y + V_RIM - 2.0);
pub const PEPPERS: usize = 280;
/// Emissive strength (display units) of cheddar / swiss / leicester for rivers, craters and mountain lava-falls.
const RIVER_E: [f32; 3] = [1.0, 0.62, 1.0];
const CRATER_E: [f32; 3] = [1.7, 1.05, 1.7];
const FLOW_E: [f32; 3] = [0.8, 0.5, 0.8];
const SPLATS_PER_COLOUR: usize = 20;
const EMBERS: usize = 150;
const RAIN_R: f32 = 26.0;
const RAIN_H: f32 = 24.0;

pub struct River { kind: u8, width: f32, hazard: bool, pts: &'static [(f32, f32)] }
const RIVERS: [River; 4] = [
    // A: cheddar, east-west band across the north half
    River { kind: gfx::CHEDDAR, width: 13.0, hazard: true, pts: &[(-150.0, -68.0), (-110.0, -72.0), (-70.0, -60.0), (-30.0, -64.0), (10.0, -72.0), (50.0, -66.0), (90.0, -56.0), (130.0, -62.0), (155.0, -60.0)] },
    // B: swiss, east-west band across the south-centre
    River { kind: gfx::SWISS, width: 15.0, hazard: true, pts: &[(-150.0, 30.0), (-110.0, 22.0), (-70.0, 30.0), (-30.0, 22.0), (10.0, 14.0), (50.0, 22.0), (90.0, 34.0), (130.0, 26.0), (155.0, 28.0)] },
    // C: red leicester, falls off the western flank and runs south into B
    River { kind: gfx::LEICESTER, width: 11.0, hazard: true, pts: &[(-84.0, -160.0), (-90.0, -130.0), (-96.0, -100.0), (-92.0, -68.0), (-100.0, -30.0), (-98.0, 0.0), (-94.0, 24.0)] },
    // D: cheddar, falls off the southern flank and joins A
    River { kind: gfx::CHEDDAR, width: 10.0, hazard: true, pts: &[(42.0, -138.0), (40.0, -118.0), (46.0, -100.0), (40.0, -82.0), (44.0, -66.0)] },
];
/// (river index, x for east-west rivers / z for north-south rivers) of each bridge.
const BRIDGES: [(usize, f32); 9] = [(0, 8.0), (0, -52.0), (0, 88.0), (1, -18.0), (1, 62.0), (1, -118.0), (2, -105.0), (2, -35.0), (3, -104.0)];
/// Molten-cheese craters (x, z, radius).
const CRATERS: [(f32, f32, f32); 19] = [
    (-40.0, 95.0, 4.0), (35.0, 80.0, 5.0), (72.0, 100.0, 3.5), (-78.0, 70.0, 4.5), (-20.0, 60.0, 3.0), (100.0, 62.0, 5.0), (16.0, 50.0, 3.0), (-112.0, 95.0, 4.0),
    (-30.0, -15.0, 5.0), (25.0, -20.0, 4.0), (65.0, -5.0, 5.5), (-65.0, -30.0, 3.5), (112.0, -25.0, 4.0), (-12.0, -48.0, 3.0),
    (-30.0, -88.0, 4.5), (64.0, -94.0, 4.5), (90.0, -82.0, 3.5), (-64.0, -96.0, 4.0), (120.0, 95.0, 3.0),
];

/// Smoothed river centre line: (position xz, half width), ~3 m spacing.
pub struct Path { pub kind: u8, pub hazard: bool, pub pts: Vec<(Vec2, f32)> }

fn catmull(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t)
}

fn smooth_path(r: &River, phase: f32) -> Vec<(Vec2, f32)> {
    let c: Vec<Vec2> = r.pts.iter().map(|&(x, z)| Vec2::new(x, z)).collect();
    let mut out: Vec<Vec2> = Vec::new();
    for i in 0..c.len() - 1 {
        let (p0, p1, p2, p3) = (c[i.saturating_sub(1)], c[i], c[i + 1], c[(i + 2).min(c.len() - 1)]);
        let n = ((p1.distance(p2) / 3.0).ceil() as usize).max(1);
        for k in 0..n { out.push(catmull(p0, p1, p2, p3, k as f32 / n as f32)); }
    }
    out.push(*c.last().unwrap());
    let mut s = 0.0;
    let mut res = Vec::with_capacity(out.len());
    for (i, p) in out.iter().enumerate() {
        if i > 0 { s += p.distance(out[i - 1]); }
        let w = r.width * 0.5 * (1.0 + 0.12 * (s * 0.045 + phase).sin() + 0.07 * (s * 0.11 + phase * 2.0).sin());
        res.push((*p, w));
    }
    res
}

/// Four hazardous rivers, then the (harmless, outside the playfield) moat of molten cheese around the volcano's foot.
pub fn paths() -> &'static Vec<Path> {
    static P: OnceLock<Vec<Path>> = OnceLock::new();
    P.get_or_init(|| {
        let mut v: Vec<Path> = RIVERS.iter().enumerate().map(|(i, r)| Path { kind: r.kind, hazard: r.hazard, pts: smooth_path(r, i as f32 * 1.7) }).collect();
        let moat: Vec<(f32, f32)> = (-8..=8).map(|i| { let a = i as f32 * 0.17; let p = VC + Vec2::new(a.sin(), a.cos()) * (V_R - 6.0); (p.x, p.y) }).collect();
        let moat: &'static [(f32, f32)] = Box::leak(moat.into_boxed_slice());
        v.push(Path { kind: gfx::SWISS, hazard: false, pts: smooth_path(&River { kind: gfx::SWISS, width: 16.0, hazard: false, pts: moat }, 3.3) });
        v
    })
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    (p.distance(a + ab * t), t)
}

/// Signed distance to the lava edge of a path (negative inside the flow).
fn path_edge_dist(p: Vec2, path: &Path) -> f32 {
    let mut best = f32::MAX;
    for w in path.pts.windows(2) {
        if (p - w[0].0).length_squared() > 400.0 { continue; } // segments are ~3 m and half widths < 10 m
        let (d, t) = seg_dist(p, w[0].0, w[1].0);
        let hw = w[0].1 + (w[1].1 - w[0].1) * t;
        best = best.min(d - hw);
    }
    best
}

#[derive(Clone, Copy, Debug)]
pub struct Bridge { pub c: Vec2, pub half: Vec2 }

pub fn bridges() -> &'static Vec<Bridge> {
    static B: OnceLock<Vec<Bridge>> = OnceLock::new();
    B.get_or_init(|| {
        BRIDGES.iter().map(|&(ri, q)| {
            let path = &paths()[ri];
            let east_west = ri < 2;
            let (pt, hw) = path.pts.iter().min_by(|a, b| {
                let (da, db) = if east_west { ((a.0.x - q).abs(), (b.0.x - q).abs()) } else { ((a.0.y - q).abs(), (b.0.y - q).abs()) };
                da.partial_cmp(&db).unwrap()
            }).copied().unwrap();
            let len = hw * 1.2 + 5.5;
            if east_west { Bridge { c: pt, half: Vec2::new(3.6, len) } } else { Bridge { c: pt, half: Vec2::new(len, 3.6) } }
        }).collect()
    })
}

fn on_bridge(p: Vec2, grow: f32) -> bool {
    bridges().iter().any(|b| (p.x - b.c.x).abs() <= b.half.x + grow && (p.y - b.c.y).abs() <= b.half.y + grow)
}

/// True if standing here is in molten cheese (river or crater, not on a bridge deck). `pad` inflates the lava.
pub fn in_hazard(p: Vec2, pad: f32) -> bool {
    if on_bridge(p, 0.0) { return false; }
    if CRATERS.iter().any(|&(x, z, r)| p.distance(Vec2::new(x, z)) < r * 1.08 + pad) { return true; }
    paths().iter().filter(|q| q.hazard).any(|q| path_edge_dist(p, q) < pad)
}

// ---------------------------------------------------------------- mountain surface

fn hash1(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Volcano height at radius `r` and azimuth `a` (radians from +z toward +x): smooth cone + ridges + ridged-noise rock
/// detail + stepped strata ledges, with a shallow gully carved down each lava-fall.
fn mount_h(r: f32, a: f32) -> f32 {
    if r >= V_R { return 0.0; }
    if r < V_RIM {
        let k = r / V_RIM;
        return V_H - 15.0 * (1.0 - k * k) + 1.5 * (a * 5.0).sin();
    }
    let s = (V_R - r) / (V_R - V_RIM);
    let base = V_H * s.powf(1.5);
    let ridge = (a * 9.0 + 0.7).sin() * 0.5 + (a * 23.0 + 1.3).sin() * 0.25 + (a * 4.0).sin() * 0.35;
    let gully = (a * 13.0).sin().abs().powf(5.0);
    let cell = gfx::pfbm((a / std::f32::consts::TAU).rem_euclid(1.0), r / 160.0, 24, 2, 5, 3) - 0.5;
    let amp = 14.0 * (s * (1.0 - s)).sqrt().max(0.0) * 1.4;
    let mut h = base + amp * ridge * 0.6 - 5.0 * gully * s + cell * 30.0 * s * (1.0 - s * 0.6);
    let p = VC + Vec2::new(a.sin(), a.cos()) * r;
    let env = ss(0.0, 0.1, s) * (1.0 - ss(0.9, 1.0, s));
    h += tl::rock_detail(p, env);
    h = tl::strata(h.max(0.0), 9.0, 0.2 * ss(0.1, 0.35, s) * (1.0 - ss(0.9, 1.0, s)));
    // gullies under the lava-falls
    for (k, &(az, _)) in FLOWS.iter().enumerate() {
        let mut da = (a - flow_az(az, k, r)).rem_euclid(std::f32::consts::TAU);
        if da > std::f32::consts::PI { da -= std::f32::consts::TAU; }
        let d = da * r;
        if d.abs() > 14.0 { continue; }
        let w = flow_hw(k, r) * 1.25 + 0.8;
        h -= 1.3 * (-(d / w).powi(2)).exp() * ss(0.0, 0.12, s) * (1.0 - ss(0.9, 1.0, s));
    }
    h.max(0.0) * ss(0.0, 0.06, s)
}

fn ss(e0: f32, e1: f32, x: f32) -> f32 { gfx::ss(e0, e1, x) }

/// World-space ground/mountain height at xz.
fn surface_y(p: Vec2) -> f32 {
    let d = p - VC;
    mount_h(d.length(), d.x.atan2(d.y))
}

fn mountain_mesh() -> Mesh {
    const SEG: usize = 360;
    // radii from the foot up to the rim, then the crater bowl; denser near the top
    let mut rings: Vec<f32> = (0..=110).map(|i| { let t = i as f32 / 110.0; V_R - (V_R - V_RIM) * t.powf(0.85) }).collect();
    rings.extend([18.0, 12.0, 6.0, 0.0]);
    let mut pos = Vec::new();
    let mut uv = Vec::new();
    let mut col: Vec<[f32; 4]> = Vec::new();
    for &r in &rings {
        for j in 0..=SEG {
            let a = j as f32 / SEG as f32 * std::f32::consts::TAU;
            let a = if j == SEG { 0.0 } else { a };
            let y = mount_h(r, a);
            pos.push([VC.x + a.sin() * r, y, VC.y + a.cos() * r]);
            let aa = j as f32 / SEG as f32 * std::f32::consts::TAU;
            uv.push([aa * 60.0, (V_R - r) * 1.1]);
            // strata banding + ash toward the foot + mottling (vertex colour multiplies the rock texture)
            let sh = ((V_R - r) / (V_R - V_RIM)).clamp(0.0, 1.0);
            let band = 1.0;
            let mott = 0.65 + 0.7 * tl::fbm(pos.last().unwrap()[0] * 0.09, pos.last().unwrap()[2] * 0.09, 7, 3);
            let ash = 1.0 + 0.5 * (1.0 - tl::ss(0.0, 0.2, sh));
            let k = band * mott * ash;
            col.push([k, k * 0.95, k * 0.92, 1.0]);
        }
    }
    let w = (SEG + 1) as u32;
    let mut idx = Vec::new();
    for i in 0..rings.len() as u32 - 1 {
        for j in 0..SEG as u32 {
            let (a, b, c, d) = (i * w + j, i * w + j + 1, (i + 1) * w + j, (i + 1) * w + j + 1);
            // outward-facing: ring i is outside ring i+1; angle increases from +z toward +x
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(bevy::mesh::Indices::U32(idx));
    m.compute_smooth_normals();
    // the winding above may face inward depending on handedness: flip normals/indices if the first normal points toward the centre
    if let Some(VertexAttributeValues::Float32x3(n)) = m.attribute(Mesh::ATTRIBUTE_NORMAL) {
        let mid = rings.len() / 2 * (SEG + 1);
        if n[mid][1] < 0.0 {
            if let Some(bevy::mesh::Indices::U32(ix)) = m.indices_mut() { for t in ix.chunks_mut(3) { t.swap(1, 2); } }
            m.compute_smooth_normals();
        }
    }
    m
}

/// Lava-fall polylines down the volcano's flanks: (azimuth from +z, kind).
const FLOWS: [(f32, u8); 9] = [(-62.0, gfx::SWISS), (-48.0, gfx::CHEDDAR), (-33.0, gfx::LEICESTER), (-14.0, gfx::CHEDDAR), (4.0, gfx::SWISS), (17.0, gfx::LEICESTER), (31.0, gfx::CHEDDAR), (47.0, gfx::SWISS), (63.0, gfx::LEICESTER)];

/// Azimuth (radians) of lava-fall `k` at radius `r`, including its meander.
fn flow_az(az_deg: f32, k: usize, r: f32) -> f32 { az_deg.to_radians() + 0.05 * (r * 0.07 + k as f32 * 1.9).sin() + 0.03 * (r * 0.19 + k as f32).sin() }
/// Half width of lava-fall `k` at radius `r` (widens toward the foot).
fn flow_hw(k: usize, r: f32) -> f32 {
    let t = ((r - (V_RIM - 6.0)) / (V_R + 1.0 - (V_RIM - 6.0))).clamp(0.0, 1.0);
    1.6 + 3.8 * t.powf(0.8) + 0.8 * (r * 0.3 + k as f32).sin()
}

/// Lava-fall centre line from the crater rim to just past the foot, where it drops into its splash pool.
fn flow_path(az_deg: f32, k: usize) -> Vec<(Vec2, f32)> {
    let n = 60;
    (0..=n).map(|i| {
        let t = i as f32 / n as f32;
        let r = V_RIM - 6.0 + (V_R + 1.0 - (V_RIM - 6.0)) * t;
        let a = flow_az(az_deg, k, r);
        (VC + Vec2::new(a.sin(), a.cos()) * r, flow_hw(k, r))
    }).collect()
}

/// Only the flanking lava-falls get a splash pool: the central ones end at the arena's north wall (z = -HALF).
fn has_pool(az_deg: f32) -> bool { az_deg.abs() >= 28.0 }

/// Splash pools where the lava-falls meet the ground: (centre, radius, kind). Visual only (outside the playfield).
fn pools() -> &'static Vec<(Vec2, f32, u8)> {
    static P: OnceLock<Vec<(Vec2, f32, u8)>> = OnceLock::new();
    P.get_or_init(|| FLOWS.iter().enumerate().filter(|(_, f)| has_pool(f.0)).map(|(i, &(az, kind))| {
        let a = flow_az(az, i, V_R);
        (VC + Vec2::new(a.sin(), a.cos()) * (V_R + 7.0), flow_hw(i, V_R) * 1.3 + 1.6, kind)
    }).collect())
}

// ---------------------------------------------------------------- terrain (visual heightfield + carved lava banks)

const EXT_MIN: Vec2 = Vec2::new(-175.0, -228.0);
const EXT_MAX: Vec2 = Vec2::new(175.0, 175.0);
const T_STEP: f32 = 0.9;
/// Visual crater radius (matches `in_hazard`'s 1.08 factor so the damage zone equals the visible lava).
const CRATER_K: f32 = 1.08;

/// Every lava body (rivers incl. the moat, craters, foot pools) as edge-distance sources.
fn lava_srcs() -> Vec<tl::Src> {
    let mut v = Vec::new();
    for q in paths().iter().filter(|q| q.hazard) {
        for w in q.pts.windows(2) { v.push(tl::Src::Seg { a: w[0].0, b: w[1].0, ra: w[0].1, rb: w[1].1 }); }
    }
    for &(x, z, r) in CRATERS.iter() { v.push(tl::Src::Disc { c: Vec2::new(x, z), r: r * CRATER_K }); }
    for &(c, r, _) in pools() { v.push(tl::Src::Disc { c, r }); }
    v
}

fn edge_field() -> &'static tl::EdgeField {
    static F: OnceLock<tl::EdgeField> = OnceLock::new();
    F.get_or_init(|| tl::EdgeField::build(EXT_MIN, EXT_MAX, 0.45, 12.0, &lava_srcs()))
}

fn relief(p: Vec2) -> f32 { tl::relief(p, HALF, VC, V_R) }

/// Visual ground height (relief + carved lava banks). Colliders stay flat at y=0: relief inside the playfield is <= ~0.1 m.
fn ground_y(p: Vec2) -> f32 { relief(p) + tl::carve(p, edge_field().at(p)) }

/// A place along a lava edge: surface point = `a + n * ext * f` (f in -1..1 for river banks, 0..1 inside round bodies);
/// ground just outside the edge = `a + n * (ext + e)`.
#[derive(Clone, Copy)]
struct EdgePt { a: Vec2, n: Vec2, ext: f32, kind: u8, river: bool }

fn edge_pts() -> &'static Vec<EdgePt> {
    static E: OnceLock<Vec<EdgePt>> = OnceLock::new();
    E.get_or_init(|| {
        let mut v = Vec::new();
        for q in paths().iter().filter(|q| q.hazard) {
            for (i, w) in q.pts.windows(2).enumerate() {
                if i % 2 != 0 || w[0].0.x.abs() > HALF || w[0].0.y.abs() > HALF { continue; }
                let d = (w[1].0 - w[0].0).normalize_or_zero();
                v.push(EdgePt { a: w[0].0, n: Vec2::new(-d.y, d.x), ext: w[0].1, kind: q.kind, river: true });
            }
        }
        for (i, &(x, z, r)) in CRATERS.iter().enumerate() {
            for j in 0..8 {
                let a = (j as f32 + hash1(i as u32 * 29 + j)) / 8.0 * std::f32::consts::TAU;
                v.push(EdgePt { a: Vec2::new(x, z), n: Vec2::new(a.cos(), a.sin()), ext: r * CRATER_K, kind: ((i * 7 + x.abs() as usize) % 3) as u8, river: false });
            }
        }
        v
    })
}

impl EdgePt {
    /// Point on the lava surface (f picks how far toward the edge; `sign` picks the bank for rivers).
    fn on_lava(&self, f: f32, sign: f32) -> Vec2 { self.a + self.n * (if self.river { sign } else { 1.0 }) * self.ext * f }
    fn off_lava(&self, e: f32, sign: f32) -> Vec2 { self.a + self.n * (if self.river { sign } else { 1.0 }) * (self.ext + e) }
}

/// Resample a centre line to ~`step` m spacing (linear), so fine bank noise is not aliased by the 3 m river samples.
fn densify(pts: &[(Vec2, f32)], step: f32) -> Vec<(Vec2, f32)> {
    let mut out = Vec::new();
    for w in pts.windows(2) {
        let n = ((w[0].0.distance(w[1].0) / step).ceil() as usize).max(1);
        for k in 0..n { let t = k as f32 / n as f32; out.push((w[0].0.lerp(w[1].0, t), w[0].1 + (w[1].1 - w[0].1) * t)); }
    }
    if let Some(l) = pts.last() { out.push(*l); }
    out
}

/// Lava-fall surface height along its centre line; plunges into the splash pool past the foot.
fn flow_y(c: Vec2, pooled: bool) -> f32 {
    let r = (c - VC).length();
    let hi = surface_y(c) + 0.7;
    if !pooled { return hi; }
    hi + (tl::LAVA_Y + 0.2 - hi) * ss(V_R - 7.0, V_R - 0.5, r)
}

fn terrain_mesh() -> Mesh {
    let f = edge_field();
    let nx = ((EXT_MAX.x - EXT_MIN.x) / T_STEP) as usize + 1;
    let nz = ((EXT_MAX.y - EXT_MIN.y) / T_STEP) as usize + 1;
    tl::height_mesh(EXT_MIN, T_STEP, nx, nz, 5.0, &|p| {
        let e = f.at(p);
        (relief(p) + tl::carve(p, e) - tl::under_offset(e), tl::ground_colour(p, e))
    })
}

// ---------------------------------------------------------------- solid blocks (pure)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Wall, Tower, Step, Rail, Barricade, Rock, Perimeter, Cage }

#[derive(Clone, Copy, Debug)]
pub struct Block { pub c: Vec3, pub half: Vec3, pub kind: Kind }

fn blk(kind: Kind, cx: f32, cz: f32, hx: f32, h: f32, hz: f32) -> Block { Block { c: Vec3::new(cx, h * 0.5, cz), half: Vec3::new(hx, h * 0.5, hz), kind } }

fn fixed_blocks() -> Vec<Block> {
    use Kind::*;
    let mut v = Vec::new();
    let t = 1.0;
    // perimeter (invisible; the jagged rock ring is visual)
    v.push(Block { c: Vec3::new(0.0, 10.0, -HALF - t), half: Vec3::new(HALF + 3.0, 10.0, t), kind: Perimeter });
    v.push(Block { c: Vec3::new(0.0, 10.0, HALF + t), half: Vec3::new(HALF + 3.0, 10.0, t), kind: Perimeter });
    v.push(Block { c: Vec3::new(-HALF - t, 10.0, 0.0), half: Vec3::new(t, 10.0, HALF + 3.0), kind: Perimeter });
    v.push(Block { c: Vec3::new(HALF + t, 10.0, 0.0), half: Vec3::new(t, 10.0, HALF + 3.0), kind: Perimeter });
    // gatehouse: ruined curtain wall with breaches, flanking towers
    for (x0, x1, h) in [(-70.0f32, -52.0f32, 9.0f32), (-46.0, -26.0, 6.5), (-22.0, -9.0, 9.0), (9.0, 24.0, 9.0), (30.0, 50.0, 7.5), (56.0, 70.0, 5.5)] {
        v.push(blk(Wall, (x0 + x1) * 0.5, -100.0, (x1 - x0) * 0.5, h, 2.0));
    }
    for x in [-13.0f32, 13.0] { v.push(blk(Tower, x, -100.0, 3.8, 17.0, 3.8)); }
    // Jesse's dais (three 0.32 m steps) and cage
    v.push(blk(Step, 0.0, -118.0, 15.0, 0.32, 9.0));
    v.push(blk(Step, 0.0, -118.0, 12.0, 0.64, 7.0));
    v.push(blk(Step, 0.0, -118.0, 9.0, DAIS_TOP, 5.0));
    let ch = 2.8;
    v.push(Block { c: Vec3::new(0.0, DAIS_TOP + ch * 0.5, -122.6), half: Vec3::new(4.3, ch * 0.5, 0.2), kind: Cage });
    for sx in [-4.1f32, 4.1] { v.push(Block { c: Vec3::new(sx, DAIS_TOP + ch * 0.5, -119.0), half: Vec3::new(0.2, ch * 0.5, 3.7), kind: Cage }); }
    // orc-rat outposts (ruined L-shaped enclosures) and a pillar court
    for (cx, cz, s) in [(-55.0f32, 92.0f32, 1.0f32), (58.0, 78.0, -1.0), (52.0, -32.0, 1.0), (-62.0, -88.0, -1.0), (84.0, -104.0, 1.0)] {
        v.push(blk(Wall, cx, cz - 8.0, 9.0, 3.4, 0.9));
        v.push(blk(Wall, cx - s * 9.0, cz - 2.0, 0.9, 3.0, 6.5));
        v.push(blk(Wall, cx + s * 8.2, cz - 5.0, 0.9, 1.8, 3.0));
        v.push(blk(Tower, cx - s * 8.0, cz - 8.0, 1.8, 7.5, 1.8));
    }
    for (px, pz) in [(-6.0f32, -30.0f32), (6.0, -30.0), (-6.0, -42.0), (6.0, -42.0)] { v.push(blk(Tower, px - 24.0, pz, 1.1, 5.5, 1.1)); }
    // spiked barricades
    for (x, z, rot) in [(-24.0f32, 102.0f32, 0u8), (22.0, 98.0, 0), (-6.0, 76.0, 0), (30.0, 60.0, 1), (-40.0, 50.0, 0), (8.0, 40.0, 0), (-70.0, 5.0, 1), (-35.0, -20.0, 0), (30.0, -40.0, 1), (-15.0, -52.0, 0), (60.0, -45.0, 0), (14.0, -90.0, 0), (-28.0, -78.0, 1), (36.0, -112.0, 0), (-10.0, 94.0, 1), (-60.0, 40.0, 0)] {
        let (hx, hz) = if rot == 0 { (2.4, 0.5) } else { (0.5, 2.4) };
        v.push(blk(Barricade, x, z, hx, 1.7, hz));
    }
    v
}

/// Bridge rails keep walkers on the deck.
fn rail_blocks() -> Vec<Block> {
    let mut v = Vec::new();
    for b in bridges() {
        if b.half.y > b.half.x {
            for s in [-1.0f32, 1.0] { v.push(Block { c: Vec3::new(b.c.x + s * (b.half.x - 0.15), 0.7, b.c.y), half: Vec3::new(0.15, 0.7, b.half.y), kind: Kind::Rail }); }
        } else {
            for s in [-1.0f32, 1.0] { v.push(Block { c: Vec3::new(b.c.x, 0.7, b.c.y + s * (b.half.y - 0.15)), half: Vec3::new(b.half.x, 0.7, 0.15), kind: Kind::Rail }); }
        }
    }
    v
}

/// Jagged basalt outcrops scattered over the plain (kept clear of lava, bridges, the gate lane and the spawn).
fn rock_blocks(existing: &[Block]) -> Vec<Block> {
    let mut v: Vec<Block> = Vec::new();
    let mut n = 0u32;
    while v.len() < 46 && n < 4000 {
        n += 1;
        let (x, z) = ((hash1(n * 3 + 1) * 2.0 - 1.0) * (HALF - 6.0), (hash1(n * 3 + 2) * 2.0 - 1.0) * (HALF - 6.0));
        let r = 1.4 + hash1(n * 3 + 3) * 2.2;
        let h = 3.5 + hash1(n * 7 + 5) * 6.0;
        let p = Vec2::new(x, z);
        if in_hazard(p, r + 3.5) || on_bridge(p, r + 9.0) { continue; }
        if p.distance(SPAWN.xz()) < 22.0 { continue; }
        if x.abs() < 18.0 && z < -78.0 { continue; } // gate lane / boss arena stay open
        if existing.iter().chain(v.iter()).any(|b| b.kind != Kind::Perimeter && (b.c.x - x).abs() < b.half.x + r + 3.5 && (b.c.z - z).abs() < b.half.z + r + 3.5) { continue; }
        v.push(Block { c: Vec3::new(x, h * 0.5, z), half: Vec3::new(r * 0.7, h * 0.5, r * 0.7), kind: Kind::Rock });
    }
    v
}

pub fn blocks() -> &'static Vec<Block> {
    static B: OnceLock<Vec<Block>> = OnceLock::new();
    B.get_or_init(|| {
        let mut v = fixed_blocks();
        // barricades/outposts must not sit in lava
        v.retain(|b| b.kind != Kind::Barricade || !in_hazard(b.c.xz(), 1.5));
        v.extend(rail_blocks());
        let rocks = rock_blocks(&v);
        v.extend(rocks);
        v
    })
}

/// Every static AABB (centre, half) of the level.
#[allow(dead_code)]
pub fn colliders() -> Vec<(Vec3, Vec3)> { blocks().iter().map(|b| (b.c, b.half)).collect() }

// ---------------------------------------------------------------- reachability grid (pure)

const GRID: usize = (HALF * 2.0) as usize;

fn cell_of(p: Vec2) -> (usize, usize) { (((p.x + HALF).floor().max(0.0) as usize).min(GRID - 1), ((p.y + HALF).floor().max(0.0) as usize).min(GRID - 1)) }

/// 1 m occupancy grid: blocked by colliders inflated by the player radius and by lava (bridges optional).
pub fn occupancy(radius: f32, with_bridges: bool) -> Vec<Vec<bool>> {
    // the dais steps are 0.32 m risers (walkable via step-up), everything else blocks
    let cols: Vec<(Vec3, Vec3)> = blocks().iter().filter(|b| b.kind != Kind::Step).map(|b| (b.c, b.half)).collect();
    let mut g = vec![vec![false; GRID]; GRID];
    for (zi, row) in g.iter_mut().enumerate() {
        for (xi, cell) in row.iter_mut().enumerate() {
            let p = Vec2::new(xi as f32 + 0.5 - HALF, zi as f32 + 0.5 - HALF);
            let lava = if with_bridges { in_hazard(p, 0.5) } else { in_hazard_nobridge(p, 0.5) };
            *cell = lava || cols.iter().any(|(c, h)| (p.x - c.x).abs() < h.x + radius && (p.y - c.z).abs() < h.z + radius);
        }
    }
    g
}

fn in_hazard_nobridge(p: Vec2, pad: f32) -> bool {
    CRATERS.iter().any(|&(x, z, r)| p.distance(Vec2::new(x, z)) < r * 1.08 + pad) || paths().iter().filter(|q| q.hazard).any(|q| path_edge_dist(p, q) < pad)
}

pub fn flood(blocked: &[Vec<bool>], start: (usize, usize)) -> Vec<Vec<bool>> {
    let n = blocked.len();
    let mut seen = vec![vec![false; n]; n];
    let mut q = std::collections::VecDeque::new();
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

fn reach() -> &'static Vec<Vec<bool>> {
    static R: OnceLock<Vec<Vec<bool>>> = OnceLock::new();
    R.get_or_init(|| flood(&occupancy(0.45, true), cell_of(SPAWN.xz())))
}

/// Nearest point to `p` (ground level) that is reachable from the spawn with some clearance.
fn snap(p: Vec3) -> Vec3 {
    let g = reach();
    let ok = |x: f32, z: f32| {
        let (cx, cz) = cell_of(Vec2::new(x, z));
        g[cz][cx] && !blocks().iter().any(|b| b.kind != Kind::Step && (x - b.c.x).abs() < b.half.x + 0.7 && (z - b.c.z).abs() < b.half.z + 0.7) && !in_hazard(Vec2::new(x, z), 0.7) && [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].iter().all(|(dx, dz)| { let (a, b) = cell_of(Vec2::new(x + dx * 1.5, z + dz * 1.5)); g[b][a] })
    };
    if ok(p.x, p.z) { return p; }
    for ring in 1..40 {
        let r = ring as f32;
        for k in 0..(ring * 8) {
            let a = k as f32 / (ring * 8) as f32 * std::f32::consts::TAU;
            let (x, z) = (p.x + a.cos() * r, p.z + a.sin() * r);
            if x.abs() < HALF - 2.0 && z.abs() < HALF - 2.0 && ok(x, z) { return Vec3::new(x, p.y, z); }
        }
    }
    p
}

pub fn enemy_spawn_list() -> Vec<(Vec3, EnemyKind)> {
    use EnemyKind::*;
    let p = |x: f32, z: f32, k: EnemyKind| (snap(Vec3::new(x, 0.5, z)), k);
    vec![
        // southern plain
        p(-50.0, 96.0, Rat), p(-60.0, 84.0, Mouse), p(54.0, 82.0, Rat), p(66.0, 90.0, Mouse), p(-8.0, 84.0, Mouse), p(20.0, 70.0, Rat), p(-30.0, 72.0, Mouse), p(50.0, 55.0, Rat),
        p(-18.0, 44.0, Mouse), p(30.0, 42.0, Rat), p(-70.0, 52.0, Mouse), p(100.0, 40.0, Rat),
        // between swiss and cheddar
        p(-45.0, -4.0, Rat), p(-10.0, -8.0, Mouse), p(20.0, -4.0, Rat), p(48.0, -22.0, RatBrute), p(78.0, -12.0, Mouse), p(-70.0, -14.0, Rat), p(0.0, -30.0, Mouse), p(110.0, -10.0, Rat),
        p(-30.0, -38.0, Rat), p(30.0, -50.0, Mouse),
        // north of the cheddar river, boss courtyard and gate
        p(-48.0, -86.0, Rat), p(-20.0, -88.0, Mouse), p(22.0, -86.0, Rat), p(60.0, -78.0, Mouse), p(100.0, -92.0, Rat), p(-110.0, -88.0, Mouse), p(-8.0, -92.0, RatBrute), p(-30.0, -108.0, Rat), p(30.0, -108.0, Mouse),
        p(-18.0, -112.0, RatBrute), p(18.0, -112.0, RatBrute), p(-24.0, -118.0, Mouse), p(24.0, -120.0, Rat), p(0.0, -108.0, Mouse),
    ]
}

pub fn cheese_spawn_list() -> Vec<(Vec3, CheeseKind)> {
    use CheeseKind::*;
    let p = |x: f32, z: f32, k: CheeseKind| (snap(Vec3::new(x, 0.5, z)), k);
    vec![
        p(0.0, 108.0, Good), p(-28.0, 88.0, Good), p(26.0, 90.0, Good), p(-52.0, 64.0, Good), p(44.0, 60.0, Good), p(0.0, 52.0, Good), p(-80.0, 40.0, Good),
        p(-20.0, -4.0, Good), p(35.0, -10.0, Good), p(-55.0, -18.0, Good), p(95.0, -12.0, Good),
        p(-4.0, -60.0 - 8.0, Good), p(-40.0, -90.0, Good), p(40.0, -92.0, Good), p(0.0, -100.0 + 0.0, Good), p(-110.0, -70.0, Good),
        p(-34.0, -8.0, Radioactive), p(28.0, -30.0, Radioactive), p(68.0, 4.0, Radioactive), p(-26.0, -92.0, Radioactive), p(70.0, -98.0, Radioactive), p(-72.0, 64.0, Radioactive),
    ]
}

/// Lava point lights along the rivers (positions only; capped).
fn lava_lights() -> Vec<(Vec3, Color)> {
    let mut v = Vec::new();
    for (pi, q) in paths().iter().enumerate().filter(|(_, q)| q.hazard) {
        let col = match q.kind { gfx::SWISS => Color::srgb(1.0, 0.72, 0.26), gfx::LEICESTER => Color::srgb(1.0, 0.2, 0.06), _ => Color::srgb(1.0, 0.5, 0.1) };
        let mut acc = 40.0;
        let _ = pi;
        for w in q.pts.windows(2) {
            acc += w[0].0.distance(w[1].0);
            if acc >= 68.0 && w[0].0.x.abs() < HALF && w[0].0.y.abs() < HALF + 4.0 {
                acc = 0.0;
                v.push((Vec3::new(w[0].0.x, 3.2, w[0].0.y), col));
            }
        }
    }
    v
}

fn brazier_spots() -> Vec<(Vec3, bool)> {
    let mut v = vec![(Vec3::new(-8.0, 0.0, -95.0), true), (Vec3::new(8.0, 0.0, -95.0), true), (Vec3::new(-10.5, DAIS_TOP, -113.5), true), (Vec3::new(10.5, DAIS_TOP, -113.5), true), (Vec3::new(-16.0, 0.0, -122.0), false), (Vec3::new(16.0, 0.0, -122.0), false)];
    for b in bridges().iter().filter(|b| b.c.y > -110.0 && b.c.x > -110.0).take(5) {
        let (a, c) = if b.half.y > b.half.x { (Vec3::new(b.c.x + 4.6, 0.0, b.c.y + b.half.y), Vec3::new(b.c.x - 4.6, 0.0, b.c.y - b.half.y)) } else { (Vec3::new(b.c.x + b.half.x, 0.0, b.c.y + 4.6), Vec3::new(b.c.x - b.half.x, 0.0, b.c.y - 4.6)) };
        v.push((a, false));
        v.push((c, false));
    }
    for (x, z) in [(-55.0f32, 84.0f32), (58.0, 70.0), (52.0, -40.0), (-62.0, -96.0), (-45.0, -4.0), (30.0, 100.0), (-20.0, 22.0)] { v.push((Vec3::new(x, 0.0, z), false)); }
    v
}

// ---------------------------------------------------------------- components / resources

#[derive(Component)] struct Flame { phase: f32, size: f32 }
#[derive(Component)] struct Pepper { vel: Vec3, spin: Vec3, seed: f32, col: usize }
#[derive(Component)] struct Splat { t: f32, size: f32 }
#[derive(Component)] struct Ember { vel: Vec3, phase: f32 }
#[derive(Component)] struct EyeGlow;
/// Floating crust plate / rock chunk bobbing on a lava surface.
#[derive(Component)] struct Bob { base: Vec3, rot: Quat, ph: f32 }
/// Gas bubble swelling and popping on a lava surface.
#[derive(Component)] struct Bubble { base: Vec3, ph: f32, period: f32, size: f32 }
/// Ember rising off a lava edge; reseeded at a random edge point near the camera when it dies.
#[derive(Component)] struct EdgeEmber { age: f32, life: f32, vel: Vec3 }

#[derive(Resource)]
struct Anim {
    river: [Handle<StandardMaterial>; 3],
    flow: [Handle<StandardMaterial>; 3],
    crater: [Handle<StandardMaterial>; 3],
    eye: Handle<StandardMaterial>,
    cracks: [Handle<StandardMaterial>; 2],
    crust: [Handle<StandardMaterial>; 2],
    splats: Vec<Entity>,
}

// ---------------------------------------------------------------- builder helper

struct B<'a, 'w, 's> { cmd: &'a mut Commands<'w, 's>, meshes: &'a mut Assets<Mesh> }
type Mat = Handle<StandardMaterial>;

impl B<'_, '_, '_> {
    fn spawn(&mut self, mesh: Handle<Mesh>, mat: &Mat, tf: Transform) -> Entity {
        self.cmd.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), tf, LevelEntity)).id()
    }
    fn stone(&mut self, c: Vec3, size: Vec3, mat: &Mat) -> Entity {
        let m = self.meshes.add(metric_cuboid(size));
        self.spawn(m, mat, Transform::from_translation(c))
    }
    fn cube(&mut self, c: Vec3, size: Vec3, rot: Quat, mat: &Mat) -> Entity {
        let m = self.meshes.add(Cuboid::new(size.x, size.y, size.z));
        self.spawn(m, mat, Transform::from_translation(c).with_rotation(rot))
    }
    fn cyl(&mut self, c: Vec3, r: f32, h: f32, mat: &Mat) -> Entity {
        let m = self.meshes.add(Cylinder::new(r, h));
        self.spawn(m, mat, Transform::from_translation(c))
    }
    fn cone(&mut self, c: Vec3, r: f32, h: f32, sides: u32, rot: Quat, mat: &Mat) -> Entity {
        let m = self.meshes.add(Cone::new(r, h).mesh().resolution(sides));
        self.spawn(m, mat, Transform::from_translation(c).with_rotation(rot))
    }
    fn frustum(&mut self, c: Vec3, r_top: f32, r_bot: f32, h: f32, sides: u32, mat: &Mat) -> Entity {
        let m = self.meshes.add(ConicalFrustum { radius_top: r_top, radius_bottom: r_bot, height: h }.mesh().resolution(sides));
        self.spawn(m, mat, Transform::from_translation(c))
    }
    fn solid(&mut self, c: Vec3, half: Vec3) { self.cmd.spawn((Transform::from_translation(c), Solid { half }, LevelEntity)); }
    fn point(&mut self, pos: Vec3, color: Color, intensity: f32, range: f32) {
        self.cmd.spawn((PointLight { color, intensity, range, shadow_maps_enabled: false, ..default() }, Transform::from_translation(pos), LevelEntity));
    }
}

fn emissive_mat(mats: &mut Assets<StandardMaterial>, c: LinearRgba) -> Mat {
    mats.add(StandardMaterial { base_color: Color::BLACK, emissive: c, perceptual_roughness: 0.6, ..default() })
}

// ---------------------------------------------------------------- build

/// Dev aid: `CHEESE_VOLCANO_SPAWN=x,z` starts the player elsewhere (e.g. in a lava river to test the hazard).
fn spawn_override() -> Vec3 {
    if let Ok(s) = std::env::var("CHEESE_VOLCANO_SPAWN") {
        let v: Vec<f32> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        if v.len() == 2 { return Vec3::new(v[0], 0.5, v[1]); }
    }
    SPAWN
}

#[allow(clippy::too_many_arguments)]
fn build_volcano(
    level: Res<LevelId>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
    mut spec: ResMut<LevelSpec>,
) {
    if *level != LevelId::Volcano { return; }
    let mut rng = StdRng::seed_from_u64(0x00_0D00_4D);
    let mut b = B { cmd: &mut commands, meshes: &mut meshes };

    // ---- light, haze
    b.cmd.spawn((DirectionalLight { illuminance: 9_000.0, shadow_maps_enabled: true, ..default() }, Transform::default().looking_to(Vec3::new(0.25, -0.62, -0.74), Vec3::Y), VolumetricLight, LevelEntity));
    b.cmd.spawn((
        FogVolume { fog_color: Color::srgb(0.9, 0.34, 0.14), density_factor: 0.0012, absorption: 0.08, scattering: 0.4, ..default() },
        Transform::from_scale(Vec3::new(HALF * 2.4, 70.0, HALF * 2.4)).with_translation(Vec3::new(0.0, 30.0, 0.0)),
        LevelEntity,
    ));

    // ---- materials
    let basalt = mats.add(tex_pbr(&server, "desert", "rock_cliff", Vec2::splat(1.0 / 9.0), Color::srgb(0.2, 0.17, 0.16), 0.9, 0.0));
    let stone = mats.add(tex_pbr(&server, "city", "brick_worn", Vec2::splat(1.0 / 3.0), Color::srgb(0.36, 0.27, 0.23), 0.9, 0.0));
    let iron = mats.add(StandardMaterial { base_color: Color::srgb(0.07, 0.06, 0.065), metallic: 0.85, perceptual_roughness: 0.5, ..default() });
    let bone = mats.add(StandardMaterial { base_color: Color::srgb(0.46, 0.4, 0.3), perceptual_roughness: 0.8, ..default() });
    let ember_core = emissive_mat(&mut mats, glow(5.0, 1.6, 0.25));
    let tex_river: [Handle<Image>; 3] = [images.add(gfx::lava_image(gfx::CHEDDAR, 11)), images.add(gfx::lava_image(gfx::SWISS, 23)), images.add(gfx::lava_image(gfx::LEICESTER, 37))];
    let lava_mat = |mats: &mut Assets<StandardMaterial>, img: &Handle<Image>, e: f32| {
        mats.add(StandardMaterial { base_color: Color::srgb(0.12, 0.03, 0.0), emissive: glow(e, e, e), emissive_texture: Some(img.clone()), perceptual_roughness: 0.35, double_sided: true, cull_mode: None, ..default() })
    };
    let river: [Mat; 3] = std::array::from_fn(|i| lava_mat(&mut mats, &tex_river[i], RIVER_E[i]));
    let crater: [Mat; 3] = std::array::from_fn(|i| lava_mat(&mut mats, &tex_river[i], CRATER_E[i]));
    let flow: [Mat; 3] = std::array::from_fn(|i| lava_mat(&mut mats, &tex_river[i], FLOW_E[i]));
    let halo_mat: [Mat; 3] = [Color::linear_rgb(1.8, 0.42, 0.05), Color::linear_rgb(1.7, 0.85, 0.15), Color::linear_rgb(1.8, 0.28, 0.06)].map(|c| fx::cone_material(&mut mats, c));
    let crack_img = images.add(gfx::crack_image(5));
    let crack_mat = |mats: &mut Assets<StandardMaterial>, tile: f32, k: f32, rot: f32| {
        mats.add(StandardMaterial {
            base_color: Color::linear_rgb(k, k, k), base_color_texture: Some(crack_img.clone()), unlit: true, alpha_mode: AlphaMode::Add,
            uv_transform: Affine2::from_scale_angle_translation(Vec2::splat(1.0 / tile), rot, Vec2::new(0.3, 0.2)), ..default()
        })
    };
    // the overlay quad's uv spans the whole plane once: scale = plane / tile_m
    let cracks = [crack_mat(&mut mats, 36.0, 2.2, 0.0), crack_mat(&mut mats, 58.0, 1.5, 0.6)];

    // ---- ground: gentle visual heightfield (<= ~0.1 m relief on the plain, mounds outside) with lava banks carved into it.
    // Colliders and spawns stay on the flat y=0 plane; the lava surface sits LAVA_Y below it.
    let ground_mat = {
        let mut g = tex_pbr(&server, "desert", "rock_dry", Vec2::splat(1.0), Color::srgb(0.52, 0.41, 0.36), 0.95, 0.0);
        g.emissive = LinearRgba::new(0.010, 0.0035, 0.001, 1.0); // furnace bounce: the plain is never pure black
        g.reflectance = 0.1; // grazing-angle sky reflections on the carved banks washed out to flat yellow otherwise
        mats.add(g)
    };
    let tm = b.meshes.add(terrain_mesh());
    b.spawn(tm, &ground_mat, Transform::IDENTITY);
    // flat slabs beyond the heightfield so the horizon has ground
    for (cx, cz, sx, sz) in [(-437.5f32, 0.0f32, 525.0f32, 1400.0f32), (437.5, 0.0, 525.0, 1400.0), (0.0, -464.0, 350.0, 472.0), (0.0, 437.5, 350.0, 525.0)] {
        let m = b.meshes.add(metric_cuboid(Vec3::new(sx, 1.0, sz)));
        b.spawn(m, &ground_mat, Transform::from_xyz(cx, -0.5, cz));
    }
    // global glowing-crack overlay follows the heightfield and fades out near lava (the bank strips carry their own cracks)
    let fld0 = edge_field();
    let cn = ((HALF * 2.0 + 20.0) / T_STEP) as usize + 1;
    let overlay = b.meshes.add(tl::height_mesh(Vec2::splat(-HALF - 10.0), T_STEP, cn, cn, 1.0, &|p| {
        let m = tl::ss(3.0, 5.0, fld0.at(p));
        (ground_y(p) + 0.05, [m, m, m, 1.0])
    }));
    for c in cracks.iter() {
        b.cmd.spawn((Mesh3d(overlay.clone()), MeshMaterial3d(c.clone()), NotShadowCaster, LevelEntity));
    }

    // ---- the volcano
    let mm = b.meshes.add(mountain_mesh());
    let mut mmat = tex_pbr(&server, "desert", "rock_cliff", Vec2::splat(1.0 / 14.0), Color::srgb(0.2, 0.16, 0.145), 0.92, 0.0);
    mmat.double_sided = true;
    mmat.cull_mode = None;
    let mountain_mat = mats.add(mmat);
    let spire_mat = mats.add(tex_pbr(&server, "desert", "rock_cliff", Vec2::splat(0.55), Color::srgb(0.2, 0.17, 0.16), 0.9, 0.0));
    let spires: Vec<Handle<Mesh>> = (0..4).map(|i| b.meshes.add(gfx::spire_mesh(i * 7 + 3))).collect();
    b.spawn(mm, &mountain_mat, Transform::default());

    // ---- molten cheese: crusted lava surfaces lying in carved channels (banks, crust, glowing cracks, heat halo)
    let crust_img = images.add(gfx::crust_image(9));
    let crust_mat = |mats: &mut Assets<StandardMaterial>| mats.add(StandardMaterial {
        base_color: Color::WHITE, base_color_texture: Some(crust_img.clone()), alpha_mode: AlphaMode::Blend, unlit: true, perceptual_roughness: 0.85, double_sided: true, cull_mode: None,
        uv_transform: Affine2::from_scale(Vec2::splat(2.0)), depth_bias: 1.0, ..default()
    });
    let crust: [Mat; 2] = [crust_mat(&mut mats), crust_mat(&mut mats)];
    let crack_add = mats.add(StandardMaterial { base_color: Color::WHITE, base_color_texture: Some(crack_img.clone()), unlit: true, alpha_mode: AlphaMode::Add, double_sided: true, cull_mode: None, depth_bias: 2.0, ..default() });
    let fld = edge_field();
    let tint = |k: u8| match k { gfx::SWISS => [1.7f32, 1.1, 0.2], gfx::LEICESTER => [1.7, 0.22, 0.06], _ => [1.7, 0.68, 0.09] };
    let mut bank = tl::MeshAcc::default();
    let mut crack_acc = tl::MeshAcc::default();
    let mut halo_acc: [tl::MeshAcc; 3] = Default::default();
    const ES_BANK: [f32; 13] = [-0.3, -0.1, 0.1, 0.3, 0.55, 0.8, 1.05, 1.3, 1.6, 1.9, 2.2, 2.6, 3.2];
    const ES_CRACK: [f32; 10] = [0.0, 0.3, 0.65, 1.0, 1.6, 2.3, 3.2, 4.3, 5.6, 7.0];
    const ES_HALO: [f32; 6] = [3.4, 2.4, 1.6, 0.9, 0.4, 0.0];
    let bank_v = |p: Vec2, _e: f32, _s: f32| {
        let e = fld.at(p);
        let mut c = tl::ground_colour(p, e);
        let k = 0.4 + 0.55 * tl::ss(0.0, 2.2, e.max(0.0));
        for ch in &mut c[..3] { *ch *= k; }
        tl::V { p: Vec3::new(p.x, ground_y(p) + 0.02, p.y), uv: [p.x / 5.0, p.y / 5.0], c }
    };
    let crack_v = move |kind: u8| move |p: Vec2, _e: f32, _s: f32| {
        let e = fld.at(p).max(0.0);
        let t = tint(kind);
        let h = 0.55 * (1.0 - tl::ss(0.0, 5.5, e)).powf(2.2) * (0.45 + 1.1 * tl::fbm(p.x * 0.35, p.y * 0.35, 61, 3));
        tl::V { p: Vec3::new(p.x, ground_y(p) + 0.035, p.y), uv: [p.x / 14.0, p.y / 14.0], c: [t[0] * h, t[1] * h, t[2] * h, 1.0] }
    };
    let halo_v = |p: Vec2, e: f32, _s: f32| {
        let _ = e;
        tl::V { p: Vec3::new(p.x, ground_y(p) + 0.06, p.y), uv: [0.0, 0.0], c: [1.0, 1.0, 1.0, 0.07 * (1.0 - tl::ss(0.0, 3.4, fld.at(p).max(0.0))).powf(2.0)] }
    };
    let river_y = |c: Vec2| { let sy = surface_y(c); tl::LAVA_Y + 0.04 + (sy + 0.12 - (tl::LAVA_Y + 0.04)) * ss(0.0, 0.4, sy) };
    let crust_lat: [(f32, f32, f32); 8] = [(-1.0, 0.0, 0.95), (-0.85, 0.0, 0.8), (-0.55, 0.0, 0.32), (-0.25, 0.0, 0.05), (0.25, 0.0, 0.05), (0.55, 0.0, 0.32), (0.85, 0.0, 0.8), (1.0, 0.0, 0.95)];
    for (pi, q) in paths().iter().enumerate() {
        let k = q.kind as usize;
        if !q.hazard { continue; } // the decorative moat under the volcano's foot is gone: the splash pools replace it
        let dense = densify(&q.pts, 1.0);
        let body = b.meshes.add(gfx::ribbon(&q.pts, &[(-1.0, 0.0, 1.0), (-0.5, 0.0, 1.0), (0.5, 0.0, 1.0), (1.0, 0.0, 1.0)], &|_, c| river_y(c)));
        b.cmd.spawn((Mesh3d(body), MeshMaterial3d(river[k].clone()), NotShadowCaster, LevelEntity));
        let cm = b.meshes.add(gfx::ribbon(&q.pts, &crust_lat, &|_, c| river_y(c) + 0.035));
        b.cmd.spawn((Mesh3d(cm), MeshMaterial3d(crust[0].clone()), NotShadowCaster, LevelEntity));
        if !q.hazard { let _ = pi; continue; }
        for side in [-1.0f32, 1.0] {
            bank.push_rows(&tl::bank_rows(&dense, side, &ES_BANK, &bank_v));
            crack_acc.push_rows(&tl::bank_rows(&dense, side, &ES_CRACK, &crack_v(q.kind)));
            halo_acc[k].push_rows(&tl::bank_rows(&dense, side, &ES_HALO, &halo_v));
        }
    }
    for (i, &(az, kind)) in FLOWS.iter().enumerate() {
        let pooled = has_pool(az);
        let mut pts = flow_path(az, i);
        pts.retain(|(p, _)| (*p - VC).length() < if pooled { V_R - 0.5 } else { V_R - 5.0 });
        let k = kind as usize;
        let body = b.meshes.add(gfx::ribbon(&pts, &[(-1.0, 0.0, 1.0), (-0.5, 0.0, 1.0), (0.5, 0.0, 1.0), (1.0, 0.0, 1.0)], &|_, c| flow_y(c, pooled)));
        b.cmd.spawn((Mesh3d(body), MeshMaterial3d(flow[k].clone()), NotShadowCaster, LevelEntity));
        let cm = b.meshes.add(gfx::ribbon(&pts, &crust_lat, &|_, c| flow_y(c, pooled) + 0.03));
        b.cmd.spawn((Mesh3d(cm), MeshMaterial3d(crust[0].clone()), NotShadowCaster, LevelEntity));
        let halo = b.meshes.add(gfx::ribbon(&pts, &[(-1.0, -4.0, 0.0), (-1.0, 0.0, 0.05), (-0.6, 0.0, 0.0), (0.6, 0.0, 0.0), (1.0, 0.0, 0.05), (1.0, 4.0, 0.0)], &|_, c| flow_y(c, pooled) + 0.3));
        b.cmd.spawn((Mesh3d(halo), MeshMaterial3d(halo_mat[k].clone()), NotShadowCaster, LevelEntity));
    }
    // crater lake inside the summit
    let lake = b.meshes.add(gfx::disc(VC, V_RIM - 5.0, V_H - 11.0, 1.0, 1.0));
    b.cmd.spawn((Mesh3d(lake), MeshMaterial3d(crater[0].clone()), NotShadowCaster, LevelEntity));
    // round lava bodies: craters on the plain and splash pools at the foot of each lava-fall (bowl + lava + crust + cracks + halo)
    let mut bowls: Vec<(Vec2, f32, u8, bool)> = CRATERS.iter().enumerate().map(|(i, &(x, z, r))| (Vec2::new(x, z), r * CRATER_K, ((i * 7 + (x as i32).unsigned_abs() as usize) % 3) as u8, false)).collect();
    bowls.extend(pools().iter().map(|&(c, r, k)| (c, r, k, true)));
    for (i, &(c, r, kind, pool)) in bowls.iter().enumerate() {
        let k = kind as usize;
        let d = b.meshes.add(tl::disc_mesh(c, r, tl::LAVA_Y + 0.04, 32, 8.0));
        b.cmd.spawn((Mesh3d(d), MeshMaterial3d(if pool { flow[k].clone() } else { crater[k].clone() }), NotShadowCaster, LevelEntity));
        let ring: Vec<(Vec2, f32)> = (0..=40).map(|j| { let a = j as f32 / 40.0 * std::f32::consts::TAU; (c + Vec2::new(a.cos(), a.sin()) * r, 0.0) }).collect();
        let crust_v = |p: Vec2, e: f32, _s: f32| tl::V { p: Vec3::new(p.x, tl::LAVA_Y + 0.075, p.y), uv: [p.x / 8.0, p.y / 8.0], c: [1.0, 1.0, 1.0, 0.95 * (1.0 - ss(0.0, 2.2, -e))] };
        let cm = tl::rows_mesh(&tl::bank_rows(&ring, -1.0, &[0.0, -0.4, -0.9, -1.5, -2.2], &crust_v));
        let cmh = b.meshes.add(cm);
        b.cmd.spawn((Mesh3d(cmh), MeshMaterial3d(crust[1].clone()), NotShadowCaster, LevelEntity));
        bank.push_rows(&tl::bank_rows(&ring, -1.0, &ES_BANK, &bank_v));
        crack_acc.push_rows(&tl::bank_rows(&ring, -1.0, &ES_CRACK, &crack_v(kind)));
        halo_acc[k].push_rows(&tl::bank_rows(&ring, -1.0, &ES_HALO, &halo_v));
        // broken basalt lip chunks resting on the rim
        for j in 0..(if pool { 10 } else { 6 }) {
            let a = j as f32 / 6.0 * std::f32::consts::TAU + hash1(i as u32 * 11 + j) * 0.9;
            let rr = r + 0.5 + 1.2 * hash1(i as u32 * 13 + j);
            let sz = 0.18 + 0.32 * hash1(i as u32 * 17 + j) * if pool { 1.8 } else { 1.0 };
            let p = c + Vec2::new(a.cos(), a.sin()) * rr;
            b.cone(Vec3::new(p.x, ground_y(p) + sz * 0.5, p.y), sz * 0.8, sz * 1.9, 5, Quat::from_euler(EulerRot::YXZ, a * 3.0, (hash1(j * 5) - 0.5) * 0.7, (hash1(j * 7) - 0.5) * 0.7), &basalt);
        }
    }
    let bm = b.meshes.add(bank.into_mesh());
    b.cmd.spawn((Mesh3d(bm), MeshMaterial3d(ground_mat.clone()), LevelEntity));
    let cm = b.meshes.add(crack_acc.into_mesh());
    b.cmd.spawn((Mesh3d(cm), MeshMaterial3d(crack_add.clone()), NotShadowCaster, LevelEntity));
    for (k, acc) in halo_acc.into_iter().enumerate() {
        let hm = b.meshes.add(acc.into_mesh());
        b.cmd.spawn((Mesh3d(hm), MeshMaterial3d(halo_mat[k].clone()), NotShadowCaster, LevelEntity));
    }

    // ---- Saurind's tower, burning eye, rim fortifications
    let eye = build_tower(&mut b, &mut mats, &mut images, &basalt, &iron, &stone, &ember_core, &mut rng);

    // ---- bridges
    for br in bridges() {
        let along_z = br.half.y > br.half.x;
        let (sx, sz) = (br.half.x * 2.0, br.half.y * 2.0);
        b.stone(Vec3::new(br.c.x, 0.15, br.c.y), Vec3::new(sx, 0.3, sz), &stone);
        // piers in the lava + a few missing-plank gaps drawn as dark patches
        let n = ((if along_z { sz } else { sx }) / 6.0) as i32;
        for k in 0..=n {
            let t = -0.5 + k as f32 / n.max(1) as f32;
            let off = if along_z { Vec3::new(0.0, 0.0, t * (sz - 1.0)) } else { Vec3::new(t * (sx - 1.0), 0.0, 0.0) };
            b.cyl(Vec3::new(br.c.x, -0.45, br.c.y) + off, 0.9, 1.5, &basalt);
        }
        let axis = if along_z { Vec3::Z } else { Vec3::X };
        let perp = if along_z { Vec3::X } else { Vec3::Z };
        let len = if along_z { br.half.y } else { br.half.x };
        for side in [-1.0f32, 1.0] {
            let wall = if along_z { br.half.x - 0.15 } else { br.half.y - 0.15 };
            let rail_c = Vec3::new(br.c.x, 0.0, br.c.y) + perp * side * wall;
            b.stone(rail_c + Vec3::Y * 0.85, if along_z { Vec3::new(0.3, 1.1, len * 2.0) } else { Vec3::new(len * 2.0, 1.1, 0.3) }, &stone);
            let mut t = -len + 1.5;
            while t < len {
                b.cone(rail_c + axis * t + Vec3::Y * 1.75, 0.2, 0.9, 5, Quat::IDENTITY, &iron);
                t += 4.2;
            }
        }
    }

    // ---- solid blocks (render + collide)
    for blk in blocks() {
        let (c, h) = (blk.c, blk.half);
        match blk.kind {
            Kind::Perimeter => {}
            Kind::Wall => {
                b.stone(c, h * 2.0, &stone);
                // crenellations along the top
                let along_x = h.x > h.z;
                let len = if along_x { h.x * 2.0 } else { h.z * 2.0 };
                let mut t = -len * 0.5 + 0.8;
                let mut i = 0;
                while t < len * 0.5 - 0.4 {
                    if hash1((c.x * 7.0 + c.z * 3.0) as u32 + i) > 0.3 {
                        let off = if along_x { Vec3::new(t, 0.0, 0.0) } else { Vec3::new(0.0, 0.0, t) };
                        let sz = if along_x { Vec3::new(1.2, 1.1, h.z * 2.0 + 0.2) } else { Vec3::new(h.x * 2.0 + 0.2, 1.1, 1.2) };
                        b.stone(c + off + Vec3::Y * (h.y + 0.55), sz, &stone);
                    }
                    t += 2.6;
                    i += 1;
                }
                // fallen rubble
                for k in 0..3 {
                    let rv = Vec3::new((hash1(k * 3 + c.x as u32) - 0.5) * h.x * 2.0, 0.4, h.z + 1.0 + hash1(k * 5) * 1.5);
                    b.cube(c * Vec3::new(1.0, 0.0, 1.0) + rv, Vec3::new(1.0, 0.8, 1.2), Quat::from_rotation_y(k as f32 * 1.3), &stone);
                }
            }
            Kind::Tower => {
                b.stone(c, h * 2.0, &stone);
                let top = c.y + h.y;
                b.stone(Vec3::new(c.x, top + 0.4, c.z), Vec3::new(h.x * 2.0 + 1.0, 0.8, h.z * 2.0 + 1.0), &stone);
                for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    b.cone(Vec3::new(c.x + sx * (h.x + 0.1), top + 1.7, c.z + sz * (h.z + 0.1)), 0.4, 1.8, 5, Quat::IDENTITY, &iron);
                }
                // glowing arrow-slit on the south face
                if h.y > 4.0 { b.cube(Vec3::new(c.x, c.y + h.y * 0.35, c.z + h.z + 0.04), Vec3::new(0.35, 1.6, 0.1), Quat::IDENTITY, &ember_core); }
            }
            Kind::Step => { b.stone(c, h * 2.0, &basalt); }
            Kind::Rail => {}
            Kind::Barricade => {
                let along_x = h.x > h.z;
                b.cube(c - Vec3::Y * 0.5, h * 2.0 * Vec3::new(1.0, 0.4, 1.0), Quat::IDENTITY, &bone);
                let n = 5;
                for i in 0..n {
                    let t = (i as f32 / (n - 1) as f32 - 0.5) * 2.0 * (if along_x { h.x } else { h.z } - 0.3);
                    let off = if along_x { Vec3::new(t, 0.0, 0.0) } else { Vec3::new(0.0, 0.0, t) };
                    let lean = if i % 2 == 0 { 0.5 } else { -0.5 };
                    let rot = if along_x { Quat::from_rotation_z(lean * 0.4) * Quat::from_rotation_x(0.45) } else { Quat::from_rotation_x(lean * 0.4) * Quat::from_rotation_z(-0.45) };
                    b.cone(c + off + Vec3::Y * 0.2, 0.18, 2.4, 5, rot, &bone);
                }
                b.cube(c + Vec3::Y * 0.2, Vec3::new(h.x * 2.0, 0.18, h.z * 2.0), Quat::IDENTITY, &iron);
            }
            Kind::Rock => {
                let r = h.x / 0.7;
                let hh = h.y * 2.0;
                let seed = (c.x * 13.0 + c.z * 7.0) as u32;
                for k in 0..3u32 {
                    let (dx, dz) = if k == 0 { (0.0, 0.0) } else { ((hash1(seed + k) - 0.5) * r * 1.5, (hash1(seed + k * 9) - 0.5) * r * 1.5) };
                    let s = if k == 0 { 1.0 } else { 0.5 + 0.3 * hash1(seed + k * 3) };
                    let rot = Quat::from_rotation_y(hash1(seed + k * 5) * 6.28);
                    b.spawn(spires[(seed + k) as usize % 4].clone(), &spire_mat, Transform::from_xyz(c.x + dx, -0.4, c.z + dz).with_rotation(rot).with_scale(Vec3::new(r * s * 1.05, hh * s, r * s * 1.05)));
                }
            }
            Kind::Cage => {
                // iron bars
                let along_x = h.x > h.z;
                let n = ((if along_x { h.x } else { h.z }) * 2.0 / 0.45) as i32;
                for i in 0..=n {
                    let t = (i as f32 / n as f32 - 0.5) * 2.0 * (if along_x { h.x } else { h.z });
                    let p = c - Vec3::Y * (h.y - 0.0) + if along_x { Vec3::new(t, h.y, 0.0) } else { Vec3::new(0.0, h.y, t) };
                    b.cyl(p, 0.05, h.y * 2.0, &iron);
                }
                b.cube(c + Vec3::Y * (h.y - 0.05), h * 2.0 * Vec3::new(1.0, 0.0, 1.0) + Vec3::new(0.0, 0.1, 0.0) + Vec3::new(0.1, 0.0, 0.1), Quat::IDENTITY, &iron);
            }
        }
        b.solid(c, h);
    }
    // cage roof
    b.cube(Vec3::new(0.0, DAIS_TOP + 2.85, -119.0), Vec3::new(8.8, 0.12, 7.6), Quat::IDENTITY, &iron);
    for z in [-122.6f32, -115.6] { b.cube(Vec3::new(0.0, DAIS_TOP + 3.1, z), Vec3::new(0.2, 0.7, 0.2), Quat::IDENTITY, &ember_core); }

    // ---- jagged rock ring: the plain is walled in by black spires
    let ring_c = Vec2::ZERO;
    let mut n = 0u32;
    for side in 0..4 {
        for i in 0..22 {
            n += 1;
            let t = (i as f32 / 22.0 - 0.5) * 2.0 * (HALF + 14.0);
            let off = HALF + 5.0 + hash1(n) * 8.0;
            let (x, z) = match side { 0 => (t, off), 1 => (t, -off - 6.0), 2 => (off, t), _ => (-off, t) };
            if side == 1 { continue; } // the north edge is the volcano's foot
            let r = 5.0 + hash1(n * 3) * 7.0;
            let h = 14.0 + hash1(n * 5) * 26.0;
            b.spawn(spires[n as usize % 4].clone(), &spire_mat, Transform::from_xyz(x + ring_c.x, -2.0, z + ring_c.y).with_rotation(Quat::from_rotation_y(hash1(n * 7) * 6.28)).with_scale(Vec3::new(r * 1.2, h, r * 1.2)));
        }
    }
    // distant ridge of tall spires for the horizon
    for i in 0..46 {
        let ang = (i as f32 / 46.0) * std::f32::consts::TAU + hash1(i) * 0.1;
        let (s, c) = ang.sin_cos();
        if c < -0.2 { continue; } // not behind the volcano
        let d = 230.0 + hash1(i * 3 + 1) * 130.0;
        let r = 16.0 + hash1(i * 5) * 28.0;
        let h = 40.0 + hash1(i * 7) * 80.0;
        b.spawn(spires[i as usize % 4].clone(), &spire_mat, Transform::from_xyz(s * d, -3.0, c * d).with_rotation(Quat::from_rotation_y(hash1(i * 11) * 6.28)).with_scale(Vec3::new(r * 1.3, h, r * 1.3)));
    }
    // loose debris: shards of black rock strewn over the plain (shared meshes, no collision)
    let mut placed = 0;
    let mut dn = 0u32;
    while placed < 520 && dn < 4000 {
        dn += 1;
        let (x, z) = ((hash1(dn * 5 + 1) * 2.0 - 1.0) * HALF, (hash1(dn * 5 + 2) * 2.0 - 1.0) * HALF);
        if in_hazard(Vec2::new(x, z), 1.0) || on_bridge(Vec2::new(x, z), 1.0) { continue; }
        placed += 1;
        let s = 0.25 + hash1(dn * 5 + 3).powi(2) * 1.1;
        b.spawn(spires[dn as usize % 4].clone(), &spire_mat, Transform::from_xyz(x, -0.05, z).with_rotation(Quat::from_euler(EulerRot::YXZ, hash1(dn * 5 + 4) * 6.28, (hash1(dn * 5 + 5) - 0.5) * 0.6, (hash1(dn * 7) - 0.5) * 0.6)).with_scale(Vec3::new(s * 1.4, s * (0.6 + hash1(dn * 3) * 0.9), s * 1.4)));
    }

    // mid-size boulders (1.5-5 m) so the 20-130 m band has silhouettes and scale cues; no collision, kept off the spawn
    let mut placed = 0;
    let mut bn = 0u32;
    while placed < 90 && bn < 3000 {
        bn += 1;
        let (x, z) = ((hash1(bn * 11 + 1) * 2.0 - 1.0) * HALF, (hash1(bn * 11 + 2) * 2.0 - 1.0) * HALF);
        let pt = Vec2::new(x, z);
        if in_hazard(pt, 4.0) || on_bridge(pt, 4.0) || pt.distance(Vec2::new(0.0, HALF - 20.0)) < 16.0 { continue; }
        placed += 1;
        let r = 1.2 + hash1(bn * 11 + 3).powi(2) * 3.2;
        let h = r * (0.9 + hash1(bn * 11 + 4) * 1.6);
        b.spawn(spires[bn as usize % 4].clone(), &spire_mat, Transform::from_xyz(x, -0.2, z).with_rotation(Quat::from_euler(EulerRot::YXZ, hash1(bn * 11 + 5) * 6.28, (hash1(bn * 11 + 6) - 0.5) * 0.25, (hash1(bn * 11 + 7) - 0.5) * 0.25)).with_scale(Vec3::new(r * 1.3, h, r * 1.3)));
    }
    // second ridge layer between the wall and the far ridge (fog separates the layers)
    for i in 0..40 {
        let ang = (i as f32 / 40.0) * std::f32::consts::TAU + hash1(i + 500) * 0.15;
        let (s, c) = ang.sin_cos();
        if c < -0.2 { continue; }
        let d = 165.0 + hash1(i * 3 + 501) * 60.0;
        let r = 9.0 + hash1(i * 5 + 502) * 14.0;
        let h = 22.0 + hash1(i * 7 + 503) * 45.0;
        b.spawn(spires[i as usize % 4].clone(), &spire_mat, Transform::from_xyz(s * d, -3.0, c * d).with_rotation(Quat::from_rotation_y(hash1(i * 11 + 504) * 6.28)).with_scale(Vec3::new(r * 1.3, h, r * 1.3)));
    }

    // ---- braziers + flames
    let flame_img = images.add(gfx::flame_image());
    let flame_mat = mats.add(StandardMaterial { base_color: Color::linear_rgb(1.5, 0.7, 0.2), base_color_texture: Some(flame_img), unlit: true, alpha_mode: AlphaMode::Add, double_sided: true, cull_mode: None, ..default() });
    let quad = b.meshes.add(Rectangle::new(1.0, 1.0));
    let mut lit = 0;
    for (p, with_light) in brazier_spots() {
        b.cyl(p + Vec3::Y * 0.7, 0.28, 1.4, &iron);
        b.cyl(p + Vec3::Y * 1.5, 0.62, 0.32, &iron);
        b.cyl(p + Vec3::Y * 1.62, 0.5, 0.12, &ember_core);
        b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(flame_mat.clone()), Transform::from_translation(p + Vec3::Y * 2.35).with_scale(Vec3::new(1.3, 1.9, 1.0)), Flame { phase: rng.random_range(0.0..6.28), size: 1.0 }, NotShadowCaster, LevelEntity));
        if with_light && lit < 8 {
            lit += 1;
            b.point(p + Vec3::Y * 2.6, Color::srgb(1.0, 0.5, 0.16), 8.0e6, 22.0);
        }
    }
    // crater flares: tall flames licking from some craters
    for (i, &(x, z, r)) in CRATERS.iter().enumerate().filter(|(i, c)| i % 2 == 0 && c.2 >= 4.0) {
        let _ = i;
        b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(flame_mat.clone()), Transform::from_xyz(x, r * 0.9, z).with_scale(Vec3::new(r * 1.1, r * 1.7, 1.0)), Flame { phase: rng.random_range(0.0..6.28), size: 1.0 }, NotShadowCaster, LevelEntity));
    }
    // lava point lights
    let lights = lava_lights();
    for (p, c) in &lights { b.point(*p, *c, 3.0e7, 46.0); }
    for &(x, z, r) in CRATERS.iter().filter(|c| c.2 >= 4.5) { b.point(Vec3::new(x, 2.4, z), Color::srgb(1.0, 0.45, 0.1), 1.6e7, 30.0 + r); }
    for &(c, r, _) in pools().iter() { b.point(Vec3::new(c.x, 3.0, c.y), Color::srgb(1.0, 0.45, 0.1), 2.5e7, 40.0 + r); }

    // ---- ash, smoke
    let steam_img = images.add(fx::decal_image(fx::Decal::Steam, 121));
    let mk_puff = |mats: &mut Assets<StandardMaterial>, glow_c: LinearRgba| mats.add(StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, 0.0), base_color_texture: Some(steam_img.clone()), emissive: glow_c, alpha_mode: AlphaMode::Blend, perceptual_roughness: 1.0, reflectance: 0.0, double_sided: true, cull_mode: None, ..default() });
    let plume = if std::env::var_os("CHEESE_NOPLUME").is_some() { 0 } else { 22 };
    for i in 0..plume {
        let m = mk_puff(&mut mats, glow(0.16, 0.035, 0.006));
        let base = Vec3::new(rng.random_range(-14.0..14.0), V_H - 6.0, VC.y + rng.random_range(-12.0..12.0));
        b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(m.clone()), Transform::from_translation(base).with_scale(Vec3::splat(1.0)), fx::Steam { base, drift: Vec3::new(rng.random_range(10.0..20.0), rng.random_range(34.0..46.0), rng.random_range(-12.0..-2.0)), phase: i as f32 / 22.0, speed: 0.032, size: rng.random_range(45.0..85.0), mat: m, tint: Vec3::new(0.09, 0.055, 0.05), peak: 0.6 }, NotShadowCaster, LevelEntity));
    }
    for (i, &(x, z, r)) in CRATERS.iter().enumerate().filter(|(i, _)| i % 2 == 1) {
        for k in 0..2 {
            let m = mk_puff(&mut mats, glow(0.12, 0.03, 0.005));
            let base = Vec3::new(x + rng.random_range(-1.0..1.0), 1.0, z + rng.random_range(-1.0..1.0));
            b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(m.clone()), Transform::from_translation(base), fx::Steam { base, drift: Vec3::new(rng.random_range(0.5..2.0), rng.random_range(3.0..5.0), rng.random_range(-0.5..1.0)), phase: (i * 2 + k) as f32 * 0.19, speed: 0.1, size: r * 2.2, mat: m, tint: Vec3::new(0.2, 0.12, 0.1), peak: 0.35 }, NotShadowCaster, LevelEntity));
        }
    }

    // ---- scotch-bonnet rain: 3 shared meshes x 1 material, pooled and recycled around the camera
    let pepper_mat = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.42, reflectance: 0.3, ..default() });
    let pepper_meshes = [[0.5, 0.012, 0.01], [0.85, 0.16, 0.01], [0.85, 0.55, 0.03]].map(|c| b.meshes.add(gfx::pepper_mesh(c)));
    for i in 0..PEPPERS {
        let col = i % 3;
        let size = rng.random_range(0.26..0.46);
        let pos = Vec3::new(SPAWN.x + rng.random_range(-RAIN_R..RAIN_R), rng.random_range(0.2..RAIN_H), SPAWN.z + rng.random_range(-RAIN_R..RAIN_R));
        b.cmd.spawn((
            Mesh3d(pepper_meshes[col].clone()), MeshMaterial3d(pepper_mat.clone()),
            Transform::from_translation(pos).with_scale(Vec3::splat(size)).with_rotation(Quat::from_euler(EulerRot::XYZ, rng.random_range(0.0..6.28), rng.random_range(0.0..6.28), 0.0)),
            Pepper { vel: Vec3::new(2.2, -rng.random_range(8.0..13.0), 0.8), spin: Vec3::new(rng.random_range(-4.0..4.0), rng.random_range(-4.0..4.0), rng.random_range(-4.0..4.0)), seed: rng.random_range(0.0..1.0), col },
            NotShadowCaster, LevelEntity,
        ));
    }
    let splat_mesh = b.meshes.add(Circle::new(0.5));
    let splat_mats: [Mat; 3] = [(0.5, 0.03, 0.02), (0.9, 0.22, 0.02), (0.95, 0.62, 0.03)].map(|(r, g, bl)| mats.add(StandardMaterial { base_color: Color::linear_rgb(r, g, bl), emissive: glow(r * 0.25, g * 0.2, bl * 0.2), perceptual_roughness: 0.25, reflectance: 0.5, double_sided: true, cull_mode: None, ..default() }));
    let mut splats = Vec::new();
    for c in 0..3 {
        for _ in 0..SPLATS_PER_COLOUR {
            let e = b.cmd.spawn((Mesh3d(splat_mesh.clone()), MeshMaterial3d(splat_mats[c].clone()), Transform::from_xyz(0.0, -5.0, 0.0).with_scale(Vec3::ZERO).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)), Splat { t: 99.0, size: 1.0 }, NotShadowCaster, LevelEntity)).id();
            splats.push(e);
        }
    }
    // ---- embers
    let ember_mesh = b.meshes.add(Cuboid::new(0.09, 0.09, 0.09));
    let ember_glow = mats.add(StandardMaterial { base_color: Color::linear_rgb(5.0, 1.5, 0.25), unlit: true, ..default() });
    for _ in 0..EMBERS {
        let pos = Vec3::new(SPAWN.x + rng.random_range(-30.0..30.0), rng.random_range(0.2..18.0), SPAWN.z + rng.random_range(-30.0..30.0));
        b.cmd.spawn((Mesh3d(ember_mesh.clone()), MeshMaterial3d(ember_glow.clone()), Transform::from_translation(pos), Ember { vel: Vec3::new(rng.random_range(0.5..2.5), rng.random_range(0.8..2.6), rng.random_range(-0.6..0.6)), phase: rng.random_range(0.0..6.28) }, NotShadowCaster, LevelEntity));
    }

    // ---- life along the land/lava interface (all shared meshes, capped counts)
    let edge = edge_pts();
    let chunk_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.05, 0.04, 0.04), emissive: glow(0.14, 0.03, 0.0), perceptual_roughness: 0.9, ..default() });
    let plate = b.meshes.add(Cylinder::new(0.5, 0.14).mesh().resolution(7));
    let (mut n_float, mut n_rim, mut n_bub) = (0, 0, 0);
    let bub_mesh = b.meshes.add(Sphere::new(0.5).mesh().uv(10, 7));
    let bub_mat = emissive_mat(&mut mats, glow(1.5, 0.4, 0.04));
    for (i, e) in edge.iter().enumerate() {
        let i = i as u32;
        let sign = if hash1(i * 5 + 1) > 0.5 { 1.0 } else { -1.0 };
        // floating plates / chunks
        if n_float < 130 && hash1(i * 7 + 2) < 0.3 {
            n_float += 1;
            let p = e.on_lava(0.45 + 0.45 * hash1(i * 7 + 3), sign);
            let sz = 0.3 + 0.9 * hash1(i * 7 + 4).powi(2);
            let rot = Quat::from_euler(EulerRot::YXZ, hash1(i * 7 + 5) * 6.28, (hash1(i * 7 + 6) - 0.5) * 0.25, (hash1(i * 7 + 8) - 0.5) * 0.25);
            let base = Vec3::new(p.x, tl::LAVA_Y + 0.03, p.y);
            if hash1(i * 11 + 1) < 0.55 {
                b.cmd.spawn((Mesh3d(plate.clone()), MeshMaterial3d(chunk_mat.clone()), Transform::from_translation(base).with_rotation(rot).with_scale(Vec3::new(sz * 2.4, 1.0, sz * 1.9)), Bob { base, rot, ph: hash1(i * 3) * 6.28 }, NotShadowCaster, LevelEntity));
            } else {
                b.cmd.spawn((Mesh3d(spires[i as usize % 4].clone()), MeshMaterial3d(chunk_mat.clone()), Transform::from_translation(base - Vec3::Y * 0.1).with_rotation(rot).with_scale(Vec3::new(sz * 1.1, sz * 0.6, sz * 1.1)), Bob { base: base - Vec3::Y * 0.1, rot, ph: hash1(i * 3) * 6.28 }, NotShadowCaster, LevelEntity));
            }
        }
        // charred rocks lying on the rim
        if n_rim < 170 && hash1(i * 13 + 2) < 0.45 {
            n_rim += 1;
            let p = e.off_lava(0.5 + 3.8 * hash1(i * 13 + 3).powi(2), sign);
            let sz = 0.2 + 0.55 * hash1(i * 13 + 4).powi(2);
            b.spawn(spires[i as usize % 4].clone(), &spire_mat, Transform::from_xyz(p.x, ground_y(p) - 0.04, p.y).with_rotation(Quat::from_euler(EulerRot::YXZ, hash1(i * 13 + 5) * 6.28, (hash1(i * 13 + 6) - 0.5) * 0.7, (hash1(i * 13 + 7) - 0.5) * 0.7)).with_scale(Vec3::new(sz * 1.4, sz * (0.5 + hash1(i * 13 + 9)), sz * 1.4)));
        }
        // bubbles
        if n_bub < 80 && hash1(i * 17 + 2) < 0.34 {
            n_bub += 1;
            let p = e.on_lava(0.7 * hash1(i * 17 + 3), sign);
            let base = Vec3::new(p.x, tl::LAVA_Y + 0.04, p.y);
            b.cmd.spawn((Mesh3d(bub_mesh.clone()), MeshMaterial3d(bub_mat.clone()), Transform::from_translation(base).with_scale(Vec3::ZERO), Bubble { base, ph: hash1(i * 17 + 4), period: 2.0 + 3.0 * hash1(i * 17 + 5), size: if e.river { 0.4 + 0.8 * hash1(i * 17 + 6) } else { 0.25 + 0.4 * hash1(i * 17 + 6) } }, NotShadowCaster, LevelEntity));
        }
    }
    // steam wisps drifting off the river edges and mist where each lava-fall hits its pool
    for k in 0..22usize {
        let e = edge[(k * 11 + 3) % edge.len()];
        if !e.river { continue; }
        let p = e.off_lava(0.8, 1.0);
        let m = mk_puff(&mut mats, glow(0.12, 0.03, 0.005));
        let base = Vec3::new(p.x, 0.15, p.y);
        b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(m.clone()), Transform::from_translation(base), fx::Steam { base, drift: Vec3::new(rng.random_range(0.2..1.0), rng.random_range(1.2..2.2), rng.random_range(-0.4..0.4)), phase: rng.random_range(0.0..1.0), speed: 0.1, size: rng.random_range(2.5..4.5), mat: m, tint: Vec3::new(0.2, 0.12, 0.1), peak: 0.3 }, NotShadowCaster, LevelEntity));
    }
    for (i, &(c, r, _)) in pools().iter().enumerate() {
        for k in 0..2 {
            let m = mk_puff(&mut mats, glow(0.14, 0.04, 0.006));
            let base = Vec3::new(c.x + rng.random_range(-0.4..0.4) * r, 0.0, c.y + rng.random_range(-0.4..0.4) * r);
            b.cmd.spawn((Mesh3d(quad.clone()), MeshMaterial3d(m.clone()), Transform::from_translation(base), fx::Steam { base, drift: Vec3::new(rng.random_range(0.5..2.0), rng.random_range(3.0..4.5), rng.random_range(-1.0..1.0)), phase: (i * 2 + k) as f32 * 0.23, speed: 0.07, size: r * 1.8, mat: m, tint: Vec3::new(0.2, 0.12, 0.1), peak: 0.38 }, NotShadowCaster, LevelEntity));
        }
    }
    // embers streaming off the lava edges
    for _ in 0..90 {
        b.cmd.spawn((Mesh3d(ember_mesh.clone()), MeshMaterial3d(ember_glow.clone()), Transform::from_xyz(0.0, -50.0, 0.0), EdgeEmber { age: 99.0, life: 1.0, vel: Vec3::ZERO }, NotShadowCaster, LevelEntity));
    }

    // ---- LevelSpec
    spec.half_extent = HALF;
    spec.player_spawn = spawn_override();
    spec.jesse_pos = JESSE;
    spec.boss_pos = Some(snap(BOSS));
    spec.enemy_spawns = enemy_spawn_list();
    spec.cheese_spawns = cheese_spawn_list();
    spec.radiation_zones = Vec::new();

    b.cmd.insert_resource(Anim { river, flow, crater, eye, cracks, crust, splats });
}

/// Saurind's tower and eye; returns the eye material (pulsed by `eye_and_beam`).
#[allow(clippy::too_many_arguments)]
fn build_tower(b: &mut B, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>, basalt: &Mat, iron: &Mat, stone: &Mat, ember: &Mat, rng: &mut StdRng) -> Mat {
    let base = TOWER_BASE;
    let dark = mats.add(StandardMaterial { base_color: Color::srgb(0.06, 0.05, 0.055), metallic: 0.5, perceptual_roughness: 0.5, ..default() });
    // tapering shaft
    let mut y = base.y;
    for (rb, rt, h) in [(15.0f32, 12.0f32, 14.0f32), (12.0, 9.5, 16.0), (9.5, 7.5, 14.0), (7.5, 8.6, 8.0), (8.6, 5.0, 10.0)] {
        b.frustum(Vec3::new(base.x, y + h * 0.5, base.z), rt, rb, h, 10, &dark);
        y += h;
    }
    let top = y;
    // buttresses and flanking spires
    for s in [-1.0f32, 1.0] {
        b.frustum(Vec3::new(s * 20.0, base.y + 14.0, base.z + 3.0), 3.0, 6.5, 32.0, 7, &dark);
        b.cone(Vec3::new(s * 20.0, base.y + 36.0, base.z + 3.0), 3.0, 12.0, 7, Quat::IDENTITY, iron);
        b.frustum(Vec3::new(s * 9.0, base.y + 10.0, base.z + 9.0), 1.6, 3.4, 20.0, 6, &dark);
        b.cone(Vec3::new(s * 9.0, base.y + 24.0, base.z + 9.0), 1.6, 8.0, 6, Quat::IDENTITY, iron);
    }
    // horned crown
    let nhorn = 9;
    for i in 0..nhorn {
        let a = i as f32 / nhorn as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let rot = Quat::from_rotation_z(-s * 0.35) * Quat::from_rotation_x(c * 0.35);
        b.cone(Vec3::new(base.x + s * 6.8, top + 6.0, base.z + c * 6.8), 1.1, 16.0 + 6.0 * hash1(i as u32 + 3), 5, rot, iron);
    }
    b.frustum(Vec3::new(base.x, top + 1.0, base.z), 9.5, 6.0, 2.0, 10, stone);
    let _ = (basalt, rng);
    // the eye: a vertical-slit burning eye facing south, in an iron frame
    let eye_img = images.add(gfx::eye_image());
    let eye_mat = mats.add(StandardMaterial { base_color: Color::linear_rgb(1.9, 1.9, 1.9), base_color_texture: Some(eye_img), unlit: true, alpha_mode: AlphaMode::Blend, double_sided: true, cull_mode: None, ..default() });
    let ey = top - 12.0;
    let ez = base.z + 8.2;
    let quad = b.meshes.add(Rectangle::new(1.0, 1.0));
    b.cmd.spawn((Mesh3d(quad), MeshMaterial3d(eye_mat.clone()), Transform::from_xyz(base.x, ey, ez).with_scale(Vec3::new(24.0, 36.0, 1.0)), EyeGlow, NotShadowCaster, LevelEntity));
    b.cmd.spawn((PointLight { color: Color::srgb(1.0, 0.45, 0.1), intensity: 7.0e9, range: 320.0, shadow_maps_enabled: false, ..default() }, Transform::from_xyz(base.x, ey, ez + 12.0), LevelEntity));
    b.point(Vec3::new(0.0, V_H - 4.0, VC.y), Color::srgb(1.0, 0.4, 0.08), 5.0e9, 190.0);
    // fiery halo around the eye (additive soft sprite, faces south)
    let glow_img = images.add(gfx::glow_image());
    let glow_mat = mats.add(StandardMaterial { base_color: Color::linear_rgb(3.0, 1.0, 0.16), base_color_texture: Some(glow_img), unlit: true, alpha_mode: AlphaMode::Add, double_sided: true, cull_mode: None, ..default() });
    let gq = b.meshes.add(Rectangle::new(1.0, 1.0));
    b.cmd.spawn((Mesh3d(gq), MeshMaterial3d(glow_mat), Transform::from_xyz(base.x, ey, ez - 0.5).with_scale(Vec3::splat(100.0)), NotShadowCaster, LevelEntity));
    // emissive window slits down the shaft
    for k in 0..6 {
        let yy = base.y + 6.0 + k as f32 * 8.0;
        let rad = 14.0 - k as f32 * 1.7;
        b.cube(Vec3::new(base.x + (k as f32 - 2.5) * 0.9, yy, base.z + rad + 0.2), Vec3::new(0.8, 3.0, 0.3), Quat::IDENTITY, ember);
    }
    eye_mat
}

// ---------------------------------------------------------------- systems

fn animate_lava(time: Res<Time>, anim: Res<Anim>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let t = time.elapsed_secs();
    for (i, h) in anim.river.iter().enumerate() {
        if let Some(mut m) = mats.get_mut(h) {
            m.uv_transform = Affine2::from_translation(Vec2::new(0.012 * t * (1.0 + i as f32 * 0.2), -t * (0.075 + 0.01 * i as f32)));
            let p = RIVER_E[i] * (1.0 + 0.12 * (t * 1.3 + i as f32 * 2.0).sin());
            m.emissive = glow(p, p, p);
        }
    }
    for (i, h) in anim.flow.iter().enumerate() {
        if let Some(mut m) = mats.get_mut(h) {
            m.uv_transform = Affine2::from_translation(Vec2::new(0.01 * t, -t * (0.12 + 0.015 * i as f32)));
            let p = FLOW_E[i] * (1.0 + 0.15 * (t * 1.1 + i as f32 * 2.4).sin());
            m.emissive = glow(p, p, p);
        }
    }
    for (i, h) in anim.crater.iter().enumerate() {
        if let Some(mut m) = mats.get_mut(h) {
            m.uv_transform = Affine2::from_translation(Vec2::new(t * 0.018, t * 0.011 * (1.0 + i as f32 * 0.3)));
            let p = CRATER_E[i] * (1.0 + 0.15 * (t * 0.9 + i as f32 * 1.4).sin());
            m.emissive = glow(p, p, p);
        }
    }
    // crust plates drift with the flow (rivers) or turn slowly (craters/pools)
    if let Some(mut m) = mats.get_mut(&anim.crust[0]) { m.uv_transform = Affine2::from_scale_angle_translation(Vec2::splat(2.0), 0.0, Vec2::new(0.01 * t, -t * 0.12)); }
    if let Some(mut m) = mats.get_mut(&anim.crust[1]) { m.uv_transform = Affine2::from_scale_angle_translation(Vec2::splat(2.0), 0.0, Vec2::new(0.012 * t, 0.008 * t)); }
    for (i, h) in anim.cracks.iter().enumerate() {
        if let Some(mut m) = mats.get_mut(h) {
            let k = (if i == 0 { 2.2 } else { 1.5 }) * (0.85 + 0.2 * (t * 0.7 + i as f32 * 3.0).sin());
            m.base_color = Color::linear_rgb(k, k, k);
        }
    }
}

fn cam_pos(cams: &Query<(&Camera, &GlobalTransform), With<Camera3d>>) -> Option<Vec3> {
    cams.iter().filter(|(c, _)| c.is_active).max_by_key(|(c, _)| c.order).map(|(_, g)| g.translation())
}

fn flames(time: Res<Time>, cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>, mut q: Query<(&Flame, &mut Transform)>) {
    let Some(cam) = cam_pos(&cams) else { return };
    let t = time.elapsed_secs();
    for (f, mut tf) in &mut q {
        let d = cam - tf.translation;
        tf.rotation = Quat::from_rotation_y(d.x.atan2(d.z));
        let fl = 1.0 + 0.12 * (t * 11.0 + f.phase).sin() + 0.08 * (t * 17.3 + f.phase * 2.0).sin();
        let base = tf.scale.x / tf.scale.x.max(1e-3);
        let _ = base;
        tf.scale.y = (tf.scale.x * 1.45) * fl * f.size;
    }
}

fn pepper_rain(
    time: Res<Time>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    anim: Res<Anim>,
    mut peppers: Query<(&mut Pepper, &mut Transform), Without<Splat>>,
    mut splats: Query<(&mut Splat, &mut Transform), Without<Pepper>>,
    mut cursor: Local<[usize; 3]>,
) {
    let Some(cam) = cam_pos(&cams) else { return };
    let dt = time.delta_secs().min(0.05);
    for (mut p, mut tf) in &mut peppers {
        let mut pos = tf.translation + p.vel * dt;
        pos.x = cam.x + (pos.x - cam.x + RAIN_R).rem_euclid(2.0 * RAIN_R) - RAIN_R;
        pos.z = cam.z + (pos.z - cam.z + RAIN_R).rem_euclid(2.0 * RAIN_R) - RAIN_R;
        if pos.y < 0.12 {
            let near = Vec2::new(pos.x - cam.x, pos.z - cam.z).length() < 22.0;
            if near && !in_hazard(Vec2::new(pos.x, pos.z), 0.0) {
                let c = p.col;
                let idx = c * SPLATS_PER_COLOUR + cursor[c] % SPLATS_PER_COLOUR;
                cursor[c] += 1;
                if let Some(&e) = anim.splats.get(idx) {
                    if let Ok((mut s, mut st)) = splats.get_mut(e) {
                        s.t = 0.0;
                        s.size = 0.7 + 0.8 * p.seed;
                        st.translation = Vec3::new(pos.x, 0.035 + 0.002 * c as f32, pos.z);
                    }
                }
            }
            p.seed = (p.seed * 13.37 + 0.41).fract();
            pos.y = RAIN_H * (0.75 + 0.5 * p.seed);
        }
        tf.translation = pos;
        tf.rotate_local_x(p.spin.x * dt);
        tf.rotate_local_y(p.spin.y * dt);
        tf.rotate_local_z(p.spin.z * dt);
    }
    for (mut s, mut tf) in &mut splats {
        if s.t > 3.0 { continue; }
        s.t += dt;
        let grow = (s.t * 9.0).min(1.0);
        let fade = 1.0 - ss(0.9, 2.4, s.t);
        tf.scale = Vec3::splat(s.size * grow * fade * 0.5 + 0.0001) * Vec3::new(1.0, 1.0, 1.0);
        if s.t > 2.4 { tf.scale = Vec3::ZERO; s.t = 99.0; }
    }
}

fn embers(time: Res<Time>, cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>, mut q: Query<(&Ember, &mut Transform)>) {
    let Some(cam) = cam_pos(&cams) else { return };
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    for (e, mut tf) in &mut q {
        let mut p = tf.translation + (e.vel + Vec3::new((t * 1.3 + e.phase).sin() * 0.8, 0.0, (t * 0.9 + e.phase).cos() * 0.8)) * dt;
        p.x = cam.x + (p.x - cam.x + 34.0).rem_euclid(68.0) - 34.0;
        p.z = cam.z + (p.z - cam.z + 34.0).rem_euclid(68.0) - 34.0;
        if p.y > 22.0 { p.y = 0.2; }
        tf.translation = p;
        tf.scale = Vec3::splat(0.6 + 0.5 * (t * 7.0 + e.phase * 3.0).sin().abs());
    }
}

fn bob_chunks(time: Res<Time>, mut q: Query<(&Bob, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (b, mut tf) in &mut q {
        tf.translation.y = b.base.y + 0.035 * (t * 0.9 + b.ph).sin();
        tf.rotation = Quat::from_rotation_z(0.05 * (t * 0.7 + b.ph).sin()) * Quat::from_rotation_x(0.04 * (t * 0.55 + b.ph * 2.0).sin()) * b.rot;
    }
}

/// Bubbles swell, hang, then pop (shrink fast).
fn bubbles(time: Res<Time>, mut q: Query<(&Bubble, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (b, mut tf) in &mut q {
        let u = (t / b.period + b.ph).fract();
        let k = ss(0.0, 0.7, u) * (1.0 - ss(0.78, 0.84, u));
        let s = b.size * (0.15 + 0.85 * k) * if k > 0.01 { 1.0 } else { 0.0 };
        tf.translation = b.base + Vec3::Y * (0.05 * k);
        tf.scale = Vec3::new(s, s * 0.55, s);
    }
}

fn edge_embers(time: Res<Time>, cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>, mut q: Query<(&mut EdgeEmber, &mut Transform)>, mut ctr: Local<u32>) {
    let Some(cam) = cam_pos(&cams) else { return };
    let dt = time.delta_secs().min(0.05);
    let t = time.elapsed_secs();
    let edge = edge_pts();
    for (mut e, mut tf) in &mut q {
        e.age += dt;
        if e.age >= e.life {
            // reseed at a random edge point within 45 m of the camera (a few tries, else park far below)
            let mut placed = false;
            for _ in 0..6 {
                *ctr = ctr.wrapping_add(1);
                let pt = edge[(hash1(ctr.wrapping_mul(2654435761)) * edge.len() as f32) as usize % edge.len()];
                let p = pt.on_lava(0.2 + 0.7 * hash1(*ctr + 7), if *ctr % 2 == 0 { 1.0 } else { -1.0 });
                if p.distance(cam.xz()) < 45.0 {
                    tf.translation = Vec3::new(p.x, tl::LAVA_Y + 0.2, p.y);
                    e.vel = Vec3::new((hash1(*ctr + 11) - 0.5) * 1.2, 1.0 + 2.2 * hash1(*ctr + 13), (hash1(*ctr + 17) - 0.5) * 1.2);
                    e.life = 1.8 + 3.0 * hash1(*ctr + 19);
                    e.age = 0.0;
                    placed = true;
                    break;
                }
            }
            if !placed { e.age = e.life - 0.3; tf.translation.y = -50.0; }
            continue;
        }
        tf.translation += (e.vel + Vec3::new((t * 1.7 + e.life * 3.0).sin() * 0.5, 0.0, (t * 1.3 + e.life).cos() * 0.5)) * dt;
        tf.scale = Vec3::splat((0.55 + 0.5 * (t * 9.0 + e.life * 5.0).sin().abs()) * (1.0 - ss(0.6, 1.0, e.age / e.life)));
    }
}

fn eye_pulse(time: Res<Time>, anim: Res<Anim>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let t = time.elapsed_secs();
    if let Some(mut m) = mats.get_mut(&anim.eye) {
        let k = 1.9 * (1.0 + 0.18 * (t * 2.3).sin() + 0.1 * (t * 5.1).sin());
        m.base_color = Color::linear_rgb(k, k * 0.95, k * 0.9);
    }
}

/// Molten cheese burns: 20 hp/s while standing in a river or crater at ground level.
fn hazard_damage(time: Res<Time>, player: Query<&Transform, With<Player>>, mut hurt: MessageWriter<DamagePlayer>, mut acc: Local<f32>) {
    let Ok(tf) = player.single() else { return };
    if in_hazard(Vec2::new(tf.translation.x, tf.translation.z), 0.0) && tf.translation.y < 0.45 {
        *acc += time.delta_secs();
        if *acc >= 0.3 {
            *acc = 0.0;
            hurt.write(DamagePlayer { amount: 6.0 });
        }
    } else {
        *acc = (*acc - time.delta_secs()).max(0.0);
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_at(p: Vec3, pad: f32) -> bool {
        colliders().iter().any(|(c, h)| (p.x - c.x).abs() < h.x + pad && (p.z - c.z).abs() < h.z + pad)
    }

    #[test]
    fn level_id_chain_ends_at_volcano() {
        assert_eq!(LevelId::City.next(), Some(LevelId::Volcano));
        assert_eq!(LevelId::Volcano.next(), None);
        assert!(LevelId::ALL.contains(&LevelId::Volcano));
        assert_eq!(LevelId::Volcano.title(), "Mouldor: Mount Cheddoom");
    }

    #[test]
    fn spawns_are_clear_of_colliders_and_lava() {
        assert!(!solid_at(SPAWN, 0.5) && !in_hazard(SPAWN.xz(), 0.5));
        assert!(!blocks().iter().any(|b| b.kind != Kind::Step && (b.c.x.abs() - 0.0).abs() < b.half.x + 0.3 && (b.c.z + 112.0).abs() < b.half.z + 0.3), "dais approach blocked");
        for (p, k) in enemy_spawn_list() {
            assert!(!solid_at(p, 0.3), "enemy {k:?} at {p} in a collider");
            assert!(!in_hazard(p.xz(), 0.3), "enemy {k:?} at {p} in lava");
            assert!(p.x.abs() < HALF && p.z.abs() < HALF);
        }
        for (p, k) in cheese_spawn_list() {
            assert!(!solid_at(p, 0.3), "cheese {k:?} at {p} in a collider");
            assert!(!in_hazard(p.xz(), 0.3), "cheese {k:?} at {p} in lava");
        }
        let boss = snap(BOSS);
        assert!(!solid_at(boss, 2.0) && !in_hazard(boss.xz(), 2.0), "boss spot {boss}");
    }

    #[test]
    fn counts_are_sensible() {
        let e = enemy_spawn_list();
        assert!((25..=45).contains(&e.len()));
        assert!(e.iter().any(|(_, k)| *k == EnemyKind::RatBrute) && e.iter().any(|(_, k)| *k == EnemyKind::Mouse));
        let c = cheese_spawn_list();
        assert!(c.iter().any(|(_, k)| *k == CheeseKind::Good) && c.iter().any(|(_, k)| *k == CheeseKind::Radioactive));
        assert!(PEPPERS <= 300, "pepper rain must stay capped");
        assert!(lava_lights().len() + brazier_spots().iter().filter(|b| b.1).count() + CRATERS.len() + pools().len() <= 44, "point light budget");
    }

    #[test]
    fn rivers_are_hazards_and_bridges_are_safe() {
        for q in paths().iter().filter(|q| q.hazard) {
            let mid = q.pts[q.pts.len() / 2].0;
            if mid.x.abs() < HALF && mid.y.abs() < HALF && !on_bridge(mid, 0.0) { assert!(in_hazard(mid, 0.0), "river centre {mid} not hazardous"); }
        }
        for b in bridges() {
            assert!(!in_hazard(b.c, 0.0), "bridge centre {:?} hazardous", b.c);
            // both deck ends must land on dry ground
            let along_z = b.half.y > b.half.x;
            for s in [-1.0f32, 1.0] {
                let end = if along_z { Vec2::new(b.c.x, b.c.y + s * (b.half.y + 1.5)) } else { Vec2::new(b.c.x + s * (b.half.x + 1.5), b.c.y) };
                assert!(!in_hazard(end, 0.5), "bridge {:?} end {end} lands in lava", b.c);
            }
        }
        assert!(in_hazard(Vec2::new(CRATERS[0].0, CRATERS[0].1), 0.0));
    }

    #[test]
    fn everything_reachable_from_spawn() {
        let g = occupancy(0.45, true);
        let seen = flood(&g, cell_of(SPAWN.xz()));
        let must = |p: Vec2, what: &str| { let c = cell_of(p); assert!(seen[c.1][c.0], "{what} at {p} unreachable"); };
        must(Vec2::new(0.0, -112.0), "Jesse's dais (open side)");
        must(Vec2::new(0.0, -100.0), "gate");
        must(snap(BOSS).xz(), "boss");
        for (p, _) in enemy_spawn_list() { must(p.xz(), "enemy"); }
        for (p, _) in cheese_spawn_list() { must(p.xz(), "cheese"); }
        for b in bridges() { must(b.c, "bridge deck"); }
        // the playable plain is one connected region (a few pocket cells of slack)
        let open: usize = g.iter().flatten().filter(|b| !**b).count();
        let reach: usize = seen.iter().flatten().filter(|b| **b).count();
        assert!(open - reach < 1500, "{} open cells unreachable", open - reach);
    }

    #[test]
    fn rivers_cannot_be_crossed_without_bridges() {
        let g = occupancy(0.45, false);
        let seen = flood(&g, cell_of(SPAWN.xz()));
        let c = cell_of(Vec2::new(0.0, -112.0));
        assert!(!seen[c.1][c.0], "Jesse reachable without any bridge: rivers do not block");
    }

    #[test]
    fn visible_lava_matches_hazard_region() {
        // the raster that carves the channels is built from the same segments/discs as `in_hazard`
        let f = edge_field();
        let mut n = 0;
        for i in 0..6000u32 {
            let p = Vec2::new((hash1(i * 3 + 1) * 2.0 - 1.0) * (HALF - 2.0), (hash1(i * 3 + 2) * 2.0 - 1.0) * (HALF - 2.0));
            if on_bridge(p, 1.0) { continue; }
            let e = f.at(p);
            if in_hazard(p, 0.0) { assert!(e < 0.4, "hazard at {p} but carved edge distance {e}"); n += 1; }
            if e < -0.4 { assert!(in_hazard(p, 0.5), "visible lava at {p} (e={e}) outside the damage zone"); }
        }
        assert!(n > 100, "sampled too few lava points ({n})");
    }

    #[test]
    fn terrain_keeps_walkable_plain_flat() {
        // relief + carve must stay within a few cm of y=0 on every dry cell the player/enemies can stand on
        for p in enemy_spawn_list().into_iter().map(|e| e.0).chain(cheese_spawn_list().into_iter().map(|c| c.0)) {
            assert!(ground_y(p.xz()).abs() < 0.15, "ground at {p} is {}", ground_y(p.xz()));
        }
        assert!(ground_y(SPAWN.xz()).abs() < 0.15);
        assert!(ground_y(JESSE.xz()).abs() < 0.15 + 0.01);
        // lava channels are really carved below the ground
        let q = &paths()[0];
        let mid = q.pts[q.pts.len() / 2].0;
        assert!(ground_y(mid) < -0.5, "river bed not carved: {}", ground_y(mid));
        assert!(!pools().is_empty() && pools().iter().all(|(c, r, _)| c.y + r < -HALF - 1.0), "splash pools must stay behind the north wall");
    }

    #[test]
    fn mountain_profile_is_sane() {
        assert!(mount_h(V_R, 0.0).abs() < 0.01);
        assert!(mount_h(V_RIM + 0.1, 0.5) > V_H * 0.8 && mount_h(V_RIM + 0.1, 0.5) < V_H * 1.3);
        assert!(mount_h(V_RIM * 0.2, 0.5) < V_H - 10.0, "crater bowl missing");
        assert!(surface_y(Vec2::new(0.0, -10.0)).abs() < 0.01, "playfield must be flat");
        // the whole playfield must be outside the cone's foot
        assert!(VC.y + V_R <= -HALF + 0.01);
    }

    #[test]
    fn rocks_stay_off_the_boss_lane_and_spawn() {
        for b in blocks().iter().filter(|b| b.kind == Kind::Rock) {
            assert!(b.c.xz().distance(SPAWN.xz()) > 20.0);
            assert!(!(b.c.x.abs() < 14.0 && b.c.z < -80.0));
        }
        assert!(blocks().iter().filter(|b| b.kind == Kind::Rock).count() > 20);
    }
}
