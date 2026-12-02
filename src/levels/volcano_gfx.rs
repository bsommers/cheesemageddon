//! Procedural graphics for Mouldor: Mount Cheddoom. Everything is CPU-generated once at level load (no downloads):
//! tileable molten-cheese flow maps (cheddar / swiss / red leicester), glowing crack network, the burning slit-eye of
//! Saurind, flame sprites, scotch-bonnet pepper meshes, and ribbon (river / lava-fall) meshes.
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::bunker::fx::mipped;

// ---------------------------------------------------------------- tileable noise

fn fh(x: i32, y: i32, s: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ s.wrapping_mul(0xC2B2_AE35);
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 12;
    n = n.wrapping_mul(0x297A_2D39);
    n ^= n >> 15;
    (n & 0xFFFF) as f32 / 65535.0
}

/// Value noise, periodic over the unit square with `px` x `py` lattice cells.
pub fn pnoise(u: f32, v: f32, px: i32, py: i32, s: u32) -> f32 {
    let (x, y) = (u * px as f32, v * py as f32);
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (tx, ty) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (xi, yi) = (xi as i32, yi as i32);
    let g = |ix: i32, iy: i32| fh(ix.rem_euclid(px), iy.rem_euclid(py), s);
    let a = g(xi, yi) * (1.0 - tx) + g(xi + 1, yi) * tx;
    let b = g(xi, yi + 1) * (1.0 - tx) + g(xi + 1, yi + 1) * tx;
    a * (1.0 - ty) + b * ty
}

pub fn pfbm(u: f32, v: f32, px: i32, py: i32, s: u32, oct: u32) -> f32 {
    let (mut sum, mut amp, mut norm) = (0.0, 0.5, 0.0);
    for o in 0..oct {
        sum += amp * pnoise(u, v, px << o, py << o, s.wrapping_add(o * 31));
        norm += amp;
        amp *= 0.5;
    }
    sum / norm
}

pub fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

// ---------------------------------------------------------------- molten cheese

pub const CHEDDAR: u8 = 0;
pub const SWISS: u8 = 1;
pub const LEICESTER: u8 = 2;

/// (cold, hot, white-hot) display colours per cheese.
fn lava_palette(kind: u8) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match kind {
        SWISS => ([0.42, 0.24, 0.025], [0.95, 0.60, 0.10], [1.0, 0.85, 0.4]),
        LEICESTER => ([0.3, 0.012, 0.003], [0.9, 0.13, 0.02], [1.0, 0.42, 0.1]),
        _ => ([0.4, 0.08, 0.006], [1.0, 0.6, 0.06], [1.0, 0.85, 0.3]),
    }
}

/// Tileable flow map: v runs along the flow. Glowing molten body, dark cooling-skin patches, and for swiss
/// cheese round bubble holes with bright rims. RGB only (emissive use).
pub fn lava_image(kind: u8, seed: u32) -> Image {
    const N: u32 = 256;
    let (cold, hot, white) = lava_palette(kind);
    // swiss bubbles (periodic): (cx, cy, r)
    let bubbles: Vec<(f32, f32, f32)> = (0..26).map(|i| (fh(i, 1, seed), fh(i, 2, seed), 0.022 + 0.05 * fh(i, 3, seed).powi(2))).collect();
    let mut d = vec![255u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            let n = pfbm(u, v, 3, 6, seed, 5);
            let m = pfbm(u, v, 5, 10, seed + 7, 4);
            let heat = ss(0.28, 0.72, n) * (0.55 + 0.45 * m);
            let crust = ss(0.48, 0.66, pfbm(u, v, 4, 8, seed + 3, 4));
            let mut c = lerp3(cold, hot, heat);
            c = lerp3(c, white, ss(0.78, 1.0, heat) * 0.65);
            c = lerp3(c, [0.035, 0.012, 0.006], crust * 0.92);
            if kind == SWISS {
                for &(cx, cy, r) in &bubbles {
                    let (mut dx, mut dy) = ((u - cx).abs(), (v - cy).abs());
                    if dx > 0.5 { dx = 1.0 - dx; }
                    if dy > 0.5 { dy = 1.0 - dy; }
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist < r {
                        let k = dist / r;
                        let hole = 0.30 + 0.45 * k * k; // dark hole interior, brightening toward the rim
                        let rim = ss(0.7, 0.95, k) * (1.0 - ss(0.95, 1.0, k)) * 0.9;
                        for ch in &mut c { *ch = (*ch * hole + rim * 0.9).min(1.0); }
                    }
                }
            }
            let i = ((y * N + x) * 4) as usize;
            for k in 0..3 { d[i + k] = (c[k].clamp(0.0, 1.0) * 255.0) as u8; }
        }
    }
    mipped(N, N, d, true, true)
}

