#!/usr/bin/env node
// Draws the flat animated sprites (characters and combat effects) in code and writes them as sheets the engine loads.
//
//   node tools/make-sprites.js [outDir] [--contact]
//
// Writes into outDir (default: assets):
//   sprites/<id>.png        8-bit RGBA, straight alpha, a grid of frameW x frameH cells
//   sprites/sprites.json    { "sheets": [ { id, file, frameW, frameH, pivot, height, additive, glow, anims } ] }
// With --contact it also writes outDir/contact/*.png: every animation at 4x on a ground colour, for looking at.
//
// Sheet layout: an anim with "dirs": N uses N rows starting at "row", column = frame. Direction 0 faces the viewer
// (down the screen) and directions go clockwise seen from above: 0 down, 1 down-left, 2 left, 3 up-left, 4 up,
// 5 up-right, 6 right, 7 down-right.
//
// Characters are not placed pixel by pixel. Each one is a small 3D figure (ellipsoids and capsules, a pose per
// frame) that is ray-cast for each of the 8 directions with the engine's view (ground squashed by SQUASH, one pixel
// up per unit of height), then given two flat tones and a dark outline. That keeps the directions consistent.
// Needs only Node (no packages).
const fs = require("fs"), path = require("path"), zlib = require("zlib");

const args = process.argv.slice(2);
const CONTACT = args.includes("--contact");
const outDir = args.filter(a => !a.startsWith("--"))[0] || "assets";
const SQUASH = 0.75;                  // the engine's ground squash (src/app.rs SQUASH)
const CELL = 64, PIVOT = [32, 46];    // character cells; a sword at full reach needs more room than 48 px
const OUTLINE = [24, 18, 30];

// ---------------------------------------------------------------- PNG (as in tools/export.js)
const crcTable = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
function crc(buf) { let c = -1; for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; }
function chunk(type, data) {
  const head = Buffer.alloc(8); head.writeUInt32BE(data.length, 0); head.write(type, 4, "ascii");
  const tail = Buffer.alloc(4); tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
}
function writePng(out, rgba, w, h) {
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) Buffer.from(rgba.buffer, rgba.byteOffset + y * w * 4, w * 4).copy(raw, y * (w * 4 + 1) + 1);
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 6;
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]));
}

// ---------------------------------------------------------------- small vector helpers
const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const mul = (a, s) => [a[0] * s, a[1] * s, a[2] * s];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const len = a => Math.hypot(a[0], a[1], a[2]);
const norm = a => { const l = len(a) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };
const mix = (a, b, t) => a + (b - a) * t;
const mix3 = (a, b, t) => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const DEG = Math.PI / 180;
// Figure space is [r, f, z]: r to the figure's right, f the way it faces, z up. Units are pixels.
const yaw = (p, a) => { const c = Math.cos(a), s = Math.sin(a); return [p[0] * c + p[1] * s, -p[0] * s + p[1] * c, p[2]]; };    // + turns towards the right hand
const pitch = (p, a) => { const c = Math.cos(a), s = Math.sin(a); return [p[0], p[1] * c + p[2] * s, -p[1] * s + p[2] * c]; };  // + tips forward
// Blend two key poses: numbers and lists of numbers are mixed, anything else is taken from the nearer key.
function lerpKey(a, b, t) {
  const o = {};
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    const x = a[k] ?? b[k], y = b[k] ?? a[k];
    o[k] = typeof x === "number" ? mix(x, y, t) : Array.isArray(x) ? x.map((v, i) => mix(v, y[i], t)) : t < 0.5 ? x : y;
  }
  return o;
}
function keyAt(keys, t) { t = clamp(t, 0, keys.length - 1); const i = Math.min(Math.floor(t), keys.length - 2); return lerpKey(keys[i], keys[i + 1], t - i); }
// The middle joint of a two-bone limb from a to b, bent towards pole.
function joint(a, b, l1, l2, pole) {
  const ab = sub(b, a), d = clamp(len(ab), 0.01, l1 + l2 - 0.01), n = norm(ab);
  const along = (l1 * l1 - l2 * l2 + d * d) / (2 * d), h = Math.sqrt(Math.max(0, l1 * l1 - along * along));
  const pp = norm(sub(pole, mul(n, dot(pole, n))));
  return add(add(a, mul(n, along)), mul(pp, h));
}

// ---------------------------------------------------------------- the figure
const HIP = 10;
const REST = {
  root: [0, 0, 0],            // moves the hips (and everything above); the feet stay where the pose puts them
  lean: 0, twist: 0,          // upper body: tip forward, turn the shoulders (radians)
  pitch: 0, shift: [0, 0, 0], // whole body about the ground point, then moved (falling over)
  handR: [5, 1.5, 3], handL: [-5, 1.5, 3],     // from the hips, leaning with the body but not twisting
  footR: [2.4, 0, 0], footL: [-2.4, 0, 0],     // on the ground, from the ground point
  sword: [0.4, 0.7, -0.5],    // the way the blade points from the right hand (same space as the hands)
  twoHands: 0,                // 1: the left hand holds the hilt below the right
  head: 0,                    // nod (radians, + down)
};

