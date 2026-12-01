//! Reusable land/lava interface helpers (pure functions + mesh builders, no game state): value-noise / ridged noise,
//! an edge-distance raster for rivers (segments with varying half width) and craters (discs), the carved-bank height
//! profile (rounded lip, noise-displaced rim), rim/scorch vertex colours, heat falloff, a heightfield mesh and a
//! generic "rows" mesh for fine bank strips and overlays. Everything is deterministic and unit-tested so it can be
//! backported to other levels (desert dry riverbeds, city canals ...).
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

// ---------------------------------------------------------------- noise

pub fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn h2(x: i32, y: i32, s: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ s.wrapping_mul(0xC2B2_AE35);
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 12;
    n = n.wrapping_mul(0x297A_2D39);
    n ^= n >> 15;
    (n & 0xFFFF) as f32 / 65535.0
}

pub fn vnoise(x: f32, y: f32, s: u32) -> f32 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (xi, yi) = (xi as i32, yi as i32);
    let a = h2(xi, yi, s) * (1.0 - u) + h2(xi + 1, yi, s) * u;
    let b = h2(xi, yi + 1, s) * (1.0 - u) + h2(xi + 1, yi + 1, s) * u;
    a * (1.0 - v) + b * v
}

/// Fractal value noise in 0..1.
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

/// Ridged multifractal in 0..1 (sharp crests where the base noise crosses 0.5).
pub fn ridged(x: f32, y: f32, s: u32, oct: u32) -> f32 {
    let (mut a, mut f, mut sum, mut norm) = (0.5, 1.0, 0.0, 0.0);
    for o in 0..oct {
        let n = 1.0 - (2.0 * vnoise(x * f, y * f, s.wrapping_add(o * 29)) - 1.0).abs();
        sum += a * n * n;
        norm += a;
        a *= 0.5;
        f *= 2.1;
    }
    sum / norm
}

// ---------------------------------------------------------------- bank profile

/// Lava surface height (the bank bottom); ground is y = 0.
pub const LAVA_Y: f32 = -0.75;
/// The bank wall starts this far inside the lava edge and reaches ground level `BANK_W` outside it.
pub const BANK_IN: f32 = 0.25;
pub const BANK_W: f32 = 1.9;
/// The fine bank strip mesh ends here (metres outside the edge); the heightfield takes over.
pub const STRIP_OUT: f32 = 3.2;
pub const HEAT_REACH: f32 = 7.0;
pub const SCORCH_REACH: f32 = 10.0;

/// Smooth carved bank: LAVA_Y inside, rounded lip back to 0 at e >= BANK_W (e = signed distance to the lava edge).
pub fn bank_profile(e: f32) -> f32 {
    let t = ((e + BANK_IN) / (BANK_W + BANK_IN)).clamp(0.0, 1.0);
    LAVA_Y * (1.0 - ss(0.0, 1.0, t))
}

/// Noise-displaced rim: moves the outer lip in and out by up to ~0.9 m; zero at the lava edge.
pub fn rim_displace(p: Vec2, e: f32) -> f32 {
    0.9 * (fbm(p.x * 0.4, p.y * 0.4, 71, 3) - 0.5) * 2.0 * ss(0.2, 1.8, e)
}

/// Height offset of the carved bank at world point `p` with edge distance `e` (<= ~0.1, 0 far away).
pub fn carve(p: Vec2, e: f32) -> f32 {
    if e > STRIP_OUT + 1.5 { return 0.0; }
    let ee = e + rim_displace(p, e);
    let lump = 0.14 * (fbm(p.x * 1.1, p.y * 1.1, 83, 3) - 0.5) * ss(0.1, 0.9, e) * (1.0 - ss(2.0, 3.2, e));
    bank_profile(ee) + lump
}

/// How far the coarse heightfield sinks under the fine bank strip so the strip always sits on top.
pub fn under_offset(e: f32) -> f32 { 0.3 * (1.0 - ss(1.9, 3.1, e)) }

/// Heat glow 0..1: 1 at the lava edge, falling off over `HEAT_REACH` metres.
pub fn heat(e: f32) -> f32 { (1.0 - ss(0.0, HEAT_REACH, e)).powf(1.6) }

/// Scorched ground tint (multiplies the ground texture): charred black-brown at the lava, back to 1.0 at SCORCH_REACH.
pub fn scorch(e: f32, n: f32) -> [f32; 3] {
    let k = (1.0 - ss(0.0, SCORCH_REACH, e)) * (0.65 + 0.35 * n);
    let dark = [0.2, 0.16, 0.145];
    [1.0 + (dark[0] - 1.0) * k, 1.0 + (dark[1] - 1.0) * k, 1.0 + (dark[2] - 1.0) * k]
}

