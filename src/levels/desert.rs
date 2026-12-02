//! Desert level: The Glowing Wastes. Procedural heightfield terrain, ruins, glowing cheese crater.
use bevy::{
    asset::RenderAssetUsages,
    light::{FogVolume, VolumetricLight},
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::render_resource::PrimitiveTopology,
};
use std::f32::consts::{PI, TAU};

use crate::core::*;

pub struct DesertPlugin;
impl Plugin for DesertPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), build_desert.in_set(SpawnSet::Level))
            .add_systems(Update, (spin_tumbleweeds, pulse_glow, scroll_water).run_if(in_state(AppState::Playing)));
    }
}

const SIZE: f32 = 400.0;
const GRID: usize = 320;
const JESSE: Vec3 = Vec3::new(0.0, 0.0, -150.0);

#[derive(Component)]
struct Tumbleweed {
    center: Vec3,
    phase: f32,
    radius: f32,
}
#[derive(Component)]
struct GlowPulse {
    base: f32,
    phase: f32,
}

// ---------- deterministic noise ----------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}
fn hash2(x: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (z as u32).wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}
fn vnoise(x: f32, z: f32) -> f32 {
    let (xi, zi) = (x.floor(), z.floor());
    let (fx, fz) = (x - xi, z - zi);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (xi, zi) = (xi as i32, zi as i32);
    let a = hash2(xi, zi);
    let b = hash2(xi + 1, zi);
    let c = hash2(xi, zi + 1);
    let d = hash2(xi + 1, zi + 1);
    (a + (b - a) * u) + ((c + (d - c) * u) - (a + (b - a) * u)) * v
}
fn fbm(x: f32, z: f32) -> f32 {
    let mut s = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    for _ in 0..4 {
        s += amp * vnoise(x * f, z * f);
        amp *= 0.5;
        f *= 2.0;
    }
    s
}

use super::terrain::{self as tr, Heightfield, Layer};
use std::sync::OnceLock;

// Wind blows toward +WIND (x,z); sand piles on the upwind (-WIND) face of obstacles.
const WIND: Vec2 = Vec2::new(0.8, 0.6);
const POOL: Vec2 = Vec2::new(-132.0, 26.0);
const WATER_Y: f32 = -0.55;
const VENTS: [(f32, f32, f32); 5] = [(260.0, -250.0, 1.0), (330.0, -120.0, 1.4), (-300.0, -330.0, 1.2), (170.0, -390.0, 1.8), (-380.0, -180.0, 0.9)];

fn bump(x: f32, c: f32, w: f32) -> f32 {
    let t = (x - c) / w;
    (-t * t).exp()
}
/// Playa noise field; pans only form in the near field (fades out over 150..260 m so hills stay rock/sand).
fn playa_raw(x: f32, z: f32) -> f32 {
    let r = (x * x + z * z).sqrt();
    tr::fbm(x * 0.022 + 21.0, z * 0.022 - 13.0, 41, 4) + (tr::vnoise(x * 0.7, z * 0.7, 43) - 0.5) * 0.02 - 0.3 * tr::smoothstep(150.0, 260.0, r)
}
fn pool_dist(x: f32, z: f32) -> f32 {
    ((x - POOL.x).powi(2) + (z - POOL.y).powi(2)).sqrt() + (tr::fbm(x * 0.13, z * 0.13, 47, 3) - 0.5) * 6.0
}
fn road_dist(x: f32, z: f32) -> f32 {
    let on = tr::smoothstep(-179.0, -170.0, z) * (1.0 - tr::smoothstep(74.0, 82.0, z));
    if on <= 0.0 { 999.0 } else { (x - road_x(z)).abs() + (1.0 - on) * 40.0 }
}

/// Un-attenuated relief (>= 0): wind dunes with slip faces, rolling ridged hills, terraced mesas, outcrops, arroyo carving.
fn relief(x: f32, z: f32) -> f32 {
    let r = (x * x + z * z).sqrt();
    let warp = tr::fbm(x * 0.006 + 3.0, z * 0.006, 7, 3) * 2.0 - 1.0;
    let ph = (x * WIND.x + z * WIND.y) / 75.0 + warp * 1.6;
    let dmask = tr::smoothstep(0.35, 0.6, tr::fbm(x * 0.008 + 9.0, z * 0.008, 11, 3));
    let dunes = tr::dune_profile(ph) * 15.0 * dmask + tr::fbm(x * 0.02, z * 0.02, 5, 4) * 9.0;
    let hills = (tr::ridged(x * 0.0042 + 20.0, z * 0.0042, 3, 3) * 0.5 + tr::fbm(x * 0.005 + 70.0, z * 0.005, 17, 3) * 0.7) * (14.0 + 75.0 * tr::smoothstep(150.0, 800.0, r));
    let mesa_n = tr::fbm(x * 0.006 + 50.0, z * 0.006 - 20.0, 13, 3);
    let mesa = tr::terrace(tr::smoothstep(0.5, 0.64, mesa_n) * 36.0, 8.5, 0.88);
    let out = tr::ridged(x * 0.03, z * 0.03, 21, 3).powf(3.0) * 7.0 * tr::smoothstep(0.52, 0.7, tr::fbm(x * 0.01 + 4.0, z * 0.01, 23, 2));
    let mut rel = dunes + hills * 0.7 + mesa + out;
    // rock strata ledges in patches
    let strata = tr::smoothstep(0.42, 0.62, tr::fbm(x * 0.011 - 8.0, z * 0.011, 25, 2)) * 0.75;
    rel += (tr::terrace(rel, 5.5, 0.7) - rel) * strata;
    // dry arroyos
    let g = tr::gully_mask(x, z, 31, 0.009, 0.03);
    rel - g * rel.min(7.0)
}

fn raw_height(x: f32, z: f32) -> f32 {
    let dx = (x.abs() - 95.0).max(0.0);
    let dz = if z > 80.0 { z - 80.0 } else if z < -180.0 { -180.0 - z } else { 0.0 };
    let d = (dx * dx + dz * dz).sqrt();
    let k = tr::smoothstep(4.0, 44.0, d);
    let r = (x * x + z * z).sqrt();
    let linf = x.abs().max(z.abs());
    let far = 1.0 + tr::smoothstep(200.0, 550.0, r) * 0.8;
    let fade = 1.0 - tr::smoothstep(1000.0, 1290.0, linf);
    let mut rel = relief(x, z) * k * far * fade;
    // flat oasis apron
    let pd = pool_dist(x, z);
    rel *= tr::smoothstep(22.0, 60.0, pd);
    let dr = road_dist(x, z);
    let ripple = (tr::fbm(x * 0.05 + 11.0, z * 0.05, 2, 3) - 0.5) * 0.4 * tr::smoothstep(5.0, 9.0, dr);
    let mut h = rel + ripple - 0.3 * tr::smoothstep(200.0, 1000.0, linf);
    // road: dirt berm and drainage ditch beside the asphalt
    if dr < 30.0 {
        h += 0.16 * bump(dr, 7.6, 1.2) - 0.09 * bump(dr, 10.2, 1.6);
    }
    // playa: shallow eroded pan with a raised, crusted lip
    let pr = playa_raw(x, z);
    h += -0.12 * tr::smoothstep(0.56, 0.74, pr) + 0.035 * bump(pr, 0.565, 0.035);
    // oasis basin
    let bowl = 1.0 - tr::smoothstep(6.5, 24.5, pd);
    h -= bowl.powf(1.5) * 1.7;
    h
}

fn vent_levels() -> &'static [f32; 5] {
    static L: OnceLock<[f32; 5]> = OnceLock::new();
    L.get_or_init(|| {
        let mut o = [0.0; 5];
        for (i, v) in VENTS.iter().enumerate() {
            o[i] = raw_height(v.0, v.1).max(0.0);
        }
        o
    })
}

/// Terrain height. Playable box (|x|<95, -180<z<80) is near flat (|h|<0.3); relief grows outside it and out to the far ridges.
fn height(x: f32, z: f32) -> f32 {
    let mut h = raw_height(x, z);
    for (i, v) in VENTS.iter().enumerate() {
        let d = ((x - v.0).powi(2) + (z - v.1).powi(2)).sqrt();
        let w = 1.0 - tr::smoothstep(13.0 * v.2, 30.0 * v.2, d);
        if w > 0.0 { h += (vent_levels()[i] - h) * w; }
    }
    h
}