// Turns a pose into shapes in figure space: prims (solid), lines (sword, scabbard), dots (eyes).
function buildFigure(style, pose) {
  const P = Object.assign({}, REST, pose);
  const S = style, prims = [], lines = [], dots = [];
  const whole = p => add(pitch(p, P.pitch), P.shift);
  const wdir = v => pitch(v, P.pitch);
  const hip = [P.root[0], P.root[1], HIP + P.root[2]];
  const up = p => whole(add(pitch(yaw(p, P.twist), P.lean), hip));     // rides the twisted, leaning upper body
  const udir = v => wdir(pitch(yaw(v, P.twist), P.lean));
  const ln = p => whole(add(pitch(p, P.lean), hip));                     // leans but does not twist (hands)
  const ldir = v => wdir(pitch(v, P.lean));
  const axes = f => [f([1, 0, 0]), f([0, 1, 0]), f([0, 0, 1])];
  const ell = (c, ax, r, col, g) => prims.push({ t: 0, c, ax, r, col, g, br: Math.max(r[0], r[1], r[2]) });
  const cap = (a, b, ra, rb, col, g) => prims.push({ t: 1, a, b, ra, rb, col, g, c: mul(add(a, b), 0.5), br: len(sub(a, b)) / 2 + Math.max(ra, rb) });

  // legs
  for (const side of [1, -1]) {
    const g = side > 0 ? "legR" : "legL";
    const h = whole([hip[0] + side * S.hipW, hip[1], hip[2] - 0.5]);
    const foot = side > 0 ? P.footR : P.footL, ankle = whole(add(foot, [0, 0, 1.3]));
    const knee = joint(h, ankle, 5.2, 5.2, wdir([side * 0.25, 1, 0.15]));
    cap(h, knee, S.thigh, S.knee, "legs", g);
    cap(knee, ankle, S.knee, S.shin, "legs", g);
    ell(whole(add(foot, [0, 0.9, 0.9])), axes(wdir), [1.3, 1.9, 1.0], "foot", g);
  }
  // body
  ell(up([0, 0, 4.9]), axes(udir), [S.torsoW, S.torsoD, 5.7], "body", "torso");
  ell(up([0, 0, 0.9]), axes(udir), [S.torsoW * 0.93, S.torsoD * 1.08, 1.4], "belt", "torso");
  if (S.scarf) ell(up([0, 0.3, 9.6]), axes(udir), [2.9, 2.6, 1.3], "scarf", "torso");
  // head
  const hdir = v => udir(pitch(v, P.head)), headC = up([0, 0.7, 12.3]);
  const hp = v => add(headC, hdir(v));
  ell(headC, axes(hdir), [3.2, 3.2, 3.3], "skin", "head");
  for (const e of [1.3, -1.3]) dots.push({ p: hp([e, 3.1, 0.3]), col: "eye" });
  if (S.hat) {
    const tdir = v => hdir(pitch(v, 0.12));     // worn tipped a little forward
    ell(hp(tdir([0, 0, 2.3])), axes(tdir), [8.3, 8.3, 2.5], "hat", "hat");
    ell(hp(tdir([0, 0, 4.4])), axes(tdir), [1.6, 1.6, 1.2], "hatTop", "hat");
  } else {
    ell(hp([0, -0.9, 0.9]), axes(hdir), [3.4, 3.3, 3.1], "hair", "head");
    ell(hp([0, -0.2, 1.0]), axes(hdir), [3.5, 3.55, 0.85], "band", "head");
    ell(hp([0, -1.2, 4.6]), axes(hdir), [1.3, 1.5, 1.7], "hair", "head");                 // topknot
    for (const e of [0.7, -0.7]) cap(hp([e * 2, -3.4, 0.8]), hp([e * 3.2, -5.6, -1.6]), 0.7, 0.6, "band", "head");   // headband tails
  }
  // sword: in the right hand, or lying where it was dropped
  const sd = norm(P.sword);
  const handR = ln(P.handR), handL = P.twoHands > 0.5 ? ln(add(P.handR, mul(sd, -1.6))) : ln(P.handL);
  // arms
  for (const side of [1, -1]) {
    const g = side > 0 ? "armR" : "armL";
    const sh = up([side * (S.torsoW - 0.4), 0, 8.3]), hand = side > 0 ? handR : handL;
    const reach = sub(hand, sh), d = len(reach), h2 = d > 8.6 ? add(sh, mul(reach, 8.6 / d)) : hand;   // a hand never leaves its arm
    const elbow = joint(sh, h2, 4.4, 4.4, ldir([side * 0.6, -0.7, -1]));
    cap(sh, elbow, S.arm, S.arm, S.sleeve ? "body" : "skin", g);
    cap(elbow, h2, S.arm, S.cuff, S.sleeve ? "body" : "skin", g);
    ell(h2, axes(ldir), [1.35, 1.35, 1.35], "skin", g);
  }
  if (S.saya) lines.push({ a: up([-S.torsoW + 0.4, 2.0, 1.8]), b: up([-S.torsoW - 0.8, -6.5, -0.8]), segs: [[1, "saya"]] });
  if (P.dropped) {
    const a = P.dropped.slice(0, 3), d = norm(P.dropped.slice(3));
    lines.push({ a, b: add(a, mul(d, S.blade + 3)), segs: [[3 / (S.blade + 3), "hilt"], [1, "blade"]], thick: S.thick });
  } else {
    const a = add(handR, mul(ldir(sd), -1.6)), b = add(handR, mul(ldir(sd), S.blade + 1.4));
    lines.push({ a, b, segs: [[2.6 / (S.blade + 3), "hilt"], [3.6 / (S.blade + 3), "guard"], [1, "blade"]], thick: S.thick, sword: true });
  }
  return { prims, lines, dots };
}

// ---------------------------------------------------------------- ray-casting a figure into a cell
const TOCAM = norm([0, 1, SQUASH]);        // points on this line land on one screen pixel
const LIGHT = norm([-0.45, 0.4, 0.8]);     // screen space: from the upper left, a little towards the viewer

function sdf(q, p) {
  if (q.t === 0) {       // ellipsoid (the usual bound: exact on the surface, a little short away from it)
    const v = sub(p, q.c), x = dot(v, q.ax[0]) / q.r[0], y = dot(v, q.ax[1]) / q.r[1], z = dot(v, q.ax[2]) / q.r[2];
    const k0 = Math.hypot(x, y, z), k1 = Math.hypot(x / q.r[0], y / q.r[1], z / q.r[2]);
    return k1 < 1e-6 ? -Math.min(q.r[0], q.r[1], q.r[2]) : k0 * (k0 - 1) / k1;
  }
  const pa = sub(p, q.a), ba = sub(q.b, q.a), h = clamp(dot(pa, ba) / (dot(ba, ba) || 1), 0, 1);     // capsule, radius changing along it
  return len(sub(pa, mul(ba, h))) - mix(q.ra, q.rb, h);
}

