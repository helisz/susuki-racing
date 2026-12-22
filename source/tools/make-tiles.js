// Draws the demo ground tile sheet and writes the level that shows it:
//
//   node tools/make-tiles.js          writes assets/tiles/ground.png and levels/tiles.json
//
// A tile sheet is nothing but a PNG cut into squares (here 16 px, four to a row), so one can as well be painted by
// hand: this file is only how the demo's was made. Tile 1 is the top left square, 2 the one to its right.
// See it with:  cargo run --release --example field -- --bench --scene tiles --shot out/tiles.png
// Needs only Node (no packages).
const fs = require("fs"), path = require("path"), zlib = require("zlib");

const T = 16, COLS = 4, ROWS = 4, W = T * COLS, H = T * ROWS;
const px = Buffer.alloc(W * H * 4);

// the engine's hash2 (light.wgsl, scene.rs): a number 0..1 for a whole-number place
function hash(x, y) {
  let h = (Math.imul(x, 0x9E3779B1) ^ Math.imul(y, 0x85EBCA77)) >>> 0;
  h ^= h >>> 15; h = Math.imul(h, 0x2C1B3C6D) >>> 0; h ^= h >>> 12; h = Math.imul(h, 0x297A2D39) >>> 0; h ^= h >>> 15;
  return (h & 0xFFFF) / 65535;
}
function put(tile, x, y, c, a) {
  const i = ((Math.floor((tile - 1) / COLS) * T + y) * W + (tile - 1) % COLS * T + x) * 4;
  px[i] = c[0]; px[i + 1] = c[1]; px[i + 2] = c[2]; px[i + 3] = a === undefined ? 255 : a;
}
// every pixel of a tile: f(x, y) gives [r, g, b], [r, g, b, a] or nothing for a see-through pixel
function tile(n, f) {
  for (let y = 0; y < T; y++) for (let x = 0; x < T; x++) { const c = f(x, y); if (c) put(n, x, y, c, c[3]); }
}
const add = (c, d) => [c[0] + d, c[1] + d, c[2] + d];

// Flagstones, 8 x 8 px, every other row moved along by half a stone. It repeats every 16 px, so tiles join.
const JOINT = [84, 82, 80], RIM = [66, 64, 60];
const STONES = [[134, 130, 120], [146, 142, 130], [124, 122, 116]];
function stone(x, y, seed) {
  const row = Math.floor(y / 8), along = (x + (row % 2 ? 4 : 0)) % 16;
  if (y % 8 === 0 || along % 8 === 0) return JOINT;
  let c = STONES[Math.floor(hash(Math.floor(along / 8) + seed * 3, row + seed * 7) * 3) % 3];
  if (y % 8 === 1) c = add(c, 12);
  const speck = hash(x + seed * 31, y + seed * 17);
  return speck > 0.93 ? add(c, 14) : speck < 0.07 ? add(c, -16) : c;
}
// A stone tile cut to a shape: `inside(x, y)` says where there is stone; its edge toward the grass gets a dark rim.
function cut(n, seed, inside) {
  const at = (x, y) => x < 0 || y < 0 || x >= T || y >= T || inside(x, y);
  tile(n, (x, y) => !at(x, y) ? null : at(x - 1, y) && at(x + 1, y) && at(x, y - 1) && at(x, y + 1) ? stone(x, y, seed) : RIM);
}
// A stone tile with paint on it, a little worn.
const WHITE = [226, 220, 196], YELLOW = [214, 176, 72], OCHRE = [170, 74, 54];
function painted(n, seed, colour, where) {
  tile(n, (x, y) => where(x, y) && hash(x + n * 13, y + n * 29) < 0.88 ? colour : stone(x, y, seed));
}