/// Cracked highway from the player spawn toward Jesse's crater, hugging the terrain.
fn road_x(z: f32) -> f32 { (z * 0.035).sin() * 14.0 + (z * 0.011).cos() * 8.0 }
/// Asphalt strip whose lateral edges are ragged / eaten by drifting sand: vertex alpha blends into gravel shoulders below.
fn build_road() -> Mesh {
    let (n, w) = (250usize, 5.5f32);
    let lat = 25usize;
    let (mut pos, mut nor, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    for i in 0..n {
        let z = 75.0 - i as f32 * 1.0;
        let cx = road_x(z);
        let end = tr::smoothstep(-178.0, -168.0, z) * (1.0 - tr::smoothstep(74.0, 78.0, z).max(0.0));
        for j in 0..lat {
            let t = j as f32 / (lat - 1) as f32 * 2.0 - 1.0; // -1..1 across (1 = nominal edge at 0.8)
            let o = t * w * 1.3;
            let x = cx + o;
            let side = if t < 0.0 { 0.0 } else { 1.0 };
            let wob = (tr::fbm(z * 0.35, side * 9.0 + 3.0, 61, 3) - 0.5) * 1.6 + (tr::vnoise(z * 2.5, side * 5.0, 62) - 0.5) * 0.7;
            let eo = o.abs();
            // broken edge: alpha falls off around 0.86w..1.12w with noisy position
            let edge_a = 1.0 - tr::smoothstep(w * 0.86 + wob, w * 1.12 + wob + 0.35, eo);
            // sand drifts creeping over the asphalt from the upwind side
            let drift_n = tr::fbm(x * 0.11 + 2.0, z * 0.11, 63, 4);
            let drift = tr::smoothstep(0.62, 0.85, drift_n) * (0.35 + 0.65 * tr::smoothstep(w * 0.2, w * 0.9, eo));
            let a = (edge_a * (1.0 - drift * 0.92) * end).clamp(0.0, 1.0);
            let dirt = drift.max(tr::smoothstep(w * 0.55, w * 0.95, eo) * 0.35);
            let k = 0.8 + 0.4 * tr::vnoise(x * 1.7, z * 1.7, 64);
            let c = Vec3::new(1.0, 1.0, 1.0).lerp(Vec3::new(1.9, 1.6, 1.25), dirt) * k;
            let h = height(x, z);
            pos.push([x, h + 0.05 + 0.02 * (1.0 - edge_a), z]);
            nor.push([0.0, 1.0, 0.0]);
            uv.push([o + w * 1.3, -z]);
            col.push([c.x, c.y, c.z, a]);
        }
    }
    for i in 0..n - 1 {
        for j in 0..lat - 1 {
            let a = (i * lat + j) as u32;
            let (b, c, d) = (a + 1, a + lat as u32, a + lat as u32 + 1);
            idx.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

fn sstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Everything the colour layers need at one terrain point.
struct Surf {
    sp: tr::Splat,
    fine: f32,
    wet: f32,
    crust: f32,
    haze: f32,
    ny: f32,
    h: f32,
    x: f32,
    z: f32,
}
fn surf(x: f32, z: f32, h: f32, ny: f32) -> Surf {
    let fine = vnoise(x * 0.9, z * 0.9) * 0.5 + vnoise(x * 0.23, z * 0.23) * 0.5;
    let dr = road_dist(x, z);
    let chan = tr::gully_mask(x, z, 31, 0.009, 0.03) * 0.8 + 0.9 * bump(dr, 6.4, 1.1) * if dr < 30.0 { 1.0 } else { 0.0 };
    let pr = playa_raw(x, z);
    let mut sp = tr::splat_weights(ny, h, tr::fbm(x * 0.035 - 4.0, z * 0.035 + 2.0, 51, 4), pr, chan.clamp(0.0, 1.0));
    // road bed and berm are never mud/rock: dust/gravel only
    if dr < 12.0 { let k = 1.0 - sstep(7.0, 12.0, dr); sp.mud *= 1.0 - k; sp.rock *= 1.0 - k * 0.8; let s = sp.sum().max(1e-4); sp = tr::Splat { sand: (sp.sand + 1.0 - s).max(0.0), ..sp }; }
    let wet = tr::wet_sand_factor((h - WATER_Y).max(0.0) * 4.0, 2.4) * if pool_dist(x, z) < 40.0 { 1.0 } else { 0.0 };
    let crust = bump(pr, 0.60, 0.035);
    let r = (x * x + z * z).sqrt();
    let haze = sstep(260.0, 1500.0, r).powf(0.8) * 0.38;
    Surf { sp, fine, wet, crust, haze, ny, h, x, z }
}
impl Surf {
    fn rock_tone(&self) -> Vec3 {
        let (x, z, h) = (self.x, self.z, self.h);
        let band = ((h * 1.7 + fbm(x * 0.06, z * 0.06) * 5.0).sin() * 0.5 + 0.5).powf(1.5);
        let fine2 = ((h * 5.5 + fbm(x * 0.2, z * 0.2) * 4.0).sin() * 0.5 + 0.5) * 0.22;
        let strat = Vec3::new(0.66, 0.47, 0.34).lerp(Vec3::new(0.84, 0.66, 0.48), band * 0.45).lerp(Vec3::new(0.7, 0.4, 0.28), sstep(0.7, 1.0, (h * 0.37).sin() * 0.5 + 0.5) * 0.35);
        strat * (0.78 + fine2 + self.fine * 0.35)
    }
    fn finish(&self, c: Vec3) -> Vec3 {
        let mut c = c;
        c *= 1.0 - self.wet * 0.5;
        let l = c.dot(Vec3::new(0.3, 0.59, 0.11));
        c = Vec3::splat(l).lerp(c, 0.85) * Vec3::new(1.1, 1.0, 0.9);
        let hz = Vec3::new(0.82, 0.72, 0.62); // warm dusty haze (a grey one turned the far ridges lavender-white)
        c.lerp(hz * (0.6 + 0.4 * l), self.haze)
    }
}

/// Base ground colour: sand/gravel/mud/rock splat albedo with dune ripples, roadside gravel spill, dirt berm, wet shore.
fn color_base(x: f32, z: f32, h: f32, ny: f32) -> [f32; 4] {
    let s = surf(x, z, h, ny);
    let fine = s.fine;
    let sand_a = Vec3::new(0.98, 0.9, 0.78);
    let sand_b = Vec3::new(0.7, 0.62, 0.55);
    // wind ripples run across the wind direction
    let ripple = (((x * WIND.x + z * WIND.y) * 1.9 + fbm(x * 0.05, z * 0.05) * 9.0).sin() * 0.5 + 0.5) * 0.14;
    let mut sand = sand_a.lerp(sand_b, (fbm(x * 0.02 + 9.0, z * 0.02) * 1.6 - 0.2).clamp(0.0, 1.0)) * (0.9 + ripple + fine * 0.14) * (0.78 + 0.5 * fbm(x * 0.007 + 31.0, z * 0.007 - 5.0)) * (0.92 + 0.16 * vnoise(x * 2.7, z * 2.7));
    // sheltered lee / lowland tends to be darker, windblown crests paler
    sand *= 0.92 + 0.14 * sstep(0.0, 12.0, h);
    let gravel = Vec3::new(0.56, 0.5, 0.44) * (0.75 + fine * 0.6);
    let mud = Vec3::new(0.95, 0.86, 0.74) * (0.85 + fine * 0.25);
    let mut c = s.sp.albedo(sand, gravel, mud, s.rock_tone());
    // dirt berm
    let dr = road_dist(x, z);
    if dr < 14.0 { c = c.lerp(Vec3::new(0.5, 0.41, 0.32) * (0.8 + fine * 0.4), bump(dr, 8.0, 1.5) * 0.65); }
    // salt crust pales the playa rim
    c = c.lerp(Vec3::new(1.0, 0.98, 0.92), s.crust * 0.6);
    let c = s.finish(c);
    [c.x, c.y, c.z, 1.0]
}
/// Playa overlay (cracked-mud texture): alpha = mud weight, soft at the eroded rim.
fn color_mud(x: f32, z: f32, h: f32, ny: f32) -> [f32; 4] {
    let s = surf(x, z, h, ny);
    let c = s.finish(Vec3::new(1.0, 0.92, 0.8) * (0.85 + s.fine * 0.25)).lerp(Vec3::new(1.0, 0.98, 0.9), s.crust * 0.5);
    let a = (s.sp.mud * 1.15).clamp(0.0, 1.0);
    [c.x * 1.1, c.y * 1.1, c.z * 1.1, sstep(0.04, 0.96, a)]
}
/// Rock overlay (rock texture): alpha = rock weight, strata colour; steep triangles use arc-length side UVs.
fn color_rock(x: f32, z: f32, h: f32, ny: f32) -> [f32; 4] {
    let s = surf(x, z, h, ny);
    let c = s.finish(s.rock_tone() * 1.5);
    let a = (s.sp.rock * 1.2).clamp(0.0, 1.0);
    [c.x, c.y, c.z, sstep(0.05, 0.95, a)]
}

/// Main (fine) terrain: base + playa overlay + rock overlay, sharing one height sampling.
fn build_terrain() -> [Mesh; 3] {
    let mut cfg = Heightfield::new(-SIZE / 2.0, -SIZE / 2.0, SIZE, GRID);
    cfg.skirt = 4.0;
    let m = tr::build_layers(&cfg, &height, &[
        Layer { color: &color_base, min_alpha: -1.0, y_lift: 0.0, steep_ny: 0.0 },
        Layer { color: &color_mud, min_alpha: 0.02, y_lift: 0.03, steep_ny: 0.0 },
        Layer { color: &color_rock, min_alpha: 0.02, y_lift: 0.04, steep_ny: 0.8 },
    ]);
    let mut it = m.into_iter();
    [it.next().unwrap(), it.next().unwrap(), it.next().unwrap()]
}
/// Far ridge ring: coarse heightfield out to +-1300 m with the fine terrain's square cut out; haze baked into colours.
fn build_far() -> [Mesh; 2] {
    let mut cfg = Heightfield::new(-1300.0, -1300.0, 2600.0, 450);
    cfg.hole = Some((-SIZE / 2.0, SIZE / 2.0, -SIZE / 2.0, SIZE / 2.0));
    cfg.skirt = 8.0;
    let m = tr::build_layers(&cfg, &height, &[
        Layer { color: &color_base, min_alpha: -1.0, y_lift: 0.0, steep_ny: 0.0 },
        Layer { color: &color_rock, min_alpha: 0.03, y_lift: 0.25, steep_ny: 0.8 },
    ]);
    let mut it = m.into_iter();
    [it.next().unwrap(), it.next().unwrap()]
}

/// Oasis water sheet: flat grid whose vertex colour/alpha is the shallow-to-deep gradient from the real basin depth.
fn build_water() -> Mesh {
    let (half, n) = (30.0f32, 56usize);
    let (mut pos, mut nor, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    for iz in 0..=n {
        for ix in 0..=n {
            let (x, z) = (POOL.x - half + ix as f32 / n as f32 * half * 2.0, POOL.y - half + iz as f32 / n as f32 * half * 2.0);
            let depth = WATER_Y - height(x, z);
            pos.push([x, WATER_Y, z]);
            nor.push([0.0, 1.0, 0.0]);
            uv.push([x, z]);
            col.push(tr::water_gradient(depth, 1.15));
        }
    }
    for iz in 0..n {
        for ix in 0..n {
            let a = (iz * (n + 1) + ix) as u32;
            let (b, c, d) = (a + 1, a + n as u32 + 1, a + n as u32 + 2);
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

#[derive(Component)]
struct WaterSurface(Handle<StandardMaterial>);
fn scroll_water(time: Res<Time>, q: Query<&WaterSurface>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let t = time.elapsed_secs();
    for w in &q {
        if let Some(mut m) = mats.get_mut(&w.0) {
            // two slow drifting scales folded into one transform: gentle ripples, no refraction
            m.uv_transform = bevy::math::Affine2::from_scale_angle_translation(Vec2::splat(0.22), 0.4, Vec2::new(t * 0.012, t * 0.007));
        }
    }
}

fn sky_dome() -> Mesh {
    let mut m: Mesh = Sphere::new(900.0).mesh().uv(32, 18);
    let cols: Vec<[f32; 4]> = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(p)) => p
            .iter()
            .map(|v| {
                let y = (v[1] / 900.0).clamp(-1.0, 1.0);
                let horizon = Vec3::new(1.0, 0.55, 0.22);
                let top = Vec3::new(0.10, 0.16, 0.34);
                let c = if y > 0.0 { horizon.lerp(top, y.powf(0.45)) } else { horizon * (1.0 + y * 0.6) };
                [c.x * 2.0, c.y * 2.0, c.z * 2.0, 1.0]
            })
            .collect(),
        _ => Vec::new(),
    };
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    m
}

// ---------- materials / textures ----------
/// `uv_scale` = texture tiles per metre (cuboids use metric UVs), 0.25 = 4 m tile.
fn pbr(assets: &AssetServer, names: &[&str], tint: Color, rough: f32, metal: f32, uv_scale: f32) -> StandardMaterial {
    for n in names {
        if std::path::Path::new("assets").join(format!("textures/desert/{n}_color.jpg")).exists() || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("assets/textures/desert/{n}_color.jpg")).exists() {
            return crate::render::mats::tex_pbr(assets, "desert", n, Vec2::splat(uv_scale), tint, rough, metal);
        }
    }
    StandardMaterial { base_color: tint, perceptual_roughness: rough, metallic: metal, ..default() }
}

struct Mats {
    rust: Handle<StandardMaterial>,
    rust2: Handle<StandardMaterial>,
    rock: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    concrete: Handle<StandardMaterial>,
    barrel: Handle<StandardMaterial>,
    glow: Handle<StandardMaterial>,
    cheese: Handle<StandardMaterial>,
    bars: Handle<StandardMaterial>,
    hay: Handle<StandardMaterial>,
    sign: Handle<StandardMaterial>,
    tyre: Handle<StandardMaterial>,
    scrub: Handle<StandardMaterial>,
    burnt: Handle<StandardMaterial>,
}

#[derive(Clone, Copy)]
enum Kind {
    Box,
    Cyl,
    Rock,
}

struct B<'a, 'w, 's> {
    c: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    spec: &'a mut LevelSpec,
    skirt: Handle<Mesh>,
    skirt_mat: Handle<StandardMaterial>,
    drift: Handle<Mesh>,
    drift_mat: Handle<StandardMaterial>,
    n_skirt: usize,
    n_drift: usize,
}
impl B<'_, '_, '_> {
    /// Spawn a prop; `solid` adds a Solid AABB (rotation-aware bound). Position is the base-centre.
    fn prop(&mut self, kind: Kind, mat: &Handle<StandardMaterial>, base: Vec3, size: Vec3, yaw: f32, solid: bool) -> Entity {
        let mesh = match kind {
            Kind::Box => self.meshes.add(crate::render::mats::metric_cuboid(size)),
            // half-buried: the whole sculpt sits ~20% of its height into the ground
            Kind::Rock => self.meshes.add(rock_mesh((base.x * 13.0 + base.z * 7.0) as u32, size).translated_by(Vec3::Y * -0.2 * size.y)),
            Kind::Cyl => self.meshes.add(Cylinder::new(size.x * 0.5, size.y)),
        };
        let gh = height(base.x, base.z);
        let y = base.y + gh + size.y * 0.5;
        let pos = Vec3::new(base.x, y, base.z);
        let mut e = self.c.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)),
            LevelEntity,
        ));
        let id = e.id();
        if matches!(kind, Kind::Rock) && size.max_element() > 2.0 && self.n_skirt < 70 {
            // dirt skirt + contact shadow ring melting the rock into the ground
            self.n_skirt += 1;
            let r = (size.x.max(size.z) * 0.5).min(9.0);
            self.c.spawn((
                Mesh3d(self.skirt.clone()),
                MeshMaterial3d(self.skirt_mat.clone()),
                Transform::from_xyz(base.x, gh + 0.01, base.z).with_rotation(Quat::from_rotation_y(yaw)).with_scale(Vec3::new(r * 1.15, 1.0 + r * 0.05, r * 1.0)),
                bevy::light::NotShadowCaster,
                LevelEntity,
            ));
        }
        let mut e = self.c.entity(id);
        if solid {
            let (s, c) = (yaw.sin().abs(), yaw.cos().abs());
            let half = Vec3::new((size.x * c + size.z * s) * 0.5, size.y * 0.5, (size.x * s + size.z * c) * 0.5);
            e.insert(Solid { half });
        }
        id
    }

    /// Wind-blown sand heaped against the upwind side of an obstacle at `pos` (radius `r` from its centre).
    fn drift_at(&mut self, pos: Vec3, r: f32, scale: Vec3) {
        if self.n_drift >= 60 { return; }
        self.n_drift += 1;
        let wd = WIND.normalize();
        let yaw = (-wd.y).atan2(wd.x);
        let o = pos - Vec3::new(wd.x, 0.0, wd.y) * r;
        let gh = height(o.x, o.z) - 0.04;
        self.c.spawn((
            Mesh3d(self.drift.clone()),
            MeshMaterial3d(self.drift_mat.clone()),
            Transform::from_xyz(o.x, gh, o.z).with_rotation(Quat::from_rotation_y(yaw)).with_scale(scale),
            bevy::light::NotShadowCaster,
            LevelEntity,
        ));
    }
}