// Draws a figure facing direction dir (0..7) into a CELL x CELL RGBA cell. smear: extra sword lines for the frame's blur.
function renderFigure(style, fig, dir, smear) {
  const a = dir * 45 * DEG, fw = [-Math.sin(a), Math.cos(a), 0], rt = [-Math.cos(a), -Math.sin(a), 0];
  const W = p => [p[0] * rt[0] + p[1] * fw[0], p[0] * rt[1] + p[1] * fw[1], p[2]];      // figure space to screen space
  const prims = fig.prims.map(q => q.t === 0 ? { ...q, c: W(q.c), ax: q.ax.map(W) } : { ...q, a: W(q.a), b: W(q.b), c: W(q.c) });
  const N = CELL * CELL, rgba = new Uint8ClampedArray(N * 4), depth = new Float32Array(N).fill(-1e9), group = new Array(N).fill(null), soft = new Uint8Array(N);
  const pal = style.pal;
  for (let py = 0; py < CELL; py++) for (let px = 0; px < CELL; px++) {
    const sx = px + 0.5 - PIVOT[0], sy = py + 0.5 - PIVOT[1];
    const o = add([sx, 0, -sy], mul(TOCAM, 60));
    const near = prims.filter(q => { const v = sub(q.c, o), t = -dot(v, TOCAM); return len(add(v, mul(TOCAM, t))) < q.br + 0.01; });
    if (!near.length) continue;
    let t = 0, hit = null, p = o;
    for (let step = 0; step < 90 && t < 120; step++) {
      p = add(o, mul(TOCAM, -t));
      let d = 1e9, best = null;
      for (const q of near) { const e = sdf(q, p); if (e < d) { d = e; best = q; } }
      if (d < 0.02) { hit = best; break; }
      t += Math.max(d * 0.8, 0.03);
    }
    if (!hit) continue;
    const e = 0.05, n = norm([sdf(hit, add(p, [e, 0, 0])) - sdf(hit, add(p, [-e, 0, 0])), sdf(hit, add(p, [0, e, 0])) - sdf(hit, add(p, [0, -e, 0])),
      sdf(hit, add(p, [0, 0, e])) - sdf(hit, add(p, [0, 0, -e]))]);
    let tone = dot(n, LIGHT) > 0.2 ? 0 : 1;
    if (hit.col === "hat") {      // a straw hat reads by its dark rim, not by shading
      const v = sub(p, hit.c), rr = Math.hypot(dot(v, hit.ax[0]) / hit.r[0], dot(v, hit.ax[1]) / hit.r[1]);
      tone = rr > 0.8 || dot(v, hit.ax[2]) < 0 ? 1 : dot(n, LIGHT) > 0.5 ? 0 : 2;
    }
    const i = py * CELL + px, c = pal[hit.col][tone];
    rgba.set([c[0], c[1], c[2], 255], i * 4); depth[i] = dot(p, TOCAM); group[i] = hit.g;
  }
  // a darker line where one part passes in front of another, so arms and legs read against the body
  const lineAt = [];
  for (let i = 0; i < N; i++) if (group[i]) for (const j of [i - 1, i + 1, i - CELL, i + CELL]) {
    if (j >= 0 && j < N && group[j] && group[j] !== group[i] && depth[j] > depth[i] + 2.2) { lineAt.push(i); break; }
  }
  for (const i of lineAt) for (let k = 0; k < 3; k++) rgba[i * 4 + k] = mix(rgba[i * 4 + k], OUTLINE[k], 0.55);
  // eyes: one pixel each, if nothing is in front
  const toPix = p => [Math.floor(p[0] + PIVOT[0]), Math.floor(p[1] * SQUASH - p[2] + PIVOT[1])];
  for (const d of fig.dots) {
    const p = W(d.p), [x, y] = toPix(p), i = y * CELL + x;
    if (x >= 0 && y >= 0 && x < CELL && y < CELL && group[i] === "head" && dot(p, TOCAM) > depth[i] - 1.2) rgba.set(pal[d.col][0], i * 4);
  }
  // thin things as pixel lines with a depth test, so a blade is never a broken row of dots
  const drawLine = (l, alpha, isSmear) => {
    const A = W(l.a), B = W(l.b), [x0, y0] = toPix(A), [x1, y1] = toPix(B);
    const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0), 1), steep = Math.abs(y1 - y0) > Math.abs(x1 - x0);
    for (let s = 0; s <= n; s++) {
      const u = s / n, x = Math.round(mix(x0, x1, u)), y = Math.round(mix(y0, y1, u)), dp = dot(mix3(A, B, u), TOCAM);
      const col = pal[l.segs.find(g => u <= g[0] + 1e-6)[1]][0];
      for (let w = 0; w < (l.thick || 1); w++) {
        const X = steep ? x + w : x, Y = steep ? y : y - w, i = Y * CELL + X;
        if (X < 0 || Y < 0 || X >= CELL || Y >= CELL || dp < depth[i] - 1) continue;
        if (isSmear) { if (!group[i] && rgba[i * 4 + 3] < alpha) { rgba.set([col[0], col[1], col[2], alpha], i * 4); soft[i] = 1; } }
        else { rgba.set([col[0], col[1], col[2], 255], i * 4); depth[i] = dp; group[i] = "line"; soft[i] = 0; }
      }
    }
  };
  for (const s of smear || []) drawLine(s.line, s.alpha, true);
  for (const l of fig.lines) drawLine(l, 255, false);
  // outline: every empty pixel that touches the figure (the blur is not outlined)
  const edge = [];
  for (let y = 0; y < CELL; y++) for (let x = 0; x < CELL; x++) {
    const i = y * CELL + x; if (group[i]) continue;
    if ((x > 0 && group[i - 1]) || (x < CELL - 1 && group[i + 1]) || (y > 0 && group[i - CELL]) || (y < CELL - 1 && group[i + CELL])) edge.push(i);
  }
  for (const i of edge) rgba.set([OUTLINE[0], OUTLINE[1], OUTLINE[2], 255], i * 4);
  let clipped = false;
  for (let k = 0; k < CELL; k++) if (rgba[k * 4 + 3] || rgba[(N - CELL + k) * 4 + 3] || rgba[k * CELL * 4 + 3] || rgba[(k * CELL + CELL - 1) * 4 + 3]) clipped = true;
  return { rgba, clipped };
}

