//! Reusable terrain helpers (pure maths + mesh builders): layered noise (fbm / ridged / terrace / dune profile),
//! slope/height splat weights, shoreline gradients, a heightfield mesh builder with slope-aware (arc-length,
//! per-triangle projected) UVs and edge skirts, contact skirts for half-buried rocks, wedge sand drifts,
//! reed clumps and a tileable water normal map. No level specifics live here.
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

// ---------- noise ----------
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn hash(ix: i32, iz: i32, seed: u32) -> f32 {
    let mut h = (ix as u32).wrapping_mul(374_761_393) ^ (iz as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(0x9E37_79B1);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Value noise in [0,1]. `period` > 0 wraps the lattice so the result tiles every `period` cells.
pub fn vnoise_p(x: f32, z: f32, seed: u32, period: i32) -> f32 {
    let (xi, zi) = (x.floor(), z.floor());
    let (fx, fz) = (x - xi, z - zi);
    let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fz * fz * (3.0 - 2.0 * fz));
    let (xi, zi) = (xi as i32, zi as i32);
    let w = |a: i32| if period > 0 { a.rem_euclid(period) } else { a };
    let (a, b) = (hash(w(xi), w(zi), seed), hash(w(xi + 1), w(zi), seed));
    let (c, d) = (hash(w(xi), w(zi + 1), seed), hash(w(xi + 1), w(zi + 1), seed));
    let top = a + (b - a) * u;
    top + ((c + (d - c) * u) - top) * v
}
pub fn vnoise(x: f32, z: f32, seed: u32) -> f32 {
    vnoise_p(x, z, seed, 0)
}

/// Fractal Brownian motion in [0,1).
pub fn fbm(x: f32, z: f32, seed: u32, oct: u32) -> f32 {
    let (mut s, mut a, mut f, mut n) = (0.0, 0.5, 1.0, 0.0);
    for o in 0..oct {
        s += a * vnoise(x * f, z * f, seed.wrapping_add(o * 31));
        n += a;
        a *= 0.5;
        f *= 2.03;
    }
    s / n
}

/// Ridged multifractal in [0,1]: sharp crests where the underlying noise crosses 0.5, detail weighted by the crest.
pub fn ridged(x: f32, z: f32, seed: u32, oct: u32) -> f32 {
    let (mut s, mut a, mut f, mut n, mut w) = (0.0, 0.5, 1.0, 0.0, 1.0f32);
    for o in 0..oct {
        let r = 1.0 - (vnoise(x * f, z * f, seed.wrapping_add(o * 57)) * 2.0 - 1.0).abs();
        let r = r * r;
        s += a * r * w;
        n += a;
        w = (r * 1.6).clamp(0.2, 1.0);
        a *= 0.5;
        f *= 2.1;
    }
    (s / n).clamp(0.0, 1.0)
}

/// Mesa-style terracing: flat shelves joined by steep risers (`sharp` 0..1, 1 = nearly vertical).
pub fn terrace(h: f32, step: f32, sharp: f32) -> f32 {
    let t = h / step;
    let f = t.floor();
    let w = (0.5 * (1.0 - sharp.clamp(0.0, 0.98))).max(0.01);
    (f + smoothstep(0.5 - w, 0.5 + w, t - f)) * step
}

/// Asymmetric wind-dune profile in [0,1]: long gentle windward rise to a crest at 0.8, steep slip face.
pub fn dune_profile(phase: f32) -> f32 {
    let f = phase.rem_euclid(1.0);
    if f < 0.8 { let s = f / 0.8; (s * s * (3.0 - 2.0 * s)).powf(1.3) } else { 1.0 - smoothstep(0.0, 1.0, (f - 0.8) / 0.2) }
}

/// Winding dry-riverbed mask in [0,1] (1 on the channel centreline), `width` is the half-width in noise units.
pub fn gully_mask(x: f32, z: f32, seed: u32, scale: f32, width: f32) -> f32 {
    let n = fbm(x * scale, z * scale, seed, 4);
    1.0 - smoothstep(0.0, width, (n - 0.5).abs())
}

// ---------- material splat ----------
#[derive(Clone, Copy, Debug)]
pub struct Splat { pub sand: f32, pub gravel: f32, pub mud: f32, pub rock: f32 }

/// Slope / height / noise driven blend weights (sum to 1). `n_gravel`, `n_mud` are 0..1 noise fields, `chan` is a
/// 0..1 channel mask (gravel collects in gullies), `ny` the surface normal's y, `h` height above the datum.
pub fn splat_weights(ny: f32, h: f32, n_gravel: f32, n_mud: f32, chan: f32) -> Splat {
    let steep = 1.0 - smoothstep(0.45, 0.85, ny);
    let rock = (steep.max(smoothstep(20.0, 60.0, h) * 0.25)).clamp(0.0, 1.0);
    let flat = smoothstep(0.82, 0.97, ny);
    let mud = (smoothstep(0.55, 0.8, n_mud) * flat * (1.0 - smoothstep(3.0, 9.0, h))).clamp(0.0, 1.0) * (1.0 - rock);
    let gravel = ((smoothstep(0.5, 0.85, n_gravel) * 0.8).max(chan * 0.9) * (1.0 - rock) * (1.0 - mud * 0.8)).clamp(0.0, 1.0);
    let sand = (1.0 - rock - mud - gravel).max(0.0);
    let sum = (sand + gravel + mud + rock).max(1e-5);
    Splat { sand: sand / sum, gravel: gravel / sum, mud: mud / sum, rock: rock / sum }
}
impl Splat {
    pub fn sum(&self) -> f32 { self.sand + self.gravel + self.mud + self.rock }
    pub fn albedo(&self, sand: Vec3, gravel: Vec3, mud: Vec3, rock: Vec3) -> Vec3 {
        sand * self.sand + gravel * self.gravel + mud * self.mud + rock * self.rock
    }
}

// ---------- shoreline ----------
/// 1 at the waterline falling to 0 `width` metres inland (wet, darker sand strip).
pub fn wet_sand_factor(dist_from_waterline: f32, width: f32) -> f32 {
    1.0 - smoothstep(0.0, width, dist_from_waterline)
}

/// Water RGBA for a given depth (m): clear pale shallows -> deep teal, alpha rises with depth, foam-pale line at the edge.
pub fn water_gradient(depth: f32, max_depth: f32) -> [f32; 4] {
    if depth <= 0.0 { return [0.7, 0.72, 0.62, 0.0]; }
    let t = (depth / max_depth).clamp(0.0, 1.0);
    let shallow = Vec3::new(0.5, 0.58, 0.46);
    let deep = Vec3::new(0.05, 0.22, 0.26);
    let c = shallow.lerp(deep, smoothstep(0.0, 1.0, t).powf(0.7));
    let foam = (1.0 - smoothstep(0.0, 0.05 * max_depth, depth)) * 0.35;
    let c = c.lerp(Vec3::new(0.85, 0.85, 0.78), foam);
    [c.x, c.y, c.z, (0.15 + 0.6 * smoothstep(0.0, 0.5, t)) * smoothstep(0.0, 0.03 * max_depth, depth)]
}

// ---------- heightfield mesh ----------
pub struct Heightfield {
    pub x0: f32,
    pub z0: f32,
    pub size: f32,
    pub grid: usize,
    /// (xmin, xmax, zmin, zmax) rectangle of cells to leave out (the detailed mesh sits there).
    pub hole: Option<(f32, f32, f32, f32)>,
    /// metres of vertical skirt on every open edge (hides T-junction cracks against another mesh).
    pub skirt: f32,
    /// triangles with normal.y below this get arc-length side projections instead of planar xz UVs.
    pub steep_ny: f32,
    /// skip cells whose four vertex alphas are all below this (overlay meshes only keep where they matter).
    pub min_alpha: f32,
    pub y_lift: f32,
}
impl Heightfield {
    pub fn new(x0: f32, z0: f32, size: f32, grid: usize) -> Self {
        Self { x0, z0, size, grid, hole: None, skirt: 0.0, steep_ny: 0.84, min_alpha: -1.0, y_lift: 0.0 }
    }
}

/// UV (metres) for a triangle: planar xz when flat; on steep faces the dominant horizontal axis plus arc-length
/// along the slope (y / sin(theta)), so the texture is neither stretched nor banded on cliffs.
pub fn slope_uv(p: Vec3, n: Vec3) -> [f32; 2] {
    let sin_t = (1.0 - n.y * n.y).max(0.0).sqrt().max(0.35);
    if n.x.abs() > n.z.abs() { [p.z, -p.y / sin_t] } else { [p.x, -p.y / sin_t] }
}

/// One output mesh of a heightfield: its own vertex colours (rgb + alpha mask), cell filter and lift.
pub struct Layer<'a> {
    pub color: &'a dyn Fn(f32, f32, f32, f32) -> [f32; 4],
    pub min_alpha: f32,
    pub y_lift: f32,
    /// faces flatter than this keep planar xz UVs, steeper ones get arc-length side projection (0 = never).
    pub steep_ny: f32,
}

