// Builds Sector Zero as a static browser game (WebGPU/wasm) into a folder ready for any static host or Pages:
//
//   node examples/sectorzero/build-web.js [--out DIR]
//
// Default output: out/sectorzero-web/ holding index.html, sectorzero.js and sectorzero_bg.wasm.
// One-time setup:  rustup target add wasm32-unknown-unknown
//                  cargo install wasm-bindgen-cli --version 0.2.130
// Run from the repository root (or from this folder; the script changes to the repository root itself).
const fs = require("fs"), path = require("path");
const { execFileSync } = require("child_process");

const exampleDir = __dirname;
const root = path.resolve(exampleDir, "../..");
const args = process.argv.slice(2);
let out = path.join(root, "out/sectorzero-web");
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--out" && args[i + 1]) out = path.resolve(args[++i]);
}
const run = (cmd, cmdArgs) => execFileSync(cmd, cmdArgs, { cwd: root, stdio: "inherit" });

if (!fs.existsSync(path.join(exampleDir, "assets/sprites/sprites.json"))) {
  run(process.execPath, [path.join(exampleDir, "tools/make-art.js")]);
}

// 1. Pack the shared assets, this game's own assets, levels and music into one file that the wasm embeds.
run("cargo", ["run", "--release", "--example", "sectorzero", "--", "--pack", "target/sectorzero.pack"]);

// 2. Build the example for wasm32, then bind it for the browser.
run("cargo", ["build", "--release", "--locked", "--target", "wasm32-unknown-unknown", "--example", "sectorzero"]);
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });
run("wasm-bindgen", ["--target", "web", "--no-typescript", "--out-dir", out, "target/wasm32-unknown-unknown/release/examples/sectorzero.wasm"]);
fs.rmSync(path.join(out, "package.json"), { force: true });

// 3. The page: a loading screen, a WebGPU check and the module bootstrap.
fs.copyFileSync(path.join(exampleDir, "web.html"), path.join(out, "index.html"));
for (const extra of ["README.md", "LICENSE"]) {
  if (fs.existsSync(path.join(exampleDir, extra))) fs.copyFileSync(path.join(exampleDir, extra), path.join(out, extra));
}
const files = fs.readdirSync(out).sort();
const mb = files.reduce((n, f) => n + fs.statSync(path.join(out, f)).size, 0) / (1024 * 1024);
console.log(`Sector Zero web build: ${out} (${files.join(", ")}; ${mb.toFixed(1)} MB)`);