// ---------------------------------------------------------------- the two characters
const SWORDSMAN = {
  hat: true, scarf: true, saya: true, sleeve: true, blade: 13, thick: 1,
  torsoW: 4.1, torsoD: 2.9, hipW: 2.0, thigh: 2.4, knee: 2.3, shin: 2.5, arm: 1.5, cuff: 1.9,
  pal: {
    hat: [[232, 202, 124], [150, 112, 60], [204, 168, 96]], hatTop: [[176, 138, 74], [140, 104, 56]],
    body: [[62, 92, 162], [38, 56, 110]], belt: [[224, 222, 208], [160, 160, 164]], scarf: [[206, 54, 54], [150, 34, 44]],
    legs: [[52, 52, 74], [32, 32, 50]], foot: [[150, 110, 76], [104, 74, 54]], skin: [[238, 194, 154], [192, 142, 112]],
    hair: [[40, 34, 40], [24, 20, 28]], band: [[206, 54, 54], [150, 34, 44]], eye: [[30, 22, 30]],
    blade: [[238, 242, 250]], hilt: [[52, 40, 52]], guard: [[214, 170, 70]], saya: [[130, 36, 44]], smear: [[200, 228, 255]],
  },
};
const BANDIT = {
  hat: false, scarf: false, saya: false, sleeve: false, blade: 12, thick: 2,
  torsoW: 5.2, torsoD: 3.5, hipW: 2.6, thigh: 2.5, knee: 2.1, shin: 1.8, arm: 1.75, cuff: 1.6,
  pal: {
    body: [[132, 86, 52], [88, 54, 36]], belt: [[196, 48, 44], [136, 30, 36]],
    legs: [[98, 96, 78], [64, 62, 54]], foot: [[60, 44, 40], [40, 30, 30]], skin: [[214, 160, 116], [166, 114, 84]],
    hair: [[44, 38, 44], [26, 22, 30]], band: [[206, 52, 46], [146, 32, 38]], eye: [[30, 22, 30]],
    blade: [[206, 208, 200]], hilt: [[70, 50, 40]], guard: [[150, 130, 90]], smear: [[255, 236, 200]],
  },
};

const TAU = Math.PI * 2;
// One foot of a run cycle: on the ground going back, lifted coming forward.
const stride = (ph, side, reach, lift, wide) => [side * wide, reach * Math.cos(ph), Math.max(0, -lift * Math.sin(ph))];
// Sword direction from a swing angle (0 forward, + to the right) and how far the tip is raised.
const swing = (th, el) => [Math.sin(th * DEG) * Math.cos(el * DEG), Math.cos(th * DEG) * Math.cos(el * DEG), Math.sin(el * DEG)];
// Sword direction for an overhead cut: angle up from straight ahead.
const chop = (ph, side) => [side, Math.cos(ph * DEG), Math.sin(ph * DEG)];

// Each anim is { frames, fps, loop, pose(t) } with t in frames (fractions are used for the sword blur), and
// optionally smear: the frames whose sword leaves a blur.
const hurtKeys = (hr, sw) => [
  { root: [0, -2.5, -0.6], lean: -0.5, twist: 0.35, head: -0.35, handR: [7.5, 0, 8], handL: [-7.5, -1, 7], sword: sw, footR: [2.6, -3.5, 0], footL: [-2.6, 1.5, 1.2] },
  { root: [0, -2.2, -1.2], lean: -0.32, twist: 0.2, head: -0.15, handR: [7, 1, 5.5], handL: [-6.5, 0, 5], sword: sw, footR: [2.6, -3.5, 0], footL: [-2.6, -0.5, 0] },
  { root: [0, -0.8, -0.8], lean: -0.08, twist: 0.05, head: 0.1, handR: hr, handL: [-5, 1.5, 3], sword: sw, footR: [2.6, -2, 0], footL: [-2.6, 0.5, 0] },
];

// Both characters die the same way.
const fall = -Math.PI / 2;
const dieKeys = [     // staggers, falls on his back; the sword is dropped on frame 2
  { pitch: -0.2, shift: [0, 0, 0], lean: -0.35, head: -0.4, root: [0, -1, -0.5], handR: [7.5, 0, 8], handL: [-7.5, -1, 7.5], footR: [3, -2.5, 0], footL: [-3, 1.5, 1.5], sword: [0.5, 0.2, 0.8] },
  { pitch: -0.55, shift: [0, 2.5, 0], lean: -0.3, head: -0.45, root: [0, -1, -1], handR: [8, 0.5, 9], handL: [-8, 0, 9], footR: [3, -1.5, 0], footL: [-3, 2.5, 2], sword: [0.6, 0.1, 0.8] },
  { pitch: -1.0, shift: [0, 5.5, 0.4], lean: -0.2, head: -0.3, root: [0, 0, -1], handR: [8.2, 1, 9], handL: [-8.2, 1, 9.5], footR: [3, 0, 0.5], footL: [-3, 3, 2.5], dropped: [8, 3, 6, 0.7, 0.3, 0.65] },
  { pitch: -1.4, shift: [0, 7.5, 1.8], lean: -0.05, head: -0.1, root: [0, 0, 0], handR: [8.4, 1.5, 8.5], handL: [-8.4, 1.5, 9], footR: [3.2, 1, 1], footL: [-3.2, 3, 2], dropped: [8.5, 3.5, 2.2, 0.8, 0.5, 0.33] },
  { pitch: fall, shift: [0, 8.5, 3.9], lean: 0.12, head: 0.2, root: [0, 0, 0], handR: [8.3, 0, 6.5], handL: [-8.3, 0, 8], footR: [3.4, 1.4, 0], footL: [-3.4, 2.4, 0], dropped: [7.5, 1, 0.6, 0.6, 0.8, 0] },
  { pitch: fall, shift: [0, 8.5, 3.4], lean: 0.0, head: 0.0, root: [0, 0, 0], handR: [8.5, -0.6, 5.5], handL: [-8.5, -0.6, 9], footR: [3.8, 0.2, 0], footL: [-3.4, 0.6, 0], dropped: [7.5, 1, 0.6, 0.6, 0.8, 0] },
];