pub fn build_heightfield(cfg: &Heightfield, height: &dyn Fn(f32, f32) -> f32, color: &dyn Fn(f32, f32, f32, f32) -> [f32; 4]) -> Mesh {
    build_layers(cfg, height, &[Layer { color, min_alpha: cfg.min_alpha, y_lift: cfg.y_lift, steep_ny: cfg.steep_ny }]).remove(0)
}

/// Samples heights/normals once and emits one mesh per layer (base + alpha overlays share the expensive part).
pub fn build_layers(cfg: &Heightfield, height: &dyn Fn(f32, f32) -> f32, layers: &[Layer]) -> Vec<Mesh> {
    let n = cfg.grid + 1;
    let step = cfg.size / cfg.grid as f32;
    let e = (step * 0.5).max(0.5);
    let mut ps = Vec::with_capacity(n * n);
    let mut ns = Vec::with_capacity(n * n);
    let mut hs = Vec::with_capacity(n * n);
    for iz in 0..n {
        for ix in 0..n {
            let (x, z) = (cfg.x0 + ix as f32 * step, cfg.z0 + iz as f32 * step);
            let h = height(x, z);
            let nv = Vec3::new(height(x - e, z) - height(x + e, z), 2.0 * e, height(x, z - e) - height(x, z + e)).normalize();
            ps.push(Vec3::new(x, h, z));
            ns.push(nv);
            hs.push(h);
        }
    }
    layers
        .iter()
        .map(|l| {
            let cs: Vec<[f32; 4]> = (0..n * n).map(|i| (l.color)(ps[i].x, ps[i].z, hs[i], ns[i].y)).collect();
            emit_layer(cfg, &ps, &ns, &cs, l.min_alpha, l.y_lift, l.steep_ny)
        })
        .collect()
}

