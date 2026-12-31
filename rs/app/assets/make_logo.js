#!/usr/bin/env node
// Yozora night-sky logo generator (Node port of make_logo.py, stdlib only).
//
// Rasterizes the same design as rs/app/ui/logo.svg into:
//   - logo.ico            multi-size Windows icon (16/24/32/48/64/128/256, 32bpp BGRA)
//   - logo_preview.png    256px PNG preview for eyeballing
//
// Usage: node make_logo.js   (run from anywhere; paths are relative to this file)
'use strict';
const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

const HERE = __dirname;
const SIZES = [16, 24, 32, 48, 64, 128, 256];
const SS = 4; // supersampling per axis

// ---- design constants (256-space), mirrored from logo.svg -------------------
const MOON_C = [158.0, 96.0];
const MOON_R = 52.0;
const SHADOW_C = [138.0, 78.0];
const SHADOW_R = 47.0;
const GLOW_C = [158.7, 96.0];
const GLOW_R = 107.0;
const STARS = [ // x, y, r, opacity
  [52, 64, 2.6, 0.90], [86, 150, 2.0, 0.75], [44, 178, 3.0, 0.85],
  [110, 196, 2.2, 0.70], [196, 180, 2.4, 0.80], [216, 120, 1.8, 0.60],
  [70, 108, 1.6, 0.55], [160, 214, 1.8, 0.60], [98, 34, 1.7, 0.65],
];
const SPARKLE_C = [78.0, 190.0]; // four-point star
const ARM_A = 4.2, ARM_B = 18.0; // waist / length

const lerp = (a, b, t) => a + (b - a) * t;

function skyColor(y) {
  // Piecewise gradient: #3d4f9e -> #1c2456 (t=.55) -> #0c1130.
  const stops = [[0.0, [0x3D, 0x4F, 0x9E]], [0.55, [0x1C, 0x24, 0x56]], [1.0, [0x0C, 0x11, 0x30]]];
  const t = Math.max(0, Math.min(1, y / 256.0));
  for (let i = 0; i < stops.length - 1; i++) {
    const [t0, c0] = stops[i];
    const [t1, c1] = stops[i + 1];
    if (t <= t1) {
      const u = (t - t0) / (t1 - t0);
      return [lerp(c0[0], c1[0], u), lerp(c0[1], c1[1], u), lerp(c0[2], c1[2], u)];
    }
  }
  return stops[stops.length - 1][1];
}

function glowAlpha(x, y) {
  const d = Math.hypot(x - GLOW_C[0], y - GLOW_C[1]) / GLOW_R;
  if (d >= 1.0) return 0.0;
  // stops: 0 -> .28, .55 -> .10, 1 -> 0 (piecewise linear)
  if (d <= 0.55) return lerp(0.28, 0.10, d / 0.55);
  return lerp(0.10, 0.0, (d - 0.55) / 0.45);
}

function blend(rgb, dst, a) {
  if (a <= 0) return dst;
  a = Math.min(1.0, a);
  return [dst[0] * (1 - a) + rgb[0] * a, dst[1] * (1 - a) + rgb[1] * a, dst[2] * (1 - a) + rgb[2] * a];
}

function sample(x, y) {
  // Color+alpha of one point in 256-space.
  const d = Math.hypot(x - 128.0, y - 128.0);
  const cov = Math.max(0.0, Math.min(1.0, 124.0 + 0.5 - d));
  if (cov <= 0) return [0, 0, 0, 0.0];
  const col = skyColor(y);
  // moon glow
  let c = blend([0xF6, 0xEF, 0xD3], col, glowAlpha(x, y));
  // stars
  for (const [sx, sy, sr, so] of STARS) {
    const sd = Math.hypot(x - sx, y - sy);
    const scov = Math.max(0.0, Math.min(1.0, sr + 0.5 - sd)) * so;
    if (scov > 0) c = blend([0xE8, 0xEC, 0xFF], c, scov);
  }
  // sparkle star (union of two soft diamonds)
  const dx = x - SPARKLE_C[0], dy = y - SPARKLE_C[1];
  const tv = Math.abs(dx) / ARM_A + Math.abs(dy) / ARM_B;
  const th = Math.abs(dy) / ARM_A + Math.abs(dx) / ARM_B;
  const tcov = Math.max(0.0, 1.0 - Math.min(tv, th)) * 0.95;
  if (tcov > 0) c = blend([0xF2, 0xF5, 0xFF], c, tcov);
  // crescent moon on top
  const dm = Math.hypot(x - MOON_C[0], y - MOON_C[1]);
  if (dm <= MOON_R) {
    const ds = Math.hypot(x - SHADOW_C[0], y - SHADOW_C[1]);
    if (ds > SHADOW_R) {
      const shade = Math.max(0.0, Math.min(1.0, Math.hypot(x - 140.0, y - 78.0) / 70.0));
      c = [lerp(0xFB, 0xE9, shade), lerp(0xF6, 0xDF, shade), lerp(0xE4, 0xB8, shade)];
    }
  }
  return [c[0], c[1], c[2], cov];
}

