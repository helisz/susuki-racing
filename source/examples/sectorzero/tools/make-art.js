#!/usr/bin/env node
// Draws Sector Zero's pixel art in code and writes it into examples/sectorzero/assets:
//
//   node examples/sectorzero/tools/make-art.js
//
//   assets/sprites/<id>.png + assets/sprites/sprites.json   flat sprites: the marine, the aliens, pickups, shots
//   assets/tiles/lab.png                                    the lab floor and its decals, 16 px tiles
//   assets/objects.json                                     an empty object pack (only the shared assets' objects are used)
//
// Needs only Node (no packages), like tools/make-sprites.js.
const fs = require("fs"), path = require("path"), zlib = require("zlib");

const ROOT = path.join(__dirname, "..");
const OUT = path.join(ROOT, "assets");

// ---------------------------------------------------------------- PNG
const crcTable = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
function crc(buf) { let c = -1; for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; }
function chunk(type, data) {
  const head = Buffer.alloc(8); head.writeUInt32BE(data.length, 0); head.write(type, 4, "ascii");
  const tail = Buffer.alloc(4); tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
}
function writePng(out, rgba, w, h) {
  const raw = Buffer.alloc(h * (w * 4 + 1));
  for (let y = 0; y < h; y++) Buffer.from(rgba.buffer, rgba.byteOffset + y * w * 4, w * 4).copy(raw, y * (w * 4 + 1) + 1);
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 6;
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]));
}

// ---------------------------------------------------------------- pixels
const PI = Math.PI, TAU = PI * 2;
const LIGHT = (() => { const x = -0.6, y = -0.8, l = Math.hypot(x, y); return [x / l, y / l]; })();
function hash(x, y) {
  let h = (Math.imul(x | 0, 0x9E3779B1) ^ Math.imul(y | 0, 0x85EBCA77)) >>> 0;
  h ^= h >>> 15; h = Math.imul(h, 0x2C1B3C6D) >>> 0; h ^= h >>> 12; h = Math.imul(h, 0x297A2D39) >>> 0; h ^= h >>> 15;
  return (h & 0xFFFF) / 65535;
}
const nudge = (c, n) => [Math.max(0, Math.min(255, c[0] + n)), Math.max(0, Math.min(255, c[1] + n)), Math.max(0, Math.min(255, c[2] + n)), c[3] === undefined ? 255 : c[3]];

function newCell(w, h) { return new Uint8ClampedArray(w * h * 4); }
function setPx(buf, w, x, y, c, a) {
  if (x < 0 || y < 0 || x >= w || y >= Math.floor(buf.length / (w * 4))) return;
  const i = (y * w + x) * 4;
  buf[i] = Math.max(0, Math.min(255, c[0])); buf[i + 1] = Math.max(0, Math.min(255, c[1])); buf[i + 2] = Math.max(0, Math.min(255, c[2]));
  buf[i + 3] = a === undefined ? (c[3] === undefined ? 255 : c[3]) : a;
}
function cellFrom(buf, cw, ch, fn) {
  for (let y = 0; y < ch; y++) for (let x = 0; x < cw; x++) { const c = fn(x, y); if (c) setPx(buf, cw, x, y, c); }
}

// An ellipse lit from the upper left of the *screen*, so a rotated creature keeps one light direction.
function ell(lx, ly, cx, cy, rx, ry, pal, ca, sa, seed = 0) {
  const ux = (lx - cx) / rx, uy = (ly - cy) / ry, q = ux * ux + uy * uy;
  if (q >= 1) return null;
  let nx = ux / rx, ny = uy / ry; const nl = Math.hypot(nx, ny) || 1; nx /= nl; ny /= nl;
  const wnx = nx * ca - ny * sa, wny = nx * sa + ny * ca;
  const lit = wnx * LIGHT[0] + wny * LIGHT[1];
  let t = lit > 0.58 ? 0 : lit > 0.1 ? 1 : lit > -0.48 ? 2 : 3;
  if (q > 0.86 && t < 3) t = Math.min(3, t + 1);
  const c = pal[Math.min(t, pal.length - 1)];
  return nudge(c, (hash(Math.round(lx * 3), Math.round(ly * 3) + seed * 31) - 0.5) * 9);
}
function seg(lx, ly, ax, ay, bx, by, r, col, col2) {
  const vx = bx - ax, vy = by - ay, l2 = vx * vx + vy * vy || 1;
  let t = ((lx - ax) * vx + (ly - ay) * vy) / l2; t = Math.max(0, Math.min(1, t));
  const dx = lx - (ax + vx * t), dy = ly - (ay + vy * t);
  if (dx * dx + dy * dy > r * r) return null;
  return col2 && (dx + dy) > 0 ? col2 : col;
}
function dot(lx, ly, cx, cy, r, col) { const dx = lx - cx, dy = ly - cy; return dx * dx + dy * dy <= r * r ? col : null; }
function box(lx, ly, x0, y0, x1, y1, col, leftCol) {
  if (lx < x0 || lx > x1 || ly < y0 || ly > y1) return null;
  if (leftCol && lx < x0 + 1.2) return leftCol;
  return col;
}

