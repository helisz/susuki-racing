// Draws the Susuki logo: docs/logo.svg (mark and name, for the README), docs/logo.png (the mark, 512 px) and
// docs/social.png (1280 x 640, for the repository's social preview).   node tools/make-logo.js
const fs = require("fs"), path = require("path"), zlib = require("zlib");
const root = path.join(__dirname, "..");

// the mark: susuki, the plume grass, before a low sun; one character a pixel
const MARK = [
  "........................................",
  "........................................",
  ".........................WW.............",
  ".......................WWW..............",
  ".....................WWW................",
  "....................WWss....WWWWW.......",
  "...................WsW...WWWW...........",
  "..................Wss..WWsWs............",
  "..................WsOWWWssOO............",
  "................OWWOWssOOOOOOO..........",
  "...............OOsWWWsOWWWWWWWWWWWWWW...",
  "..............OOWsWsWWWssWssWssO........",
  ".............OOOsWWWssWsOOOOOOOOO.......",
  "............OOOOWWsWsOOOOOOOOOOOOO......",
  "...........OOOOWWWWWWWWWWWWWWWWWOOO.....",
  "...........OOOOWWsWssWssWssWssWWWWWW....",
  "..........OOOOOWWWWWWWWWOOOOOOOOOOOWWW..",
  "..........OOOOOGGOssWssWWWWOOOOOOOOO....",
  "..........OOOOGGGOOOOOOWssWWWWOOOOOO....",
  "..........OOOOGGOOOOOOOOOOWssWWWOOOO....",
  "..........OOOOGGOOOOOOOOOOOOOWOWWWOO....",
  "..d.......OOOOGGOOOOOOOOOWWWWWOOOWWO....",
  "..d.......OOOOGGOOOOOGWWWssOOOOOOOOO....",
  "..dd......OOOGGOOOOOGWssWsOOOOOOOOOO....",
  "...d......OOOGGOOOOGWWsOOOOOOOOOOOOO....",
  "...d......OOOGGOOOGWsWWWWWWWWWWWOOOO....",
  "...dd......OOGGOOGWWWWsWssWssWsWWWW.....",
  "....d......OOGGOGGWWWWWOOOOOOOOOOOO.....",
  "....dd.d....OGGOGGGGssWWWWOOOOOOOO......",
  ".....ddd....GGGGGGGoooWssWWWWoooo.......",
  ".....dddd...GGGGGGoooooooWssWWWW........",
  "......ddd...GGGGGoooooooooooWooWW.......",
  "......ddd...GGGGGooooooooooooo..........",
  ".......ddd..GGGG..oooooooooo............",
  ".......dddd.GGGG.dddddddd...............",
  "........ddd.GGGdddd.....ddd.............",
  ".........dddGGGdd.........dd............",
  "..........ddGGG.........................",
  "...........dGG..........................",
  "............GG..........................",
];
const INK = { O: [226, 98, 62], o: [186, 66, 58], G: [112, 158, 92], d: [62, 118, 84], W: [255, 241, 214], s: [222, 190, 142] };
const BACK = [20, 18, 34], NAME = [244, 246, 250], SOFT = [150, 170, 210];

// the name is set in the engine's own 5 x 7 font
const ui = fs.readFileSync(path.join(root, "src/ui.rs"), "utf8");
const FONT = [...ui.slice(ui.indexOf("const FONT")).matchAll(/\[((?:0x[0-9A-F]{2},? ?){5})\]/g)].slice(0, 95).map((m) => m[1].split(",").map((x) => parseInt(x)));
const text = (s) => {
  const rows = Array.from({ length: 7 }, () => []);
  for (const ch of s) {
    const glyph = FONT[ch.charCodeAt(0) - 32];
    for (let x = 0; x < 6; x++) for (let y = 0; y < 7; y++) rows[y].push(x < 5 && (glyph[x] >> y) & 1 ? 1 : 0);
  }
  return rows;
};

// a picture as a list of rectangles: x, y, size, colour
function layout(width, height, markPx, namePx, tag) {
  const out = [];
  const name = text("susuki");
  const tagPx = Math.max(2, Math.floor(namePx / 3.5));
  const nameW = Math.max((name[0].length - 1) * namePx, tag ? (tag.length * 6 - 1) * tagPx : 0), markW = 20 * markPx;
  const gap = markPx * 2;
  const x0 = Math.round((width - (markW + gap + nameW)) / 2), y0 = Math.round((height - markW) / 2);
  MARK.forEach((row, y) => [...row].forEach((c, x) => INK[c] && out.push([x0 + (x * markPx) / 2, y0 + (y * markPx) / 2, markPx / 2, INK[c]])));
  const nx = x0 + markW + gap, ny = Math.round(height / 2 - (tag ? 6 : 3.5) * namePx);
  name.forEach((row, y) => row.forEach((on, x) => on && out.push([nx + x * namePx, ny + y * namePx, namePx, NAME])));
  if (tag) {
    const t = text(tag), px = tagPx;
    t.forEach((row, y) => row.forEach((on, x) => on && out.push([nx + x * px, ny + 9 * namePx + y * px, px, SOFT])));
  }
  return out;
}

function png(file, width, height, rects) {
  const px = Buffer.alloc(width * height * 3);
  for (let i = 0; i < width * height; i++) px.set(BACK, i * 3);
  for (const [x, y, s, c] of rects) for (let j = y; j < y + s; j++) for (let i = x; i < x + s; i++) if (i >= 0 && j >= 0 && i < width && j < height) px.set(c, (j * width + i) * 3);
  const raw = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++) px.copy(raw, y * (width * 3 + 1) + 1, y * width * 3, (y + 1) * width * 3);
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]), len = Buffer.alloc(4), crc = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    crc.writeUInt32BE(zlib.crc32(body) >>> 0);
    return Buffer.concat([len, body, crc]);
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0); head.writeUInt32BE(height, 4); head[8] = 8; head[9] = 2;
  fs.writeFileSync(file, Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", head), chunk("IDAT", zlib.deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]));
}

function svg(file, width, height, rects) {
  const hex = (c) => "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
  const body = rects.map(([x, y, s, c]) => `<rect x="${x}" y="${y}" width="${s}" height="${s}" fill="${hex(c)}"/>`).join("");
  fs.writeFileSync(file, `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" width="${width}" height="${height}" shape-rendering="crispEdges"><rect width="${width}" height="${height}" rx="16" fill="${hex(BACK)}"/>${body}</svg>\n`);
}

const docs = path.join(root, "docs");
svg(path.join(docs, "logo.svg"), 640, 220, layout(640, 220, 8, 8));
const mark = [];
MARK.forEach((row, y) => [...row].forEach((c, x) => INK[c] && mark.push([56 + x * 10, 56 + y * 10, 10, INK[c]])));
png(path.join(docs, "logo.png"), 512, 512, mark);
png(path.join(docs, "social.png"), 1280, 640, layout(1280, 640, 16, 14, "AGENT-FRIENDLY PIXEL-ART GAME ENGINE"));
console.log("docs/logo.svg, docs/logo.png, docs/social.png");
