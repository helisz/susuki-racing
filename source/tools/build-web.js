// Builds the browser demo into web/: a landing page, Field, Viraj and Rainstrike.
//   node tools/build-web.js   then   node tools/serve-web.js   (or upload web/ to any static host)
// One-time setup:  rustup target add wasm32-unknown-unknown   and   cargo install wasm-bindgen-cli --version <the
// wasm-bindgen version in Cargo.lock>
const { execFileSync } = require("child_process");
const fs = require("fs"), path = require("path");
const root = path.join(__dirname, "..");
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: "inherit" });
run("cargo", ["run", "--release", "--", "--pack", "target/web-assets.pack"]);
for (const game of ["field", "viraj"]) {
  run("cargo", ["build", "--release", "--target", "wasm32-unknown-unknown", "--example", game]);
  run("wasm-bindgen", ["--target", "web", "--no-typescript", "--out-dir", "web/pkg", path.join(process.env.CARGO_TARGET_DIR || "target", "wasm32-unknown-unknown", "release", "examples", `${game}.wasm`)]);
}
run(process.execPath, ["tools/pack-viraj.js"]);
run(process.execPath, ["examples/rainstrike/build-web.js", "--site"]);
fs.mkdirSync(path.join(root, "web/img"), { recursive: true });
for (const [from, to] of [["docs/logo.svg", "logo.svg"], ["docs/logo.png", "icon.png"], ["docs/social.png", "social.png"], ["docs/field-3.png", "field.png"], ["docs/rainstrike.png", "rainstrike.png"], ["docs/viraj.png", "viraj.png"]]) {
  fs.copyFileSync(path.join(root, from), path.join(root, "web/img", to));
}
console.log("built web/: index.html, play.html, pkg/, img/, rainstrike/");