/// Sculpted rock: high-res displaced sphere with ledges, strata vertex colours, smooth normals, triplanar-ish UVs.
fn rock_mesh(seed: u32, size: Vec3) -> Mesh {
    let big = size.max_element() > 7.0;
    let sub = if big { 26 } else if size.max_element() > 1.5 { 16 } else { 7 };
    let mut m: Mesh = Sphere::new(1.0).mesh().ico(sub).unwrap();
    let s = seed as f32 * 0.37;
    let half = size * 0.5;
    let mesa = size.y > 7.0;
    let mut cols: Vec<[f32; 4]> = Vec::new();
    if let Some(VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let d = Vec3::from(*v);
            let n1 = fbm(d.x * 2.2 + d.y * 1.3 + s, d.z * 2.2 + d.y * 2.1 + s) - 0.5;
            let n2 = vnoise(d.x * 7.0 + d.y * 3.0 + s, d.z * 7.0 + d.y * 5.0) - 0.5;
            let n3 = vnoise(d.x * 24.0 + s, d.z * 24.0 + d.y * 17.0) - 0.5;
            let mut r = 1.0 + n1 * 0.9 + n2 * 0.18 + n3 * 0.05;
            if mesa {
                // eroded ledges: each stratum bulges (hard layer) or recedes (soft layer)
                let ph = d.y * 3.2 + n1 * 1.2;
                let layer = ph.sin() * 0.5 + 0.5; // smooth hard/soft strata
                r *= 0.94 + sstep(0.35, 0.8, layer) * 0.1;
                r = 1.0 + (r - 1.0) * 0.55; // calmer overall silhouette
            }
            let mut q = d * r * half;
            q.y = q.y.max(-half.y * 0.9);
            if mesa {
                q.y = q.y.min(half.y * 0.72 + n2 * 1.5);
                // steepen walls: push xz outward on the upper part so the silhouette is cliff-like
                let k = sstep(-0.3, 0.5, d.y);
                q.x *= 1.0 + 0.25 * k;
                q.z *= 1.0 + 0.25 * k;
            }
            *v = q.to_array();
            // strata colour by height
            let hy = q.y / half.y.max(0.1);
            let band = ((q.y * 1.3 + n1 * 3.0 + s).sin() * 0.5 + 0.5).powf(1.3);
            let fine = ((q.y * 7.0 + n2 * 6.0).sin() * 0.5 + 0.5) * 0.18;
            let tone = Vec3::new(0.5, 0.34, 0.27).lerp(Vec3::new(0.76, 0.6, 0.47), (band * 2.0).min(1.0)).lerp(Vec3::new(0.88, 0.78, 0.64), (band * 2.0 - 1.0).clamp(0.0, 1.0));
            let c = tone * (0.8 + fine + n3 * 0.5);
            let dust = (1.0 - sstep(-0.9, -0.2, hy)) * 0.55; // sand drift at the base
            let c = c.lerp(Vec3::new(0.85, 0.72, 0.58), dust);
            let top = sstep(0.55, 0.95, d.y) * 0.35; // sun-bleached tops
            let c = c.lerp(Vec3::new(0.95, 0.85, 0.72), top);
            cols.push([c.x, c.y, c.z, 1.0]);
        }
    }
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    m.compute_smooth_normals();
    // triplanar-ish UV chosen per triangle (duplicate verts so each face has a consistent projection)
    m.duplicate_vertices();
    let (pp, nn): (Vec<[f32; 3]>, Vec<[f32; 3]>) = match (m.attribute(Mesh::ATTRIBUTE_POSITION), m.attribute(Mesh::ATTRIBUTE_NORMAL)) {
        (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x3(n))) => (p.clone(), n.clone()),
        _ => return m,
    };
    let mut uv = vec![[0.0f32; 2]; pp.len()];
    for t in 0..pp.len() / 3 {
        let nsum = Vec3::from(nn[t * 3]) + Vec3::from(nn[t * 3 + 1]) + Vec3::from(nn[t * 3 + 2]);
        let (ax, ay, az) = (nsum.x.abs(), nsum.y.abs(), nsum.z.abs());
        for k in 0..3 {
            let p = pp[t * 3 + k];
            uv[t * 3 + k] = if ax > ay && ax > az { [p[2], -p[1]] } else if ay > az { [p[0], p[2]] } else { [p[0], -p[1]] };
        }
    }
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m
}

