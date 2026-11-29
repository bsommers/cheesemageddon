#!/usr/bin/env python3
"""Procedural fiery ash sky for Mouldor: Mount Cheddoom -> assets/textures/sky/volcano_fire.hdr (Radiance RGBE, 1024x512).
Centre of the image (u=0.5) is world north (-z) where the volcano stands. Requires numpy only. Original work (no external data)."""
import os
import numpy as np

W, H = 1024, 512
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "textures", "sky", "volcano_fire.hdr")
rng = np.random.default_rng(666)


def pnoise(w, h, px, py):
    """Value noise on a lattice periodic in x (px cells across) so the equirect seam is invisible."""
    g = rng.random((py + 2, px))
    ys, xs = np.mgrid[0:h, 0:w]
    fx, fy = xs / w * px, ys / h * py
    x0, y0 = np.floor(fx).astype(int), np.floor(fy).astype(int)
    tx, ty = fx - x0, fy - y0
    tx, ty = tx * tx * (3 - 2 * tx), ty * ty * (3 - 2 * ty)
    a, b = g[y0, x0 % px], g[y0, (x0 + 1) % px]
    c, d = g[y0 + 1, x0 % px], g[y0 + 1, (x0 + 1) % px]
    return (a * (1 - tx) + b * tx) * (1 - ty) + (c * (1 - tx) + d * tx) * ty


def fbm(px, py, octs=6):
    """fractal value noise, periodic in x"""
    tot, amp, n = 0, 0.5, 0
    for o in range(octs):
        tot = tot + amp * pnoise(W, H, px * 2 ** o, py * 2 ** o)
        n += amp
        amp *= 0.5
    return tot / n


v = (np.arange(H) + 0.5) / H
u = (np.arange(W) + 0.5) / W
el = (0.5 - v)[:, None] * np.pi                       # +90deg zenith .. -90deg nadir
az = (u - 0.5)[None, :] * 2 * np.pi                   # 0 = north (-z)
elv = np.broadcast_to(el, (H, W))
azv = np.broadcast_to(az, (H, W))

# base gradient: furnace-orange horizon -> crimson -> near-black ash at zenith
hor = np.exp(-(np.clip(elv, 0, None) / 0.16) ** 1.1)
base = np.zeros((H, W, 3))
base[..., 0] = 0.03 + 1.9 * hor
base[..., 1] = 0.006 + 0.42 * hor ** 1.6
base[..., 2] = 0.002 + 0.04 * hor ** 2.4

# eruption glow centred on the volcano (north, ~30 deg up) + a lava-lit wide halo
d_n = np.arccos(np.clip(np.cos(elv) * np.cos(azv) * np.cos(0.5) + np.sin(elv) * np.sin(0.5), -1, 1))
glow = np.exp(-(d_n / 0.38) ** 2) * 2.6 + np.exp(-(d_n / 1.0) ** 2) * 0.4
base += glow[..., None] * np.array([1.0, 0.34, 0.05])

# ash clouds: dense dark billows, lit from below by the furnace glow (gradient of density = rim light)
c1 = fbm(4, 3)
c2 = fbm(10, 6, 5)
c3 = fbm(24, 12, 4)
dens = c1 * 0.55 + c2 * 0.33 + c3 * 0.12


def blur(a, sig):
    fy = np.fft.fftfreq(a.shape[0])[:, None]
    fx = np.fft.fftfreq(a.shape[1])[None, :]
    return np.real(np.fft.ifft2(np.fft.fft2(a) * np.exp(-2 * (np.pi * sig) ** 2 * (fx ** 2 + fy ** 2))))


dens = blur(dens, 5.0)
dens = (dens - dens.mean()) / dens.std()
fine = fbm(40, 20, 5)
dens = dens + (fine - 0.5) * 2.2 * (0.5 + 0.5 * np.clip(dens + 1, 0, 1))   # wispy billows, mostly inside the cloud bank
t_ = np.clip((dens + 1.6) / 4.6, 0, 1)
cloud = t_ * t_ * (3 - 2 * t_)
cloud = blur(cloud, 3.0)
cloud *= np.clip(elv / 0.03 + 0.3, 0, 1)
shift = 7
under_grad = blur(np.clip(np.roll(dens, shift, axis=0) - dens, 0, None), 2.5) * 7.0   # density falls going up => lit underside
under = np.clip(1.0 - (np.clip(elv, 0, None) / 1.1), 0, 1) ** 1.3
ash = np.array([0.028, 0.017, 0.015])
lit = np.array([1.0, 0.22, 0.03]) * (0.05 + 0.9 * under + 0.12 * glow)[..., None] * np.clip(0.12 + under_grad * 1.4, 0, 2.5)[..., None] * (0.55 + 0.9 * fine)[..., None]
shade = (0.55 + 0.9 * fbm(30, 15, 5))[..., None]   # billow mottling so cloud interiors are not flat
sky = base * (1 - 0.82 * cloud[..., None]) + cloud[..., None] * (ash * shade + lit)

# thin glowing fissures between clouds near the horizon
seam = np.clip(1 - np.abs(fbm(7, 4) - 0.5) * 8, 0, 1) ** 3 * cloud * under
sky += seam[..., None] * np.array([1.6, 0.4, 0.05])

# below the horizon: dark scorched ground colour
below = np.clip(-elv / 0.5, 0, 1)
sky = sky * (1 - below[..., None]) + below[..., None] * np.array([0.03, 0.008, 0.004])

# ember specks high in the sky
sparks = (rng.random((H, W)) > 0.9993) & (elv > 0.05)
sky[sparks] += np.array([6.0, 2.0, 0.3])


# RGBE shares one exponent per pixel, so a channel far below the brightest one is quantised coarsely and the decoder's
# rounding bias shows up as hard hue steps wherever the exponent changes. Keep every channel within ~14x of the max.
sky[..., 1] = np.sqrt(sky[..., 1] ** 2 + (0.28 * sky[..., 0]) ** 2)   # smooth floor (a hard max() makes visible contour lines)
sky[..., 2] = np.sqrt(sky[..., 2] ** 2 + (0.10 * sky[..., 0]) ** 2)


def rgbe(a):
    m = a.max(axis=-1)
    out = np.zeros(a.shape[:2] + (4,), np.uint8)
    nz = m > 1e-9
    e = np.zeros_like(m)
    e[nz] = np.ceil(np.log2(m[nz]))
    f = np.where(nz, 256.0 / 2.0 ** e, 0.0)
    # dither before quantising so the small colour channels do not posterise into visible bands
    out[..., :3] = np.clip(np.floor(a * f[..., None] + rng.random(a.shape)), 0, 255).astype(np.uint8)
    out[..., 3] = np.where(nz, e + 128, 0).astype(np.uint8)
    # a flat scanline whose first pixel looks like an RLE marker (2,2,<128) would be misparsed
    bad = (out[:, 0, 0] == 2) & (out[:, 0, 1] == 2) & (out[:, 0, 2] < 128)
    out[bad, 0, 0] = 3
    return out


os.makedirs(os.path.dirname(OUT), exist_ok=True)
with open(OUT, "wb") as f:
    f.write(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y %d +X %d\n" % (H, W))
    f.write(rgbe(sky).tobytes())
print("wrote", OUT, os.path.getsize(OUT) // 1024, "KB")