tile(1, (x, y) => stone(x, y, 0));
tile(2, (x, y) => (x + y === 13 && x > 3 && x < 9) || (x === 9 && y > 4 && y < 8) ? JOINT : stone(x, y, 5));          // a cracked one
const ragged = v => 4 + (hash(v, 77) > 0.6 ? 1 : 0) - (hash(v, 78) > 0.8 ? 1 : 0);
cut(3, 2, (x, y) => y >= ragged(x));                                                                                 // the path's north edge
cut(4, 3, (x, y) => x >= ragged(y + 40) && y >= ragged(x + 40) && !(x < 8 && y < 8 && Math.hypot(x - 8.5, y - 8.5) > 4.9));   // its north-west corner
painted(5, 1, WHITE, (x, y) => (x === 7 || x === 8) && y >= 2 && y <= 13);                                           // a dash of the middle line
painted(6, 4, YELLOW, (x, y) => ((x === 7 || x === 8) && y >= 6 && y <= 13) || (y >= 2 && y <= 5 && Math.abs(x - 7.5) < y - 1));   // an arrow north
tile(7, (x, y) => { const d = Math.hypot(x - 7.5, y - 7.5); return d > 4.6 && d < 6.6 && hash(x + 5, y + 9) < 0.85 ? WHITE : null; });   // a ring painted on bare ground
tile(8, (x, y) => {                                                                                                  // planks
  const row = Math.floor(y / 4);
  if (y % 4 === 3 || x === (row * 5 + 2) % 16) return [72, 52, 36];
  const c = [[128, 94, 60], [114, 82, 52], [140, 104, 66]][Math.floor(hash(row, Math.floor((x + 16 - (row * 5 + 2) % 16) % 16 / 16) + 3) * 3) % 3];
  return hash(x * 3 + 1, row) > 0.8 ? add(c, -10) : c;
});
tile(9, (x, y) => {                                                                                                  // a stain: half see-through
  const d = Math.hypot(x - 7.5, (y - 7.5) * 1.15) + (hash(x, y + 50) - 0.5) * 2.5;
  return d < 3.5 ? [34, 30, 30, 150] : d < 6.2 ? [34, 30, 30, 90] : null;
});
tile(10, (x, y) => {                                                                                                 // a checkered floor
  const dark = (Math.floor(x / 8) + Math.floor(y / 8)) % 2 === 1;
  const c = dark ? [92, 96, 108] : [182, 176, 160];
  if (x % 8 === 0 || y % 8 === 0) return add(c, -22);
  return hash(x + 3, y + 90) > 0.9 ? add(c, dark ? 10 : -12) : c;
});
painted(11, 6, OCHRE, (x, y) => { const d = Math.abs(x - 7.5) + Math.abs(y - 7.5); return d > 3.2 && d < 5.8; });    // a diamond
tile(12, (x, y) => {                                                                                                 // stepping stones
  for (const [cx, cy, r, k] of [[4.5, 5, 3.3, 0], [11, 11, 3.7, 1]]) {
    const d = Math.hypot(x - cx, (y - cy) * 1.2);
    if (d < r) return d > r - 1.1 && y > cy ? RIM : add(STONES[k], hash(x, y + 7) > 0.85 ? 12 : y < cy ? 8 : 0);
  }
  return null;
});
painted(13, 1, WHITE, (x, y) => x === 7 || x === 8 || y === 7 || y === 8);                                           // where two lines cross
tile(14, (x, y) => {                                                                                                 // moss between the stones
  const m = hash(Math.floor(x / 2) + 9, Math.floor(y / 2) + 4) + (y % 8 < 2 || (x + (Math.floor(y / 8) % 2 ? 4 : 0)) % 8 < 2 ? 0.45 : 0);
  return m > 1.0 ? (hash(x, y) > 0.5 ? [86, 104, 54] : [72, 92, 48]) : stone(x, y, 8);
});
tile(15, (x, y) => {                                                                                                 // a drain
  if (x < 2 || y < 2 || x > 13 || y > 13) return stone(x, y, 0);
  if (x === 2 || y === 2 || x === 13 || y === 13) return [58, 60, 66];
  return x % 3 === 1 ? [22, 24, 30] : [96, 100, 108];
});
// 16 is left empty

const crcTable = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
function crc(buf) { let c = -1; for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; }
function chunk(type, data) {
  const head = Buffer.alloc(8); head.writeUInt32BE(data.length, 0); head.write(type, 4, "ascii");
  const tail = Buffer.alloc(4); tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
}
function writePng(out, rgba, w, h) {
  const head = Buffer.alloc(13); head.writeUInt32BE(w, 0); head.writeUInt32BE(h, 4); head[8] = 8; head[9] = 6;
  const raw = Buffer.alloc(h * (w * 4 + 1));
  for (let y = 0; y < h; y++) rgba.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", head), chunk("IDAT", zlib.deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]));
}
const SHEET = "assets/tiles/ground.png";
writePng(SHEET, px, W, H);