impl B<'_, '_, '_> {
    fn part(&mut self, parent: Entity, mesh: Mesh, mat: &Handle<StandardMaterial>, t: Transform) {
        let h = self.meshes.add(mesh);
        self.c.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), t, ChildOf(parent)));
    }

    /// Wrecked car (shared prop), some tilted / missing a wheel.
    fn car(&mut self, m: &Mats, body: &Handle<StandardMaterial>, pos: Vec3, yaw: f32, i: usize) {
        let pm = crate::render::props::PropMats { glass: m.bars.clone(), tyre: m.tyre.clone(), trim: m.bars.clone(), lamp: m.sign.clone() };
        let pos = Vec3::new(pos.x, height(pos.x, pos.z) - 0.03, pos.z);
        self.drift_at(pos, 1.9, Vec3::new(1.0, 1.0, 1.0));
        crate::render::props::car(self.c, self.meshes, &pm, body, pos, yaw, if i % 3 == 0 { 0.06 } else { 0.0 }, i % 3, i % 4 == 1);
    }

    fn branch(&mut self, parent: Entity, mat: &Handle<StandardMaterial>, from: Vec3, dir: Vec3, len: f32, r: f32, depth: u32, rng: &mut Rng) {
        let mid = from + dir * len * 0.5;
        self.part(parent, ConicalFrustum { radius_top: r * 0.45, radius_bottom: r, height: len }.mesh().build(), mat, Transform::from_translation(mid).with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)));
        if depth == 0 { return; }
        let tip = from + dir * len;
        for _ in 0..2 {
            let side = Quat::from_rotation_y(rng.range(0.0, TAU)) * Vec3::X;
            let nd = (dir + side * rng.range(0.5, 1.0)).normalize();
            self.branch(parent, mat, tip - dir * len * 0.15, nd, len * rng.range(0.55, 0.75), r * 0.55, depth - 1, rng);
        }
    }

    fn tree(&mut self, mat: &Handle<StandardMaterial>, base: Vec3, h: f32, yaw: f32, rng: &mut Rng) {
        let base = Vec3::new(base.x, height(base.x, base.z) - 0.1, base.z);
        let root = self.c.spawn((Transform::from_translation(base).with_rotation(Quat::from_rotation_y(yaw)), Visibility::default(), LevelEntity)).id();
        self.branch(root, mat, Vec3::ZERO, Vec3::new(0.04, 1.0, 0.02).normalize(), h * 0.6, 0.22, 0, rng);
        for k in 0..4 {
            let ang = k as f32 * 1.7 + rng.range(0.0, 1.0);
            let dir = Vec3::new(ang.cos() * 0.7, 1.0, ang.sin() * 0.7).normalize();
            self.branch(root, mat, Vec3::Y * h * (0.35 + 0.1 * k as f32), dir, h * rng.range(0.45, 0.65), 0.1, 2, rng);
        }
        self.c.spawn((Transform::from_translation(base + Vec3::Y * h * 0.3), Solid { half: Vec3::new(0.2, h * 0.3, 0.2) }, LevelEntity));
    }
}

fn smooth_ground(x: f32, z: f32) -> f32 {
    height(x, z)
}

/// Procedural tileable dust-cloud RGBA texture (alpha = billowing noise, fading at top/bottom).
fn dust_texture() -> Image {
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    let (w, h) = (512usize, 128usize);
    let mut d = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            // tile horizontally by blending with shifted sample
            let f = |u: f32| fbm(u * 8.0, v * 5.0 + 3.0) * 0.6 + fbm(u * 24.0 + 7.0, v * 14.0) * 0.4;
            let n = f(u) * (1.0 - u) + f(u - 1.0) * u; // crossfade with the wrapped sample so the texture tiles
            let vert = sstep(0.0, 0.18, v) * (1.0 - sstep(0.55, 1.0, v));
            let a = (sstep(0.15, 0.95, n) * vert).clamp(0.0, 1.0);
            let shade = 1.0 + 0.5 * (1.0 - v);
            d.extend_from_slice(&[(255.0 * 0.76 * shade).min(255.0) as u8, (255.0 * 0.69 * shade) as u8, (255.0 * 0.6 * shade) as u8, (a * 75.0) as u8]);
        }
    }
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        d,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::Repeat, address_mode_v: ImageAddressMode::ClampToEdge, ..ImageSamplerDescriptor::linear() });
    img
}

/// Curved wall segment (arc of a cylinder, inside faces visible) for the distant dust storm.
fn dust_wall_mesh(radius: f32, height: f32, a0: f32, a1: f32) -> Mesh {
    let n = 48usize;
    let (mut pos, mut nor, mut uv, mut idx, mut col) = (vec![], vec![], vec![], vec![], vec![]);
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let a = a0 + (a1 - a0) * t;
        let (x, z) = (a.cos() * radius, a.sin() * radius);
        for (j, y) in [-4.0f32, height].iter().enumerate() {
            pos.push([x, *y, z]);
            nor.push([-a.cos(), 0.0, -a.sin()]);
            uv.push([t * 1.5, 1.0 - j as f32]);
            col.push([1.0, 1.0, 1.0, (sstep(0.0, 0.2, t) * (1.0 - sstep(0.8, 1.0, t))).max(0.0)]);
        }
    }
    for i in 0..n {
        let k = (i * 2) as u32;
        idx.extend_from_slice(&[k, k + 1, k + 2, k + 2, k + 1, k + 3]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

/// Tapering light shaft: bright at the base, fading to zero at the top (additive, unlit).
fn beam_mesh(r: f32, h: f32, alpha: f32) -> Mesh {
    let mut m: Mesh = ConicalFrustum { radius_top: r * 2.2, radius_bottom: r, height: h }.mesh().resolution(24).build();
    let cols: Vec<[f32; 4]> = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(p)) => p
            .iter()
            .map(|v| {
                let t = (v[1] / h + 0.5).clamp(0.0, 1.0);
                let k = (1.0 - t).powf(1.5);
                [0.05, 0.85, 0.4, k * alpha]
            })
            .collect(),
        _ => vec![],
    };
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    m
}