fn emit_layer(cfg: &Heightfield, ps: &[Vec3], ns: &[Vec3], cs: &[[f32; 4]], min_alpha: f32, y_lift: f32, steep_ny: f32) -> Mesh {
    let n = cfg.grid + 1;
    let step = cfg.size / cfg.grid as f32;
    let ps: Vec<Vec3> = ps.iter().map(|p| *p + Vec3::Y * y_lift).collect();
    let (mut pos, mut nor, mut uv, mut col, mut idx): (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<u32>) = Default::default();
    let mut shared: Vec<u32> = vec![u32::MAX; n * n];
    let in_hole = |ix: i32, iz: i32| -> bool {
        if ix < 0 || iz < 0 || ix >= cfg.grid as i32 || iz >= cfg.grid as i32 { return true; }
        match cfg.hole {
            Some((x0, x1, z0, z1)) => {
                let (cx, cz) = (cfg.x0 + (ix as f32 + 0.5) * step, cfg.z0 + (iz as f32 + 0.5) * step);
                cx > x0 && cx < x1 && cz > z0 && cz < z1
            }
            None => false,
        }
    };
    let mut push_shared = |vi: usize, pos: &mut Vec<[f32; 3]>, nor: &mut Vec<[f32; 3]>, uv: &mut Vec<[f32; 2]>, col: &mut Vec<[f32; 4]>| -> u32 {
        if shared[vi] == u32::MAX {
            shared[vi] = pos.len() as u32;
            pos.push(ps[vi].to_array());
            nor.push(ns[vi].to_array());
            uv.push([ps[vi].x, ps[vi].z]);
            col.push(cs[vi]);
        }
        shared[vi]
    };
    for iz in 0..cfg.grid {
        for ix in 0..cfg.grid {
            if in_hole(ix as i32, iz as i32) { continue; }
            let a = iz * n + ix;
            let (b, c, d) = (a + 1, a + n, a + n + 1);
            if min_alpha > 0.0 && [a, b, c, d].iter().all(|&i| cs[i][3] < min_alpha) { continue; }
            for tri in [[a, c, b], [b, c, d]] {
                let fy = (ns[tri[0]].y + ns[tri[1]].y + ns[tri[2]].y) / 3.0;
                if fy >= steep_ny {
                    for &vi in &tri {
                        let k = push_shared(vi, &mut pos, &mut nor, &mut uv, &mut col);
                        idx.push(k);
                    }
                } else {
                    let nsum = (ns[tri[0]] + ns[tri[1]] + ns[tri[2]]).normalize();
                    for &vi in &tri {
                        idx.push(pos.len() as u32);
                        pos.push(ps[vi].to_array());
                        nor.push(ns[vi].to_array());
                        uv.push(slope_uv(ps[vi], nsum));
                        col.push(cs[vi]);
                    }
                }
            }
            if cfg.skirt > 0.0 {
                for (dx, dz, v0, v1) in [(0i32, -1i32, a, b), (0, 1, c, d), (-1, 0, a, c), (1, 0, b, d)] {
                    if !in_hole(ix as i32 + dx, iz as i32 + dz) { continue; }
                    let s0 = push_shared(v0, &mut pos, &mut nor, &mut uv, &mut col);
                    let s1 = push_shared(v1, &mut pos, &mut nor, &mut uv, &mut col);
                    let base = pos.len() as u32;
                    for &vi in &[v0, v1] {
                        pos.push((ps[vi] - Vec3::Y * cfg.skirt).to_array());
                        nor.push(ns[vi].to_array());
                        uv.push([ps[vi].x, ps[vi].z]);
                        col.push(cs[vi]);
                    }
                    idx.extend_from_slice(&[s0, s1, base, s1, base + 1, base, s0, base, s1, s1, base, base + 1]);
                }
            }
        }
    }
    mesh_from(pos, nor, uv, col, idx)
}

