#!/usr/bin/env node
// Build a multi-size .ico from the user's PNG (std lib only).
// Center-crops to a square, bilinear-resizes, writes classic
// BITMAPINFOHEADER icon entries (same format as make_logo.js).
'use strict';
const fs = require('fs');
const path = require('path');
const zlib = require('zlib');

const HERE = __dirname;
const SIZES = [16, 24, 32, 48, 64, 128, 256];

function decodePng(buf) {
  if (buf.readUInt32BE(0) !== 0x89504E47) throw new Error('not a PNG');
  let pos = 8, width, height, bitDepth, colorType, idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos), type = buf.toString('ascii', pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') { width = data.readUInt32BE(0); height = data.readUInt32BE(4); bitDepth = data[8]; colorType = data[9]; }
    else if (type === 'IDAT') idat.push(data);
    else if (type === 'IEND') break;
    pos += 12 + len;
  }
  if (bitDepth !== 8 || ![2, 3, 4, 6].includes(colorType)) throw new Error(`unsupported PNG bitDepth=${bitDepth} colorType=${colorType}`);
  const ch = { 2: 3, 3: 1, 4: 2, 6: 4 }[colorType];
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const stride = width * ch;
  const img = Buffer.alloc(height * stride);
  let src = 0, prev = null;
  for (let y = 0; y < height; y++) {
    const filter = raw[src++], row = raw.subarray(src, src + stride); src += stride;
    const out = img.subarray(y * stride, (y + 1) * stride);
    for (let i = 0; i < stride; i++) {
      const a = i >= ch ? out[i - ch] : 0;
      const b = prev ? prev[i] : 0;
      const c = prev && i >= ch ? prev[i - ch] : 0;
      let v = row[i];
      if (filter === 1) v = (v + a) & 255;
      else if (filter === 2) v = (v + b) & 255;
      else if (filter === 3) v = (v + ((a + b) >> 1)) & 255;
      else if (filter === 4) { const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c); v = (v + (pa <= pb && pa <= pc ? a : pb <= pc ? b : c)) & 255; }
      else if (filter !== 0) throw new Error('bad filter ' + filter);
      out[i] = v;
    }
    prev = out;
  }
  // Normalize to RGBA rows.
  const rgba = [];
  for (let y = 0; y < height; y++) {
    const row = [];
    for (let x = 0; x < width; x++) {
      const o = y * stride + x * ch;
      if (colorType === 6) row.push([img[o], img[o + 1], img[o + 2], img[o + 3]]);
      else if (colorType === 2) row.push([img[o], img[o + 1], img[o + 2], 255]);
      else if (colorType === 4) row.push([img[o], img[o], img[o], img[o + 1]]);
      else row.push([img[o], img[o], img[o], 255]); // palette: gray fallback
    }
    rgba.push(row);
  }
  return { width, height, rows: rgba };
}

function resize(rows, w, h, size) {
  const out = [];
  for (let py = 0; py < size; py++) {
    const row = [];
    const sy = (py + 0.5) * h / size - 0.5;
    const y0 = Math.max(0, Math.floor(sy)), y1 = Math.min(h - 1, y0 + 1);
    const fy = Math.min(1, Math.max(0, sy - y0));
    for (let px = 0; px < size; px++) {
      const sx = (px + 0.5) * w / size - 0.5;
      const x0 = Math.max(0, Math.floor(sx)), x1 = Math.min(w - 1, x0 + 1);
      const fx = Math.min(1, Math.max(0, sx - x0));
      const p00 = rows[y0][x0], p10 = rows[y0][x1], p01 = rows[y1][x0], p11 = rows[y1][x1];
      row.push([0, 1, 2, 3].map(k => Math.round((p00[k] * (1 - fx) + p10[k] * fx) * (1 - fy) + (p01[k] * (1 - fx) + p11[k] * fx) * fy)));
    }
    out.push(row);
  }
  return out;
}

function icoEntry(rows, size) {
  const xor = Buffer.alloc(size * size * 4);
  let off = 0;
  for (let y = size - 1; y >= 0; y--) for (const [r, g, b, a] of rows[y]) { xor[off++] = b; xor[off++] = g; xor[off++] = r; xor[off++] = a; }
  const mask = Buffer.alloc((((size + 31) >> 5) << 2) * size);
  const hdr = Buffer.alloc(40);
  hdr.writeUInt32LE(40, 0); hdr.writeInt32LE(size, 4); hdr.writeInt32LE(size * 2, 8);
  hdr.writeUInt16LE(1, 12); hdr.writeUInt16LE(32, 14);
  hdr.writeUInt32LE(40 + xor.length + mask.length, 20);
  return Buffer.concat([hdr, xor, mask]);
}

const { width, height, rows } = decodePng(fs.readFileSync(path.join(HERE, 'user-icon.png')));
console.log(`source ${width}x${height}`);
// Center-crop to a square.
const side = Math.min(width, height), ox = (width - side) >> 1, oy = (height - side) >> 1;
const sq = rows.slice(oy, oy + side).map(r => r.slice(ox, ox + side));

const parts = [], bodies = [];
const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0); header.writeUInt16LE(1, 2); header.writeUInt16LE(SIZES.length, 4);
parts.push(header);
let offset = 6 + 16 * SIZES.length;
for (const s of SIZES) {
  const data = icoEntry(resize(sq, side, side, s), s);
  const dir = Buffer.alloc(16);
  dir.writeUInt8(s % 256, 0); dir.writeUInt8(s % 256, 1);
  dir.writeUInt16LE(1, 4); dir.writeUInt16LE(32, 6);
  dir.writeUInt32LE(data.length, 8); dir.writeUInt32LE(offset, 12);
  offset += data.length; parts.push(dir); bodies.push(data);
}
const out = path.join(HERE, '../ui/logo.ico');
fs.writeFileSync(out, Buffer.concat(parts.concat(bodies)));
console.log(`wrote ${out} (${SIZES.join('/')})`);