fn build_desert(
    level: Res<LevelId>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    if *level != LevelId::Desert {
        return;
    }
    let mut rng = Rng(0xC0FFEE_u64);
    let a = &*assets;

    // Ground: base splat mesh (sand/gravel/mud/rock vertex blend) + playa and rock texture overlays (alpha = weight),
    // a far ridge ring with baked haze, a ragged-edged highway, and an oasis. Meshes/materials are shared.
    let ground = materials.add(StandardMaterial { reflectance: 0.2, ..pbr(a, &["sand_gravel", "sand_dune"], Color::srgb(0.76, 0.8, 0.9), 1.0, 0.0, 1.0 / 2.5) });
    let blend = |mut g: StandardMaterial, refl: f32| { g.alpha_mode = AlphaMode::Blend; g.reflectance = refl; g };
    let playa_mat = materials.add(blend(pbr(a, &["mud_cracked", "cracked_dry_earth"], Color::srgb(1.0, 0.95, 0.88), 0.95, 0.0, 1.0 / 4.5), 0.15));
    let rock_ov = materials.add(blend(pbr(a, &["rock_dry", "rock_cliff"], Color::srgb(0.95, 0.9, 0.86), 1.0, 0.0, 1.0 / 5.0), 0.15));
    let [t_base, t_mud, t_rock] = build_terrain();
    commands.spawn((Mesh3d(meshes.add(t_base)), MeshMaterial3d(ground.clone()), Transform::default(), LevelEntity));
    commands.spawn((Mesh3d(meshes.add(t_mud)), MeshMaterial3d(playa_mat), Transform::default(), bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, LevelEntity));
    commands.spawn((Mesh3d(meshes.add(t_rock)), MeshMaterial3d(rock_ov), Transform::default(), bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, LevelEntity));
    {
        let far_ground = {
            let mut g = materials.get(&ground).cloned().unwrap_or_default();
            g.uv_transform = bevy::math::Affine2::from_scale(Vec2::splat(1.0 / 14.0));
            materials.add(g)
        };
        let far_rock = materials.add(blend(pbr(a, &["rock_dry", "rock_cliff"], Color::srgb(0.78, 0.66, 0.56), 1.0, 0.0, 1.0 / 18.0), 0.15));
        let [f_base, f_rock] = build_far();
        commands.spawn((Mesh3d(meshes.add(f_base)), MeshMaterial3d(far_ground), Transform::default(), bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, LevelEntity));
        commands.spawn((Mesh3d(meshes.add(f_rock)), MeshMaterial3d(far_rock), Transform::default(), bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver, LevelEntity));
    }
    let far_mat = {
        let mut g = materials.get(&ground).cloned().unwrap_or_default();
        g.base_color = Color::srgb(0.7, 0.67, 0.63);
        g.uv_transform = bevy::math::Affine2::from_scale(Vec2::splat(6000.0 / 5.0));
        materials.add(g)
    };
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(6000.0, 6000.0))),
        MeshMaterial3d(far_mat),
        Transform::from_xyz(0.0, -2.5, 0.0),
        bevy::light::NotShadowCaster,
        LevelEntity,
    ));
    let road_mat = materials.add(blend(StandardMaterial { reflectance: 0.12, ..pbr(a, &["asphalt_cracked"], Color::srgb(0.42, 0.41, 0.4), 1.0, 0.0, 1.0) }, 0.12));
    commands.spawn((Mesh3d(meshes.add(build_road())), MeshMaterial3d(road_mat), Transform::default(), bevy::light::NotShadowCaster, LevelEntity));
    // oasis water: alpha-blended sheet, scrolling normal map for ripples, subtle specular, no refraction
    {
        let nm = images.add(tr::water_normal_image(256, 5));
        let wm = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.08,
            reflectance: 0.22,
            specular_tint: Color::srgb(0.75, 0.88, 1.0),
            normal_map_texture: Some(nm),
            ..default()
        });
        commands.spawn((Mesh3d(meshes.add(build_water())), MeshMaterial3d(wm.clone()), Transform::default(), bevy::light::NotShadowCaster, WaterSurface(wm), LevelEntity));
    }
    let skirt_mat = materials.add(StandardMaterial { base_color: Color::srgb(0.85, 0.82, 0.78), perceptual_roughness: 1.0, reflectance: 0.1, alpha_mode: AlphaMode::Blend, ..default() });
    let drift_mat = materials.add(blend(StandardMaterial { reflectance: 0.2, ..pbr(a, &["sand_gravel", "sand_dune"], Color::srgb(0.78, 0.8, 0.86), 1.0, 0.0, 1.0 / 2.5) }, 0.2));
    let skirt_mesh = meshes.add(tr::contact_skirt(40, 3));
    let drift_mesh = meshes.add(tr::drift_mesh(6.0, 4.6, 1.0, 9));

    let m = Mats {
        rust: materials.add(pbr(a, &["rusty_car_body_metal"], Color::srgb(0.85, 0.72, 0.65), 0.6, 0.4, 0.4)),
        rust2: materials.add(pbr(a, &["rusted_corrugated_metal"], Color::srgb(0.8, 0.75, 0.7), 0.7, 0.45, 0.35)),
        rock: materials.add(pbr(a, &["rock_dry", "rock_cliff"], Color::linear_rgb(2.3, 2.1, 1.95), 1.0, 0.0, 0.18)),
        wood: materials.add(pbr(a, &["cracked_dry_earth"], Color::srgb(0.38, 0.32, 0.28), 1.0, 0.0, 0.5)),
        concrete: materials.add(pbr(a, &["asphalt_cracked"], Color::srgb(1.1, 1.05, 0.95), 1.0, 0.0, 0.25)),
        barrel: materials.add(StandardMaterial { base_color: Color::srgb(0.25, 0.28, 0.2), perceptual_roughness: 0.6, metallic: 0.7, ..default() }),
        glow: materials.add(StandardMaterial {
            base_color: Color::srgb(0.2, 0.9, 0.2),
            emissive: crate::render::mats::glow(1.0, 6.0, 0.6),
            perceptual_roughness: 0.3,
            ..default()
        }),
        cheese: materials.add(StandardMaterial {
            base_color: Color::srgb(0.7, 0.9, 0.15),
            emissive: crate::render::mats::glow(0.3, 1.3, 0.04),
            perceptual_roughness: 0.4,
            ..default()
        }),
        bars: materials.add(StandardMaterial { base_color: Color::srgb(0.2, 0.2, 0.22), metallic: 0.9, perceptual_roughness: 0.4, ..default() }),
        hay: materials.add(StandardMaterial { base_color: Color::srgb(0.55, 0.42, 0.2), perceptual_roughness: 1.0, ..default() }),
        scrub: materials.add(pbr(a, &["cracked_dry_earth"], Color::srgb(0.42, 0.36, 0.22), 1.0, 0.0, 1.5)),
        burnt: materials.add(pbr(a, &["rusty_car_body_metal"], Color::srgb(0.16, 0.13, 0.11), 0.85, 0.35, 0.4)),
        tyre: materials.add(StandardMaterial { base_color: Color::srgb(0.03, 0.03, 0.03), perceptual_roughness: 0.9, ..default() }),
        sign: materials.add(StandardMaterial {
            base_color: Color::srgb(0.9, 0.75, 0.1),
            emissive: crate::render::mats::glow(0.6, 0.45, 0.0),
            perceptual_roughness: 0.6,
            ..default()
        }),
    };

    // ---- lighting: sun + sky come from the HDRI (render/sky.rs); the sun direction is derived from it ----
    let sun_dir = Vec3::new(-0.6, -0.3, -0.55).normalize();
    commands.spawn((
        DirectionalLight { illuminance: 60_000.0, shadow_maps_enabled: true, shadow_depth_bias: 0.07, shadow_normal_bias: 2.8, ..default() },
        Transform::default().looking_to(sun_dir, Vec3::Y),
        VolumetricLight,
        LevelEntity,
    ));
    // dust haze
    commands.spawn((
        FogVolume { fog_color: Color::srgb(0.85, 0.76, 0.66), density_factor: 0.0035, scattering: 0.6, absorption: 0.04, ..default() },
        Transform::from_scale(Vec3::new(900.0, 18.0, 900.0)).with_translation(Vec3::Y * 6.0),
        LevelEntity,
    ));


    // ---- distant atmosphere: dust-storm wall, radioactive vents / cheese craters on the horizon ----
    let dust_tex = images.add(dust_texture());
    let dust_mat = materials.add(StandardMaterial {
        base_color_texture: Some(dust_tex),
        base_color: Color::srgb(0.85, 0.8, 0.75),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    });
    for (r, hgt, a0, a1) in [(560.0f32, 150.0f32, 3.7f32, 4.5f32), (470.0, 90.0, 3.55, 4.35)] {
        commands.spawn((Mesh3d(meshes.add(dust_wall_mesh(r, hgt, a0, a1))), MeshMaterial3d(dust_mat.clone()), Transform::from_xyz(0.0, 0.0, -50.0), bevy::light::NotShadowCaster, LevelEntity));
    }
    let beam_mat = materials.add(StandardMaterial { base_color: Color::WHITE, alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, fog_enabled: false, ..default() });
    let vent_glow = materials.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.9, 0.5),
        emissive: crate::render::mats::glow(0.5, 6.0, 2.4),
        unlit: true,
        ..default()
    });
    let vent_rock = materials.add(pbr(a, &["rock_dry", "rock_cliff"], Color::srgb(0.35, 0.3, 0.28), 1.0, 0.0, 0.1));
    for (i, (vx, vz, sc)) in [(260.0f32, -250.0f32, 1.0f32), (330.0, -120.0, 1.4), (-300.0, -330.0, 1.2), (170.0, -390.0, 1.8), (-380.0, -180.0, 0.9)].iter().enumerate() {
        let base = Vec3::new(*vx, vent_levels()[i], *vz);
        commands.spawn((Mesh3d(meshes.add(Annulus::new(7.0 * sc, 12.0 * sc))), MeshMaterial3d(vent_rock.clone()), Transform::from_translation(base + Vec3::Y * 0.4).with_rotation(Quat::from_rotation_x(-PI / 2.0)), bevy::light::NotShadowCaster, LevelEntity));
        commands.spawn((Mesh3d(meshes.add(Circle::new(7.5 * sc))), MeshMaterial3d(vent_glow.clone()), Transform::from_translation(base + Vec3::Y * 0.5).with_rotation(Quat::from_rotation_x(-PI / 2.0)), bevy::light::NotShadowCaster, LevelEntity));
        let bh = 150.0 * sc;
        // nested shafts: wide+faint to narrow+bright approximates a soft gaussian cross-section (no hard cylinder edge)
        for (rs, al) in [(2.4f32, 0.16f32), (1.7, 0.2), (1.15, 0.26), (0.7, 0.34)] {
            commands.spawn((Mesh3d(meshes.add(beam_mesh(3.0 * sc * rs, bh, al))), MeshMaterial3d(beam_mat.clone()), Transform::from_translation(base + Vec3::Y * bh * 0.5), bevy::light::NotShadowCaster, LevelEntity));
        }
        let _ = i;
    }

    let mut spec = LevelSpec { player_spawn: Vec3::new(0.0, 0.1, 55.0), jesse_pos: JESSE, boss_pos: None, half_extent: 190.0, ..default() };
    let mut b = B { c: &mut commands, meshes: &mut meshes, spec: &mut spec, skirt: skirt_mesh, skirt_mat, drift: drift_mesh, drift_mat, n_skirt: 0, n_drift: 0 };

    // ---- giant cheese crater (far end) ----
    let rim_h = 1.2;
    for i in 0..28 {
        let ang = i as f32 / 28.0 * TAU;
        let p = JESSE + Vec3::new(ang.cos() * 17.0, 0.0, ang.sin() * 17.0);
        let id = b.prop(Kind::Rock, &m.rock, p, Vec3::new(5.5, rim_h * 2.0 + rng.range(0.5, 2.6), 3.6), -ang, false);
        b.c.entity(id).insert(Solid { half: Vec3::new(2.8, 1.0, 2.8) });
    }
    // glowing wheel (flat so floor stays y=0) with wedge cuts
    b.prop(Kind::Cyl, &m.cheese, Vec3::new(JESSE.x, 0.0, JESSE.z), Vec3::new(30.0, 0.35, 30.0), 0.0, false);
    for i in 0..6 {
        let ang = i as f32 / 6.0 * TAU + 0.3;
        let p = JESSE + Vec3::new(ang.cos() * 9.0, 0.0, ang.sin() * 9.0);
        b.prop(Kind::Cyl, &m.glow, p, Vec3::new(2.2, 0.55, 2.2), 0.0, false);
    }
    let glow_light = b.c.spawn((
        PointLight { color: Color::srgb(0.4, 1.0, 0.3), intensity: 600_000.0, range: 60.0, shadow_maps_enabled: false, ..default() },
        Transform::from_translation(JESSE + Vec3::Y * 6.0),
        GlowPulse { base: 600_000.0, phase: 0.0 },
        LevelEntity,
    )).id();
    let _ = glow_light;
    // Jesse's cage (open-front bars so she can be reached; no Solid)
    for i in 0..12 {
        let ang = i as f32 / 12.0 * TAU;
        if ang.sin() > 0.6 { continue; } // gap on the +z (player) side
        let p = JESSE + Vec3::new(ang.cos() * 2.2, 0.0, ang.sin() * 2.2);
        b.prop(Kind::Cyl, &m.bars, p, Vec3::new(0.12, 3.0, 0.12), 0.0, false);
    }
    b.prop(Kind::Cyl, &m.bars, JESSE + Vec3::new(0.0, 3.0, 0.0), Vec3::new(4.6, 0.12, 4.6), 0.0, false);

    // ---- oasis shore: reed clumps on the waterline, rocks, drift wedges against the road and ruins ----
    {
        let reed_meshes: Vec<Handle<Mesh>> = (0..3).map(|i| b.meshes.add(tr::reed_clump(26, 70 + i))).collect();
        let reed_mat = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.85, cull_mode: None, double_sided: true, ..default() });
        let mut placed = 0;
        for i in 0..90 {
            if placed >= 42 { break; }
            let ang = rng.range(0.0, TAU);
            let dir = Vec2::new(ang.cos(), ang.sin());
            // walk outward to the waterline, then jitter slightly into the wet margin
            let mut r = 6.0;
            while r < 30.0 && height(POOL.x + dir.x * r, POOL.y + dir.y * r) < WATER_Y + 0.02 { r += 0.4; }
            r += rng.range(-0.8, 1.6);
            let (x, z) = (POOL.x + dir.x * r, POOL.y + dir.y * r);
            if r >= 30.0 || (i % 5 == 0 && rng.next() < 0.5) { continue; }
            let sc = rng.range(0.7, 1.4);
            b.c.spawn((
                Mesh3d(reed_meshes[i % 3].clone()),
                MeshMaterial3d(reed_mat.clone()),
                Transform::from_xyz(x, height(x, z) - 0.05, z).with_rotation(Quat::from_rotation_y(rng.range(0.0, TAU))).with_scale(Vec3::new(sc, sc * rng.range(0.8, 1.3), sc)),
                LevelEntity,
            ));
            placed += 1;
        }
        for _ in 0..10 {
            let ang = rng.range(0.0, TAU);
            let dir = Vec2::new(ang.cos(), ang.sin());
            let mut r = 6.0;
            while r < 30.0 && height(POOL.x + dir.x * r, POOL.y + dir.y * r) < WATER_Y + 0.05 { r += 0.4; }
            let s = rng.range(1.4, 3.2);
            b.prop(Kind::Rock, &m.rock, Vec3::new(POOL.x + dir.x * (r + 1.0), 0.0, POOL.y + dir.y * (r + 1.0)), Vec3::new(s * 1.5, s, s * 1.2), rng.range(0.0, PI), false);
        }
        // sand drifts creeping over the road edges
        for i in 0..9 {
            let z = 60.0 - i as f32 * 21.0 + rng.range(-5.0, 5.0);
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let x = road_x(z) + side * rng.range(4.6, 5.6);
            b.drift_at(Vec3::new(x, 0.0, z), 0.0, Vec3::new(rng.range(0.9, 1.4), rng.range(0.5, 0.8), rng.range(0.9, 1.5)));
        }
    }

    // ---- gas station ruin (-45, -60) ----
    let gs = Vec3::new(-45.0, 0.0, -60.0);
    b.prop(Kind::Box, &m.concrete, gs + Vec3::new(0.0, 0.0, -6.0), Vec3::new(14.0, 3.4, 0.5), 0.0, true);
    b.prop(Kind::Box, &m.concrete, gs + Vec3::new(-7.0, 0.0, 0.0), Vec3::new(0.5, 3.4, 12.0), 0.0, true);
    b.prop(Kind::Box, &m.concrete, gs + Vec3::new(7.0, 0.0, 2.0), Vec3::new(0.5, 2.2, 8.0), 0.0, true);
    b.prop(Kind::Box, &m.rust2, gs + Vec3::new(0.0, 4.6, 8.0), Vec3::new(16.0, 0.4, 10.0), 0.05, false); // canopy
    for px in [-6.5, 6.5] {
        for pz in [4.0, 12.0] {
            b.prop(Kind::Cyl, &m.concrete, gs + Vec3::new(px, 0.0, pz), Vec3::new(0.6, 4.6, 0.6), 0.0, true);
        }
    }
    for px in [-3.0, 3.0] {
        b.prop(Kind::Box, &m.rust, gs + Vec3::new(px, 0.0, 8.0), Vec3::new(0.9, 1.6, 0.9), 0.0, true); // pumps
    }
    // billboards
    for (p, yaw) in [(Vec3::new(40.0, 0.0, -20.0), 0.4), (Vec3::new(-70.0, 0.0, 10.0), -0.3), (Vec3::new(60.0, 0.0, -110.0), 2.8)] {
        b.prop(Kind::Cyl, &m.rust2, p, Vec3::new(0.5, 9.0, 0.5), 0.0, true);
        b.prop(Kind::Cyl, &m.rust2, p + Vec3::new(3.0, 0.0, 0.0), Vec3::new(0.5, 9.0, 0.5), 0.0, true);
        b.prop(Kind::Box, &m.sign, p + Vec3::new(1.5, 7.0, 0.0), Vec3::new(8.0, 4.0, 0.3), yaw * 0.0, false);
    }
    // crashed bus (corrugated shell, window band, flat tyres)
    let bus = Vec3::new(35.0, 0.0, -75.0);
    b.prop(Kind::Box, &m.rust2, bus + Vec3::Y * 0.5, Vec3::new(2.6, 2.3, 11.0), 0.5, true);
    b.prop(Kind::Box, &m.bars, bus + Vec3::Y * 1.5, Vec3::new(2.64, 0.7, 10.2), 0.5, false);
    b.prop(Kind::Box, &m.rust, bus + Vec3::new(0.0, 2.8, 0.0), Vec3::new(2.5, 0.2, 10.8), 0.5, false);

    b.drift_at(bus, 6.5, Vec3::new(1.5, 1.1, 2.0));
    b.drift_at(gs + Vec3::new(0.0, 0.0, -2.0), 8.0, Vec3::new(1.8, 1.3, 2.6));
    // wrecked cars
    let car_pts = [(-20.0, 30.0), (22.0, 18.0), (-60.0, -15.0), (10.0, -40.0), (-35.0, -110.0), (55.0, -140.0), (-80.0, -90.0), (70.0, 45.0), (road_x(10.0) + 7.0, 10.0), (road_x(-60.0) - 6.0, -60.0), (road_x(-100.0) + 2.5, -100.0)];
    for (i, (x, z)) in car_pts.iter().enumerate() {
        let yaw = rng.range(0.0, PI);
        let mat = if i % 3 == 2 { &m.burnt } else if i % 2 == 0 { &m.rust } else { &m.rust2 };
        b.car(&m, mat, Vec3::new(*x, 0.0, *z), yaw, i);
    }

    // dead trees (tapered trunks, forked branches)
    for _ in 0..30 {
        let (x, z) = (rng.range(-90.0, 90.0), rng.range(-170.0, 75.0));
        if (x * x + (z + 150.0).powi(2)) < 600.0 || (x * x + (z - 55.0).powi(2)) < 100.0 || (x - road_x(z)).abs() < 7.0 { continue; }
        let h = rng.range(3.5, 7.0);
        b.tree(&m.wood, Vec3::new(x, 0.0, z), h, rng.range(0.0, TAU), &mut rng);
    }

    // power-line poles along x=-80 and spanning
    for i in 0..9 {
        let z = 60.0 - i as f32 * 28.0;
        let x = 78.0;
        b.prop(Kind::Cyl, &m.wood, Vec3::new(x, 0.0, z), Vec3::new(0.4, 11.0, 0.4), 0.0, true);
        b.prop(Kind::Box, &m.wood, Vec3::new(x, 10.0, z), Vec3::new(3.0, 0.2, 0.2), 0.0, false);
        if i < 8 {
            let wire = b.meshes.add(Cuboid::new(0.04, 0.04, 28.0));
            b.c.spawn((Mesh3d(wire), MeshMaterial3d(m.bars.clone()), Transform::from_xyz(x + 1.2, 10.0, z - 14.0), LevelEntity));
        }
    }

    // rock arches in the outer ring: sculpted pillars + overlapping blobs forming a lintel
    for (c, yaw) in [(Vec3::new(-120.0, 0.0, -30.0), 0.0), (Vec3::new(125.0, 0.0, -100.0), 1.2), (Vec3::new(-100.0, 0.0, -150.0), 0.7)] {
        let q = Quat::from_rotation_y(yaw);
        for s in [-1.0, 1.0] {
            let p = c + q * Vec3::new(s * 8.0, 0.0, 0.0);
            b.prop(Kind::Rock, &m.rock, p, Vec3::new(7.0, 15.0, 7.5), yaw + s, true);
            b.prop(Kind::Rock, &m.rock, p + q * Vec3::new(s * 3.0, 0.0, 2.5), Vec3::new(5.0, 5.0, 5.0), yaw, false);
        }
        for (dx, w, dy) in [(-4.5, 9.0, 0.0), (0.0, 12.0, 0.8), (4.5, 9.0, 0.0)] {
            b.prop(Kind::Rock, &m.rock, c + q * Vec3::new(dx, 11.0 + dy, 0.0), Vec3::new(w, 3.6, 6.0), yaw + dx * 0.05, false);
        }
        let sp = b.c.spawn((Transform::from_translation(c + Vec3::Y * 12.5), Solid { half: Vec3::new(9.0, 1.8, 3.0) }, LevelEntity)).id();
        let _ = sp;
    }

    // ruined highway overpass across the road: broken deck, rebar, piers, barriers
    {
        let oz = -95.0;
        let deck_y = 8.5;
        let conc = &m.concrete;
        for px in [-44.0, -14.0, 36.0] {
            for dz in [-3.0, 3.0] {
                b.prop(Kind::Box, conc, Vec3::new(px, 0.0, oz + dz), Vec3::new(2.4, deck_y, 2.4), 0.0, true);
            }
            b.prop(Kind::Box, conc, Vec3::new(px, deck_y - 1.6, oz), Vec3::new(3.0, 1.6, 10.0), 0.0, false);
        }
        // intact deck spans, a sagging span, and a collapsed chunk resting on the ground
        b.prop(Kind::Box, conc, Vec3::new(-64.0, deck_y, oz), Vec3::new(40.0, 1.4, 10.0), 0.0, false);
        b.prop(Kind::Box, conc, Vec3::new(-29.0, deck_y, oz), Vec3::new(30.0, 1.4, 10.0), 0.0, false);
        let sag = b.prop(Kind::Box, conc, Vec3::new(-2.0, deck_y - 3.5, oz), Vec3::new(24.0, 1.4, 10.0), 0.0, false);
        b.c.entity(sag).insert(Transform::from_xyz(-2.0, deck_y - 3.5, oz).with_rotation(Quat::from_rotation_z(-0.3)));
        let fall = b.prop(Kind::Box, conc, Vec3::new(24.0, 1.8, oz + 1.0), Vec3::new(12.0, 1.4, 9.0), 0.0, true);
        b.c.entity(fall).insert(Transform::from_xyz(24.0, 2.2, oz + 1.0).with_rotation(Quat::from_euler(EulerRot::YXZ, 0.3, 0.1, 0.35)));
        b.prop(Kind::Box, conc, Vec3::new(56.0, deck_y, oz), Vec3::new(40.0, 1.4, 10.0), 0.0, false);
        // jersey barriers on the intact spans
        for (x0, x1) in [(-84.0, -44.0), (-44.0, -14.0), (36.0, 76.0)] {
            for dz in [-4.6, 4.6] {
                b.prop(Kind::Box, conc, Vec3::new((x0 + x1) * 0.5, deck_y + 0.7, oz + dz), Vec3::new(x1 - x0, 1.0, 0.5), 0.0, false);
            }
        }
        // rebar sticking out of the broken ends
        for i in 0..9 {
            let z = oz - 4.0 + i as f32;
            b.prop(Kind::Cyl, &m.bars, Vec3::new(-13.0 + i as f32 * 0.02, deck_y - 0.5, z), Vec3::new(0.06, 2.4, 0.06), 0.0, false);
            let r = b.prop(Kind::Cyl, &m.bars, Vec3::new(36.0, deck_y - 0.3, z), Vec3::new(0.06, 2.0, 0.06), 0.0, false);
            b.c.entity(r).insert(Transform::from_xyz(34.8, deck_y + 0.3, z).with_rotation(Quat::from_rotation_z(1.2 + i as f32 * 0.07)));
        }
        // chunks of debris under the break
        for i in 0..9 {
            let x = rng.range(-12.0, 34.0);
            let z = oz + rng.range(-6.0, 6.0);
            let sz = rng.range(0.8, 2.6);
            let e = b.prop(Kind::Box, conc, Vec3::new(x, 0.0, z), Vec3::new(sz * 1.5, sz * 0.7, sz), rng.range(0.0, PI), i % 3 == 0);
            b.c.entity(e).insert(Transform::from_xyz(x, sz * 0.3, z).with_rotation(Quat::from_euler(EulerRot::YXZ, rng.range(0.0, PI), rng.range(-0.3, 0.3), rng.range(-0.3, 0.3))));
        }
        // a pile-up of wrecks under the overpass
        for (i, (dx, dz)) in [(-30.0, 3.0), (-22.0, -2.0), (4.0, 2.0)].iter().enumerate() {
            b.car(&m, &m.burnt, Vec3::new(road_x(oz) + dx, 0.0, oz + dz), rng.range(0.0, PI), i + 1);
        }
    }

    // mesas / big rocks in outer ring (Solid AABBs)
    for i in 0..14 {
        let ang = i as f32 / 14.0 * TAU + rng.range(-0.15, 0.15);
        let r = rng.range(112.0, 150.0);
        let p = Vec3::new(ang.cos() * r * 0.85, 0.0, -50.0 + ang.sin() * r * 1.25);
        if p.z > 85.0 || p.z < -178.0 { continue; }
        let sz = Vec3::new(rng.range(8.0, 22.0), rng.range(8.0, 26.0), rng.range(8.0, 22.0));
        b.prop(Kind::Rock, &m.rock, p, sz, rng.range(0.0, PI), true);
    }
    // scattered boulders inside the arena
    for _ in 0..22 {
        let (x, z) = (rng.range(-85.0, 85.0), rng.range(-170.0, 70.0));
        if (x * x + (z + 150.0).powi(2)) < 900.0 || (x * x + (z - 55.0).powi(2)) < 225.0 { continue; }
        let s = rng.range(1.2, 3.5);
        b.prop(Kind::Rock, &m.rock, Vec3::new(x, 0.0, z), Vec3::new(s * 1.6, s * 1.1, s * 1.3), rng.range(0.0, PI), true);
        if rng.next() < 0.5 { b.prop(Kind::Rock, &m.rock, Vec3::new(x + s, 0.0, z + 0.6 * s), Vec3::new(s * 0.7, s * 0.5, s * 0.6), rng.range(0.0, PI), false); }
    }

    // ground clutter: shared small rocks and dry scrub clumps scattered across the arena (batched by handle)
    let pebble_meshes: Vec<Handle<Mesh>> = (0..6).map(|i| b.meshes.add(rock_mesh(100 + i * 7, Vec3::new(1.0, 0.7, 0.9)))).collect();
    for i in 0..420 {
        let (x, z) = (rng.range(-90.0, 90.0), rng.range(-175.0, 78.0));
        if (x - road_x(z)).abs() < 5.0 && rng.next() < 0.9 { continue; }
        let s = rng.range(0.15, 0.9) * if rng.next() < 0.12 { 2.5 } else { 1.0 };
        b.c.spawn((
            Mesh3d(pebble_meshes[i % 6].clone()),
            MeshMaterial3d(m.rock.clone()),
            Transform::from_xyz(x, s * 0.2, z).with_rotation(Quat::from_rotation_y(rng.range(0.0, TAU))).with_scale(Vec3::new(s * 1.3, s, s)),
            LevelEntity,
        ));
    }
    // scattered debris: rusted sheet-metal scraps, concrete chunks, tyres, half-buried planks (shared meshes)
    let scrap = b.meshes.add(crate::render::mats::metric_cuboid(Vec3::new(1.6, 0.05, 1.0)));
    let chunk = b.meshes.add(crate::render::mats::metric_cuboid(Vec3::new(0.7, 0.4, 0.5)));
    let plank = b.meshes.add(crate::render::mats::metric_cuboid(Vec3::new(2.2, 0.08, 0.2)));
    let tyre = b.meshes.add(Torus::new(0.14, 0.34));
    for i in 0..150 {
        let (x, z) = (rng.range(-88.0, 88.0), rng.range(-172.0, 76.0));
        if (x * x + (z + 150.0).powi(2)) < 400.0 { continue; }
        let s = rng.range(0.6, 1.6);
        let tilt = Quat::from_euler(EulerRot::YXZ, rng.range(0.0, TAU), rng.range(-0.25, 0.25), rng.range(-0.25, 0.25));
        let (mesh, mat, y) = match i % 4 { 0 => (&scrap, &m.burnt, 0.06), 1 => (&chunk, &m.concrete, 0.12), 2 => (&plank, &m.wood, 0.05), _ => (&tyre, &m.tyre, 0.14) };
        let sc = if i % 4 == 3 { Vec3::splat(1.0) } else { Vec3::splat(s) };
        b.c.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_xyz(x, y, z).with_rotation(tilt).with_scale(sc), LevelEntity));
    }
    let bush_mesh = b.meshes.add(rock_mesh(900, Vec3::new(1.0, 0.8, 1.0)));
    for _ in 0..140 {
        let (x, z) = (rng.range(-90.0, 90.0), rng.range(-175.0, 78.0));
        let s = rng.range(0.4, 1.1);
        b.c.spawn((
            Mesh3d(bush_mesh.clone()),
            MeshMaterial3d(m.scrub.clone()),
            Transform::from_xyz(x, s * 0.3, z).with_rotation(Quat::from_rotation_y(rng.range(0.0, TAU))).with_scale(Vec3::new(s, s * 0.7, s)),
            LevelEntity,
        ));
    }

    // tumbleweeds
    for _ in 0..10 {
        let c = Vec3::new(rng.range(-80.0, 80.0), 0.6, rng.range(-150.0, 60.0));
        let e = b.c.spawn((
            Mesh3d(b.meshes.add(Sphere::new(0.6))),
            MeshMaterial3d(m.hay.clone()),
            Transform::from_translation(c),
            Tumbleweed { center: c, phase: rng.range(0.0, TAU), radius: rng.range(6.0, 16.0) },
            LevelEntity,
        )).id();
        let _ = e;
    }

    // radioactive barrels (glowing green), clustered; 3 radiation zones
    let clusters = [Vec3::new(-45.0, 0.0, -48.0), Vec3::new(40.0, 0.0, -100.0), Vec3::new(0.0, 0.0, -128.0)];
    for c in clusters {
        for _ in 0..5 {
            let p = c + Vec3::new(rng.range(-4.0, 4.0), 0.0, rng.range(-4.0, 4.0));
            b.prop(Kind::Cyl, &m.barrel, p, Vec3::new(0.8, 1.1, 0.8), 0.0, true);
            b.prop(Kind::Cyl, &m.glow, p + Vec3::new(0.0, 1.1, 0.0), Vec3::new(0.7, 0.08, 0.7), 0.0, false);
        }
        b.c.spawn((
            PointLight { color: Color::srgb(0.3, 1.0, 0.3), intensity: 300_000.0, range: 18.0, ..default() },
            Transform::from_translation(c + Vec3::Y * 2.0),
            GlowPulse { base: 300_000.0, phase: c.x },
            LevelEntity,
        ));
        b.spec.radiation_zones.push((c, 9.0));
        b.spec.cheese_spawns.push((c + Vec3::new(7.0, 0.5, 5.0), CheeseKind::Radioactive));
    }
    b.spec.radiation_zones.push((JESSE, 18.0));
    b.spec.radiation_zones.truncate(3);
    b.spec.radiation_zones[2] = (JESSE, 18.0);

    // good cheese along the route
    for p in [(-15.0, 35.0), (20.0, 5.0), (-30.0, -30.0), (30.0, -55.0), (-55.0, -80.0), (15.0, -105.0), (-25.0, -125.0), (50.0, -135.0)] {
        b.spec.cheese_spawns.push((Vec3::new(p.0, 0.5, p.1), CheeseKind::Good));
    }

    // enemy spawns clustered at ruins (~14)
    let mut enemies: Vec<(Vec3, EnemyKind)> = Vec::new();
    let hot = [(gs, 4), (bus, 3), (Vec3::new(40.0, 0.0, -100.0), 3), (Vec3::new(-10.0, 0.0, -125.0), 4)];
    for (c, n) in hot {
        for i in 0..n {
            let ang = i as f32 / n as f32 * TAU;
            let p = c + Vec3::new(ang.cos() * 7.0, 0.0, ang.sin() * 7.0 + 6.0);
            let kind = match i % 3 { 0 => EnemyKind::Rat, 1 => EnemyKind::Mouse, _ => EnemyKind::Rat };
            enemies.push((p, kind));
        }
    }
    if let Some(e) = enemies.get_mut(13) { e.1 = EnemyKind::RatBrute; }
    enemies.truncate(14);
    b.spec.enemy_spawns = enemies;

    let _ = smooth_ground;
    commands.insert_resource(spec);
}