const swordsmanAnims = (() => {
  const slashKeys = [   // th: swing angle, el: tip raised (degrees); both hands on the hilt
    { th: 55, el: 15, twist: 0.3, lean: 0.0, root: [0, -0.5, -0.5], footL: [-2.4, 1.5, 0], footR: [2.6, -1.5, 0], hz: 6.0, rad: 4.5 },
    { th: 118, el: 28, twist: 0.75, lean: -0.08, root: [0.5, -1.6, -1.0], footL: [-2.4, 1.5, 0], footR: [2.8, -2.2, 0], hz: 7.5, rad: 4.5 },
    { th: 138, el: 36, twist: 0.95, lean: -0.1, root: [0.6, -2.0, -1.4], footL: [-2.4, 1.5, 0], footR: [2.8, -2.2, 0], hz: 8.2, rad: 4.3 },
    { th: 15, el: 2, twist: 0.0, lean: 0.25, root: [0, 2.6, -2.0], footL: [-2.2, 6.0, 0], footR: [2.8, -2.6, 0], hz: 6.5, rad: 6.0 },
    { th: -100, el: -14, twist: -0.8, lean: 0.32, root: [-0.4, 3.6, -2.4], footL: [-2.2, 6.5, 0], footR: [2.8, -2.6, 0], hz: 5.0, rad: 5.5 },
    { th: -128, el: -20, twist: -0.95, lean: 0.3, root: [-0.4, 3.4, -2.2], footL: [-2.2, 6.5, 0], footR: [2.8, -2.6, 0], hz: 4.5, rad: 5.0 },
    { th: -75, el: -22, twist: -0.5, lean: 0.16, root: [0, 2.0, -1.2], footL: [-2.3, 4.5, 0], footR: [2.7, -2.0, 0], hz: 4.0, rad: 4.6 },
    { th: 10, el: -24, twist: -0.1, lean: 0.04, root: [0, 0.6, -0.4], footL: [-2.4, 2.2, 0], footR: [2.6, -1.4, 0], hz: 3.4, rad: 4.6 },
  ];
  return {
    idle: { frames: 4, fps: 6, loop: true, pose: t => { const b = -0.55 + 0.55 * Math.cos(t / 4 * TAU);
      return { root: [0, 0, b], twist: 0.18, handR: [5.3, 1.2, 2.6 - b * 0.4], handL: [-4.6, 2.2, 2.4], sword: [0.5, 0.62, -0.6], footR: [2.6, -1.3, 0], footL: [-2.4, 1.4, 0] }; } },
    run: { frames: 8, fps: 12, loop: true, pose: t => { const ph = t / 8 * TAU;
      return { root: [0, 1.0, -1.4 + 1.1 * Math.abs(Math.sin(ph))], lean: 0.3, twist: 0.2 * Math.cos(ph), head: -0.15,
        footR: stride(ph, 1, 5.2, 3.6, 2.2), footL: stride(ph + Math.PI, -1, 5.2, 3.6, 2.2),
        handR: [5.6, -2.2 + 0.8 * Math.cos(ph), 2.6], sword: [0.32, -0.9, -0.16 + 0.08 * Math.sin(ph)], handL: [-5.2, 3.6 * Math.cos(ph), 3.2] }; } },
    slash: { frames: 8, fps: 18, loop: false, smear: [3, 4], pose: t => { const k = keyAt(slashKeys, t), d = swing(k.th, k.el);
      return { ...k, handR: [k.rad * Math.sin(k.th * 0.8 * DEG), k.rad * Math.cos(k.th * 0.8 * DEG), k.hz], sword: d, twoHands: 1, head: 0.05 }; } },
    dash: { frames: 4, fps: 14, loop: true, pose: t => { const ph = t / 4 * TAU;
      return { root: [0, 3.0, -3.6 + 0.5 * Math.abs(Math.sin(ph))], lean: 0.8, head: -0.55, twist: 0.12 * Math.cos(ph),
        footR: stride(ph, 1, 7.0, 2.6, 2.2), footL: stride(ph + Math.PI, -1, 7.0, 2.6, 2.2),
        handR: [5.0, -5.0, 4.4], sword: [0.25, -0.96, 0.12], handL: [-5.0, -5.0 + 0.6 * Math.sin(ph), 4.6] }; } },
    hurt: { frames: 3, fps: 10, loop: false, pose: t => keyAt(hurtKeys([5.3, 1.2, 2.8], [0.6, 0.3, 0.6]), t) },
    // the shift that keeps a falling body over its ground point is a little more for him: his hat would leave the cell
    die: { frames: 6, fps: 10, loop: false, pose: t => { const k = keyAt(dieKeys, t); return { ...k, shift: [k.shift[0], k.shift[1] * 1.3, k.shift[2]] }; } },
  };
})();

const banditAnims = (() => {
  const slashKeys = [   // an overhead cut, slower to start than the swordsman's: ph is the blade's angle up from straight ahead
    { ph: 75, hand: [2.0, 3.0, 8.5], lean: 0.0, root: [0, 0, 0], footL: [-3.2, 1.0, 0], footR: [3.2, -1.0, 0] },
    { ph: 112, hand: [1.6, 2.2, 12.5], lean: -0.1, root: [0, -1.0, 0], footL: [-3.2, 1.0, 0], footR: [3.2, -1.6, 0] },
    { ph: 122, hand: [1.5, 1.2, 13.0], lean: -0.18, root: [0, -1.6, 0.3], footL: [-3.2, 1.0, 0], footR: [3.2, -2.0, 0] },
    { ph: 128, hand: [1.5, 0.8, 13.3], lean: -0.22, root: [0, -1.9, 0.4], footL: [-3.2, 1.6, 0.8], footR: [3.2, -2.0, 0] },
    { ph: 8, hand: [1.0, 6.5, 7.0], lean: 0.3, root: [0, 2.8, -1.4], footL: [-3.0, 6.0, 0], footR: [3.2, -2.4, 0] },
    { ph: -42, hand: [0.6, 5.6, 3.6], lean: 0.46, root: [0, 2.4, -2.2], footL: [-3.0, 6.4, 0], footR: [3.2, -2.4, 0] },
    { ph: -34, hand: [0.8, 5.6, 3.6], lean: 0.34, root: [0, 2.6, -1.6], footL: [-3.0, 5.4, 0], footR: [3.2, -2.0, 0] },
    { ph: 30, hand: [1.8, 3.6, 6.0], lean: 0.1, root: [0, 1.0, -0.4], footL: [-3.1, 2.6, 0], footR: [3.2, -1.2, 0] },
  ];
  return {
    idle: { frames: 4, fps: 5, loop: true, pose: t => { const b = -0.6 + 0.6 * Math.cos(t / 4 * TAU);    // the blade rests on his shoulder
      return { root: [0, 0, b - 0.6], lean: 0.08, twist: -0.12, handR: [4.6, 2.8, 6.4], sword: [0.1, -0.62, 0.78], handL: [-6.2, 0.6, 1.6 - b * 0.5], footR: [3.4, -0.8, 0], footL: [-3.4, 0.8, 0] }; } },
    run: { frames: 8, fps: 11, loop: true, pose: t => { const ph = t / 8 * TAU;                              // charges with the blade up
      return { root: [0, 0.8, -1.5 + 1.2 * Math.abs(Math.sin(ph))], lean: 0.22, twist: 0.22 * Math.cos(ph),
        footR: stride(ph, 1, 5.0, 3.8, 3.0), footL: stride(ph + Math.PI, -1, 5.0, 3.8, 3.0),
        handR: [5.0, 2.6, 7.4 + 0.7 * Math.sin(ph * 2)], sword: [0.12, 0.2 + 0.12 * Math.cos(ph), 0.95], handL: [-6.0, 3.8 * Math.cos(ph), 3.0] }; } },
    slash: { frames: 8, fps: 16, loop: false, smear: [4, 5], pose: t => { const k = keyAt(slashKeys, t);
      return { ...k, handR: k.hand, sword: chop(k.ph, 0.12), twoHands: 1, head: k.lean > 0.2 ? 0.15 : -0.1 }; } },
    hurt: { frames: 3, fps: 10, loop: false, pose: t => keyAt(hurtKeys([4.6, 2.8, 6.4], [0.5, -0.2, 0.85]), t) },
    die: { frames: 6, fps: 10, loop: false, pose: t => keyAt(dieKeys, t) },
  };
})();