/// Ground vertex colour (rgba) from edge distance and position: scorch near lava, pale ash drifts away from it.
pub fn ground_colour(p: Vec2, e: f32) -> [f32; 4] {
    let n = fbm(p.x * 0.7, p.y * 0.7, 91, 3);
    let s = scorch(e, n);
    let ash = (1.0 + 0.22 * (fbm(p.x * 0.06, p.y * 0.06, 93, 3) - 0.5) * 2.0) * (0.92 + 0.16 * fbm(p.x * 2.3, p.y * 2.3, 95, 2));
    // mid-distance breakup: big char/pale-ash patches (30-60 m) and streaks (8-15 m) so the plain is not one flat dark sheet
    let patch = 1.0 + 0.55 * (fbm(p.x * 0.022, p.y * 0.022, 97, 3) - 0.5) * 2.0;
    let streak = 1.0 + 0.30 * (fbm(p.x * 0.11, p.y * 0.035, 99, 3) - 0.5) * 2.0;
    let k = (patch * streak).clamp(0.6, 1.7);
    // furnace bounce: the plain warms toward the volcano foot (z < 0) and near big heat
    let warm = ss(-40.0, -130.0, p.y) * 0.5 + (1.0 - ss(0.0, 30.0, e.max(0.0))) * 0.25;
    [s[0] * ash * k * (1.0 + 0.5 * warm), s[1] * ash * k * (1.0 + 0.1 * warm), s[2] * ash * k * (1.0 - 0.25 * warm), 1.0]
}

/// Gentle visual relief at `p`: ash ripples and drifts (<= ~0.07 m) over the whole plain, plus big mounds in a ring
/// outside the playfield box (`half`) that fade out near the volcano (`mount_c`, `mount_r`) and at +40 m.
pub fn relief(p: Vec2, half: f32, mount_c: Vec2, mount_r: f32) -> f32 {
    let drift = ridged(p.x * 0.05, p.y * 0.05, 9, 3) - 0.35;
    let ripple = fbm(p.x * 0.9, p.y * 0.9, 5, 2) - 0.5;
    let small = 0.07 * drift + 0.035 * ripple;
    let out = p.x.abs().max(p.y.abs()) - (half + 1.5);
    let ramp = ss(0.0, 18.0, out) * (1.0 - ss(26.0, 40.0, out));
    let mound = ramp * (1.5 + 8.0 * ridged(p.x * 0.022, p.y * 0.022, 21, 4)) * ss(mount_r + 6.0, mount_r + 34.0, p.distance(mount_c));
    small + mound
}

// ---------------------------------------------------------------- edge-distance raster

#[derive(Clone, Copy, Debug)]
pub enum Src {
    /// River segment a->b with half widths ra, rb.
    Seg { a: Vec2, b: Vec2, ra: f32, rb: f32 },
    /// Round crater / pool.
    Disc { c: Vec2, r: f32 },
}

impl Src {
    /// Signed distance from `p` to the lava edge of this source (negative inside).
    pub fn edge(&self, p: Vec2) -> f32 {
        match *self {
            Src::Seg { a, b, ra, rb } => {
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                p.distance(a + ab * t) - (ra + (rb - ra) * t)
            }
            Src::Disc { c, r } => p.distance(c) - r,
        }
    }
    fn bounds(&self) -> (Vec2, Vec2) {
        match *self {
            Src::Seg { a, b, ra, rb } => { let r = ra.max(rb); (a.min(b) - Vec2::splat(r), a.max(b) + Vec2::splat(r)) }
            Src::Disc { c, r } => (c - Vec2::splat(r), c + Vec2::splat(r)),
        }
    }
}

/// Raster of the minimum signed edge distance to any source, capped at `cap` where nothing is near.
pub struct EdgeField { min: Vec2, cell: f32, nx: usize, nz: usize, cap: f32, d: Vec<f32> }