fn spin_tumbleweeds(time: Res<Time>, mut q: Query<(&mut Transform, &Tumbleweed)>) {
    let t = time.elapsed_secs();
    for (mut tr, w) in &mut q {
        let a = t * 0.25 + w.phase;
        let p = w.center + Vec3::new(a.cos() * w.radius, 0.0, a.sin() * w.radius);
        tr.translation = Vec3::new(p.x, 0.6, p.z);
        tr.rotate_local_x(time.delta_secs() * 3.0);
    }
}

fn pulse_glow(time: Res<Time>, mut q: Query<(&mut PointLight, &GlowPulse)>) {
    let t = time.elapsed_secs();
    for (mut l, g) in &mut q {
        l.intensity = g.base * (0.85 + 0.15 * (t * 2.0 + g.phase).sin());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oasis_basin_holds_water_and_arena_is_flat() {
        let c = height(POOL.x, POOL.y);
        assert!(c < WATER_Y - 0.5, "pool centre {c}");
        assert!(height(POOL.x + 40.0, POOL.y) > WATER_Y + 0.3, "dry land beyond the pool");
        // walkable box stays near flat (ripple, berm and playa pan only)
        let mut worst = 0.0f32;
        for i in 0..60 {
            for j in 0..60 {
                let (x, z) = (-94.0 + i as f32 * 3.2, -178.0 + j as f32 * 4.3);
                worst = worst.max(height(x, z).abs());
            }
        }
        assert!(worst < 0.45, "arena relief {worst}");
        assert!(height(0.0, 55.0).abs() < 0.4 && height(0.0, -150.0).abs() < 0.4);
    }
    #[test]
    fn water_sheet_has_visible_alpha() {
        let m = build_water();
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
        let opaque = c.iter().filter(|v| v[3] > 0.3).count();
        assert!(opaque > 300, "only {opaque} visible water vertices");
    }
    #[test]
    fn far_ridges_reach_height_and_fade_out() {
        let mut mx = 0.0f32;
        for i in 0..80 { mx = mx.max(height(-1100.0 + i as f32 * 27.0, -700.0)); }
        assert!(mx > 25.0, "ridges {mx}");
        assert!(height(1299.0, 1299.0) < 1.0);
    }
}
