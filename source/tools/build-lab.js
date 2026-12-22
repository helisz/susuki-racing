// Builds the browser test page's program, examples/lab, into web/pkg. The page is web/lab.html.
//   node tools/build-lab.js   then   node tools/serve-web.js   and open http://localhost:8080/lab.html
// Needs what tools/build-web.js needs: the wasm32-unknown-unknown target and wasm-bindgen-cli.
const { execFileSync } = require("child_process");
const path = require("path");
const root = path.join(__dirname, "..");
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: "inherit" });
run("cargo", ["run", "--release", "--example", "lab", "--", "--pack", "target/lab.pack"]);
run("cargo", ["build", "--release", "--target", "wasm32-unknown-unknown", "--example", "lab"]);
run("wasm-bindgen", ["--target", "web", "--no-typescript", "--out-dir", "web/pkg", path.join(process.env.CARGO_TARGET_DIR || "target", "wasm32-unknown-unknown", "release", "examples", "lab.wasm")]);
console.log("built web/pkg/lab.js and lab_bg.wasm: open lab.html");