// Outlines a cell in `outline` and returns it. `filled` is a cw x ch mask of what the figure covered.
function outlinePass(buf, cw, ch, filled, outline) {
  if (!outline) return;
  const edge = [];
  for (let y = 0; y < ch; y++) for (let x = 0; x < cw; x++) {
    if (filled[y * cw + x]) continue;
    const near = (x > 0 && filled[y * cw + x - 1]) || (x < cw - 1 && filled[y * cw + x + 1]) || (y > 0 && filled[(y - 1) * cw + x]) || (y < ch - 1 && filled[(y + 1) * cw + x]);
    if (near) edge.push([x, y]);
  }
  for (const [x, y] of edge) setPx(buf, cw, x, y, outline);
}
// Draws a figure that faces local +y (down) turned to direction d, by sampling the local shape at every screen px.
function rotatedCell(cw, ch, pivot, d, shade, outline, seed = 0) {
  const buf = newCell(cw, ch), filled = new Uint8Array(cw * ch);
  const a = d * PI / 4, ca = Math.cos(a), sa = Math.sin(a);
  for (let y = 0; y < ch; y++) for (let x = 0; x < cw; x++) {
    const wx = x + 0.5 - pivot[0], wy = y + 0.5 - pivot[1];
    const lx = wx * ca + wy * sa, ly = -wx * sa + wy * ca;
    const c = shade(lx, ly, ca, sa, seed);
    if (c) { setPx(buf, cw, x, y, c); filled[y * cw + x] = 1; }
  }
  outlinePass(buf, cw, ch, filled, outline);
  return buf;
}

// ---------------------------------------------------------------- sheet writer
const sheets = [];
function addSheet(spec) {
  const { id, frameW, frameH, pivot, height = 0, additive = false, glow = false, shadow = 0, anims, outline = null } = spec;
  const names = Object.keys(anims);
  const cols = Math.max(...names.map(n => anims[n].frames));
  let rows = 0;
  for (const n of names) { anims[n].row = rows; rows += anims[n].dirs; }
  const w = cols * frameW, h = rows * frameH, buf = newCell(w, h), meta = {};
  for (const name of names) {
    const an = anims[name];
    meta[name] = { row: an.row, dirs: an.dirs, frames: an.frames, fps: an.fps, loop: !!an.loop };
    for (let d = 0; d < an.dirs; d++) for (let f = 0; f < an.frames; f++) {
      const cell = an.draw(d, f, an.frames);
      if (cell) {
        for (let y = 0; y < frameH; y++) for (let x = 0; x < frameW; x++) {
          const i = (y * frameW + x) * 4, j = (((an.row + d) * frameH + y) * w + f * frameW + x) * 4;
          buf[j] = cell[i]; buf[j + 1] = cell[i + 1]; buf[j + 2] = cell[i + 2]; buf[j + 3] = cell[i + 3];
        }
      }
    }
  }
  writePng(path.join(OUT, "sprites", `${id}.png`), buf, w, h);
  const entry = { id, file: `sprites/${id}.png`, frameW, frameH, pivot, height, additive, glow, anims: meta };
  if (shadow > 0) entry.shadow = shadow;
  sheets.push(entry);
}
// A single-picture sheet (pickups, props, shots): fn(x, y) gives a colour or nothing, in a grid of `frames` cells.
function stillSheet(id, frameW, frameH, opts, frames, fn) {
  addSheet({ id, frameW, frameH, ...opts, anims: { play: { dirs: 1, frames, fps: opts.fps || 8, loop: !!opts.loop, draw: (_, f) => {
    const buf = newCell(frameW, frameH), filled = new Uint8Array(frameW * frameH);
    for (let y = 0; y < frameH; y++) for (let x = 0; x < frameW; x++) {
      const c = fn(x, y, f); if (c) { setPx(buf, frameW, x, y, c); filled[y * frameW + x] = 1; }
    }
    if (opts.outline) outlinePass(buf, frameW, frameH, filled, opts.outline);
    return buf;
  } } } });
}

// ---------------------------------------------------------------- palettes
const OUTLINE = [8, 10, 16];
const ARMOR = [[190, 214, 236], [116, 146, 180], [62, 84, 114], [34, 46, 66]];
const ARMOR_DARK = [[120, 148, 178], [70, 92, 120], [40, 54, 76], [22, 30, 46]];
const GUN = [[196, 204, 214], [116, 126, 140], [62, 68, 82], [34, 38, 48]];
const CYAN = [104, 236, 255];
const GREEN = [[176, 236, 96], [84, 164, 72], [40, 102, 50], [18, 42, 28]];
const GREEN_DARK = [[118, 184, 96], [56, 116, 66], [28, 70, 46], [14, 32, 28]];
const TEAL = [[172, 236, 172], [72, 152, 122], [34, 88, 78], [16, 40, 40]];
const ACID = [[240, 255, 200], [168, 248, 108], [86, 184, 76], [38, 92, 54]];
const RED = [[224, 110, 84], [146, 46, 46], [82, 26, 34], [38, 14, 22]];
const ORANGE = [[255, 240, 160], [255, 156, 60], [214, 78, 38], [112, 30, 24]];
const FLESH = [[230, 130, 150], [158, 66, 100], [94, 36, 72], [46, 18, 42]];
const BRASS = [[255, 226, 130], [204, 160, 70], [132, 96, 42], [76, 52, 26]];
const STEEL = [[180, 194, 210], [108, 122, 140], [62, 74, 92], [34, 42, 56]];

