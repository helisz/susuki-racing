// Films the field's trailer and cuts it to the music: out/reel/the-field.mp4, 1920 x 1080 at 60 frames a second.
//   node tools/make-reel.js           film every shot, then cut      (needs ffmpeg)
//   node tools/make-reel.js cut       cut what is filmed already
//   node tools/make-reel.js gale fog  film these shots again, then cut
// The shots are staged in examples/field/reel.rs. When something happens in a shot (a guard, a hit) is in its
// out/reel/NAME.txt, in frames: that is what the numbers in CUT come from.
const { execFileSync } = require("child_process");
const fs = require("fs"), path = require("path");
process.chdir(path.join(__dirname, ".."));
const dir = "out/reel";
const FPS = 60;

/// The part of music/field.ogg the trailer runs over, in seconds into the file.
const MUSIC = [128.51, 160.12];
/// Until when in the music, the shot, its first frame, words over it. Cuts are on beats, and so are the big hits.
const CUT = [
  [132.12, "open", 10],
  [136.14, "gate", 20, "title"],
  [138.61, "guard", 34, "guard"],
  [141.1, "whirl", 29, "whirl"],
  [143.6, "gale", 25, "gale"],
  [146.14, "night", 24],
  [148.01, "rain", 30],
  [149.08, "fog", 40],
  [149.92, "yard", 50],
  [150.75, "gold", 200],
  [151.61, "lamps", 364],
  [152.47, "rain", 235],
  [153.36, "yard", 275],
  [154.29, "lamps", 200],
  [157.95, "last", 0],
];
/// How long the last shot goes on under the end card, in seconds.
const MELT = 0.6;
/// How long the end card stays after the music, in seconds, so that the link can be read.
const HOLD = 1.4;
const WIDE = ["open", "gate", "night"];

const ffmpeg = (args, input) => execFileSync("ffmpeg", ["-v", "error", "-y", ...args], { input, stdio: ["pipe", "inherit", "inherit"] });

// ---- filming
const asked = process.argv.slice(2);
const shots = asked.length ? asked.filter((s) => s !== "cut") : [...new Set(CUT.map((c) => c[1]))];
fs.mkdirSync(dir, { recursive: true });
if (shots.length) execFileSync("cargo", ["build", "--release", "--example", "field"], { stdio: "inherit" });
for (const shot of shots) {
  // px 4 or 6 screen px large; one px on each side is lost to the camera's smooth movement
  const size = WIDE.includes(shot) ? ["482x272", "4"] : ["322x182", "6"];
  const log = execFileSync("target/release/examples/field", ["--bench", "--scene", `reel-${shot}`, "--size", size[0], "--shot-scale", size[1], "--video", `${dir}/${shot}.mkv`, "--wav", `${dir}/${shot}.wav`]);
  fs.writeFileSync(`${dir}/${shot}.txt`, log);
  console.log(`filmed ${shot}`);
}

// ---- words, in the engine's own font
const source = fs.readFileSync("src/ui.rs", "utf8");
const table = source.slice(source.indexOf("const FONT:")).match(/= \[([\s\S]*?)\n\];/)[1].replace(/\/\/.*$/gm, "");
const FONT = [...table.matchAll(/\[([^\]]+)\]/g)].map((m) => m[1].split(",").filter((n) => n.trim()).map(Number));
if (FONT.length !== 95) throw new Error(`read ${FONT.length} letters from src/ui.rs, not 95`);
const CREAM = [255, 241, 214], RED = [214, 64, 48], DARK = [20, 18, 32];