// ---------------------------------------------------------------- the level
// A cell is the tile's number, + 4096 for every quarter turn clockwise, + 16384 if mirrored: `Tile` in src/tiles.rs.
const TURN = 4096, MIRROR = 16384;
const PLAN = [
  "..............................",
  ".............<|>..............",
  ".............<|>....:.........",
  ".............<|>.....:..o.....",
  ".............<U>......:.......",
  ".............<|>..............",
  "......q^^^^^^#|#^^^^^^p.......",
  "......<###cccc|cccc###>.......",
  "......<#x#cccc|cccc#x#>.......",
  "^^^^^^####cccc|cccc####^^^^^^^",
  "--R-----------+---------R-----",
  "vvvvvv####cccc|cccc####vvvvvvv",
  "......<#x#cccc|cccc#O#>.......",
  "......<###cccc|cccc###>.......",
  "......bvvvvvv#|#vvvvvvd.......",
  ".............<D>..............",
  "..o..........<|>.....wwww.....",
  ".............<|>.....wwww.....",
  "....s........<|>...s.wwww.....",
];
const ORIGIN = [240, 160];
const KEY = {
  ".": 0, "^": 3, ">": 3 + TURN, "v": 3 + 2 * TURN, "<": 3 + 3 * TURN, "q": 4, "p": 4 + TURN, "d": 4 + 2 * TURN, "b": 4 + 3 * TURN,
  "|": 5, "-": 5 + TURN, "U": 6, "R": 6 + TURN, "D": 6 + 2 * TURN, "L": 6 + 3 * TURN, "o": 7, "w": 8, "s": 9, "c": 10, "x": 11, "+": 13, "O": 15,
};
const rows = PLAN.map((line, r) => [...line].map((ch, c) => {
  if (ch === "#") { const h = hash(c + 100, r + 200); return h < 0.6 ? 1 : h < 0.82 ? 2 : 14; }
  if (ch === ":") return 12 + (hash(c, r) > 0.5 ? MIRROR : 0);
  if (!(ch in KEY)) throw new Error("the plan has a " + ch + " in row " + r);
  return KEY[ch];
}));
const tiled = (x, y, margin) => {
  for (const [dx, dy] of [[0, 0], [-margin, 0], [margin, 0], [0, -margin], [0, margin]]) {
    const c = Math.floor((x + dx - ORIGIN[0]) / T), r = Math.floor((y + dy - ORIGIN[1]) / T);
    if (rows[r] && rows[r][c]) return true;
  }
  return false;
};
const at = (c, r) => [ORIGIN[0] + c * T + T / 2, ORIGIN[1] + r * T + T / 2];

const WORLD = [960, 640];
const ids = ["lantern@1.5", "torii@2", "maple@2.2", "pine@1.8", "rock@1.4", "banner@1.5", "gunship", "grass@1.3", "grass", "pampas@1.3"];
// index into ids, x, y, turn, paint, then if not the usual: sway (-1), px above the ground (0), scale (1), phase (0)
const lanterns = [[330, 250], [614, 250], [330, 406], [614, 406]];
const objects = lanterns.map(([x, y], n) => [0, x, y, 0, n % 2]);
objects.push([1, at(14, 3)[0], at(14, 3)[1], 0, 0]);                 // a gate over the north path: its shadow lies on the arrow
objects.push([2, 404, 196, 0.4, 0], [2, 668, 214, 2.1, 1], [3, 262, 222, 1.0, 0], [3, 742, 470, 0.3, 1], [2, 216, 470, 4.0, 2]);
objects.push([4, 392, 368, 0.7, 0], [5, 548, 262, 0, 0]);
objects.push([6, 628, 300, 1.2, 0, -1, 84]);                         // something flying: its whole shadow falls on the east path's markings
for (let n = 0; n < 1300; n++) {
  const x = Math.round(hash(n, 1) * WORLD[0] * 10) / 10, y = Math.round(hash(n, 2) * WORLD[1] * 10) / 10;
  if (tiled(x, y, 5) || lanterns.some(l => Math.hypot(l[0] - x, l[1] - y) < 12)) continue;
  const kind = hash(n, 3);
  objects.push([kind > 0.985 ? 9 : kind > 0.5 ? 7 : 8, x, y, Math.round(hash(n, 4) * 628) / 100, Math.floor(hash(n, 5) * 3)]);
}
const level = {
  world: WORLD, focus: [472, 316],
  wind: { dir: [1, 0.3], strength: 0.4, gust_len: 340, gust_speed: 90 },
  // the meadow's own yard and path are put outside the world: this level's paths are tiles
  meadow: { yard: [-600, -600], yard_r: 10, swing: 0, swing_len: 800, half: 0 },
  lights: lanterns.map(([x, y]) => ({ pos: [x, y], radius: 110, colour: [1, 0.82, 0.55], strength: 0.9 })),
  tiles: { sheet: SHEET, tile: T, origin: ORIGIN, rows },
  ids, objects,
};
const text = JSON.stringify(level).replace(/\],\[/g, "],\n[").replace('"objects":[[', '"objects":[\n[').replace('"rows":[[', '"rows":[\n[');
fs.writeFileSync("levels/tiles.json", text);
console.log("wrote " + SHEET + " (" + fs.statSync(SHEET).size + " bytes) and levels/tiles.json (" + objects.length + " objects, " + rows[0].length + " x " + rows.length + " cells)");