// ---------------------------------------------------------------- the marine
function playerCell(d, frame, anim) {
  const cw = 32, ch = 32, pivot = [16, 20];
  const ph = anim === "run" ? frame / 6 * TAU : 0;
  const bob = anim === "run" ? -0.45 * Math.abs(Math.sin(ph)) : (frame === 1 ? -0.35 : 0);
  const step = Math.sin(ph) * 2.3;
  const shade = (lx, ly, ca, sa) => {
    let c = null;
    // boots
    c = ell(lx, ly, -2.9, 2.0 + step, 2.1, 2.8, [[70, 82, 102], [44, 54, 72], [26, 34, 48], [16, 22, 32]], ca, sa, 1) || c;
    c = ell(lx, ly, 2.9, 2.0 - step, 2.1, 2.8, [[70, 82, 102], [44, 54, 72], [26, 34, 48], [16, 22, 32]], ca, sa, 2) || c;
    // backpack
    c = ell(lx, ly, 0, -5.8 + bob, 4.3, 3.6, ARMOR_DARK, ca, sa, 3) || c;
    c = box(lx, ly, -1.0, -8.8 + bob, 1.0, -6.8 + bob, [150, 190, 220]) || c;
    // torso and shoulder pads
    c = ell(lx, ly, 0, -2.4 + bob, 5.1, 5.3, ARMOR, ca, sa, 4) || c;
    c = ell(lx, ly, -5.3, -1.2 + bob, 2.7, 3.0, ARMOR_DARK, ca, sa, 5) || c;
    c = ell(lx, ly, 5.3, -1.2 + bob, 2.7, 3.0, ARMOR_DARK, ca, sa, 6) || c;
    // chest lamp
    c = dot(lx, ly, 0, -3.2 + bob, 1.1, [110, 230, 255]) || c;
    // arms and gloves holding the gun
    c = ell(lx, ly, -2.2, 1.6 + bob, 1.9, 2.4, ARMOR_DARK, ca, sa, 7) || c;
    c = ell(lx, ly, 2.2, 1.6 + bob, 1.9, 2.4, ARMOR_DARK, ca, sa, 8) || c;
    // rifle, pointing forward
    c = box(lx, ly, -1.1, 1.8 + bob, 1.1, 11.6 + bob, GUN[1], GUN[0]) || c;
    c = box(lx, ly, -1.6, 7.0 + bob, 1.6, 9.2 + bob, GUN[2], GUN[1]) || c;
    c = box(lx, ly, -1.1, 11.6 + bob, 1.1, 13.0 + bob, GUN[3], GUN[2]) || c;
    c = dot(lx, ly, 0, 10.4 + bob, 0.8, [255, 240, 190]) || c;
    // helmet and visor
    c = ell(lx, ly, 0, 0.6 + bob, 3.7, 3.7, ARMOR, ca, sa, 9) || c;
    c = ell(lx, ly, 0, 2.3 + bob, 2.7, 1.4, [[190, 250, 255], CYAN, [58, 150, 186], [26, 66, 92]], ca, sa, 10) || c;
    c = dot(lx, ly, -1.5, 2.4 + bob, 0.8, [236, 255, 255]) || c;
    return c;
  };
  return rotatedCell(cw, ch, pivot, d, shade, OUTLINE);
}

// ---------------------------------------------------------------- the aliens
function runnerCell(d, frame) {
  const cw = 24, ch = 24, pivot = [12, 15], ph = frame / 4 * TAU;
  const shade = (lx, ly, ca, sa) => {
    let c = null;
    for (let k = 0; k < 3; k++) {
      const ly0 = -3.2 + k * 3.1, sw = Math.sin(ph + k * 2.1) * 1.6;
      c = seg(lx, ly, -3.2, ly0, -8.2, ly0 + sw, 1.05, [54, 112, 62], [30, 64, 42]) || c;
      c = seg(lx, ly, 3.2, ly0, 8.2, ly0 - sw, 1.05, [54, 112, 62], [30, 64, 42]) || c;
    }
    // mandibles
    c = seg(lx, ly, -1.8, 5.4, -3.8, 8.6, 0.9, [170, 226, 120], [108, 160, 84]) || c;
    c = seg(lx, ly, 1.8, 5.4, 3.8, 8.6, 0.9, [170, 226, 120], [108, 160, 84]) || c;
    // tail spike
    c = ell(lx, ly, 0, -5.8, 1.7, 2.8, GREEN_DARK, ca, sa, 2) || c;
    // body and head
    c = ell(lx, ly, 0, 0.2, 4.5, 6.0, GREEN, ca, sa, 3) || c;
    c = ell(lx, ly, 0, 3.5, 3.5, 3.1, GREEN, ca, sa, 4) || c;
    // glowing eyes
    c = dot(lx, ly, -1.6, 5.1, 1.15, [244, 255, 160]) || c;
    c = dot(lx, ly, 1.6, 5.1, 1.15, [244, 255, 160]) || c;
    return c;
  };
  return rotatedCell(cw, ch, pivot, d, shade, [10, 26, 18]);
}