/// A picture of lines of text: [text, y, screen px per font px, colour].
function words(name, lines) {
  const [w, h] = [1920, 1080], px = Buffer.alloc(w * h * 4);
  const block = (x, y, s, [r, g, b]) => {
    for (let j = y; j < y + s; j++) for (let i = x; i < x + s; i++) px.set([r, g, b, 255], (j * w + i) * 4);
  };
  for (const [text, y, s, colour] of lines) {
    const x0 = Math.round((w - (text.length * 6 - 1) * s) / 2);
    for (const [off, c] of [[s, DARK], [0, colour]]) {
      [...text].forEach((ch, n) => FONT[ch.charCodeAt(0) - 32].forEach((column, x) => {
        for (let row = 0; row < 8; row++) if ((column >> row) & 1) block(x0 + (n * 6 + x) * s + off, y + row * s + off, s, c);
      }));
    }
  }
  ffmpeg(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", `${w}x${h}`, "-i", "-", `${dir}/words-${name}.png`], px);
}
words("title", [["THE FIELD", 760, 20, CREAM]]);
words("guard", [["GUARD", 880, 12, CREAM]]);
words("whirl", [["WHIRL", 880, 12, CREAM]]);
words("gale", [["GALE", 880, 12, CREAM]]);
words("end", [["SUSUKI", 600, 16, CREAM], ["A PIXEL ART ENGINE IN RUST", 770, 6, [170, 164, 190]], ["susuki.baylel.games", 880, 8, [255, 214, 120]]]);

// ---- the cut
const inputs = [], graph = [], files = {};
const input = (...args) => (inputs.push(args), inputs.length - 1);
const frame = (at) => Math.round((at - MUSIC[0]) * FPS);
const melt = Math.round(MELT * FPS), played = MUSIC[1] - MUSIC[0], total = frame(MUSIC[1] + HOLD);
let from = 0;
CUT.forEach(([until, shot, first, text], n) => {
  const to = frame(until), long = to - from + (n === CUT.length - 1 ? melt : 0), s = long / FPS;
  const v = input("-i", `${dir}/${shot}.mkv`), a = input("-i", `${dir}/${shot}.wav`);
  graph.push(`[${v}:v]trim=start_frame=${first}:end_frame=${first + long},setpts=PTS-STARTPTS${text ? `[b${n}]` : `[v${n}]`}`);
  if (text) {
    const w = input("-loop", "1", "-r", `${FPS}`, "-t", `${s}`, "-i", `${dir}/words-${text}.png`);
    const [come, stay] = text === "title" ? [0.5, s - 0.9] : [0.12, s - 0.35];
    graph.push(`[${w}:v]format=rgba,fade=in:st=${text === "title" ? 0.4 : 0}:d=${come}:alpha=1,fade=out:st=${stay}:d=0.3:alpha=1[w${n}]`);
    graph.push(`[b${n}][w${n}]overlay=format=rgb:shortest=1,format=gbrp[v${n}]`);
  }
  graph.push(`[${a}:a]atrim=start=${first / FPS}:duration=${s},asetpts=PTS-STARTPTS,afade=in:d=0.02,afade=out:st=${s - 0.05}:d=0.05[a${n}]`);
  files[n] = long;
  if (Object.values(files).some((f) => f <= 0)) throw new Error(`cut ${n} has no length`);
  from = to;
});
const last = CUT.length - 1, start = from / FPS, card = (total - from) / FPS;
const all = CUT.map((_, n) => n);
graph.push(`${all.map((n) => `[v${n}]settb=1/${FPS},format=gbrp[x${n}]`).join(";")}`);
graph.push(`${all.map((n) => `[x${n}]`).join("")}concat=n=${all.length},fps=${FPS},settb=1/${FPS}[film]`);
const ground = input("-f", "lavfi", "-i", `color=0x141222:s=1920x1080:r=${FPS}:d=${card}`);
const logo = input("-loop", "1", "-r", `${FPS}`, "-t", `${card}`, "-i", "docs/logo.png");
const end = input("-loop", "1", "-r", `${FPS}`, "-t", `${card}`, "-i", `${dir}/words-end.png`);
graph.push(`[${logo}:v]format=rgba[logo]`);
graph.push(`[${ground}:v][logo]overlay=(W-w)/2:70:format=rgb[g1];[g1][${end}:v]overlay=format=rgb,format=gbrp,fps=${FPS},settb=1/${FPS}[card]`);
graph.push(`[film][card]xfade=transition=fade:duration=${MELT}:offset=${start},fade=in:d=0.5,fade=out:st=${total / FPS - 0.5}:d=0.5,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p[video]`);
const music = input("-ss", `${MUSIC[0]}`, "-t", `${played}`, "-i", "music/field.ogg");
graph.push(`${all.map((n) => `[a${n}]`).join("")}concat=n=${all.length}:v=0:a=1,afade=out:st=${start}:d=${MELT},volume=0.95,apad[game]`);
graph.push(`[${music}:a]aresample=44100,afade=in:d=0.25,afade=out:st=${played - 1}:d=1,volume=1.0,apad[music]`);
graph.push(`[music][game]amix=inputs=2:duration=first:normalize=0,alimiter=limit=0.85:level=disabled,aresample=48000[audio]`);
const out = `${dir}/the-field.mp4`;
ffmpeg([...inputs.flat(), "-filter_complex", graph.join(";"), "-map", "[video]", "-map", "[audio]",
  "-c:v", "libx264", "-preset", "slow", "-crf", "19", "-maxrate", "40M", "-bufsize", "60M", "-profile:v", "high", "-pix_fmt", "yuv420p",
  "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
  "-c:a", "aac", "-b:a", "256k", "-movflags", "+faststart", "-t", `${total / FPS}`, out]);
console.log(`saved ${out}: ${(total / FPS).toFixed(2)} s, ${(fs.statSync(out).size / 1e6).toFixed(1)} MB`);
