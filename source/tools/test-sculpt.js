#!/usr/bin/env node
// Checks the sculptor's object model (tools/sculptor/vox.js) and its export, without a browser or an agent.
//   node tools/test-sculpt.js        PASS/FAIL lines, exit code 1 on a failure
const fs = require("fs"), path = require("path"), os = require("os"), { execFileSync } = require("child_process");
const Vox = require("./sculptor/vox.js");
let failed = 0;
function check(name, ok, detail) { console.log((ok ? "PASS  " : "FAIL  ") + name + (ok || !detail ? "" : "  (" + detail + ")")); if (!ok) failed++; }

const first = { id: "c1", where: "all", prompt: "a post on a base",
  code: 'S.part("base"); S.box(2, 2, 0, 13, 13, 1, [100, 100, 110]); S.part("post"); S.box(7, 7, 2, 8, 8, 9, [150, 90, 60]); S.glow([255, 200, 120]); S.set(7, 9, 5, [255, 200, 120]);' };
const doc = { id: "test-post", name: "Test post", w: 16, h: 16, count: 12, changes: [first] };
let r = Vox.replay(doc);
check("code draws voxels", r.grid.filled() === 321, r.grid.filled() + " filled");
check("parts are named", r.grid.parts.join() === ",base,post");
check("a lamp colour is kept", r.grid.emissive.length === 1);

const mask = Vox.partMask(r.grid, "post", 2), flood = { id: "c2", where: "post", prompt: "flood", mask: Vox.maskText(mask), code: "S.box(0, 0, 0, 15, 15, 11, [9, 9, 9]);" };
const before = r.grid.copy();
r = Vox.replay(doc, [flood]);
let outside = 0, inside = 0;
for (let i = 0; i < mask.length; i++) { if (mask[i]) { if (r.grid.rgb[i] === Vox.pack([9, 9, 9])) inside++; } else if (r.grid.rgb[i] !== before.rgb[i]) outside++; }
check("a change cannot write outside its selection", outside === 0, outside + " voxels changed outside");
check("a change writes everywhere inside its selection", inside === Vox.bounds(r.grid, mask).voxels);
check("a part's selection leaves other parts out", !mask[r.grid.at(3, 3, 1)] && mask[r.grid.at(7, 7, 5)] === 1);

const space = Vox.boxMask(before, 0, 0, 0, 15, 15, 3, true);
check("new space leaves filled voxels out", !space[before.at(3, 3, 0)] && space[before.at(0, 0, 0)] === 1);

const off = { w: 16, h: 16, count: 12, changes: [first, Object.assign({ off: true }, flood)] };
check("a change taken out is not replayed", Vox.replay(off).grid.filled() === 321);
const bad = Vox.replay({ w: 8, h: 8, count: 8, changes: [{ id: "a", code: "fetch('http://example.com')" }, { id: "b", code: "S.set(1, 1, 1, [1, 2, 3])" }] });
check("a change that fails is skipped, the rest still apply", bad.errors.length === 1 && bad.errors[0].id === "a" && bad.grid.filled() === 1);
check("code gets no network", /fetch is not a function/.test(bad.errors[0].error), bad.errors[0].error);

const baked = Vox.bake(r.grid), again = new Vox.Grid(16, 16, 12);
Vox.unbake(baked, again);
let same = true;
for (let i = 0; i < again.rgb.length; i++) if (again.rgb[i] !== r.grid.rgb[i] || again.parts[again.part[i]] !== r.grid.parts[r.grid.part[i]]) same = false;
check("voxels survive being stored as text", same);
const back = Vox.maskFrom(Vox.maskText(mask), r.grid);
check("a selection survives being stored as text", back.every((v, i) => v === mask[i]));
const pic = Vox.picture(before, { min: [6, 6, 2], max: [9, 9, 3] });
check("an agent gets the slices as text", pic.slices.startsWith("z = 2\n....\n.aa.") && pic.key.length === 1, pic.slices.slice(0, 30));

// the export: write the page as the server does, then let the engine's exporter read it
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "sculpt-"));
try {
  const src = fs.readFileSync(path.join(__dirname, "sculpt.js"), "utf8");
  // the server's own function, taken out of its file so that no server starts
  const body = src.slice(src.indexOf("function exportPage"), src.indexOf("// ---- an agent beside the page"));
  const exportPage = new Function("fs", "Vox", "TEMPLATE", body + "\nreturn exportPage;")(fs, Vox, path.join(__dirname, "..", "art", "field-objects.html"));
  const page = path.join(tmp, "test-post.html");
  fs.writeFileSync(page, exportPage(doc, Vox.bake(before)));
  const out = execFileSync(process.execPath, [path.join(__dirname, "export.js"), "--out", path.join(tmp, "pack"), page], { encoding: "utf8" });
  const objects = JSON.parse(fs.readFileSync(path.join(tmp, "pack", "objects.json"), "utf8"));
  const o = (objects.objects || objects)[0];
  check("the engine's exporter reads the page", o && o.id === "test-post", out.trim().split("\n").pop());
  check("unused room is left out of the sheet", o && o.w === 12 && o.h === 12 && o.count === 10, o && [o.w, o.h, o.count].join(" x "));
  check("the lamp is exported as a lamp", o && o.paints[0].emissive.length === 1);
} catch (e) { check("the export", false, String(e.message || e).split("\n")[0]); }
fs.rmSync(tmp, { recursive: true, force: true });

console.log(failed ? failed + " failed" : "all passed");
process.exit(failed ? 1 : 0);