// ---------- contact skirt / drift / reeds ----------
fn mesh_from(pos: Vec<[f32; 3]>, nor: Vec<[f32; 3]>, uv: Vec<[f32; 2]>, col: Vec<[f32; 4]>, idx: Vec<u32>) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nor)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

/// Unit-radius dirt skirt ring for half-buried objects: a noisy-edged mound that is dark at the contact line and fades
/// to transparent sand (alpha-blend). Scale x/z by the object footprint; y is already centimetres.
pub fn contact_skirt(segs: usize, seed: u32) -> Mesh {
    let rings: [(f32, f32, [f32; 3], f32); 5] = [
        (0.70, 0.07, [0.30, 0.24, 0.19], 0.95),
        (0.92, 0.08, [0.42, 0.34, 0.26], 0.85),
        (1.15, 0.05, [0.62, 0.52, 0.40], 0.6),
        (1.40, 0.02, [0.74, 0.64, 0.52], 0.25),
        (1.65, 0.0, [0.78, 0.68, 0.56], 0.0),
    ];
    let (mut pos, mut nor, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    for (ri, (r, y, c, a)) in rings.iter().enumerate() {
        for s in 0..segs {
            let t = s as f32 / segs as f32 * std::f32::consts::TAU;
            let wob = 0.85 + 0.3 * vnoise_p(t.cos() * 2.0 + 5.0 + ri as f32 * 0.2, t.sin() * 2.0 + 5.0, seed, 0);
            let rr = if ri == 0 { *r } else { r * wob };
            pos.push([t.cos() * rr, *y, t.sin() * rr]);
            nor.push([0.0, 1.0, 0.0]);
            uv.push([t.cos() * rr, t.sin() * rr]);
            let sh = 0.85 + 0.3 * vnoise(t.cos() * 6.0, t.sin() * 6.0 + ri as f32, seed + 3);
            col.push([c[0] * sh, c[1] * sh, c[2] * sh, *a]);
        }
    }
    for ri in 0..rings.len() - 1 {
        for s in 0..segs {
            let (a, b) = ((ri * segs + s) as u32, (ri * segs + (s + 1) % segs) as u32);
            let (c, d) = (a + segs as u32, b + segs as u32);
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    mesh_from(pos, nor, uv, col, idx)
}

/// Wedge-shaped wind-blown sand drift. Local +x is the object side (peak near x=0, steep lee drop there), the long gentle
/// windward ramp extends toward -x for `length`; `width` is the full lateral extent. Alpha fades to 0 around the border so it
/// melts into the terrain.
pub fn drift_mesh(length: f32, width: f32, height: f32, seed: u32) -> Mesh {
    let (nu, nv) = (14usize, 8usize);
    let (mut pos, mut nor, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    let hf = |u: f32, v: f32| -> f32 {
        // u: 0 windward tip .. 1 object; v: -1..1 lateral
        let prof = if u < 0.88 { smoothstep(0.0, 0.88, u).powf(1.4) } else { 1.0 - 0.25 * smoothstep(0.88, 1.0, u) };
        let lat = (1.0 - v * v).max(0.0).powf(0.8);
        let tap = 1.0 - 0.45 * u; // narrower at the windward tip
        let _ = tap;
        prof * lat
    };
    for iu in 0..=nu {
        for iv in 0..=nv {
            let (u, v) = (iu as f32 / nu as f32, iv as f32 / nv as f32 * 2.0 - 1.0);
            let wid = 0.35 + 0.65 * u;
            let (x, z) = (-length * (1.0 - u) + 0.3, v * width * 0.5 * wid);
            let wob = (vnoise(x * 0.6, z * 0.6, seed) - 0.5) * 0.25;
            let h = hf(u, v) * height * (1.0 + wob);
            let ripple = ((x * 2.4 + z * 0.7).sin() * 0.5 + 0.5) * 0.02 * hf(u, v);
            pos.push([x, h + ripple + 0.01, z]);
            let dh = height * 1.2 / length;
            nor.push(Vec3::new(-dh * (u < 0.88) as i32 as f32, 1.0, -v * 0.3).normalize().to_array());
            uv.push([x, z]);
            let edge = smoothstep(0.0, 0.35, hf(u, v) * 3.0).min(smoothstep(0.0, 0.2, u * 4.0 * wid));
            let shade = 0.9 + 0.2 * smoothstep(0.3, 1.0, hf(u, v));
            col.push([0.86 * shade, 0.75 * shade, 0.6 * shade, edge.clamp(0.0, 1.0) * 0.95]);
        }
    }
    for iu in 0..nu {
        for iv in 0..nv {
            let a = (iu * (nv + 1) + iv) as u32;
            let (b, c, d) = (a + 1, a + nv as u32 + 1, a + nv as u32 + 2);
            idx.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    mesh_from(pos, nor, uv, col, idx)
}

/// Clump of bent reed blades (two-sided via cull_mode None on the material); vertex colour dark base -> straw tip.
pub fn reed_clump(blades: usize, seed: u32) -> Mesh {
    let (mut pos, mut nor, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    for b in 0..blades {
        let r = |k: u32| hash(b as i32, k as i32, seed);
        let ang = r(0) * std::f32::consts::TAU;
        let rad = r(1).sqrt() * 0.45;
        let (bx, bz) = (ang.cos() * rad, ang.sin() * rad);
        let hgt = 0.9 + r(2) * 1.1;
        let lean = Vec2::new((r(3) - 0.5) * 0.9, (r(4) - 0.5) * 0.9);
        let dir = r(5) * std::f32::consts::TAU;
        let (cx, cz) = (dir.cos(), dir.sin());
        let base = pos.len() as u32;
        for (k, (t, w)) in [(0.0f32, 0.035f32), (0.45, 0.028), (0.8, 0.016), (1.0, 0.0)].iter().enumerate() {
            let bend = t * t;
            let (px, pz) = (bx + lean.x * bend * hgt, bz + lean.y * bend * hgt);
            for s in [-1.0f32, 1.0] {
                if *w == 0.0 && s > 0.0 { continue; }
                pos.push([px + cx * w * s, t * hgt * (1.0 - 0.1 * bend), pz + cz * w * s]);
                nor.push([cz, 0.0, -cx]);
                uv.push([s * 0.5 + 0.5, *t]);
                let g = Vec3::new(0.16, 0.2, 0.08).lerp(Vec3::new(0.62, 0.55, 0.28), t.powf(0.8) * (0.7 + 0.3 * r(6)));
                col.push([g.x, g.y, g.z, 1.0]);
            }
            let _ = k;
        }
        // 4 rows: rows 0..2 have 2 verts, tip has 1
        idx.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2, base + 2, base + 3, base + 4, base + 3, base + 5, base + 4, base + 4, base + 5, base + 6]);
    }
    mesh_from(pos, nor, uv, col, idx)
}

/// Tileable tangent-space normal map (RGBA8, repeat) made of two crossing periodic ripple fields; scrolled via uv_transform.
pub fn water_normal_image(size: u32, seed: u32) -> Image {
    let h = |x: i32, y: i32| -> f32 {
        let (u, v) = (x.rem_euclid(size as i32) as f32 / size as f32, y.rem_euclid(size as i32) as f32 / size as f32);
        let p = 8;
        let a = vnoise_p(u * p as f32 * 1.0, v * p as f32 * 1.0, seed, p);
        let b = vnoise_p(u * 16.0, v * 16.0, seed + 1, 16);
        let c = vnoise_p(u * 32.0 + 3.0, v * 32.0, seed + 2, 32);
        a * 0.5 + b * 0.35 + c * 0.15
    };
    let mut d = Vec::with_capacity((size * size * 4) as usize);
    let k = 9.0;
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let (dx, dy) = ((h(x - 1, y) - h(x + 1, y)) * k, (h(x, y - 1) - h(x, y + 1)) * k);
            let nrm = Vec3::new(dx, dy, 1.0).normalize();
            d.extend_from_slice(&[((nrm.x * 0.5 + 0.5) * 255.0) as u8, ((nrm.y * 0.5 + 0.5) * 255.0) as u8, ((nrm.z * 0.5 + 0.5) * 255.0) as u8, 255]);
        }
    }
    let mut img = Image::new(Extent3d { width: size, height: size, depth_or_array_layers: 1 }, TextureDimension::D2, d, TextureFormat::Rgba8Unorm, RenderAssetUsages::default());
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mipmap_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn noise_ranges_and_determinism() {
        for i in 0..200 {
            let (x, z) = (i as f32 * 1.37 - 80.0, i as f32 * 0.71 + 3.0);
            let (f, r) = (fbm(x, z, 3, 5), ridged(x, z, 3, 4));
            assert!((0.0..1.0).contains(&f), "fbm {f}");
            assert!((0.0..=1.0).contains(&r), "ridged {r}");
            assert_eq!(f, fbm(x, z, 3, 5));
        }
    }
    #[test]
    fn periodic_noise_tiles() {
        for i in 0..50 {
            let (x, z) = (i as f32 * 0.37, i as f32 * 0.91);
            assert!((vnoise_p(x, z, 4, 8) - vnoise_p(x + 8.0, z + 16.0, 4, 8)).abs() < 1e-5);
        }
    }
    #[test]
    fn terrace_is_monotone_and_bounded() {
        let mut prev = -1.0;
        for i in 0..400 {
            let h = i as f32 * 0.05;
            let t = terrace(h, 4.0, 0.8);
            assert!(t >= prev - 1e-4);
            assert!((t - h).abs() <= 4.0);
            prev = t;
        }
    }
    #[test]
    fn dune_profile_continuous_and_bounded() {
        let mut prev = dune_profile(0.0);
        for i in 1..=400 {
            let v = dune_profile(i as f32 * 0.0025);
            assert!((0.0..=1.0).contains(&v));
            assert!((v - prev).abs() < 0.2, "jump at {i}");
            prev = v;
        }
        assert!(dune_profile(0.8) > 0.99 && dune_profile(0.0) < 0.01 && dune_profile(1.0) < 0.01);
    }
    #[test]
    fn splat_sums_to_one_and_follows_slope() {
        for ny in [0.2f32, 0.5, 0.8, 0.95, 1.0] {
            for h in [0.0, 5.0, 30.0] {
                let s = splat_weights(ny, h, 0.6, 0.7, 0.3);
                assert!((s.sum() - 1.0).abs() < 1e-4);
                assert!(s.sand >= 0.0 && s.gravel >= 0.0 && s.mud >= 0.0 && s.rock >= 0.0);
            }
        }
        assert!(splat_weights(0.3, 2.0, 0.5, 0.5, 0.0).rock > 0.9);
        assert!(splat_weights(1.0, 1.0, 0.0, 0.0, 0.0).rock < 0.01);
        assert!(splat_weights(1.0, 1.0, 0.0, 0.9, 0.0).mud > 0.5);
    }
    #[test]
    fn shore_gradients() {
        assert!(wet_sand_factor(0.0, 3.0) > 0.99 && wet_sand_factor(3.0, 3.0) < 0.01);
        assert_eq!(water_gradient(-0.1, 1.0)[3], 0.0);
        let (a, b) = (water_gradient(0.3, 1.5), water_gradient(1.5, 1.5));
        assert!(b[3] > a[3] && (b[0] + b[1] + b[2]) < (a[0] + a[1] + a[2]), "deeper = darker, more opaque");
    }
    #[test]
    fn slope_uv_does_not_stretch() {
        // 60 degree slope facing +x: arc length per unit height must be > 1 (compensates stretch)
        let n = Vec3::new(0.866, 0.5, 0.0);
        let (a, b) = (slope_uv(Vec3::new(0.0, 0.0, 0.0), n), slope_uv(Vec3::new(0.0, 1.0, 0.0), n));
        assert!((a[1] - b[1]).abs() > 1.1);
    }
    #[test]
    fn heightfield_counts_hole_and_skirt() {
        let flat = |_: f32, _: f32| 0.0;
        let col = |_: f32, _: f32, _: f32, _: f32| [1.0; 4];
        let m = build_heightfield(&Heightfield::new(0.0, 0.0, 8.0, 8), &flat, &col);
        assert_eq!(m.indices().unwrap().len(), 8 * 8 * 6);
        let mut cfg = Heightfield::new(0.0, 0.0, 8.0, 8);
        cfg.hole = Some((2.0, 6.0, 2.0, 6.0));
        let m2 = build_heightfield(&cfg, &flat, &col);
        assert_eq!(m2.indices().unwrap().len(), (64 - 16) * 6);
        cfg.skirt = 2.0;
        let m3 = build_heightfield(&cfg, &flat, &col);
        // 4 sides of the hole (4 cells each) + 4 outer sides (8 cells each), 12 indices per skirt quad
        assert_eq!(m3.indices().unwrap().len(), (64 - 16) * 6 + (16 + 32) * 12);
        let slope = |x: f32, _: f32| x * 2.0; // steep ramp
        let m4 = build_heightfield(&Heightfield::new(0.0, 0.0, 8.0, 8), &slope, &col);
        assert!(m4.count_vertices() > 81, "steep triangles get their own projected vertices");
    }
    #[test]
    fn overlay_skips_empty_cells() {
        let flat = |_: f32, _: f32| 0.0;
        let col = |x: f32, _: f32, _: f32, _: f32| [1.0, 1.0, 1.0, if x < 2.0 { 1.0 } else { 0.0 }];
        let mut cfg = Heightfield::new(0.0, 0.0, 8.0, 8);
        cfg.min_alpha = 0.01;
        let m = build_heightfield(&cfg, &flat, &col);
        assert!(m.indices().unwrap().len() < 8 * 8 * 6 / 2);
    }
    #[test]
    fn small_meshes_valid() {
        for m in [contact_skirt(24, 1), drift_mesh(4.0, 3.0, 0.8, 2), reed_clump(12, 3)] {
            let n = m.count_vertices();
            assert!(m.indices().unwrap().iter().all(|i| i < n));
        }
        let img = water_normal_image(32, 1);
        assert_eq!(img.data.as_ref().unwrap().len(), 32 * 32 * 4);
    }
}
