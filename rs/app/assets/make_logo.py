#!/usr/bin/env python3
"""Yozora night-sky logo generator (stdlib only).

Rasterizes the same design as rs/app/ui/logo.svg into:
  - logo.ico            multi-size Windows icon (16/24/32/48/64/128/256, 32bpp BGRA)
  - logo_preview.png    256px PNG preview for eyeballing

Usage: python make_logo.py   (run from anywhere; paths are relative to this file)
"""
import math
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
SIZES = [16, 24, 32, 48, 64, 128, 256]
SS = 4  # supersampling per axis

# ---- design constants (256-space), mirrored from logo.svg -------------------
MOON_C = (158.0, 96.0)
MOON_R = 52.0
SHADOW_C = (138.0, 78.0)
SHADOW_R = 47.0
GLOW_C = (158.7, 96.0)
GLOW_R = 107.0
STARS = [  # x, y, r, opacity
    (52, 64, 2.6, 0.90), (86, 150, 2.0, 0.75), (44, 178, 3.0, 0.85),
    (110, 196, 2.2, 0.70), (196, 180, 2.4, 0.80), (216, 120, 1.8, 0.60),
    (70, 108, 1.6, 0.55), (160, 214, 1.8, 0.60), (98, 34, 1.7, 0.65),
]
SPARKLE_C = (78.0, 190.0)   # four-point star, arms half-lengths ~18
ARM_A, ARM_B = 4.2, 18.0    # waist / length


def lerp(a, b, t):
    return a + (b - a) * t


def sky_color(y):
    """Piecewise gradient: #3d4f9e -> #1c2456 (t=.55) -> #0c1130."""
    stops = [(0.0, (0x3D, 0x4F, 0x9E)), (0.55, (0x1C, 0x24, 0x56)), (1.0, (0x0C, 0x11, 0x30))]
    t = max(0.0, min(1.0, y / 256.0))
    for i in range(len(stops) - 1):
        t0, c0 = stops[i]
        t1, c1 = stops[i + 1]
        if t <= t1:
            u = (t - t0) / (t1 - t0)
            return tuple(lerp(c0[k], c1[k], u) for k in range(3))
    return stops[-1][1]


def glow_alpha(x, y):
    d = math.hypot(x - GLOW_C[0], y - GLOW_C[1]) / GLOW_R
    if d >= 1.0:
        return 0.0
    # stops: 0 -> .28, .55 -> .10, 1 -> 0 (piecewise linear)
    if d <= 0.55:
        return lerp(0.28, 0.10, d / 0.55)
    return lerp(0.10, 0.0, (d - 0.55) / 0.45)


def blend(rgb, dst, a):
    """Blend color rgb over dst by alpha a; returns new tuple."""
    if a <= 0:
        return dst
    a = min(1.0, a)
    return tuple(dst[k] * (1 - a) + rgb[k] * a for k in range(3))


def sample(x, y):
    """Color+alpha of one point in 256-space."""
    # sky disc with antialiased rim
    d = math.hypot(x - 128.0, y - 128.0)
    cov = max(0.0, min(1.0, 124.0 + 0.5 - d))
    if cov <= 0:
        return (0, 0, 0, 0.0)
    col = list(sky_color(y))
    # moon glow
    col = blend((0xF6, 0xEF, 0xD3), col, glow_alpha(x, y))
    # stars
    for sx, sy, sr, so in STARS:
        sd = math.hypot(x - sx, y - sy)
        scov = max(0.0, min(1.0, sr + 0.5 - sd)) * so
        if scov > 0:
            col = blend((0xE8, 0xEC, 0xFF), col, scov)
    # sparkle star (union of two soft diamonds)
    dx, dy = x - SPARKLE_C[0], y - SPARKLE_C[1]
    tv = abs(dx) / ARM_A + abs(dy) / ARM_B
    th = abs(dy) / ARM_A + abs(dx) / ARM_B
    tcov = max(0.0, 1.0 - min(tv, th)) * 0.95
    if tcov > 0:
        col = blend((0xF2, 0xF5, 0xFF), col, tcov)
    # crescent moon on top
    dm = math.hypot(x - MOON_C[0], y - MOON_C[1])
    if dm <= MOON_R:
        ds = math.hypot(x - SHADOW_C[0], y - SHADOW_C[1])
        if ds > SHADOW_R:
            shade = max(0.0, min(1.0, math.hypot(x - 140.0, y - 78.0) / 70.0))
            col = (lerp(0xFB, 0xE9, shade), lerp(0xF6, 0xDF, shade), lerp(0xE4, 0xB8, shade))
    return (col[0], col[1], col[2], cov)


def render(size):
    """Render size x size as list of rows of (b,g,r,a)."""
    scale = size / 256.0
    step = 1.0 / (SS * scale)
    off = 0.5 / SS * scale  # pixel-center offset in design space... simpler: sample centers
    rows = []
    for py in range(size):
        row = []
        for px in range(size):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sy in range(SS):
                for sx in range(SS):
                    x = (px + (sx + 0.5) / SS) * scale
                    y = (py + (sy + 0.5) / SS) * scale
                    r, g, b, a = sample(x, y)
                    acc[0] += r; acc[1] += g; acc[2] += b; acc[3] += a
            n = SS * SS
            row.append((int(round(acc[0] / n)), int(round(acc[1] / n)),
                        int(round(acc[2] / n)), int(round(acc[3] / n))))
        rows.append(row)
    return rows


def ico_entry(rows, size):
    """BITMAPINFOHEADER + bottom-up BGRA pixels + zeroed AND mask."""
    xor = bytearray()
    for y in range(size - 1, -1, -1):
        for (r, g, b, a) in rows[y]:
            xor += bytes((b, g, r, a))
    and_row = ((size + 31) // 32) * 4
    mask = bytes(and_row * size)
    hdr = struct.pack('<IiiHHIIiiII', 40, size, size * 2, 1, 32, len(xor) + len(mask), 0, 0, 0, 0)
    return hdr + xor + mask


def write_ico(path):
    entries = []
    for s in SIZES:
        entries.append((s, ico_entry(render(s), s)))
    out = bytearray(struct.pack('<HHH', 0, 1, len(entries)))
    offset = 6 + 16 * len(entries)
    for (s, data) in entries:
        out += struct.pack('<BBBBHHII', s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    for (_, data) in entries:
        out += data
    with open(path, 'wb') as f:
        f.write(out)


def write_png(path, size=256):
    rows = render(size)
    raw = bytearray()
    for row in rows:
        raw.append(0)  # filter none
        for (r, g, b, a) in row:
            raw += bytes((r, g, b, a))

    def chunk(tag, data):
        c = struct.pack('>I', len(data)) + tag + data
        return c + struct.pack('>I', zlib.crc32(tag + data) & 0xFFFFFFFF)

    png = (b'\x89PNG\r\n\x1a\n'
           + chunk(b'IHDR', struct.pack('>IIBBBBB', size, size, 8, 6, 0, 0, 0))
           + chunk(b'IDAT', zlib.compress(bytes(raw), 9))
           + chunk(b'IEND', b''))
    with open(path, 'wb') as f:
        f.write(png)


if __name__ == '__main__':
    write_ico(os.path.join(HERE, 'logo.ico'))
    write_png(os.path.join(HERE, 'logo_preview.png'), 256)
    print('wrote logo.ico and logo_preview.png')