function spitterCell(d, frame) {
  const cw = 32, ch = 32, pivot = [16, 20], ph = frame / 4 * TAU;
  const pulse = 0.6 + 0.5 * Math.sin(ph);
  const shade = (lx, ly, ca, sa) => {
    let c = null;
    for (let k = 0; k < 2; k++) {
      const ly0 = -1.5 + k * 4.0, sw = Math.sin(ph + k * PI) * 1.4;
      c = seg(lx, ly, -4.6, ly0, -9.6, ly0 + sw, 1.1, [48, 104, 84], [26, 58, 52]) || c;
      c = seg(lx, ly, 4.6, ly0, 9.6, ly0 - sw, 1.1, [48, 104, 84], [26, 58, 52]) || c;
    }
    c = ell(lx, ly, 0, -4.2, 4.3 + pulse * 0.35, 4.5 + pulse * 0.35, ACID, ca, sa, 5) || c;
    c = ell(lx, ly, 0, 0.2, 6.2, 7.0, TEAL, ca, sa, 6) || c;
    c = ell(lx, ly, 0, 5.0, 3.4, 2.9, TEAL, ca, sa, 7) || c;
    c = dot(lx, ly, -1.5, 6.1, 1.1, [230, 255, 170]) || c;
    c = dot(lx, ly, 1.5, 6.1, 1.1, [230, 255, 170]) || c;
    c = dot(lx, ly, 0, -4.4, 1.8 + pulse * 0.4, [236, 255, 200]) || c;
    return c;
  };
  return rotatedCell(cw, ch, pivot, d, shade, [10, 22, 22]);
}

function bruteCell(d, frame) {
  const cw = 48, ch = 48, pivot = [24, 30], ph = frame / 4 * TAU;
  const shade = (lx, ly, ca, sa) => {
    let c = null;
    for (let k = 0; k < 3; k++) {
      const ly0 = -7.5 + k * 7.0, sw = Math.sin(ph + k * 2.0) * 2.6;
      c = seg(lx, ly, -9.0, ly0, -17.5, ly0 + sw, 2.1, [70, 30, 36], [42, 18, 24]) || c;
      c = seg(lx, ly, 9.0, ly0, 17.5, ly0 - sw, 2.1, [70, 30, 36], [42, 18, 24]) || c;
    }
    // back plates
    for (const [px, py, r] of [[0, -12.5, 4.0], [-7, -10, 3.4], [7, -10, 3.4]]) {
      c = ell(lx, ly, px, py, r, r * 1.15, [[190, 80, 64], [120, 38, 40], [70, 24, 30], [34, 14, 20]], ca, sa, 2 + px) || c;
    }
    // body
    c = ell(lx, ly, 0, 0, 12.6, 14.2, RED, ca, sa, 3) || c;
    // shoulder plates
    c = ell(lx, ly, -10.2, 0.6, 5.4, 7.2, [[190, 80, 64], [120, 38, 40], [70, 24, 30], [34, 14, 20]], ca, sa, 4) || c;
    c = ell(lx, ly, 10.2, 0.6, 5.4, 7.2, [[190, 80, 64], [120, 38, 40], [70, 24, 30], [34, 14, 20]], ca, sa, 5) || c;
    // cracks
    const q = Math.hypot(lx / 9.5, (ly - 1) / 11);
    if (q < 0.92 && hash(Math.round(lx * 2), Math.round(ly * 2)) > 0.86) c = [255, 136, 72, 255];
    // head
    c = ell(lx, ly, 0, 8.6, 5.8, 5.2, RED, ca, sa, 6) || c;
    // mandibles
    c = ell(lx, ly, -5.6, 13.6, 2.3, 4.6, [[220, 170, 130], [160, 104, 80], [98, 58, 52], [52, 28, 30]], ca, sa, 7) || c;
    c = ell(lx, ly, 5.6, 13.6, 2.3, 4.6, [[220, 170, 130], [160, 104, 80], [98, 58, 52], [52, 28, 30]], ca, sa, 8) || c;
    for (const ex of [-3.4, -1.2, 1.2, 3.4]) {
      c = dot(lx, ly, ex, ex < 0 ? 9.2 : 9.2, 1.05, [255, 214, 120]) || c;
    }
    return c;
  };
  return rotatedCell(cw, ch, pivot, d, shade, [16, 6, 10]);
}

function kamikazeCell(d, frame) {
  const cw = 24, ch = 24, pivot = [12, 15], ph = frame / 4 * TAU;
  const r = 6.3 + 0.5 * Math.sin(ph);
  const shade = (lx, ly, ca, sa) => {
    let c = null;
    for (let k = 0; k < 8; k++) {
      const a = k / 8 * TAU + ph * 0.25, sx = Math.cos(a), sy = Math.sin(a);
      c = seg(lx, ly, sx * 4.8, sy * 4.8, sx * 8.4, sy * 8.4, 1.0, [214, 86, 42], [150, 52, 34]) || c;
    }
    c = ell(lx, ly, 0, 0, r, r, ORANGE, ca, sa, 1) || c;
    const cr = 2.6 + 0.7 * Math.sin(ph * 2);
    c = dot(lx, ly, 0, 0, cr, [255, 250, 200]) || c;
    c = dot(lx, ly, -1.4, 1.4, 0.9, [255, 255, 235]) || c;
    return c;
  };
  return rotatedCell(cw, ch, pivot, d, shade, null);
}

