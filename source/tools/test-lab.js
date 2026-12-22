// Runs the browser test page (web/lab.html) in a hidden Chrome or Edge and says PASS or FAIL: no window opens.
//   node tools/build-lab.js        first, to build what it tests
//   node tools/test-lab.js [--browser chrome|edge] [--dpr 2] [--size 1280x720] [--phone] [--only scenes|pointer|motion]
// It checks three things:
//   scenes   every scene and variant starts, draws something and reports no error or warning
//   pointer  with a real mouse move, the cross of the pointer scene is drawn exactly under the pointer and a button
//            lights up under it, with the UI in the picture, sharp and one to one. With --phone: a finger instead
//   motion   while the camera turns or an object falls, no frame "pops": differs from the frames before and after it
//            far more than those two differ from each other
// What it cannot judge is in the page's "Look for" lists: whether it looks right is for a person.
// Exit code 1 on a failure. Needs Chrome or Edge installed; uses no packages.
const { spawn } = require("child_process"), fs = require("fs"), path = require("path"), os = require("os");
const root = path.join(__dirname, "..");
const arg = (name, d) => { const i = process.argv.indexOf("--" + name); return i < 0 ? d : process.argv[i + 1]; };
const has = (name) => process.argv.includes("--" + name);
const which = arg("browser", "chrome"), dpr = Number(arg("dpr", has("phone") ? 3 : 1)), only = arg("only", "");
const [W, H] = (has("phone") ? "390x780" : arg("size", "1280x720")).split("x").map(Number);
const exes = {
  chrome: ["C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/usr/bin/google-chrome", "/usr/bin/chromium"],
  edge: ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"],
};
const exe = (exes[which] || []).find(fs.existsSync);
if (!exe) { console.error("no " + which + " found: try --browser edge or --browser chrome"); process.exit(2); }
if (!fs.existsSync(path.join(root, "web/pkg/lab_bg.wasm"))) { console.error("web/pkg/lab_bg.wasm is missing: run node tools/build-lab.js first"); process.exit(2); }

