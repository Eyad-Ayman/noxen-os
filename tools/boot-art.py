#!/usr/bin/python3
"""NOXEN's first picture, drawn: the silver N over a horizon just before its
first light. One scene for the whole way up: the bootloader's logo.jpg, the
interface's own splash (the horizon strip) and the charging screen.

boot-art.py OUT_DIR [LOGO.jpg]
  noxen-first.png     the whole start picture, 1200x1920
  splash-horizon.jpg  the horizon alone, for noxen-shell/ui
  horizon/core/halo.png  the same scene in layers, for system/plymouth/noxen
  device-mark.bin/png the maker's mark and model cut out of LOGO.jpg (the
                      tablet's own start picture), for that tablet only:
                      it belongs to its maker and is never committed"""
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

W, H, S, CY, HY, RR = 1200, 1920, 360, 690, 1560, 2300.0
fonts = Path(__file__).resolve().parent.parent / "noxen-shell" / "fonts"
out = Path(sys.argv[1])


def fade(v, k):
    return np.exp(np.minimum(v / k, 0))


def bez(a, b, c, d, n=60):
    t = np.linspace(0, 1, n)[:, None]
    a, b, c, d = map(np.array, (a, b, c, d))
    return (1 - t) ** 3 * a + 3 * (1 - t) ** 2 * t * b + 3 * (1 - t) * t * t * c + t ** 3 * d


ox, oy = (W - S) / 2, CY - S / 2
P = np.vstack([[(25, 92)], [(25, 36)], bez((25, 36), (25, 25), (38, 21), (46, 30)), [(82, 91)], bez((82, 91), (90, 103), (104, 98), (104, 85)), [(104, 36)]]).astype(float) * S / 128 + [ox, oy]
y, x = np.mgrid[0:H, 0:W].astype(np.float32) + 0.5
img = np.zeros((H, W, 3)) + [8, 9, 13]


def add(m, c):
    img[:] += m[..., None] * np.array(c, float)


def grain(a, seed=7):
    n = np.random.default_rng(seed).triangular(-1, 0, 1, a.shape[:2] + (1,)) * 0.8
    return Image.fromarray(np.clip(a + n + 0.5, 0, 255).astype(np.uint8))


# the horizon
e = np.hypot(x - W / 2, y - (HY + RR)) - RR
side, wide = np.exp(-(((x - W / 2) / 330) ** 2)), np.exp(-(((x - W / 2) / 620) ** 2))
rise = np.clip((y - HY + 900) / 300, 0, 1)
rise = rise * rise * (3 - 2 * rise)
add(np.where(e > 0, fade(-e, 70) * 0.50 + fade(-e, 230) * 0.26, fade(e, 16) * 0.32) * wide * rise, (92, 104, 246))
add(np.where(e > 0, fade(-e, 20), fade(e, 8)) * side * 0.55, (70, 190, 240))
add(np.exp(-((e / 2.1) ** 2)) * side * 0.95, (235, 245, 255))
add(np.exp(-((e / 1.3) ** 2)) * wide * 0.35, (160, 170, 255))
grain(img[HY - 900:]).save(out / "splash-horizon.jpg", quality=90, subsampling=0)
# half the size and no grain: it travels inside the boot image
Image.fromarray(np.clip(img[HY - 900:] + 0.5, 0, 255).astype(np.uint8)).resize((600, 630), Image.LANCZOS).save(out / "horizon.png", optimize=True)
# the halo and the mark
add(np.clip(1 - np.hypot(x - W / 2, y - CY) / 620, 0, 1) ** 2.2 * 0.36, (99, 102, 241))
d = np.full(x.shape, 1e9)
for a, b in zip(P[:-1], P[1:]):
    v = b - a
    if v @ v:
        t = np.clip(((x - a[0]) * v[0] + (y - a[1]) * v[1]) / (v @ v), 0, 1)
        d = np.minimum(d, np.hypot(x - a[0] - t * v[0], y - a[1] - t * v[1]))
d -= S * 15 / 128 / 2
add(np.exp(-np.maximum(d, 0) / 30) * 0.32, (110, 108, 255))
add(np.exp(-np.maximum(d, 0) / 8) * 0.20, (150, 170, 255))
g = ((x - ox) + (y - oy)) / (2 * S)
c = np.stack([np.interp(g, [0, 0.48, 1], k) for k in ((255, 146, 229), (255, 152, 231), (255, 170, 235))], -1)
a = np.clip(0.5 - d, 0, 1)[..., None]
edge = np.exp(-(((d + 1.6) / 1.5) ** 2))[..., None] * np.clip(0.9 - g, 0, 1)[..., None]
img = img * (1 - a) + (c + (255 - c) * edge * 0.8) * a


def paint(m, x0, y0, col):
    h, w = m.shape
    p = img[y0:y0 + h, x0:x0 + w]
    p[:] = p * (1 - m[..., None]) + np.array(col, float) * m[..., None]


def text(s, f, size, gap, y0, col):
    f = ImageFont.truetype(str(fonts / f), size * 4)
    w = sum(f.getlength(ch) for ch in s) + gap * 4 * (len(s) - 1)
    m, X = Image.new("L", (W * 4, size * 8)), (W * 4 - w) / 2
    q = ImageDraw.Draw(m)
    for ch in s:
        q.text((X, size), ch, font=f, fill=255)
        X += f.getlength(ch) + gap * 4
    paint(np.asarray(m.resize((W, size * 2), Image.LANCZOS)) / 255.0, 0, y0, col)


text("NOXEN", "Inter-Regular.ttf", 72, 40, CY + 250, (229, 231, 235))
text("Beyond Ordinary", "Inter-Regular.ttf", 25, 2.6, CY + 376, (146, 152, 168))
if len(sys.argv) > 2:
    o = np.asarray(Image.open(sys.argv[2]).convert("L")).astype(float)
    top = o[600:1000]                      # "SAMSUNG / Galaxy Tab A6"
    r, q = np.where(top.max(1) > 60)[0], np.where(top.max(0) > 60)[0]
    m = Image.fromarray(top[r[0] - 2:r[-1] + 3, q[0] - 2:q[-1] + 3].astype(np.uint8))
    m = m.resize((340, round(m.height * 340 / m.width)), Image.LANCZOS)
    v = np.asarray(m).astype(float)
    v = np.clip((v - 10) / 235, 0, 1)
    (out / "device-mark.bin").write_bytes(b"NXM1" + struct.pack("<HH", m.width, m.height) + (v * 255).astype(np.uint8).tobytes())
    rgba = np.dstack([np.full(v.shape, 205), np.full(v.shape, 210), np.full(v.shape, 226), v * 235]).astype(np.uint8)
    Image.fromarray(rgba, "RGBA").save(out / "device-mark.png")
    paint(v * 235 / 255, (W - m.width) // 2, 1708 - m.height // 2, (205, 210, 226))
else:
    text("Samsung Galaxy Tab A6", "Inter-Medium.ttf", 38, 0, 1652, (190, 196, 212))
grain(img).save(out / "noxen-first.png")