function spawnerCell(d, frame) {
  const cw = 48, ch = 48, pivot = [24, 32], ph = frame / 4 * TAU;
  const pulse = 1.4 * Math.sin(ph);
  const buf = newCell(cw, ch), filled = new Uint8Array(cw * ch);
  const shade = (lx, ly, ca, sa) => {
    let c = null;
    // tentacles gripping the floor
    for (const [ax, ay, bx, by] of [[-10, 0, -19, 6], [10, 0, 19, 6], [-8, -6, -16, -10], [8, -6, 16, -10], [-4, 6, -7, 13], [4, 6, 7, 13]]) {
      c = seg(lx, ly, ax, ay, bx, by, 2.3, [118, 46, 86], [64, 26, 54]) || c;
    }
    c = ell(lx, ly, 0, -1.5, 15.0, 13.2, FLESH, ca, sa, 2) || c;
    c = ell(lx, ly, -7.5, -5, 5.2, 4.6, FLESH, ca, sa, 3) || c;
    c = ell(lx, ly, 8.0, -4, 5.4, 4.8, FLESH, ca, sa, 4) || c;
    // the pulsing brood sac
    c = ell(lx, ly, 0, -3.5, 7.4 + pulse * 0.4, 6.8 + pulse * 0.4, ACID, ca, sa, 5) || c;
    c = dot(lx, ly, -1.6, -5.2, 2.4 + pulse * 0.3, [242, 255, 206]) || c;
    c = dot(lx, ly, 2.8, -1.8, 1.5, [214, 255, 150]) || c;
    // a maw at the front
    c = ell(lx, ly, 0, 7.6, 5.6, 3.6, [[60, 20, 40], [34, 12, 28], [20, 8, 18], [10, 4, 10]], ca, sa, 6) || c;
    for (const tx of [-3.6, -1.2, 1.2, 3.6]) c = seg(lx, ly, tx, 6.0, tx, 9.6, 0.9, [232, 224, 190]) || c;
    return c;
  };
  for (let y = 0; y < ch; y++) for (let x = 0; x < cw; x++) {
    const wx = x + 0.5 - pivot[0], wy = y + 0.5 - pivot[1];
    const c = shade(wx, wy, 1, 0);
    if (c) { setPx(buf, cw, x, y, c); filled[y * cw + x] = 1; }
  }
  outlinePass(buf, cw, ch, filled, [22, 8, 20]);
  return buf;
}

// ---------------------------------------------------------------- projectiles, pickups, props
stillSheet("sz-bullet", 12, 12, { pivot: [6, 6], height: 8, additive: true, glow: true, fps: 1 }, 1, (x, y) => {
  const dy = y - 6;
  const core = Math.abs(dy) <= 0.6 && x >= 2 && x <= 11;
  const glow = Math.abs(dy) <= 1.6 && x >= 0 && x <= 11;
  if (core) return [255, 255, 240, 255];
  if (glow) return x > 6 ? [255, 226, 120, 230] : [255, 150, 50, 170];
  return null;
});

stillSheet("sz-rocket", 16, 16, { pivot: [8, 8], height: 8, glow: true, fps: 12, loop: true }, 2, (x, y, f) => {
  const dy = y - 8, flick = f === 0 ? 0 : 1;
  if (x <= 4 - flick && Math.abs(dy) <= Math.max(0.5, (4 - x) * 0.45)) return x < 2 ? [255, 250, 200, 255] : [255, 170, 60, 255];
  if (x >= 6 && x <= 12 && Math.abs(dy) <= 2.0) {
    if (Math.abs(dy) <= 0.6) return [226, 234, 242, 255];
    return x > 9 ? [150, 160, 174, 255] : [104, 116, 134, 255];
  }
  if (x >= 12 && x <= 15 && Math.abs(dy) <= (16 - x) * 0.85) return [244, 94, 62, 255];
  if (x >= 4 && x <= 7 && dy >= 2 && dy <= 4) return [204, 64, 54, 255];
  if (x >= 4 && x <= 7 && dy <= -2 && dy >= -4) return [204, 64, 54, 255];
  return null;
});

stillSheet("sz-acid", 12, 12, { pivot: [6, 6], height: 6, glow: true, fps: 8, loop: true }, 2, (x, y, f) => {
  const dx = x - 5.5, dy = y - 5.5, r = Math.hypot(dx, dy), ph = f * PI;
  if (r <= 4.6) {
    if (r <= 1.7 + (r > 0.8 ? 0.3 * Math.sin(ph + Math.atan2(dy, dx) * 2) : 0)) return [240, 255, 196, 255];
    if (r <= 3.2) return [164 - (dy < 0 ? 40 : 0), 246, 104, 255];
    return [74, 176, 72, 255];
  }
  if (r <= 5.4 && Math.abs(dx) < 1 && dy < -2) return [150, 240, 110, 220];
  return null;
});

stillSheet("sz-muzzle", 24, 24, { pivot: [12, 12], height: 12, additive: true, glow: true, fps: 32, loop: true }, 3, (x, y, f) => {
  const dx = x + 0.5 - 12, dy = y + 0.5 - 12, len = (f + 1) / 3;
  const rx = dx * len, ry = dy * len;
  const d = Math.hypot(rx, ry), ang = Math.atan2(ry, rx);
  const star = ((Math.cos(ang * 2) + 1) * 0.5) * 9 + ((Math.cos(ang - 0.4) + 1) * 0.5) * 3;
  if (d < star * (1 - 0.25 * f)) {
    if (d < 2.4 - f * 0.4) return [255, 255, 240, 255];
    if (d < star * 0.55) return [255, 214, 110, 230];
    return [255, 128, 48, 180];
  }
  return null;
});