const port = 8790 + Math.floor(Math.random() * 100), debug = port + 1000;
const profile = fs.mkdtempSync(path.join(os.tmpdir(), "susuki-lab-"));
const server = spawn(process.execPath, [path.join(root, "tools/serve-web.js"), String(port)], { stdio: "ignore" });
const browser = spawn(exe, ["--headless=new", "--mute-audio", "--enable-unsafe-webgpu", "--remote-debugging-port=" + debug, "--user-data-dir=" + profile,
  `--window-size=${W},${H}`, "--force-device-scale-factor=" + dpr, "--no-first-run", "--disable-background-timer-throttling", "about:blank"], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const say = (ok, what) => { console.log((ok ? "PASS  " : "FAIL  ") + what); if (!ok) failed++; };
const stop = (code) => { browser.kill(); server.kill(); setTimeout(() => { try { fs.rmSync(profile, { recursive: true, force: true }); } catch {} process.exit(code); }, 300); };

// In the page: copies the canvas after the program has drawn a frame, and counts or compares pixels.
const HELPERS = `
window.__grab = () => new Promise((r) => setTimeout(() => requestAnimationFrame(() => {
  const c = document.getElementById("game"), p = document.createElement("canvas");
  p.width = c.width; p.height = c.height;
  const g = p.getContext("2d", { willReadFrequently: true });
  g.drawImage(c, 0, 0);
  r(g.getImageData(0, 0, c.width, c.height));
}), 0));
// the cross (white, or red while a button or finger is down): the column and the row with the most such pixels
// within R px of a place
window.__cross = async (x, y) => {
  const img = await __grab(), R = 60, w = img.width, h = img.height;
  const white = (px, py) => { const i = (py * w + px) * 4; const [r, g, b] = [img.data[i], img.data[i + 1], img.data[i + 2]]; return (r > 225 && g > 220 && b > 200) || (r === 196 && g === 62 && b === 54); };
  const span = (along) => {
    const all = [];
    for (let a = Math.max(0, (along ? x : y) - R); a < Math.min(along ? w : h, (along ? x : y) + R); a++) {
      let n = 0;
      for (let b = Math.max(0, (along ? y : x) - R); b < Math.min(along ? h : w, (along ? y : x) + R); b++) n += along ? white(a, b) : white(b, a);
      all.push([a, n]);
    }
    const most = Math.max(...all.map((e) => e[1])), hit = all.filter((e) => e[1] === most).map((e) => e[0]);
    return [hit[0], hit.at(-1), most];
  };
  return { col: span(true), row: span(false), size: [w, h] };
};
window.__gold = async (x, y) => { const img = await __grab(), i = (y * img.width + x) * 4; return [img.data[i], img.data[i + 1], img.data[i + 2]]; };
// frames in a row for some seconds: how many pixels each differs from the one before, and from the one two before
window.__watch = async (secs) => {
  const c = document.getElementById("game"), p = document.createElement("canvas");
  p.width = c.width; p.height = c.height;
  const g = p.getContext("2d", { willReadFrequently: true });
  const frames = [], out = [];
  const diff = (a, b) => { let n = 0; for (let i = 0; i < a.length; i += 4) if (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2]) n++; return n; };
  const end = performance.now() + secs * 1000;
  await new Promise((done) => {
    const step = () => {
      g.drawImage(c, 0, 0);
      const now = new Uint32Array(g.getImageData(0, 0, c.width, c.height).data.buffer.slice(0));
      const bytes = new Uint8Array(now.buffer);
      frames.push(bytes);
      if (frames.length > 3) frames.shift();
      if (frames.length === 3) out.push([diff(frames[0], frames[1]), diff(frames[1], frames[2]), diff(frames[0], frames[2])]);
      performance.now() < end ? setTimeout(() => requestAnimationFrame(step), 0) : done();
    };
    setTimeout(() => requestAnimationFrame(step), 0);
  });
  return { px: c.width * c.height, out };
};`;

(async () => {
  let tab;
  for (let i = 0; i < 60 && !tab; i++) { await wait(250); try { tab = (await (await fetch(`http://127.0.0.1:${debug}/json`)).json()).find((t) => t.type === "page"); } catch {} }
  if (!tab) { console.error("the browser did not start"); return stop(2); }
  const ws = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let id = 0;
  const open = {}, errors = [];
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data);
    if (d.id) open[d.id](d);
    else if (d.method === "Runtime.exceptionThrown") { const t = d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text; if (!t.includes("Using exceptions for control flow")) errors.push(t.split("\n")[0]); }
    else if (d.method === "Runtime.consoleAPICalled" && ["error", "warning"].includes(d.params.type)) errors.push(d.params.type + ": " + d.params.args.map((a) => a.value ?? a.description ?? "").join(" ").split("\n")[0]);
  };
  const send = (method, params = {}) => new Promise((r) => { open[++id] = r; ws.send(JSON.stringify({ id, method, params })); });
  const run = async (js) => { const d = await send("Runtime.evaluate", { expression: js, awaitPromise: true, returnByValue: true }); if (d.result.exceptionDetails) throw new Error(d.result.exceptionDetails.exception?.description || d.result.exceptionDetails.text); return d.result.result.value; };
  const go = async (url, secs = 2.5) => { errors.length = 0; await send("Page.navigate", { url: `http://127.0.0.1:${port}/${url}` }); await wait(secs * 1000); await run(HELPERS); };
  await send("Runtime.enable");
  await send("Page.enable");
  if (has("phone")) {
    await send("Emulation.setDeviceMetricsOverride", { width: W, height: H, deviceScaleFactor: dpr, mobile: true });
    await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  }
  const version = (await send("Browser.getVersion")).result.product;
  console.log(`${version}, ${W} x ${H} CSS px, ${dpr} device px to the CSS px${has("phone") ? ", as a phone with touch" : ""}`);
  await go("lab.html", 0.5);
  if (!(await run("!!navigator.gpu"))) { console.error("this browser has no WebGPU here"); return stop(2); }

  if (!only || only === "scenes") {
    await go("lab.html", 1);
    await run(`localStorage.clear(); document.getElementById("runall").click(); 0`);
    for (let i = 0; i < 600 && !(await run(`document.getElementById("box").open`)); i++) await wait(500);
    const report = await run(`document.getElementById("out").textContent`);
    const lines = report.split("\n").filter((l) => /^\s+\[|^\s+(error|warning):/.test(l));
    const bad = lines.filter((l) => !l.includes("[ok]"));
    say(lines.length > 0 && !bad.length, `every scene starts, draws and reports no error: ${lines.filter((l) => l.includes("[ok]")).length} of ${lines.filter((l) => l.includes("[")).length} variants`);
    bad.forEach((l) => console.log("      " + l.trim()));
    const fps = lines.map((l) => Number((l.match(/(\d+) fps/) || [])[1])).filter(Boolean).sort((a, b) => a - b);
    if (fps.length) console.log(`      frames a second, slowest to fastest scene: ${fps[0]} to ${fps.at(-1)} (a hidden browser; not a measurement of speed)`);
  }

  if (!only || only === "pointer") {
    for (const [name, q] of [["in the picture", ""], ["sharp", "&ui=sharp"], ["one to one", "&ui=native"]]) {
      await go("lab-frame.html?scene=pointer" + q);
      const places = [[Math.round(W * 0.31), Math.round(H * 0.36)], [Math.round(W * 0.77), Math.round(H * 0.58)], [41, Math.round(H * 0.7)]];
      const notes = [];
      let ok = true;
      for (const [x, y] of places) {
        if (has("phone")) {
          await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
          await wait(250);
        } else {
          await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
          await wait(250);
        }
        const c = await run(`__cross(${Math.round(x * dpr)}, ${Math.round(y * dpr)})`);
        if (has("phone")) await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
        const [wx, wy] = [x * dpr, y * dpr];
        // the cross's bar is one UI px thick: the pointer must be inside it, and the bar must be a real bar
        const hit = c.col[2] >= 8 && c.row[2] >= 8 && wx >= c.col[0] - 0.5 && wx <= c.col[1] + 1.5 && wy >= c.row[0] - 0.5 && wy <= c.row[1] + 1.5;
        ok &&= hit;
        notes.push(`${wx},${wy} -> columns ${c.col[0]}..${c.col[1]}, rows ${c.row[0]}..${c.row[1]}`);
      }
      say(ok, `the cross is drawn under the ${has("phone") ? "finger" : "pointer"}, UI ${name}` + (ok ? "" : ": " + notes.join("; ")));
      if (!has("phone") && name === "one to one") {
        // button A: its place follows from the UI's size, which here is the canvas's
        const [cw, ch] = await run(`[document.getElementById("game").width, document.getElementById("game").height]`);
        const bx = Math.floor(cw * 0.5 - (58 * 3 + 12) * 0.5), by = ch - 30;
        const before = await run(`__gold(${bx + 53}, ${by + 13})`);
        await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: (bx + 50) / dpr, y: (by + 8) / dpr });
        await wait(250);
        const over = await run(`__gold(${bx + 53}, ${by + 13})`);
        say(String(over) === "236,190,96" && String(before) !== String(over), `a button lights up under the pointer (was ${before}, is ${over})`);
      }
      if (errors.length) say(false, "errors in the pointer scene: " + errors.join(" | "));
    }
  }

  if ((!only || only === "motion") && !has("phone")) {
    // [what, scene, the key held (or none), seconds]
    const runs = [["the camera turns round see-through things", "scene=see-through", "q", 3], ["the camera turns round rolled shrines", "scene=roll-shrine@2&scale=1", "q", 3],
      ["the camera turns round the awkward mixtures", "scene=mixed&scale=1", "e", 3], ["the camera turns over tiles with soft shadow edges", "scene=tiles&shadow-edge=2&dither=fine", "q", 3],
      ["the camera moves over tiles with soft shadow edges", "scene=tiles&shadow-edge=2&dither=fine", "d", 3], ["a pine falls and gets up", "scene=fall-pine", "", 4.2],
      ["a shrine falls and gets up", "scene=fall-shrine@2", "", 4.2], ["things fall, fade and pitch on tiles", "scene=combo", "", 4.2], ["the HUD's dials move at the window's resolution", "scene=hud&ui=sharp", "", 3]];
    for (const [what, q, key, secs] of runs) {
      await go("lab-frame.html?" + q);
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x: 5, y: 5, button: "left", clickCount: 1 });
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x: 5, y: 5, button: "left", clickCount: 1 });
      const code = key ? "Key" + key.toUpperCase() : "";
      if (key) await send("Input.dispatchKeyEvent", { type: "rawKeyDown", key, code, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0) });
      await wait(300);
      const w = await run(`__watch(${secs})`);
      if (key) await send("Input.dispatchKeyEvent", { type: "keyUp", key, code, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0) });
      // a pop: this frame is far from both neighbours, which are close to each other
      const floor = w.px * 0.002;
      const pops = w.out.map(([a, b, across], n) => ({ n, a, b, across })).filter((f) => f.a > floor && f.b > floor && f.across * 4 < Math.min(f.a, f.b));
      const moved = w.out.filter((f) => f[1] > 0).length;
      const steps = w.out.map((f) => f[1]).sort((x, y) => x - y);
      const detail = `${w.out.length} frames, ${moved} of them changed, a frame changes ${(steps[steps.length >> 1] / w.px * 100).toFixed(1)}% of the picture in the middle case and ${(steps.at(-1) / w.px * 100).toFixed(1)}% at most`;
      say(pops.length === 0 && moved > w.out.length * 0.3 && !errors.length, `no frame pops while ${what}: ${detail}` + (pops.length ? `; popped at frames ${pops.slice(0, 6).map((p) => p.n).join(", ")}` : "") + (errors.length ? "; " + errors.join(" | ") : ""));
    }
  }
  console.log(failed ? `\n${failed} FAILED` : "\nall passed");
  stop(failed ? 1 : 0);
})().catch((e) => { console.error(e); stop(2); });