impl EdgeField {
    pub fn build(min: Vec2, max: Vec2, cell: f32, cap: f32, srcs: &[Src]) -> Self {
        let nx = ((max.x - min.x) / cell).ceil() as usize + 1;
        let nz = ((max.y - min.y) / cell).ceil() as usize + 1;
        let mut d = vec![cap; nx * nz];
        for s in srcs {
            let (lo, hi) = s.bounds();
            let (lo, hi) = (lo - Vec2::splat(cap), hi + Vec2::splat(cap));
            let x0 = (((lo.x - min.x) / cell).floor().max(0.0)) as usize;
            let z0 = (((lo.y - min.y) / cell).floor().max(0.0)) as usize;
            let x1 = ((((hi.x - min.x) / cell).ceil()).max(0.0) as usize).min(nx - 1);
            let z1 = ((((hi.y - min.y) / cell).ceil()).max(0.0) as usize).min(nz - 1);
            if x0 > x1 || z0 > z1 { continue; }
            for zi in z0..=z1 {
                for xi in x0..=x1 {
                    let p = min + Vec2::new(xi as f32, zi as f32) * cell;
                    let e = s.edge(p);
                    let c = &mut d[zi * nx + xi];
                    if e < *c { *c = e; }
                }
            }
        }
        Self { min, cell, nx, nz, cap, d }
    }

    /// Bilinear edge distance at `p` (cap outside the raster).
    pub fn at(&self, p: Vec2) -> f32 {
        let q = (p - self.min) / self.cell;
        if q.x < 0.0 || q.y < 0.0 || q.x >= (self.nx - 1) as f32 || q.y >= (self.nz - 1) as f32 { return self.cap; }
        let (xi, zi) = (q.x as usize, q.y as usize);
        let (fx, fz) = (q.x - xi as f32, q.y - zi as f32);
        let g = |x: usize, z: usize| self.d[z * self.nx + x];
        let a = g(xi, zi) * (1.0 - fx) + g(xi + 1, zi) * fx;
        let b = g(xi, zi + 1) * (1.0 - fx) + g(xi + 1, zi + 1) * fx;
        a * (1.0 - fz) + b * fz
    }
}

// ---------------------------------------------------------------- meshes

#[derive(Clone, Copy, Debug)]
pub struct V { pub p: Vec3, pub uv: [f32; 2], pub c: [f32; 4] }

/// Flip every triangle of `idx[from..]` if the chunk mostly faces down (-y), so builders never need to reason about winding.
fn orient_up(pos: &[[f32; 3]], idx: &mut [u32]) {
    let mut sum = 0.0f32;
    for t in idx.chunks(3) {
        let (a, b, c) = (Vec3::from(pos[t[0] as usize]), Vec3::from(pos[t[1] as usize]), Vec3::from(pos[t[2] as usize]));
        sum += (b - a).cross(c - a).y;
    }
    if sum < 0.0 { for t in idx.chunks_mut(3) { t.swap(1, 2); } }
}

/// Accumulates several row-grids into one mesh (one draw call for all river banks / overlays).
#[derive(Default)]
pub struct MeshAcc { pos: Vec<[f32; 3]>, uv: Vec<[f32; 2]>, col: Vec<[f32; 4]>, idx: Vec<u32> }

