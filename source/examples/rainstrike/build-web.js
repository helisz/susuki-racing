// From the repository root: node examples/rainstrike/build-web.js [--zip]
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { createHash } = require("node:crypto");

const root = path.resolve(__dirname, "../..");
const out = path.join(root, process.argv.includes("--site") ? "web/rainstrike" : "out/rainstrike-web");
const target = "wasm32-unknown-unknown";
const run = (cmd, args, cwd = root) => execFileSync(cmd, args, { cwd, stdio: "inherit" });
fs.mkdirSync(out, { recursive: true });
fs.mkdirSync(path.join(root, "target"), { recursive: true });

// Use the checked-in sheets. Regenerate only when explicitly requested or missing.
if (process.argv.includes("--art") || !fs.existsSync(path.join(__dirname, "art/objects.json"))) {
  run(process.execPath, [path.join(__dirname, "art.js")]);
}
const files = [];
function u32(n) {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
}
function pack(dir) {
  for (const entry of fs.readdirSync(path.join(__dirname, dir), { withFileTypes: true })) {
    const name = dir + "/" + entry.name;
    if (entry.isDirectory()) {
      pack(name);
    } else if (/\.(png|json)$/.test(name) && !entry.name.startsWith(".")) {
      const key = Buffer.from(name);
      const data = fs.readFileSync(path.join(__dirname, name));
      files.push(Buffer.concat([u32(key.length), key, u32(data.length), data]));
    }
  }
}
pack("art");
fs.writeFileSync(path.join(root, "target/rainstrike.pack"), Buffer.concat([u32(files.length), ...files]));
run("cargo", ["build", "--release", "--locked", "--target", target, "--example", "rainstrike"]);
run("wasm-bindgen", ["--target", "web", "--no-typescript", "--out-dir", out,
  path.join(process.env.CARGO_TARGET_DIR || "target", target, "release/examples/rainstrike.wasm")]);

// Relative URLs allow a domain root, a project path or an embedded game page.
const assets = ["rainstrike.js", "rainstrike_bg.wasm"];
const hash = createHash("sha256");
for (const name of assets) hash.update(fs.readFileSync(path.join(out, name)));
const rev = hash.digest("hex").slice(0, 12);
const html = fs.readFileSync(path.join(__dirname, "web.html"), "utf8")
  .replaceAll("__BUILD_ID__", rev);
fs.writeFileSync(path.join(out, "index.html"), html);
console.log("Rainstrike web", rev, out);

if (process.argv.includes("--zip")) {
  // Always create a fresh archive with index.html at the root and no editor or OS files.
  const archive = path.join(root, "out/rainstrike-web.zip");
  fs.mkdirSync(path.dirname(archive), { recursive: true });
  run("python3", ["-m", "zipfile", "-c", archive, "index.html", ...assets], out);
  console.log("Upload", archive);
}
