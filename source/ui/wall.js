'use strict';
// Four original anime-style scenes, drawn entirely in code (no third-party art).
// Scenes are designed on a 1600x900 stage and scaled to cover the window.
(function () {
const W = 1600, H = 900, TAU = Math.PI * 2;
function rng(seed) { return () => (seed = (seed * 16807) % 2147483647) / 2147483647; }
function grad(g, x0, y0, x1, y1, stops) {
  const q = g.createLinearGradient(x0, y0, x1, y1);
  stops.forEach(([o, c]) => q.addColorStop(o, c));
  return q;
}
function fill(g, style, path) { g.fillStyle = style; g.beginPath(); path(); g.fill(); }
function circle(g, x, y, r, style) { fill(g, style, () => g.arc(x, y, r, 0, TAU)); }
function glow(g, x, y, r, color) {
  const q = g.createRadialGradient(x, y, 0, x, y, r);
  q.addColorStop(0, color); q.addColorStop(1, 'rgba(0,0,0,0)');
  g.fillStyle = q; g.fillRect(x - r, y - r, r * 2, r * 2);
}
// Flat cel-shaded cloud: a row of puffs with a lighter top.
function cloud(g, x, y, s, base, light, seed) {
  const r = rng(seed), puffs = [];
  for (let i = 0; i < 11; i++) puffs.push([x + (i - 5) * 34 * s, y - Math.sin((i + .5) / 11 * Math.PI) * 70 * s * (.6 + r() * .6), (30 + r() * 30) * s]);
  g.save();
  g.beginPath();
  for (const [a, b, c] of puffs) { g.moveTo(a + c, b); g.arc(a, b, c, 0, TAU); }
  g.rect(x - 190 * s, y - 30 * s, 380 * s, 50 * s);
  g.fillStyle = base; g.fill(); g.clip();
  for (const [a, b, c] of puffs) circle(g, a - 6 * s, b - 12 * s, c * .82, light);
  g.restore();
}
// Girl seen from behind. (x, y) is where she stands or sits; hair and skirt follow the wind.
function girl(g, x, y, s, t, c, sitting) {
  const w = Math.sin(t * 1.6), w2 = Math.sin(t * 2.3 + 1);
  g.save(); g.translate(x, y); g.scale(s, s);
  if (!sitting) {
    g.strokeStyle = c.body; g.lineWidth = 13; g.lineCap = 'round';
    g.beginPath(); g.moveTo(-14, -90); g.lineTo(-17, -4); g.moveTo(14, -90); g.lineTo(18, -4); g.stroke();
  }
  const base = sitting ? 0 : -72;
  g.translate(0, base);
  fill(g, c.body, () => {        // skirt
    g.moveTo(-28, -70);
    g.bezierCurveTo(-42, -40, -55, -10, -62 + w2 * 4, 8);
    g.quadraticCurveTo(0, 20 + w * 4, 68 + w * 9, 2 - w2 * 5);
    g.bezierCurveTo(52, -20, 38, -45, 28, -70);
  });
  fill(g, c.top, () => {         // blouse
    g.moveTo(-29, -68); g.quadraticCurveTo(-38, -125, -24, -148);
    g.quadraticCurveTo(0, -160, 24, -148); g.quadraticCurveTo(38, -125, 29, -68);
  });
  g.strokeStyle = c.top; g.lineWidth = 12; g.lineCap = 'round';
  g.beginPath(); g.moveTo(-27, -140); g.quadraticCurveTo(-48, -105, -44, -68);
  g.moveTo(27, -140); g.quadraticCurveTo(48, -105, 44, -68); g.stroke();
  circle(g, 0, -185, 34, c.hair);
  fill(g, c.hair, () => {        // long hair, blowing to the right
    g.moveTo(-33, -192);
    g.bezierCurveTo(-48, -150, -30, -112, -22 + w * 6, -82);
    g.quadraticCurveTo(6, -100, 26 + w2 * 10, -78);
    g.bezierCurveTo(48, -108, 76, -106 + w * 8, 118 + w * 16, -128 + w2 * 14);
    g.bezierCurveTo(78, -128, 62, -140, 52, -152);
    g.bezierCurveTo(80, -156, 100, -170 + w2 * 9, 122 + w2 * 12, -188 + w * 9);
    g.bezierCurveTo(78, -178, 55, -196, 33, -198);
  });
  g.strokeStyle = c.shine; g.lineWidth = 3;
  g.beginPath(); g.arc(-2, -186, 25, Math.PI * 1.1, Math.PI * 1.55); g.stroke();
  g.strokeStyle = c.ribbon; g.lineWidth = 6;
  g.beginPath(); g.moveTo(14, -212); g.quadraticCurveTo(46, -224 + w * 7, 72 + w * 10, -208 + w2 * 8); g.stroke();
  circle(g, 16, -211, 7, c.ribbon);
  g.restore();
}
function hill(g, y, amp, color, phase) {
  fill(g, color, () => {
    g.moveTo(0, H);
    for (let x = 0; x <= W; x += 40) g.lineTo(x, y + Math.sin(x / 260 + phase) * amp);
    g.lineTo(W, H);
  });
}
function drift(seed, n) { const r = rng(seed); return Array.from({ length: n }, () => [r() * W, r() * H, r(), r()]); }
const wrap = (v, m) => ((v % m) + m) % m;

const stars = drift(7, 260), petals = drift(19, 90), drops = drift(31, 150), beads = drift(41, 110), motes = drift(53, 40);
const bursts = drift(23, 6), embers = drift(67, 34), pollen = drift(71, 46);

const SCENES = {
  starfall: {
    still(g) {
      g.fillStyle = grad(g, 0, 0, 0, H, [[0, '#070b24'], [.5, '#1d2560'], [.8, '#5b4a9a'], [1, '#c98bb4']]);
      g.fillRect(0, 0, W, H);
      g.save(); g.translate(800, 270); g.rotate(-.45); g.scale(1, .22); glow(g, 0, 0, 900, 'rgba(150,170,255,.28)'); g.restore();
      glow(g, 1260, 170, 220, 'rgba(210,225,255,.45)'); circle(g, 1260, 170, 58, '#f4f6ff');
      circle(g, 1240, 155, 11, '#dde2fb'); circle(g, 1282, 188, 16, '#dde2fb');
      cloud(g, 260, 640, 1.5, '#453c80', '#62549a', 3); cloud(g, 1380, 690, 1.2, '#453c80', '#62549a', 9);
      hill(g, 720, 40, '#27265a', 1); hill(g, 775, 30, '#171a42', 3);
    },
    move(g, t) {
      for (const [x, y, a, b] of stars) {
        g.globalAlpha = .35 + .65 * Math.abs(Math.sin(t * (.4 + a) + b * 9));
        circle(g, x, y * .7, .6 + a * a * 2, '#fff');
      }
      g.globalAlpha = 1;
      for (let i = 0; i < 3; i++) {
        const p = wrap(t * .28 + i * .41, 1.6);
        if (p > 1) continue;
        const x = 1500 - i * 330 - p * 560, y = 40 + i * 70 + p * 300;
        g.strokeStyle = grad(g, x, y, x + 150, y - 80, [[0, 'rgba(255,255,255,' + Math.sin(p * Math.PI) + ')'], [1, 'rgba(160,190,255,0)']]);
        g.lineWidth = 3; g.beginPath(); g.moveTo(x, y); g.lineTo(x + 150, y - 80); g.stroke();
      }
      fill(g, '#0b0d26', () => { g.moveTo(560, H); g.quadraticCurveTo(1100, 610, W, 800); g.lineTo(W, H); });
      g.strokeStyle = '#0b0d26'; g.lineWidth = 3;
      for (let x = 780; x < 1580; x += 13) {
        const u = (x - 560) / 1040, y = (1 - u) * (1 - u) * H + 2 * u * (1 - u) * 610 + u * u * 800;
        g.beginPath(); g.moveTo(x, y + 8); g.quadraticCurveTo(x + 4, y - 8, x + 10 + Math.sin(t * 2 + x) * 5, y - 14 - x % 9); g.stroke();
      }
      girl(g, 1120, 737, 1.05, t, { body: '#1c1d4a', top: '#c9d2ff', hair: '#0d0c2a', shine: '#8ea2ff', ribbon: '#ff8fb8' });
    }
  },
  sakura: {
    still(g) {
      g.fillStyle = grad(g, 0, 0, 0, H, [[0, '#5a4f9c'], [.45, '#d97f9f'], [.75, '#ffc29a'], [1, '#ffe2b8']]);
      g.fillRect(0, 0, W, H);
      glow(g, 620, 600, 420, 'rgba(255,240,200,.8)'); circle(g, 620, 620, 90, '#fff1cf');
      cloud(g, 350, 330, 1.3, '#c9759f', '#f2a5ae', 4); cloud(g, 1050, 230, .9, '#b36d9e', '#e394ab', 8); cloud(g, 900, 560, 1.6, '#e89b9c', '#ffc6a8', 12);
      hill(g, 700, 26, '#9a5c86', 2); hill(g, 760, 18, '#6d416e', 4);
      const r = rng(5);
      for (let i = 0; i < 26; i++) {          // distant town
        const x = i * 64 + r() * 20, hh = 30 + r() * 70;
        g.fillStyle = '#5a355f'; g.fillRect(x, 800 - hh, 54, hh);
        g.fillStyle = '#ffd98a'; if (r() > .35) g.fillRect(x + 12, 812 - hh, 9, 11);
      }
      hill(g, 815, 10, '#3d2447', 1);
      g.strokeStyle = '#3a1f38'; g.lineCap = 'round';
      const branch = (x, y, a, len, width) => {
        if (width < 3) return;
        const x2 = x + Math.cos(a) * len, y2 = y + Math.sin(a) * len;
        g.lineWidth = width; g.beginPath(); g.moveTo(x, y); g.quadraticCurveTo((x + x2) / 2 + 10, (y + y2) / 2 - 14, x2, y2); g.stroke();
        branch(x2, y2, a - .5 - r() * .3, len * .74, width * .62);
        branch(x2, y2, a + .35 + r() * .3, len * .78, width * .68);
        if (width < 22) for (let i = 0; i < 26; i++)
          circle(g, x2 + (r() - .5) * 130, y2 + (r() - .5) * 90, 7 + r() * 13, ['#ffd3e2', '#ffb3cd', '#f890b6', '#ffe8f0'][i % 4]);
      };
      branch(1500, 930, -1.62, 250, 62);
    },
    move(g, t) {
      girl(g, 430, 862, 1.25, t, { body: '#33233f', top: '#fff0ea', hair: '#2a1730', shine: '#c47a9a', ribbon: '#e8466f' });
      for (const [x, y, a, b] of petals) {
        const px = wrap(x - t * (40 + a * 80) + Math.sin(t + b * 7) * 30, W + 40) - 20;
        const py = wrap(y + t * (25 + b * 50), H + 40) - 20;
        g.save(); g.translate(px, py); g.rotate(t * (a - .5) * 4 + b * 6); g.scale(1, .45 + .4 * Math.abs(Math.sin(t * 2 + a * 9)));
        circle(g, 0, 0, 5 + a * 6, b > .5 ? '#ffd9e6' : '#ff9fc0'); g.restore();
      }
    }
  },
  rain: {
    still(g) {
      g.fillStyle = grad(g, 0, 0, 0, H, [[0, '#0a1a2c'], [.6, '#1f4560'], [1, '#3b6b7a']]);
      g.fillRect(0, 0, W, H);
      const r = rng(11);
      for (const [top, tint, lit] of [[300, '#173049', .25], [430, '#0f2236', .4], [580, '#091524', .3]]) {
        for (let x = -40; x < W; x += 90 + r() * 60) {
          const h = top + r() * 190;
          g.fillStyle = tint; g.fillRect(x, h, 80 + r() * 50, H - h);
          for (let wy = h + 16; wy < H - 140; wy += 26) for (let wx = x + 10; wx < x + 70; wx += 19)
            if (r() < lit) { g.fillStyle = r() > .2 ? '#ffd48a' : '#7ef0ff'; g.globalAlpha = .35 + r() * .5; g.fillRect(wx, wy, 8, 12); g.globalAlpha = 1; }
        }
      }
      [[240, 620, '#ff5fa8'], [520, 690, '#53e0ff'], [1240, 560, '#ff9d4d'], [1450, 700, '#b57bff'], [860, 720, '#ffd36a']]
        .forEach(([x, y, c]) => glow(g, x, y, 170, c + '66'));
    },
    move(g, t) {
      g.strokeStyle = 'rgba(190,225,255,.38)'; g.lineWidth = 1.5;
      g.beginPath();
      for (const [x, y, a] of drops) {
        const px = wrap(x - t * 90, W), py = wrap(y + t * (700 + a * 500), H + 60) - 40;
        g.moveTo(px, py); g.lineTo(px - 5, py + 26 + a * 20);
      }
      g.stroke();
      for (const [x, y, a, b] of beads) {   // drops resting on the glass
        const py = a > .85 ? wrap(y + t * 30 * b, H) : y;
        circle(g, x, py, 2 + a * 4, 'rgba(200,235,255,.22)'); circle(g, x - 1, py - 1, 1 + a, 'rgba(255,255,255,.7)');
      }
      g.fillStyle = '#05080f';
      g.fillRect(0, 812, W, 88); g.fillRect(0, 0, W, 22); g.fillRect(790, 0, 20, 820); g.fillRect(0, 0, 22, H); g.fillRect(W - 22, 0, 22, H);
      girl(g, 1130, 812, 1.3, t * .25, { body: '#090d19', top: '#10182a', hair: '#04060d', shine: '#4fb8d8', ribbon: '#ff5fa8' }, true);
      const tail = Math.sin(t * 1.4) * 26;  // cat on the sill
      g.strokeStyle = '#04060d'; g.lineWidth = 14; g.lineCap = 'round';
      g.beginPath(); g.moveTo(1346, 806); g.quadraticCurveTo(1420, 815, 1408 + tail, 868); g.stroke();
      fill(g, '#04060d', () => { g.ellipse(1320, 778, 36, 40, 0, 0, TAU); });
      circle(g, 1304, 728, 25, '#04060d');
      fill(g, '#04060d', () => { g.moveTo(1282, 718); g.lineTo(1286, 686); g.lineTo(1304, 706); g.lineTo(1322, 686); g.lineTo(1328, 720); });
      glow(g, 130, 800, 260, 'rgba(255,190,110,.30)');
    }
  },
  sea: {
    still(g) {
      g.fillStyle = grad(g, 0, 0, 0, 600, [[0, '#1c62c9'], [.6, '#5fb4f0'], [1, '#d8f4ff']]);
      g.fillRect(0, 0, W, 600);
      glow(g, 190, 120, 260, 'rgba(255,255,235,.9)'); circle(g, 190, 120, 46, '#fffef0');
      cloud(g, 1120, 500, 2.6, '#b9d9f6', '#ffffff', 6); cloud(g, 1250, 350, 1.5, '#cfe6fb', '#ffffff', 2);
      cloud(g, 930, 540, 1.6, '#a9cdf0', '#eef8ff', 13); cloud(g, 320, 545, 1.2, '#b9d9f6', '#ffffff', 21);
      g.fillStyle = grad(g, 0, 580, 0, H, [[0, '#8fdcef'], [.25, '#2a9bd0'], [1, '#0b4c86']]);
      g.fillRect(0, 580, W, H - 580);
      fill(g, '#3d7f6a', () => { g.moveTo(0, 582); g.quadraticCurveTo(170, 500, 420, 582); });
    },
    move(g, t) {
      const r = rng(3);
      g.strokeStyle = '#eafcff'; g.lineCap = 'round';
      for (let i = 0; i < 130; i++) {
        const y = 590 + r() * r() * 300, len = 10 + (y - 580) * .25;
        g.globalAlpha = Math.max(0, Math.sin(t * (1 + r()) + r() * 9)) * .7; g.lineWidth = 1 + (y - 580) / 130;
        const x = wrap(r() * W + t * 12, W);
        g.beginPath(); g.moveTo(x, y); g.lineTo(x + len, y); g.stroke();
      }
      g.globalAlpha = 1;
      fill(g, '#6b4a3a', () => { g.moveTo(820, H); g.lineTo(1040, 735); g.lineTo(1190, 735); g.lineTo(1290, H); });
      g.strokeStyle = '#4c3129'; g.lineWidth = 4;
      for (let y = 750; y < H; y += 26) { g.beginPath(); g.moveTo(1040 - (y - 735) * 1.33, y); g.lineTo(1190 + (y - 735) * .606, y); g.stroke(); }
      girl(g, 1110, 768, 1.05, t, { body: '#23457c', top: '#ffffff', hair: '#2b2038', shine: '#7fa8e8', ribbon: '#ffcf4d' });
      g.strokeStyle = '#ffffff'; g.lineWidth = 4;
      for (const [x, y, a] of [[520, 250, 0], [610, 300, 2], [450, 320, 4]]) {
        const bx = wrap(x + t * 18, W), by = y + Math.sin(t + a) * 12, f = Math.sin(t * 4 + a) * 9;
        g.beginPath(); g.moveTo(bx - 22, by - f); g.quadraticCurveTo(bx - 10, by - 10, bx, by); g.quadraticCurveTo(bx + 10, by - 10, bx + 22, by - f); g.stroke();
      }
      for (const [x, y, a, b] of motes) {
        g.globalAlpha = .2 + .3 * Math.abs(Math.sin(t + b * 9));
        circle(g, wrap(x + t * 8, W), wrap(y - t * (8 + a * 14), H), 1.5 + a * 2.5, '#fff');
      }
      g.globalAlpha = 1;
    }
  },
  festival: {
    still(g) {
      g.fillStyle = grad(g, 0, 0, 0, H, [[0, '#0c1030'], [.55, '#232a5e'], [.85, '#4a3f7d'], [1, '#6e5a8f']]);
      g.fillRect(0, 0, W, H);
      glow(g, 1310, 150, 190, 'rgba(215,225,255,.4)'); circle(g, 1310, 150, 44, '#f2f4ff');
      circle(g, 1296, 140, 8, '#dfe3fa');
      const r = rng(17);
      for (let i = 0; i < 22; i++) {            // distant town
        const x = i * 76 + r() * 18, hh = 40 + r() * 90;
        g.fillStyle = '#1b1f45'; g.fillRect(x, 760 - hh, 60, hh);
        g.fillStyle = '#ffd98a'; if (r() > .4) g.fillRect(x + 14, 772 - hh, 9, 11);
      }
      g.fillStyle = '#8a2f3c';                  // torii gate
      g.fillRect(240, 640, 26, 260); g.fillRect(520, 640, 26, 260);
      g.fillRect(205, 628, 375, 26); g.fillRect(225, 672, 335, 18); g.fillRect(366, 628, 26, 48);
      hill(g, 812, 16, '#141633', 2);
    },
    move(g, t) {
      const quad = (x0, y0, cx, cy, x1, y1, u) => {
        const v = 1 - u;
        return [v * v * x0 + 2 * u * v * cx + u * u * x1, v * v * y0 + 2 * u * v * cy + u * u * y1];
      };
      // lantern strings across the sky
      for (const [x0, y0, x1, y1, sag, n] of [[-20, 210, 820, 150, 130, 9], [780, 160, 1620, 240, 120, 9]]) {
        g.strokeStyle = 'rgba(16,16,38,.85)'; g.lineWidth = 3;
        g.beginPath(); g.moveTo(x0, y0); g.quadraticCurveTo((x0 + x1) / 2, y0 + sag, x1, y1); g.stroke();
        for (let i = 1; i < n; i++) {
          const [lx, ly] = quad(x0, y0, (x0 + x1) / 2, y0 + sag, x1, y1, i / n);
          const fl = .8 + .2 * Math.sin(t * 3 + i * 2.1);
          glow(g, lx, ly + 16, 44 * fl, 'rgba(255,170,90,.35)');
          g.fillStyle = '#ffb45e'; g.beginPath(); g.ellipse(lx, ly + 16, 11, 14, 0, 0, TAU); g.fill();
          g.fillStyle = '#ffd9a0'; g.beginPath(); g.ellipse(lx, ly + 13, 6, 8, 0, 0, TAU); g.fill();
          g.fillStyle = '#5e2c22'; g.fillRect(lx - 5, ly, 10, 5); g.fillRect(lx - 5, ly + 28, 10, 4);
        }
      }
      // fireworks
      const cols = ['#ffd36a', '#ff8fb8', '#8fd3ff', '#c9a6ff', '#a6ffc9'];
      for (const [bx, by, a, b] of bursts) {
        const p = wrap(t * (.3 + a * .18) + b * 2.2, 2.4);
        if (p > 1.5) continue;
        const x = 180 + bx * .78, y = 90 + by * .34, rad = (1 - Math.pow(1 - Math.min(p, 1), 2.2)) * (170 + a * 160);
        const fade = Math.pow(Math.max(0, 1 - p / 1.5), 1.3);
        for (let i = 0; i < 42; i++) {
          const ang = i / 42 * TAU + b * 6;
          const px = x + Math.cos(ang) * rad, py = y + Math.sin(ang) * rad + p * p * 55;
          g.globalAlpha = fade * (.55 + .45 * Math.sin(t * 9 + i));
          circle(g, px, py, 2.6 * (1 - p * .45) + .6, cols[i % cols.length]);
        }
        if (p < .18) { g.globalAlpha = 1 - p / .18; glow(g, x, y, 60, 'rgba(255,240,210,.8)'); }
      }
      g.globalAlpha = 1;
      for (const [x, y, a, b] of embers) {      // rising embers
        g.globalAlpha = .25 + .45 * Math.abs(Math.sin(t * 2 + b * 9));
        circle(g, wrap(x + Math.sin(t * .8 + b * 6) * 26, W), wrap(y - t * (16 + a * 26), H + 30) - 15, 1.4 + a * 2, '#ffb45e');
      }
      g.globalAlpha = 1;
      girl(g, 1090, 852, 1.15, t, { body: '#191b3f', top: '#e8ecff', hair: '#100f2b', shine: '#8ea2ff', ribbon: '#ffb45e' });
    }
  },
  meadow: {
    still(g) {
      g.fillStyle = grad(g, 0, 0, 0, H, [[0, '#2c3e78'], [.4, '#7f6fb0'], [.7, '#e8a87c'], [1, '#ffd9a8']]);
      g.fillRect(0, 0, W, H);
      glow(g, 800, 560, 380, 'rgba(255,230,180,.75)'); circle(g, 800, 560, 62, '#fff4d8');
      hill(g, 470, 90, '#5a5488', 1.3);          // far ridge
      hill(g, 560, 70, '#413c6e', 4.1);          // near ridge
      g.fillStyle = grad(g, 0, 610, 0, 720, [[0, '#a8c8e8'], [1, '#6f9cc8']]);
      g.fillRect(0, 610, W, 110);                 // lake
      g.fillStyle = 'rgba(255,240,200,.5)'; g.fillRect(740, 610, 120, 110); // sun path
      hill(g, 760, 16, '#4a7a52', 2.2);           // meadow
      hill(g, 830, 12, '#39603f', 5);             // front meadow
      const r = rng(29);
      for (let i = 0; i < 90; i++) {              // flowers
        const x = r() * W, y = 770 + r() * 120;
        circle(g, x, y, 2.5 + r() * 2.5, ['#ffd36a', '#ff9fc0', '#e8ecff', '#c9a6ff'][i % 4]);
      }
    },
    move(g, t) {
      cloud(g, wrap(300 + t * 16, W + 500) - 250, 230, 1.25, '#c9b8d8', '#f4e8f0', 31);
      cloud(g, wrap(1100 + t * 11, W + 500) - 250, 340, .9, '#d8c4dc', '#f8eef4', 37);
      g.strokeStyle = 'rgba(255,250,235,.5)'; g.lineCap = 'round';  // lake shimmer
      const r = rng(9);
      for (let i = 0; i < 46; i++) {
        const y = 615 + r() * 100, len = 12 + r() * 30;
        g.globalAlpha = Math.max(0, Math.sin(t * (1.2 + r()) + r() * 9)) * .6; g.lineWidth = 1.4;
        const x = wrap(r() * W + t * 9, W);
        g.beginPath(); g.moveTo(x, y); g.lineTo(x + len, y); g.stroke();
      }
      g.globalAlpha = 1;
      g.strokeStyle = '#3a3450'; g.lineWidth = 3;  // birds
      for (const [x, y, a] of [[420, 260, 0], [520, 300, 2], [350, 330, 4]]) {
        const bx = wrap(x + t * 24, W + 80) - 40, by = y + Math.sin(t * .9 + a) * 14, f = Math.sin(t * 4 + a) * 8;
        g.beginPath(); g.moveTo(bx - 18, by - f); g.quadraticCurveTo(bx - 8, by - 9, bx, by); g.quadraticCurveTo(bx + 8, by - 9, bx + 18, by - f); g.stroke();
      }
      for (const [x, y, a, b] of pollen) {         // warm pollen drifting up
        g.globalAlpha = .25 + .4 * Math.abs(Math.sin(t * 1.4 + b * 9));
        circle(g, wrap(x + t * (10 + a * 16), W), wrap(y - t * (6 + b * 12), H), 1.3 + a * 2.2, '#ffe9b0');
      }
      g.globalAlpha = 1;
    }
  }
};

window.Wallpaper = class {
  constructor(canvas, size) {
    this.size = size;
    this.canvas = canvas; this.g = canvas.getContext('2d');
    this.back = document.createElement('canvas');
    this.name = ''; this.moving = false; this.frame = 0; this.time = 2; this.last = 0; this.key = '';
    if (!size) addEventListener('resize', () => { this.key = ''; if (this.name) this.draw(); });
    document.addEventListener('visibilitychange', () => this.run());
  }
  show(name, moving) { this.name = name; this.moving = moving; this.draw(); this.run(); }
  stop() { this.name = ''; this.moving = false; this.run(); }
  run() {
    cancelAnimationFrame(this.frame); this.frame = 0; this.last = 0;
    if (!this.name || !this.moving || document.hidden) return;
    if (typeof reducedMotion === 'function' && reducedMotion()) { this.draw(); return; }  // one static frame
    const step = ms => {
      this.frame = requestAnimationFrame(step);
      if (this.last && ms - this.last < 32) return;          // about 30 fps
      this.time += this.last ? Math.min(.1, (ms - this.last) / 1000) : 0;
      this.last = ms; this.draw();
    };
    this.frame = requestAnimationFrame(step);
  }
  draw() {
    const scene = SCENES[this.name], c = this.canvas;
    const [w, h] = this.size || [Math.max(1, Math.round(innerWidth)), Math.max(1, Math.round(innerHeight))];
    if (!scene) return;
    const k = Math.max(w / W, h / H);
    const place = g => g.setTransform(k, 0, 0, k, Math.min(0, (w - W * k) * .7), h - H * k);
    const key = this.name + w + 'x' + h;
    if (key !== this.key) {
      this.key = key; c.width = this.back.width = w; c.height = this.back.height = h;
      const b = this.back.getContext('2d'); place(b); scene.still(b);
    }
    this.g.setTransform(1, 0, 0, 1, 0, 0); this.g.drawImage(this.back, 0, 0);
    place(this.g); scene.move(this.g, this.time);
  }
};
})();