/// Tileable network of glowing ground cracks (voronoi cell borders), black elsewhere. Used additively.
pub fn crack_image(seed: u32) -> Image {
    const N: u32 = 512;
    const CELLS: i32 = 9;
    let mut d = vec![255u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            // domain-warp so the cell borders meander instead of running as straight polygon edges
            let wu = (pfbm(u, v, 6, 6, seed + 21, 3) - 0.5) * 0.9;
            let wv = (pfbm(u, v, 6, 6, seed + 22, 3) - 0.5) * 0.9;
            let (px, py) = (u * CELLS as f32 + wu, v * CELLS as f32 + wv);
            let (cx, cy) = (px.floor() as i32, py.floor() as i32);
            let (mut f1, mut f2) = (9.0f32, 9.0f32);
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (gx, gy) = (cx + ox, cy + oy);
                    let (wx, wy) = (gx.rem_euclid(CELLS), gy.rem_euclid(CELLS));
                    let fx = gx as f32 + 0.15 + 0.7 * fh(wx, wy, seed);
                    let fy = gy as f32 + 0.15 + 0.7 * fh(wx, wy, seed + 1);
                    let dd = ((px - fx).powi(2) + (py - fy).powi(2)).sqrt();
                    if dd < f1 { f2 = f1; f1 = dd; } else if dd < f2 { f2 = dd; }
                }
            }
            let edge = (f2 - f1 + (pfbm(u, v, 48, 48, seed + 23, 2) - 0.5) * 0.10).max(0.0);
            let width = 0.025 + 0.09 * pfbm(u, v, 5, 5, seed + 5, 3);
            let line = 1.0 - ss(0.0, width, edge);
            let mask = 0.12 + 0.88 * ss(0.42, 0.78, pfbm(u, v, 4, 4, seed + 9, 3));
            let heat = line * mask;
            let i = ((y * N + x) * 4) as usize;
            let c = [heat, heat.powf(1.5) * 0.46, heat.powf(3.0) * 0.08];
            for k in 0..3 { d[i + k] = (c[k].clamp(0.0, 1.0) * 255.0) as u8; }
        }
    }
    mipped(N, N, d, true, true)
}

/// Tileable cooled-crust plates (RGBA, straight alpha): dark basalt plates separated by thin gaps where the lava shows
/// through; seams get a hot orange rim. Alpha is modulated per vertex (strong at the flow edges, weak mid-stream).
pub fn crust_image(seed: u32) -> Image {
    const N: u32 = 256;
    const CELLS: i32 = 6;
    let mut d = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            let (px, py) = (u * CELLS as f32, v * CELLS as f32);
            let (cx, cy) = (px.floor() as i32, py.floor() as i32);
            let (mut f1, mut f2, mut id) = (9.0f32, 9.0f32, 0.0f32);
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (gx, gy) = (cx + ox, cy + oy);
                    let (wx, wy) = (gx.rem_euclid(CELLS), gy.rem_euclid(CELLS));
                    let fx = gx as f32 + 0.1 + 0.8 * fh(wx, wy, seed);
                    let fy = gy as f32 + 0.1 + 0.8 * fh(wx, wy, seed + 1);
                    let dd = ((px - fx).powi(2) + (py - fy).powi(2)).sqrt();
                    if dd < f1 { f2 = f1; f1 = dd; id = fh(wx, wy, seed + 2); } else if dd < f2 { f2 = dd; }
                }
            }
            let edge = f2 - f1;
            let n = pfbm(u, v, 8, 8, seed + 4, 4);
            let plate = ss(0.02, 0.14 + 0.1 * id, edge);
            let rim = (1.0 - ss(0.0, 0.07, edge)).powf(1.5);
            let tone = 0.55 + 0.9 * id + 0.5 * n;
            let base = [0.05 * tone, 0.038 * tone, 0.034 * tone];
            let c = lerp3(base, [0.9, 0.28, 0.04], rim * 0.8);
            let a = (plate * (0.78 + 0.22 * n) + rim * 0.5).clamp(0.0, 1.0);
            let i = ((y * N + x) * 4) as usize;
            for k in 0..3 { d[i + k] = (c[k].clamp(0.0, 1.0) * 255.0) as u8; }
            d[i + 3] = (a * 255.0) as u8;
        }
    }
    mipped(N, N, d, true, true)
}