// Renders every anim of a character into one sheet. Returns { rgba, w, h, anims } with anims as sprites.json wants them.
function characterSheet(id, style, anims) {
  const names = Object.keys(anims), cols = Math.max(...names.map(n => anims[n].frames)), rows = names.length * 8;
  const w = cols * CELL, h = rows * CELL, rgba = new Uint8ClampedArray(w * h * 4), out = {};
  names.forEach((name, ai) => {
    const an = anims[name];
    out[name] = { row: ai * 8, dirs: 8, frames: an.frames, fps: an.fps, loop: an.loop };
    for (let f = 0; f < an.frames; f++) {
      const fig = buildFigure(style, an.pose(f)), smears = [];
      if ((an.smear || []).includes(f)) for (let s = 1; s <= 47; s++) {     // the blade's path since the frame before, fading with age
        const u = s / 48, sw = buildFigure(style, an.pose(f - 1 + u)).lines.find(l => l.sword);
        const a = mix3(sw.a, sw.b, 0.4);
        smears.push({ line: { a, b: sw.b, segs: [[1, "smear"]], thick: 2 }, alpha: Math.round(60 + 170 * u) });
      }
      for (let d = 0; d < 8; d++) {
        const cell = renderFigure(style, fig, d, smears);
        if (cell.clipped) console.warn("  warning: " + id + " " + name + " frame " + f + " dir " + d + " touches the edge of its cell");
        for (let y = 0; y < CELL; y++) rgba.set(cell.rgba.subarray(y * CELL * 4, (y + 1) * CELL * 4), (((ai * 8 + d) * CELL + y) * w + f * CELL) * 4);
      }
    }
  });
  return { rgba, w, h, anims: out };
}