impl MeshAcc {
    pub fn push_rows(&mut self, rows: &[Vec<V>]) {
        if rows.len() < 2 { return; }
        let base = self.pos.len() as u32;
        let l = rows[0].len() as u32;
        for r in rows { for v in r { self.pos.push(v.p.to_array()); self.uv.push(v.uv); self.col.push(v.c); } }
        let mut idx = Vec::new();
        for i in 0..rows.len() as u32 - 1 {
            for j in 0..l - 1 {
                let (a, b, c, d) = (base + i * l + j, base + i * l + j + 1, base + (i + 1) * l + j, base + (i + 1) * l + j + 1);
                idx.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        orient_up(&self.pos, &mut idx);
        self.idx.extend(idx);
    }
    pub fn vertex_count(&self) -> usize { self.pos.len() }
    pub fn into_mesh(self) -> Mesh { finish(self.pos, self.uv, self.col, self.idx) }
}

fn finish(pos: Vec<[f32; 3]>, uv: Vec<[f32; 2]>, col: Vec<[f32; 4]>, mut idx: Vec<u32>) -> Mesh {
    orient_up(&pos, &mut idx);
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m.compute_smooth_normals();
    m
}

/// Heightfield mesh over `nx` x `nz` samples spaced `step` from `min`; `f(p)` gives (height, vertex colour).
/// UVs are world metres / `uv_m` (so a material with `uv_transform` scale 1 tiles every `uv_m` metres).
pub fn height_mesh(min: Vec2, step: f32, nx: usize, nz: usize, uv_m: f32, f: &dyn Fn(Vec2) -> (f32, [f32; 4])) -> Mesh {
    let mut pos = Vec::with_capacity(nx * nz);
    let mut uv = Vec::with_capacity(nx * nz);
    let mut col = Vec::with_capacity(nx * nz);
    for zi in 0..nz {
        for xi in 0..nx {
            let p = min + Vec2::new(xi as f32, zi as f32) * step;
            let (h, c) = f(p);
            pos.push([p.x, h, p.y]);
            uv.push([p.x / uv_m, p.y / uv_m]);
            col.push(c);
        }
    }
    let mut idx = Vec::with_capacity((nx - 1) * (nz - 1) * 6);
    for zi in 0..nz as u32 - 1 {
        for xi in 0..nx as u32 - 1 {
            let (a, b, c, d) = (zi * nx as u32 + xi, zi * nx as u32 + xi + 1, (zi + 1) * nx as u32 + xi, (zi + 1) * nx as u32 + xi + 1);
            idx.extend_from_slice(&[a, c, b, b, c, d]); // faces +y
        }
    }
    finish(pos, uv, col, idx)
}

/// Mesh from rows of vertices (each row the same length); winding is auto-oriented to face +y.
pub fn rows_mesh(rows: &[Vec<V>]) -> Mesh {
    let mut a = MeshAcc::default();
    a.push_rows(rows);
    a.into_mesh()
}

/// Rows of vertices along a centre line `pts` (xz, half width). Vertex j of row i sits at `centre + side * (hw + es[j])`
/// (side = +-1 picks the bank; for a closed counter-clockwise ring use hw = radius... with side = -1 = outward).
pub fn bank_rows(pts: &[(Vec2, f32)], side: f32, es: &[f32], f: &dyn Fn(Vec2, f32, f32) -> V) -> Vec<Vec<V>> {
    let mut s = 0.0f32;
    let mut rows = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        if i > 0 { s += pts[i].0.distance(pts[i - 1].0); }
        let a = pts[i.saturating_sub(1)].0;
        let b = pts[(i + 1).min(pts.len() - 1)].0;
        let dir = (b - a).normalize_or_zero();
        let nrm = Vec2::new(-dir.y, dir.x) * side;
        rows.push(es.iter().map(|&e| f(pts[i].0 + nrm * (pts[i].1 + e), e, s)).collect());
    }
    rows
}

/// Flat fan disc at height `y` (slightly wobbled by `wob` fraction), UVs world metres / `uv_m`. Faces +y.
pub fn disc_mesh(c: Vec2, r: f32, y: f32, seg: usize, uv_m: f32) -> Mesh {
    let mut pos = vec![[c.x, y, c.y]];
    for i in 0..seg {
        let a = i as f32 / seg as f32 * std::f32::consts::TAU;
        pos.push([c.x + a.cos() * r, y, c.y + a.sin() * r]);
    }
    let uv: Vec<[f32; 2]> = pos.iter().map(|p| [p[0] / uv_m, p[2] / uv_m]).collect();
    let col = vec![[1.0, 1.0, 1.0, 1.0]; pos.len()];
    let mut idx = Vec::new();
    for i in 0..seg as u32 {
        idx.extend_from_slice(&[0, 1 + (i + 1) % seg as u32, 1 + i]);
    }
    finish(pos, uv, col, idx)
}

// ---------------------------------------------------------------- mountain rock detail

/// Strata: pull heights toward stepped ledges of `step` metres by `k` (0..1).
pub fn strata(h: f32, step: f32, k: f32) -> f32 {
    let t = h / step;
    let (f, fr) = (t.floor(), t - t.floor());
    let stepped = (f + ss(0.55, 1.0, fr)) * step;
    h + (stepped - h) * k
}

/// Ridged-noise rock displacement in metres (zero where `env` = 0).
pub fn rock_detail(p: Vec2, env: f32) -> f32 {
    let big = ridged(p.x * 0.012, p.y * 0.012, 41, 4);
    let mid = ridged(p.x * 0.05, p.y * 0.05, 43, 3);
    env * (16.0 * (big - 0.45) + 3.2 * (mid - 0.45))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_profile_is_monotone_and_bounded() {
        assert!((bank_profile(-5.0) - LAVA_Y).abs() < 1e-5);
        assert!(bank_profile(BANK_W + 0.1).abs() < 1e-5);
        let mut last = bank_profile(-2.0);
        let mut e = -2.0;
        while e < 4.0 { let v = bank_profile(e); assert!(v >= last - 1e-6 && v <= 1e-6 && v >= LAVA_Y - 1e-6); last = v; e += 0.05; }
        assert!(bank_profile(0.0) < -0.5, "lava edge sits deep in the bank");
    }

    #[test]
    fn carve_is_zero_far_and_carved_near() {
        assert_eq!(carve(Vec2::new(3.0, 4.0), 20.0), 0.0);
        let p = Vec2::new(10.0, 10.0);
        assert!(carve(p, -1.0) < -0.5);
        for i in 0..200 { let q = p + Vec2::splat(i as f32 * 0.37); assert!(carve(q, 0.5) <= 0.1); assert!(carve(q, 1.0) < 0.0 || carve(q, 1.0) > -1.0); }
    }

    #[test]
    fn heat_and_scorch_fall_off() {
        assert!(heat(0.0) > 0.99 && heat(HEAT_REACH) < 0.01 && heat(2.0) > heat(4.0));
        assert!(scorch(0.0, 1.0)[0] < 0.3 && (scorch(SCORCH_REACH, 1.0)[0] - 1.0).abs() < 1e-5);
        assert!(ground_colour(Vec2::new(500.0, 500.0), 50.0).iter().all(|c| *c > 0.6));
    }

    #[test]
    fn edge_field_matches_exact_distance() {
        let srcs = [Src::Seg { a: Vec2::new(-20.0, 0.0), b: Vec2::new(20.0, 0.0), ra: 4.0, rb: 6.0 }, Src::Disc { c: Vec2::new(0.0, 30.0), r: 5.0 }];
        let f = EdgeField::build(Vec2::splat(-40.0), Vec2::splat(60.0), 0.5, 12.0, &srcs);
        for p in [Vec2::new(0.0, 3.0), Vec2::new(5.0, 8.0), Vec2::new(0.0, 26.0), Vec2::new(1.0, 0.2), Vec2::new(30.0, 30.0)] {
            let exact = srcs.iter().map(|s| s.edge(p)).fold(12.0f32, f32::min);
            assert!((f.at(p) - exact).abs() < 0.35, "{p}: {} vs {exact}", f.at(p));
        }
        assert!(f.at(Vec2::new(0.0, 0.0)) < 0.0 && f.at(Vec2::new(-39.0, 50.0)) >= 11.0);
        assert_eq!(f.at(Vec2::new(900.0, 0.0)), 12.0);
    }

    #[test]
    fn relief_is_gentle_on_the_plain_and_tall_outside() {
        let mc = Vec2::new(0.0, -280.0);
        let mut mx = 0.0f32;
        for i in 0..400 { let p = Vec2::new((i as f32 * 0.7).sin() * 120.0, (i as f32 * 1.3).cos() * 120.0); mx = mx.max(relief(p, 130.0, mc, 150.0).abs()); }
        assert!(mx < 0.12, "plain relief {mx} too big for flat colliders");
        let out = (0..80).map(|i| relief(Vec2::new(160.0 + (i as f32) * 0.3, 40.0 + i as f32), 130.0, mc, 150.0)).fold(0.0f32, f32::max);
        assert!(out > 1.0, "no mounds outside the playfield: {out}");
        assert!(relief(Vec2::new(0.0, -170.0), 130.0, mc, 150.0).abs() < 0.12, "mound would clip the volcano foot");
    }

    #[test]
    fn meshes_have_expected_counts() {
        let m = height_mesh(Vec2::ZERO, 1.0, 5, 4, 5.0, &|p| (p.x * 0.1, [1.0; 4]));
        assert_eq!(m.count_vertices(), 20);
        let pts: Vec<(Vec2, f32)> = (0..6).map(|i| (Vec2::new(0.0, i as f32 * 3.0), 4.0)).collect();
        let rows = bank_rows(&pts, 1.0, &[0.0, 1.0, 2.0], &|p, e, s| V { p: Vec3::new(p.x, e, p.y), uv: [e, s], c: [1.0; 4] });
        assert_eq!(rows.len(), 6);
        assert_eq!(rows_mesh(&rows).count_vertices(), 18);
        assert_eq!(disc_mesh(Vec2::ZERO, 3.0, 0.0, 16, 8.0).count_vertices(), 17);
    }

    #[test]
    fn strata_and_detail_are_bounded() {
        for i in 0..100 { let h = i as f32 * 1.9; let s = strata(h, 7.0, 0.5); assert!((s - h).abs() < 7.0); }
        assert_eq!(rock_detail(Vec2::new(5.0, 9.0), 0.0), 0.0);
        let mut mx = 0.0f32;
        for i in 0..300 { mx = mx.max(rock_detail(Vec2::new(i as f32 * 3.1, i as f32 * 1.7), 1.0).abs()); }
        assert!(mx > 2.0 && mx < 14.0);
    }
}