// ---------------------------------------------------------------- eye of Saurind

/// 256x384 RGBA: vertical-slit cat eye with a fiery iris and flame corona (straight alpha, for an unlit blended quad).
pub fn eye_image() -> Image {
    let (w, h) = (256u32, 384u32);
    let mut d = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let (ex, ey) = ((u - 0.5) * 2.0, (0.5 - v) * 2.0); // -1..1, y up
            let ay = ey.abs().min(1.0);
            // almond outline: half-width shrinks toward top/bottom
            let half_w = 0.62 * (1.0 - ay.powf(2.2)).max(0.0).powf(0.75);
            let inside = ex.abs() < half_w && ay < 0.82;
            let q = if half_w > 1e-3 { ex.abs() / half_w } else { 2.0 };
            let (mut rgb, a);
            if inside {
                let r = (ex * ex / 0.3 + ey * ey / 0.5).sqrt().min(1.0);
                rgb = lerp3([1.0, 0.97, 0.62], [1.0, 0.62, 0.1], ss(0.0, 1.0, r.powf(0.8)));
                let slit = 0.085 * (1.0 - ay.powf(2.6)).max(0.0);
                let sd = ss(slit * 0.7, slit * 1.25, ex.abs());
                for c in &mut rgb { *c *= 0.04 + 0.96 * sd; }
                let rim = ss(0.82, 1.0, q.max(ay / 0.82));
                rgb = lerp3(rgb, [0.95, 0.36, 0.03], rim * 0.8);
                a = 1.0;
            } else {
                // corona: distance outside the almond, broken up by flame noise
                let dist = ((ex.abs() - half_w).max(0.0).powi(2) + (ay - 0.82).max(0.0).powi(2)).sqrt();
                let n = pfbm(u, v, 6, 9, 77, 4);
                let g = (1.0 - ss(0.0, 0.5 + 0.35 * n, dist)).powf(1.8) * (0.5 + n);
                rgb = lerp3([1.0, 0.7, 0.12], [1.0, 0.3, 0.02], ss(0.0, 0.4, dist));
                a = (g * 0.9).clamp(0.0, 1.0);
            }
            let i = ((y * w + x) * 4) as usize;
            for k in 0..3 { d[i + k] = (rgb[k].clamp(0.0, 1.0) * 255.0) as u8; }
            d[i + 3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    let mut img = mipped(w, h, d, true, false);
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

/// 64x128 teardrop flame (straight alpha, white-hot core to orange edge) for additive billboards.
pub fn flame_image() -> Image {
    let (w, h) = (64u32, 128u32);
    let mut d = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let t = 1.0 - v; // 0 at the base, 1 at the tip
            let half = 0.34 * (1.0 - t.powf(1.4)).max(0.0).powf(0.7) * (0.35 + 0.65 * ss(0.0, 0.25, t));
            let dx = (u - 0.5).abs();
            let wob = (pfbm(u, v, 3, 6, 5, 3) - 0.5) * 0.18;
            let k = ((dx + wob.abs() * t) / half.max(1e-3)).min(1.5);
            let a = (1.0 - ss(0.2, 1.0, k)).max(0.0) * (1.0 - ss(0.82, 1.0, t));
            let core = (1.0 - k).max(0.0) * (1.0 - t * 0.8);
            let rgb = lerp3([1.0, 0.45, 0.04], [1.0, 0.97, 0.65], core.clamp(0.0, 1.0));
            let i = ((y * w + x) * 4) as usize;
            for c in 0..3 { d[i + c] = (rgb[c] * 255.0) as u8; }
            d[i + 3] = (a * 255.0) as u8;
        }
    }
    let mut img = mipped(w, h, d, true, false);
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

/// 128x128 smooth radial glow (straight alpha, white), for additive halo sprites.
pub fn glow_image() -> Image {
    let n = 128u32;
    let mut d = vec![255u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = ((x as f32 + 0.5) / n as f32 * 2.0 - 1.0, (y as f32 + 0.5) / n as f32 * 2.0 - 1.0);
            let r2 = dx * dx + dy * dy;
            let a = ((-r2 * 5.0).exp() * (1.0 - ss(0.7, 1.0, r2.sqrt()))).clamp(0.0, 1.0);
            let i = ((y * n + x) * 4) as usize;
            d[i + 3] = (a * 255.0) as u8;
        }
    }
    let mut img = mipped(n, n, d, true, false);
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

// ---------------------------------------------------------------- scotch bonnet peppers

/// Lantern-shaped scotch bonnet (lobed body, pinched tip, green stem) with baked vertex colours: `body` linear rgb.
pub fn pepper_mesh(body: [f32; 3]) -> Mesh {
    let mut m: Mesh = Sphere::new(0.5).mesh().uv(14, 10).into();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            let yy = (v[1] / 0.5).clamp(-1.0, 1.0);
            let az = v[2].atan2(v[0]);
            let lobe = 1.0 + 0.17 * (3.0 * az).cos() * (1.0 - yy.abs()).powf(0.6) + 0.04 * (9.0 * az + yy * 3.0).sin();
            let pinch = if yy < 0.0 { 1.0 - 0.62 * (-yy).powf(1.8) } else { 1.0 - 0.28 * yy.powf(3.0) };
            v[0] *= lobe * pinch;
            v[2] *= lobe * pinch;
            v[1] *= 0.82;
        }
    }
    m.compute_smooth_normals();
    let cols: Vec<[f32; 4]> = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| if v[1] > 0.30 { [0.05, 0.26, 0.03, 1.0] } else { [body[0], body[1], body[2], 1.0] }).collect(),
        _ => Vec::new(),
    };
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, cols);
    let mut stem: Mesh = Cylinder::new(0.055, 0.28).mesh().resolution(5).into();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = stem.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for v in p.iter_mut() {
            v[1] += 0.52;
            v[0] += 0.02 * v[1];
        }
    }
    let sn = stem.count_vertices();
    stem.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.05, 0.28, 0.03, 1.0]; sn]);
    let _ = m.merge(&stem);
    m
}