// ---------------------------------------------------------------- effects
// An effect is a function of (frame, x, y) in cell pixels giving [r, g, b, a] with a in 0..1, or null for nothing.
// Soft ones are sampled 4 x 4 times a pixel; hard ones once, so they keep pixel-art edges.
function rnd(seed) { return () => { seed = (seed + 0x6d2b79f5) | 0; let t = Math.imul(seed ^ (seed >>> 15), 1 | seed); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }; }
const segDist = (x, y, ax, ay, bx, by) => { const dx = bx - ax, dy = by - ay, h = clamp(((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1), 0, 1); return [Math.hypot(x - ax - dx * h, y - ay - dy * h), h]; };
const smooth = (a, b, x) => { const t = clamp((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t); };

const EFFECTS = [
  { // The sword's arc, lying flat at chest height in front of a figure facing direction 0 (towards the viewer):
    // it sweeps from the figure's right (screen left) across the front to its left, as the swordsman's slash does.
    id: "slash", w: 64, h: 48, pivot: [32, 36], height: 14, additive: true, glow: true, frames: 6, fps: 20, loop: false, soft: true,
    draw: (() => {
      const K = [[95, 140, 0.9, 20], [-10, 140, 1, 21.5], [-115, 110, 1, 23], [-130, 10, 0.75, 23.5], [-133, -60, 0.45, 24], [-135, -100, 0.2, 24.3]];   // head, tail (degrees), strength, radius
      return (f, x, y) => {
        const [head, tail, gain, R] = K[f], u = x - 32, v = (y - 22) / SQUASH, rho = Math.hypot(u, v);
        const s = (Math.atan2(-u, v) / DEG - tail) / (head - tail);
        if (s <= 0 || s >= 1) return null;
        const wd = 7 * Math.pow(s, 0.8) * (s > 0.88 ? Math.sqrt(1 - Math.pow((s - 0.88) / 0.12, 2)) : 1), e = (R - rho) / wd;    // a crescent: thin tail, round head
        if (!(e > 0 && e < 1)) return null;
        const b = (1 - Math.pow(e, 1.4)) * (0.3 + 0.7 * s);
        return [...mix3([90, 170, 255], [255, 255, 255], b * b), clamp(gain * b * 1.15, 0, 1)];
      };
    })() },
  { id: "spark", w: 24, h: 24, pivot: [12, 12], height: 12, additive: true, glow: true, frames: 5, fps: 20, loop: false, soft: true,
    draw: (() => {
      const r = rnd(7), S = Array.from({ length: 7 }, (_, i) => ({ a: (i + r() * 0.7) / 7 * TAU, v: 5.5 + r() * 5 }));
      return (f, x, y) => {
        const t = (f + 1) / 5; let best = null;
        if (f === 0 && Math.hypot(x - 12, y - 12) < 2.6) best = [255, 255, 255, 1];
        for (const s of S) {
          const d1 = s.v * (1 - (1 - t) * (1 - t)), d0 = Math.max(0, d1 - (5 * (1 - t) + 1)), g = 3 * t * t;
          const [d, h] = segDist(x, y, 12 + Math.cos(s.a) * d0, 12 + Math.sin(s.a) * d0 + g, 12 + Math.cos(s.a) * d1, 12 + Math.sin(s.a) * d1 + g);
          if (d < 0.75 && !best) best = [...mix3(mix3([255, 130, 40], [255, 226, 120], h), [255, 255, 255], h * (1 - t)), 1 - 0.7 * t * t * t];
        }
        return best;
      };
    })() },
  { id: "dust", w: 24, h: 24, pivot: [12, 20], height: 12, additive: false, glow: false, frames: 6, fps: 12, loop: false, soft: false,
    draw: (() => {
      const B = [[-5.5, 0.5, 3.2], [-2, 1.5, 3.8], [2.5, 1.1, 3.5], [5.5, 0.4, 2.9], [0.3, 2.3, 3.0]];     // x offset, rise, radius
      return (f, x, y) => {
        const t = f / 5; let out = null;
        for (const [bx, rise, r0] of B) {
          const r = r0 * (t < 0.25 ? 0.55 + t / 0.25 * 0.45 : 1 - (t - 0.25) / 0.75 * 0.7);
          const dx = x - (12 + bx * (0.55 + 0.75 * t)), dy = y - (18.5 - r * 0.5 - rise * t * 4.5);
          if (Math.hypot(dx, dy) < r) { const lit = dx * 0.6 + dy < r * 0.25; if (!out || lit) out = [...(lit ? [222, 208, 180] : [170, 152, 130]), 0.92 * (1 - Math.pow(t, 1.6) * 0.85)]; }
        }
        return out;
      };
    })() },
  { // a maple leaf turning over as it falls
    id: "petal", w: 16, h: 16, pivot: [8, 8], height: 8, additive: false, glow: false, frames: 8, fps: 10, loop: true, soft: false,
    draw: (f, x, y) => {
      const rot = f / 8 * TAU * 0.5 + 0.4 * Math.sin(f / 8 * TAU), flip = Math.cos(f / 8 * TAU), sx = Math.max(Math.abs(flip), 0.24);
      const dx = x - 8, dy = y - 8, c = Math.cos(rot), s = Math.sin(rot), u = (dx * c + dy * s) / sx, v = -dx * s + dy * c;
      const a = Math.atan2(u, -v), rho = Math.hypot(u, v);         // a = 0 is the leaf's tip
      const lobe = 5.4 * (0.42 + 0.58 * Math.pow(Math.abs(Math.cos(a * 2.5)), 0.7)) * (Math.abs(a) > 2.3 ? 0.55 : 1);
      if (Math.abs(u) * sx < 0.6 && v > 0 && v < 5.2) return flip >= 0 ? [150, 60, 36, 1] : [110, 36, 36, 1];   // stem
      if (rho > lobe) return null;
      if (flip < 0) return [172, 40, 40, 1];
      return Math.abs(u) * sx < 0.55 && v < 1 ? [250, 160, 64, 1] : rho > lobe - 1.3 ? [206, 52, 40, 1] : [236, 86, 44, 1];
    } },
  { id: "blood", w: 24, h: 24, pivot: [12, 12], height: 12, additive: false, glow: false, frames: 6, fps: 14, loop: false, soft: false,
    draw: (() => {
      const r = rnd(21), D = Array.from({ length: 8 }, (_, i) => ({ a: (i + r() * 0.8) / 8 * TAU, v: 4.5 + r() * 5, r: 1.2 + r() * 1.1 }));
      return (f, x, y) => {
        const t = (f + 0.6) / 6; let out = null;
        for (const d of D) {
          const cx = 12 + Math.cos(d.a) * d.v * t * 1.25, cy = 11 + Math.sin(d.a) * d.v * t * 0.9 - 3.5 * t + 9 * t * t, rad = d.r * (1.15 - 0.75 * t);
          const dx = x - cx, dy = y - cy;
          if (Math.hypot(dx, dy) < rad) out = [...(dx + dy < -rad * 0.45 ? [232, 70, 66] : [172, 22, 32]), f === 5 ? 0.6 : 1];
        }
        if (f === 0 && Math.hypot(x - 12, y - 11) < 2.6) out = [206, 36, 44, 1];
        return out;
      };
    })() },
  { id: "hit", w: 32, h: 32, pivot: [16, 16], height: 16, additive: true, glow: true, frames: 5, fps: 20, loop: false, soft: true,
    draw: (() => {
      const K = [[13, 4.6, 0, 0, 1], [16, 3.6, 6.5, 1.6, 1], [14, 2.0, 10, 1.3, 0.75], [9, 0, 13, 1.0, 0.45], [0, 0, 14.6, 0.8, 0.2]];   // star size, core radius, ring radius, ring width, strength
      return (f, x, y) => {
        const [star, core, ring, rw, gain] = K[f], u = Math.abs(x - 16), v = Math.abs(y - 16), rho = Math.hypot(u, v);
        const p = (u + v) * Math.SQRT1_2, q = Math.abs(u - v) * Math.SQRT1_2;
        let col = null, a = 0;
        const put = (c, al) => { if (al > a) { a = al; col = c; } };
        if (ring) put([255, 150, 60], smooth(rw, rw * 0.3, Math.abs(rho - ring)) * 0.9);
        if (star) {
          const s1 = Math.pow(Math.sqrt(u) + Math.sqrt(v), 2) / star, s2 = Math.pow(Math.sqrt(p) + Math.sqrt(q), 2) / (star * 0.62);   // two four-pointed stars
          put([255, 226, 120], Math.max(smooth(1, 0.35, s1), smooth(1, 0.35, s2) * 0.8));
        }
        if (core) put([255, 255, 255], smooth(core, core * 0.6, rho));
        return col ? [...col, clamp(a * gain, 0, 1)] : null;
      };
    })() },
];

function effectSheet(e) {
  const w = e.w * e.frames, h = e.h, rgba = new Uint8ClampedArray(w * h * 4), n = e.soft ? 4 : 1;
  for (let f = 0; f < e.frames; f++) for (let y = 0; y < e.h; y++) for (let x = 0; x < e.w; x++) {
    let r = 0, g = 0, b = 0, a = 0;
    for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) {
      const c = e.draw(f, x + (i + 0.5) / n, y + (j + 0.5) / n);
      if (c) { r += c[0] * c[3]; g += c[1] * c[3]; b += c[2] * c[3]; a += c[3]; }
    }
    if (a > 0) rgba.set([r / a, g / a, b / a, Math.round(a / (n * n) * 255)], (y * w + f * e.w + x) * 4);   // straight alpha: colour is not darkened by coverage
  }
  return { rgba, w, h, anims: { play: { row: 0, dirs: 1, frames: e.frames, fps: e.fps, loop: e.loop } } };
}

// ---------------------------------------------------------------- contact sheets, checks, main
// One picture at 4x of some rows of a sheet over a ground colour (or over dark, added, for additive sheets).
function contact(file, sheet, meta, row0, rows, frames) {
  const Z = 4, fw = meta.frameW, fh = meta.frameH, w = frames * fw * Z, h = rows * fh * Z, out = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const sx = Math.floor(x / Z), sy = Math.floor(y / Z), i = ((row0 * fh + sy) * sheet.w + sx) * 4, a = sheet.rgba[i + 3] / 255;
    const grid = x % (fw * Z) === 0 || y % (fh * Z) === 0, onPivot = sx % fw === meta.pivot[0] && sy % fh === meta.pivot[1] && (x % Z === 0 && y % Z === 0);
    const bg = meta.additive ? [34, 38, 52] : (Math.floor(sx / fw) + Math.floor(sy / fh)) % 2 ? [96, 118, 88] : [104, 126, 94];
    for (let k = 0; k < 3; k++) out[(y * w + x) * 4 + k] = grid ? 60 : onPivot ? 255 : meta.additive ? bg[k] + sheet.rgba[i + k] * a : mix(bg[k], sheet.rgba[i + k], a);
    out[(y * w + x) * 4 + 3] = 255;
  }
  writePng(file, out, w, h);
}