stillSheet("sz-ichor", 12, 12, { pivot: [6, 6], height: 6, fps: 14 }, 5, (x, y, f) => {
  const t = (f + 0.5) / 5, r = 1.2 + t * 3.6, dx = x + 0.5 - 6, dy = y + 0.5 - 6;
  const wob = 1 + (hash(x + f * 7, y) - 0.5) * 0.5;
  if (Math.hypot(dx, dy * 0.85) <= r * wob) {
    if (t > 0.75 && hash(x + 3, y + f * 5) < 0.45) return [140, 220, 90, 160];
    return hash(x, y + 4) > 0.6 ? [186, 246, 110, 255] : (dx + dy < 0 ? [120, 210, 84, 255] : [56, 128, 58, 255]);
  }
  return null;
});

stillSheet("sz-glow", 16, 16, { pivot: [8, 8], height: 8, additive: true, glow: true, fps: 1 }, 1, (x, y) => {
  const r = Math.hypot(x + 0.5 - 8, y + 0.5 - 8) / 8;
  if (r >= 1) return null;
  const a = Math.pow(1 - r, 1.6);
  return [255, 255, 255, Math.round(a * 255)];
});

stillSheet("sz-shell", 8, 8, { pivot: [4, 5], height: 2, fps: 1 }, 1, (x, y) => {
  if (y < 3 || y > 4 || x < 1 || x > 6) return null;
  if (x <= 2) return [246, 214, 120];
  if (x === 6) return [120, 88, 40];
  return y === 3 ? [255, 230, 140] : [196, 152, 64];
});

stillSheet("sz-coin", 12, 12, { pivot: [6, 9], height: 5, shadow: 3, fps: 8, loop: true }, 4, (x, y, f) => {
  const dx = x + 0.5 - 6, dy = y + 0.5 - 6;
  const width = [4.4, 3.0, 1.2, 3.0][f];
  if (Math.abs(dx) <= width && Math.abs(dy) <= 4.4 && dx * dx / (width * width) + dy * dy / 19.4 < 1) {
    if (Math.abs(dx) <= width - 1.4 && Math.abs(dy) <= 3.0) return dx < 0 && dy < 0 ? [255, 244, 170] : [236, 194, 70];
    return dx > width - 1.0 ? [156, 110, 34] : [204, 158, 48];
  }
  return null;
});

stillSheet("sz-medkit", 16, 16, { pivot: [8, 12], height: 5, shadow: 5, fps: 4, loop: true }, 2, (x, y, f) => {
  if (x < 2 || x > 13 || y < 3 || y > 12) return null;
  const edge = x === 2 || x === 13 || y === 3 || y === 12;
  if (edge) return y === 3 || x === 2 ? [236, 240, 244] : [128, 136, 144];
  const cx = Math.abs(x - 7.5), cy = Math.abs(y - 7.5);
  const cross = (cx < 1.2 && cy < 4.2) || (cy < 1.2 && cx < 4.2);
  if (cross) return f === 1 ? [255, 110, 110] : [226, 66, 72];
  return f === 1 ? [242, 244, 246] : [212, 218, 224];
});

stillSheet("sz-ammo", 16, 16, { pivot: [8, 12], height: 5, shadow: 5, fps: 4, loop: true }, 2, (x, y, f) => {
  if (x < 2 || x > 13 || y < 4 || y > 12) return null;
  const edge = x === 2 || x === 13 || y === 4 || y === 12;
  if (edge) return y === 4 || x === 2 ? [130, 146, 92] : [66, 78, 48];
  if (y >= 6 && y <= 8 && x >= 4 && x <= 11 && (x % 2 === 0)) return [246, 214, 120];
  if (y >= 4 && y <= 5 && x >= 4 && x <= 11 && x % 2 === 0) return [226, 170, 80];
  if (y === 10 && x >= 4 && x <= 11) return f === 1 ? [190, 152, 70] : [150, 118, 56];
  return f === 1 ? [112, 128, 82] : [96, 112, 72];
});

stillSheet("sz-armor", 16, 16, { pivot: [8, 12], height: 5, shadow: 5, fps: 3, loop: true }, 2, (x, y, f) => {
  if (x < 3 || x > 12 || y < 2 || y > 12) return null;
  const dx = x + 0.5 - 8, dy = y + 0.5 - 7;
  if (Math.abs(dx) > 4.6 - Math.max(0, (dy + 5) * 0.55) || Math.abs(dy) > 5.2) return null;
  if (Math.abs(dx) <= 1.0 && dy < -0.5) return [12, 24, 40]; // neck
  const cx = Math.abs(dx), cy = Math.abs(dy + 0.4);
  if (cy < 1.2 && cx < 3.2) return f === 1 ? [170, 236, 255] : [104, 206, 240];
  return dx < 0 ? [122, 174, 220] : [64, 108, 168];
});