function render(size) {
  // Render size x size as rows of [r,g,b,a] (255=opaque), supersampled SSxSS.
  const scale = size / 256.0;
  const rows = [];
  for (let py = 0; py < size; py++) {
    const row = [];
    for (let px = 0; px < size; px++) {
      const acc = [0, 0, 0, 0];
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const x = (px + (sx + 0.5) / SS) * scale;
          const y = (py + (sy + 0.5) / SS) * scale;
          const [r, g, b, a] = sample(x, y);
          acc[0] += r; acc[1] += g; acc[2] += b; acc[3] += a;
        }
      }
      const n = SS * SS;
      row.push([Math.round(acc[0] / n), Math.round(acc[1] / n),
        Math.round(acc[2] / n), Math.round(acc[3] / n)]);
    }
    rows.push(row);
  }
  return rows;
}

function icoEntry(rows, size) {
  // BITMAPINFOHEADER + bottom-up BGRA pixels + zeroed AND mask.
  const xor = Buffer.alloc(size * size * 4);
  let off = 0;
  for (let y = size - 1; y >= 0; y--) {
    for (const [r, g, b, a] of rows[y]) {
      xor[off++] = b; xor[off++] = g; xor[off++] = r; xor[off++] = a;
    }
  }
  const andRow = ((size + 31) >> 5) << 2;
  const mask = Buffer.alloc(andRow * size);
  const hdr = Buffer.alloc(40);
  hdr.writeUInt32LE(40, 0);
  hdr.writeInt32LE(size, 4);
  hdr.writeInt32LE(size * 2, 8); // height = 2x for icon
  hdr.writeUInt16LE(1, 12);      // planes
  hdr.writeUInt16LE(32, 14);     // bpp
  const hdrLen = 40 + xor.length + mask.length;
  hdr.writeUInt32LE(hdrLen, 20); // image size
  return Buffer.concat([hdr, xor, mask]);
}

function writeIco(file) {
  const parts = [];
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(SIZES.length, 4);
  parts.push(header);
  let offset = 6 + 16 * SIZES.length;
  const bodies = [];
  for (const s of SIZES) {
    const data = icoEntry(render(s), s);
    const dir = Buffer.alloc(16);
    dir.writeUInt8(s % 256, 0);
    dir.writeUInt8(s % 256, 1);
    dir.writeUInt8(0, 2);
    dir.writeUInt8(0, 3);
    dir.writeUInt16LE(1, 4);   // planes
    dir.writeUInt16LE(32, 6);  // bpp
    dir.writeUInt32LE(data.length, 8);
    dir.writeUInt32LE(offset, 12);
    offset += data.length;
    parts.push(dir);
    bodies.push(data);
  }
  fs.writeFileSync(file, Buffer.concat(parts.concat(bodies)));
}

function crc32(buf) {
  let table = crc32.table;
  if (!table) {
    table = crc32.table = new Int32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xEDB88320 ^ (c >>> 1) : c >>> 1;
      table[n] = c;
    }
  }
  let c = 0xFFFFFFFF;
  for (let i = 0; i < buf.length; i++) c = table[(c ^ buf[i]) & 0xFF] ^ (c >>> 8);
  return (c ^ 0xFFFFFFFF) >>> 0;
}

function writePng(file, size = 256) {
  const rows = render(size);
  const raw = Buffer.alloc(size * (1 + size * 4));
  let o = 0;
  for (const row of rows) {
    raw[o++] = 0; // filter none
    for (const [r, g, b, a] of row) {
      raw[o++] = r; raw[o++] = g; raw[o++] = b; raw[o++] = a;
    }
  }
  const chunk = (tag, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length, 0);
    const t = Buffer.from(tag, 'ascii');
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([t, data])), 0);
    return Buffer.concat([len, t, data, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;  // bit depth
  ihdr[9] = 6;  // color type RGBA
  const png = Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
  fs.writeFileSync(file, png);
}

if (require.main === module) {
  writeIco(path.join(HERE, 'logo.ico'));
  writePng(path.join(HERE, 'logo_preview.png'), 256);
  console.log('wrote logo.ico and logo_preview.png');
}