// Checks sprites.json against the sheets: fields, types, and that every anim's rows and frames are inside its picture.
function validate(json, sheets) {
  const errs = [], want = { id: "string", file: "string", frameW: "number", frameH: "number", pivot: "object", height: "number", additive: "boolean", glow: "boolean", anims: "object" };
  for (const s of json.sheets) {
    for (const k in want) if (typeof s[k] !== want[k]) errs.push(s.id + ": " + k + " is missing or not a " + want[k]);
    for (const k in s) if (!(k in want)) errs.push(s.id + ": unexpected field " + k);
    if (!Array.isArray(s.pivot) || s.pivot.length !== 2 || s.pivot[0] < 0 || s.pivot[0] >= s.frameW || s.pivot[1] < 0 || s.pivot[1] >= s.frameH) errs.push(s.id + ": pivot outside the cell");
    const pic = sheets[s.id];
    if (s.file !== "sprites/" + s.id + ".png" || !pic) errs.push(s.id + ": file name");
    for (const [name, a] of Object.entries(s.anims)) {
      if (Object.keys(a).sort().join() !== "dirs,fps,frames,loop,row") errs.push(s.id + "." + name + ": fields are " + Object.keys(a));
      if (![1, 8].includes(a.dirs) || a.frames < 1 || a.fps <= 0 || typeof a.loop !== "boolean") errs.push(s.id + "." + name + ": bad values");
      if (pic && ((a.row + a.dirs) * s.frameH > pic.h || a.frames * s.frameW > pic.w)) errs.push(s.id + "." + name + ": outside the picture");
      if (pic) for (let d = 0; d < a.dirs; d++) for (let f = 0; f < a.frames; f++) {     // an empty cell would be a frame that vanishes
        let any = false;
        for (let y = 0; y < s.frameH && !any; y++) for (let x = 0; x < s.frameW; x++) if (pic.rgba[(((a.row + d) * s.frameH + y) * pic.w + f * s.frameW + x) * 4 + 3]) { any = true; break; }
        if (!any) errs.push(s.id + "." + name + ": dir " + d + " frame " + f + " is empty");
      }
    }
  }
  const need = { swordsman: ["idle", "run", "slash", "dash", "hurt"], bandit: ["idle", "run", "slash", "hurt", "die"], slash: [], spark: [], dust: [], petal: [], blood: [], hit: [] };
  for (const id in need) {
    const s = json.sheets.find(x => x.id === id);
    if (!s) { errs.push("sheet " + id + " is missing"); continue; }
    for (const a of need[id]) if (!s.anims[a] || s.anims[a].dirs !== 8) errs.push(id + ": anim " + a + " missing or not 8 directions");
  }
  return errs;
}

const json = { sheets: [] }, sheets = {};
function emit(id, sheet, meta) {
  const entry = { id, file: "sprites/" + id + ".png", ...meta, anims: sheet.anims };
  writePng(path.join(outDir, entry.file), sheet.rgba, sheet.w, sheet.h);
  json.sheets.push(entry); sheets[id] = sheet;
  console.log(id.padEnd(10) + sheet.w + " x " + sheet.h + "  cell " + meta.frameW + " x " + meta.frameH + "  " +
    Object.entries(sheet.anims).map(([n, a]) => n + " " + a.frames + "f").join(", "));
  if (CONTACT) {
    if (meta.additive !== undefined && Object.values(sheet.anims)[0].dirs === 1) contact(path.join(outDir, "contact", id + ".png"), sheet, entry, 0, 1, sheet.w / meta.frameW);
    else for (const [n, a] of Object.entries(sheet.anims)) contact(path.join(outDir, "contact", id + "-" + n + ".png"), sheet, entry, a.row, a.dirs, a.frames);
  }
}
const t0 = Date.now();
for (const [id, style, anims] of [["swordsman", SWORDSMAN, swordsmanAnims], ["bandit", BANDIT, banditAnims]])
  emit(id, characterSheet(id, style, anims), { frameW: CELL, frameH: CELL, pivot: PIVOT, height: 30, additive: false, glow: false });
for (const e of EFFECTS) emit(e.id, effectSheet(e), { frameW: e.w, frameH: e.h, pivot: e.pivot, height: e.height, additive: e.additive, glow: e.glow });
fs.writeFileSync(path.join(outDir, "sprites", "sprites.json"), JSON.stringify(json, null, 1).replace(/\[\n\s+(\d+),\n\s+(\d+)\n\s+\]/g, "[$1, $2]") + "\n");
const errs = validate(json, sheets);
for (const e of errs) console.error("sprites.json: " + e);
console.log("wrote " + json.sheets.length + " sheets to " + path.join(outDir, "sprites") + " in " + ((Date.now() - t0) / 1000).toFixed(1) + " s" + (errs.length ? "" : ", sprites.json checks out"));
if (errs.length) process.exit(1);