// crates and barrels are drawn upright, as they stand on the floor
stillSheet("sz-crate", 24, 24, { pivot: [12, 20], height: 16, shadow: 9, fps: 1, outline: OUTLINE }, 1, (x, y) => {
  if (x < 3 || x > 20 || y < 5 || y > 19) return null;
  const top = y <= 9;
  if (x === 3 || y === 19 || x === 20) return [30, 38, 48];
  if (top) {
    if (x === 4 || y === 6) return [124, 146, 166];
    if (x === 19 || y === 9) return [64, 82, 98];
    if (Math.abs(x - y) <= 1 || Math.abs(x + y - 24) <= 1) return [180, 152, 92];
    return [86, 106, 124];
  }
  if (x <= 5 || x >= 18) return [44, 58, 72];
  if (y === 14) return [150, 164, 176];
  if (x === 6 || y === 10) return [110, 132, 150];
  if (x >= 10 && x <= 14 && y >= 12 && y <= 16) return (x === 12 || y === 14) ? [226, 190, 80] : [38, 44, 52];
  return [72, 90, 108];
});

stillSheet("sz-barrel", 24, 24, { pivot: [12, 20], height: 20, shadow: 8, fps: 1, outline: OUTLINE }, 1, (x, y) => {
  if (x < 5 || x > 18 || y < 3 || y > 19) return null;
  if (x === 5 || x === 18 || y === 3 || y === 19) return [26, 22, 24];
  if (y <= 5) return x < 11 ? [186, 82, 66] : [120, 46, 42];
  if (y === 8 || y === 15) return [54, 42, 42];
  if (y === 9 || y === 16) return [132, 102, 92];
  if (x === 6) return [228, 120, 88];
  if (x >= 16) return [88, 34, 36];
  if (y >= 11 && y <= 13) return (x + y) % 2 === 0 ? [226, 180, 64] : [40, 36, 36];
  if (x >= 9 && x <= 14 && y >= 6 && y <= 7 && x !== 14) return [236, 226, 196];
  return [158, 62, 52];
});

// ---------------------------------------------------------------- sheets
addSheet({
  id: "sz-player", frameW: 32, frameH: 32, pivot: [16, 20], height: 26, shadow: 8,
  anims: {
    idle: { dirs: 8, frames: 2, fps: 3, loop: true, draw: (d, f) => playerCell(d, f, "idle") },
    run: { dirs: 8, frames: 6, fps: 12, loop: true, draw: (d, f) => playerCell(d, f, "run") },
  },
});
addSheet({
  id: "sz-runner", frameW: 24, frameH: 24, pivot: [12, 15], height: 10, shadow: 4,
  anims: { walk: { dirs: 8, frames: 4, fps: 11, loop: true, draw: (d, f) => runnerCell(d, f) } },
});
addSheet({
  id: "sz-spitter", frameW: 32, frameH: 32, pivot: [16, 20], height: 18, shadow: 6,
  anims: { walk: { dirs: 8, frames: 4, fps: 7, loop: true, draw: (d, f) => spitterCell(d, f) } },
});
addSheet({
  id: "sz-brute", frameW: 48, frameH: 48, pivot: [24, 30], height: 30, shadow: 13,
  anims: { walk: { dirs: 8, frames: 4, fps: 6, loop: true, draw: (d, f) => bruteCell(d, f) } },
});
addSheet({
  id: "sz-kamikaze", frameW: 24, frameH: 24, pivot: [12, 15], height: 12, glow: true,
  anims: { walk: { dirs: 8, frames: 4, fps: 10, loop: true, draw: (d, f) => kamikazeCell(d, f) } },
});
addSheet({
  id: "sz-spawner", frameW: 48, frameH: 48, pivot: [24, 32], height: 26, shadow: 15,
  anims: { idle: { dirs: 1, frames: 4, fps: 5, loop: true, draw: (_, f) => spawnerCell(0, f) } },
});

// ---------------------------------------------------------------- the lab tile sheet
const T = 16, COLS = 8, ROWS = 8, SW = T * COLS, SH = T * ROWS;
const tiles = Buffer.alloc(SW * SH * 4);
function tilePx(n, x, y, c, a) {
  const i = ((Math.floor((n - 1) / COLS) * T + y) * SW + (n - 1) % COLS * T + x) * 4;
  tiles[i] = c[0]; tiles[i + 1] = c[1]; tiles[i + 2] = c[2]; tiles[i + 3] = a === undefined ? (c[3] === undefined ? 255 : c[3]) : a;
}
function tileFill(n, fn) { for (let y = 0; y < T; y++) for (let x = 0; x < T; x++) { const c = fn(x, y); if (c) tilePx(n, x, y, c); } }
function floorBase(a, x, y) {
  const h = hash(x + a * 37 + 5, y + a * 53 + 11);
  let c = a === 0 ? [62, 80, 102] : [72, 90, 112];
  // a 2 x 2 px seam grid and a top-left bevel
  if (x === 0 || y === 0) c = a === 0 ? [104, 126, 152] : [112, 134, 160];
  if (x === 15 || y === 15) c = [32, 42, 58];
  if (x === 15 && y === 15) c = [18, 24, 34];
  if ((x === 2 || x === 13) && (y === 2 || y === 13)) c = [136, 162, 190];
  if (h > 0.92) c = [c[0] + 16, c[1] + 18, c[2] + 22];
  else if (h < 0.06) c = [c[0] - 12, c[1] - 12, c[2] - 12];
  return c;
}
tileFill(1, (x, y) => floorBase(0, x, y));
tileFill(2, (x, y) => floorBase(1, x, y));
// 3: hazard stripe floor
tileFill(3, (x, y) => {
  const band = Math.floor((x + y + 2) / 4) % 2 === 0;
  const wear = hash(x + 7, y + 13);
  if (band) return wear > 0.9 ? [164, 134, 56] : wear > 0.55 ? [226, 184, 68] : [198, 158, 56];
  return wear > 0.8 ? [68, 66, 60] : [40, 40, 44];
});
// 4: vent grate
tileFill(4, (x, y) => {
  if (x < 2 || x > 13 || y < 2 || y > 13) return floorBase(0, x, y);
  if (x === 2 || x === 13 || y === 2 || y === 13) return [112, 134, 160];
  if (y % 3 === 0) return [10, 14, 20];
  return x % 3 === 1 ? [72, 90, 112] : [38, 50, 68];
});
// 5: wall tile
tileFill(5, (x, y) => {
  if (y <= 1) return y === 0 ? [140, 162, 190] : [102, 122, 150];
  if (y >= 13) return y === 15 ? [14, 18, 26] : [26, 34, 50];
  if (x === 0) return [108, 130, 158];
  if (x === 15) return [18, 26, 40];
  if (x === 7 && y > 3 && y < 12) return [42, 54, 72];
  if ((x === 3 || x === 12) && (y === 4 || y === 10)) return [150, 174, 202];
  return hash(x + 3, y + 9) > 0.86 ? [52, 66, 88] : [40, 52, 70];
});