// ---------------------------------------------------------------- jagged rock

/// Unit spire (radius 1 at y=0, apex at y=1): irregular 7-sided shaft with jittered rings and a lean, flat shaded.
pub fn spire_mesh(seed: u32) -> Mesh {
    const N: usize = 7;
    const R: usize = 5;
    let lean = (seed as f32 * 1.7).sin() * 0.2;
    let mut pos: Vec<[f32; 3]> = Vec::new();
    for i in 0..R {
        let t = i as f32 / R as f32;
        for j in 0..N {
            let ang = (j as f32 + 0.6 * (fh(j as i32, i as i32, seed) - 0.5)) / N as f32 * std::f32::consts::TAU;
            let rad = (1.0 - t).powf(0.75) * (0.68 + 0.6 * fh(j as i32, i as i32 + 10, seed));
            pos.push([ang.cos() * rad + lean * t * t, t + 0.05 * fh(j as i32, i as i32 + 20, seed), ang.sin() * rad]);
        }
    }
    pos.push([lean, 1.0, 0.0]);
    let apex = (R * N) as u32;
    let mut idx = Vec::new();
    for i in 0..R - 1 {
        for j in 0..N {
            let (a, b) = ((i * N + j) as u32, (i * N + (j + 1) % N) as u32);
            let (c, d) = (a + N as u32, b + N as u32);
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    for j in 0..N {
        let (a, b) = (((R - 1) * N + j) as u32, ((R - 1) * N + (j + 1) % N) as u32);
        idx.extend_from_slice(&[a, apex, b]);
    }
    let uv: Vec<[f32; 2]> = pos.iter().map(|p| [p[0] * 1.5 + p[2] * 0.7, p[1] * 2.5]).collect();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_indices(Indices::U32(idx));
    m.duplicate_vertices();
    m.compute_flat_normals();
    m
}

// ---------------------------------------------------------------- ribbons (rivers, lava-falls, halos)

/// Ribbon along `pts` ((xz centre, half width)). `lat` = lateral samples (k_hw, add_m, alpha): offset = k*half_w + add.
/// `y(p, centre)` gets the vertex position and its centre-line point. UV: u = lateral metres / 8, v = distance along the path / 8 (so a scrolling uv_transform flows downstream).
pub fn ribbon(pts: &[(Vec2, f32)], lat: &[(f32, f32, f32)], y: &dyn Fn(Vec2, Vec2) -> f32) -> Mesh {
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut uv = Vec::new();
    let mut col = Vec::new();
    let mut s = 0.0f32;
    for i in 0..pts.len() {
        if i > 0 { s += pts[i].0.distance(pts[i - 1].0); }
        let a = pts[i.saturating_sub(1)].0;
        let b = pts[(i + 1).min(pts.len() - 1)].0;
        let dir = (b - a).normalize_or_zero();
        let side = Vec2::new(-dir.y, dir.x);
        for &(k, add, alpha) in lat {
            let off = k * pts[i].1 + add;
            let p = pts[i].0 + side * off;
            pos.push([p.x, y(p, pts[i].0), p.y]);
            nrm.push([0.0, 1.0, 0.0]);
            uv.push([off / 8.0, s / 8.0]);
            col.push([1.0, 1.0, 1.0, alpha]);
        }
    }
    let l = lat.len() as u32;
    let mut idx = Vec::new();
    for i in 0..pts.len() as u32 - 1 {
        for j in 0..l - 1 {
            let (a, b, c, d) = (i * l + j, i * l + j + 1, (i + 1) * l + j, (i + 1) * l + j + 1);
            // wound so the face looks up (+y) for a path running toward +z with `side` = +x... verified by double-sided materials
            idx.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m
}

/// Flat disc at height `y` with world-space UVs (1 uv = 8 m, so every disc shares one scrolling material coherently).
/// `rim_alpha` = alpha at the outer ring of the optional halo ring (r*halo), centre alpha = 1.
pub fn disc(c: Vec2, r: f32, y: f32, halo: f32, halo_alpha: f32) -> Mesh {
    const SEG: usize = 28;
    let ring_list: Vec<(f32, f32)> = if halo > 1.0 { vec![(r, halo_alpha), (r * halo, 0.0)] } else { vec![(r, 1.0)] };
    let mut pos = vec![[c.x, y, c.y]];
    let mut col = vec![[1.0, 1.0, 1.0, if halo > 1.0 { 0.0 } else { 1.0 }]];
    for (rr, a) in ring_list {
        for i in 0..SEG {
            let ang = i as f32 / SEG as f32 * std::f32::consts::TAU;
            // slightly irregular outline
            let wob = 1.0 + 0.09 * (ang * 3.0 + c.x).sin() + 0.05 * (ang * 7.0 + c.y).sin();
            pos.push([c.x + ang.cos() * rr * wob, y, c.y + ang.sin() * rr * wob]);
            col.push([1.0, 1.0, 1.0, a]);
        }
    }
    let rings = if halo > 1.0 { 2 } else { 1 };
    let mut idx = Vec::new();
    let s = SEG as u32;
    for i in 0..s {
        let n = (i + 1) % s;
        idx.extend_from_slice(&[0, 1 + n, 1 + i]);
        if rings == 2 {
            idx.extend_from_slice(&[1 + i, 1 + n, 1 + s + i, 1 + n, 1 + s + n, 1 + s + i]);
        }
    }
    let uv: Vec<[f32; 2]> = pos.iter().map(|p| [p[0] / 8.0, p[2] / 8.0]).collect();
    let nrm = vec![[0.0, 1.0, 0.0]; pos.len()];
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_periodic() {
        for (u, v) in [(0.0, 0.3), (0.0, 0.77)] {
            assert!((pfbm(u, v, 3, 6, 5, 4) - pfbm(u + 1.0, v, 3, 6, 5, 4)).abs() < 1e-4);
            assert!((pfbm(v, u, 3, 6, 5, 4) - pfbm(v, u + 1.0, 3, 6, 5, 4)).abs() < 1e-4);
        }
    }

    #[test]
    fn images_have_expected_sizes_and_glow() {
        for k in [CHEDDAR, SWISS, LEICESTER] {
            let img = lava_image(k, 11);
            assert_eq!(img.width(), 256);
            let data = img.data.as_ref().unwrap();
            assert!(data.chunks(4).take(256 * 256).any(|p| p[0] > 200), "kind {k} has no hot spots");
        }
        let c = crack_image(3);
        assert!(c.data.as_ref().unwrap().chunks(4).take(512 * 512).any(|p| p[0] > 180));
    }

    #[test]
    fn pepper_mesh_has_stem_and_colours() {
        let m = pepper_mesh([0.8, 0.05, 0.02]);
        assert!(m.count_vertices() > 100);
        assert!(m.attribute(Mesh::ATTRIBUTE_COLOR).is_some());
    }

    #[test]
    fn ribbon_has_expected_vertex_count() {
        let pts: Vec<(Vec2, f32)> = (0..5).map(|i| (Vec2::new(0.0, i as f32 * 3.0), 4.0)).collect();
        let m = ribbon(&pts, &[(-1.0, 0.0, 1.0), (1.0, 0.0, 1.0)], &|_, _| 0.0);
        assert_eq!(m.count_vertices(), 10);
    }
}