// stains: splat(n, base, colours, variant) — the floor under it stays the same
function splat(n, base, pal) {
  tileFill(n, (x, y) => {
    const seed = n * 19;
    let best = null;
    // a main blotch and a few droplets, different for every variant
    const blobs = [];
    const count = 3 + (n % 2);
    for (let k = 0; k < count; k++) {
      const cx = 3 + hash(seed + k * 3, 1) * 10, cy = 3 + hash(seed + k * 7, 2) * 10;
      const r = k === 0 ? 2.6 + (n % 3) * 0.8 : 0.9 + hash(seed + k, 3) * 1.5;
      blobs.push([cx, cy, r]);
    }
    for (const [cx, cy, r] of blobs) {
      const d = Math.hypot(x + 0.5 - cx, y + 0.5 - cy) + (hash(x + seed, y) - 0.5) * 0.9;
      if (d <= r) { best = d < r * 0.45 ? pal[1] : d < r * 0.8 ? pal[0] : pal[2]; }
    }
    // streaks: a couple of pixels trailing from the main blob
    if (!best && hash(x + seed * 3, y + 40) > 0.955 && hash(x + 1, y + seed) > 0.5) best = pal[2];
    if (!best) return floorBase(base, x, y);
    return best;
  });
}
const BLOOD_GREEN = [[84, 168, 78, 240], [160, 232, 104, 255], [42, 96, 52, 235]];
const BLOOD_RED = [[152, 32, 36, 240], [216, 64, 54, 255], [86, 18, 26, 235]];
const ACID_POOL = [[86, 186, 78, 235], [186, 250, 124, 255], [42, 104, 50, 230]];
const SCORCH = [[16, 14, 16, 210], [46, 40, 36, 150], [8, 8, 10, 235]];
for (let v = 0; v < 4; v++) {
  splat(9 + v, 0, BLOOD_GREEN); splat(13 + v, 1, BLOOD_GREEN);
  splat(17 + v, 0, BLOOD_RED); splat(21 + v, 1, BLOOD_RED);
  splat(25 + v, 0, ACID_POOL); splat(29 + v, 1, ACID_POOL);
  splat(33 + v, 0, SCORCH); splat(37 + v, 1, SCORCH);
}
// 41: floor A with a cable; 42: floor B with a drain
tileFill(41, (x, y) => {
  const on = Math.abs(y - 8 - Math.sin(x * 0.55) * 2.5) < 0.9 && x > 1 && x < 15;
  return on ? [26, 30, 42] : (Math.abs(y - 7 - Math.sin(x * 0.55) * 2.5) < 0.6 && x > 1 && x < 15 ? [106, 92, 72] : floorBase(0, x, y));
});
tileFill(42, (x, y) => {
  if (x >= 5 && x <= 10 && y >= 5 && y <= 10) {
    if (x === 5 || x === 10 || y === 5 || y === 10) return [112, 134, 160];
    return (x + y) % 2 === 0 ? [10, 14, 20] : [58, 74, 94];
  }
  return floorBase(1, x, y);
});
writePng(path.join(OUT, "tiles", "lab.png"), tiles, SW, SH);

// ---------------------------------------------------------------- objects.json (empty pack, shared refs)
const shared = JSON.parse(fs.readFileSync(path.join(ROOT, "..", "..", "assets", "objects.json"), "utf8"));
fs.writeFileSync(path.join(OUT, "objects.json"), JSON.stringify({ refs: shared.refs, background: shared.background, objects: [] }));
fs.writeFileSync(path.join(OUT, "sprites", "sprites.json"), JSON.stringify({ sheets }, null, 1));
console.log(`wrote ${sheets.length} sprite sheets and a ${SW} x ${SH} lab tile sheet into ${OUT}`);
