// The sculptor's page: one object to turn and select on. What to make or change is said to an agent in a chat beside
// it, and the versions the agent sends are shown here. tools/sculpt.js serves it.
(function () {
"use strict";
var $ = function (id) { return document.getElementById(id); };
var GOLD = [236, 190, 96], BRUSH = 3, MARGIN = 3;
var still = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

var S = {
  screen: "start",       // start, object, wait, versions, changes
  doc: null, grid: null, view: null, turn: 0.6, tilt: 0.75,   // tilt: 0.75 is the engine's angle, 1 from straight above
  mode: "turn",          // turn, part, area, space
  sel: null,             // { kind, label, mask, part }
  plane: "flat", layer: 0, depth: 0, thick: 6, rect: null,
  takes: [], asked: null, list: null
};

// ---- talking to the server -------------------------------------------------------------------------------------------
function api(method, url, body) {
  return fetch(url, { method: method, headers: body ? { "content-type": "application/json" } : {}, body: body ? JSON.stringify(body) : undefined })
    .then(function (r) { return r.json().then(function (j) { if (!r.ok) throw new Error(j.error || r.statusText); return j; }); });
}
function say(text, bad) { var el = $("say"); el.textContent = text || ""; el.className = "mono" + (bad ? " bad" : ""); }

// ---- replaying, in a worker ------------------------------------------------------------------------------------------
// An agent's code runs there, away from the page, and is stopped if it does not finish.
var worker = null, waiting = {}, nextKey = 1;
function replay(doc, extra) {
  return new Promise(function (ok, no) {
    if (!worker) {
      worker = new Worker("vox.js");
      worker.onmessage = function (e) { var w = waiting[e.data.key]; if (w) { delete waiting[e.data.key]; clearTimeout(w.timer); w.ok(e.data); } };
    }
    var key = nextKey++;
    var timer = setTimeout(function () {
      worker.terminate(); worker = null;
      Object.keys(waiting).forEach(function (k) { clearTimeout(waiting[k].timer); waiting[k].no(new Error("the code did not finish in 6 seconds")); });
      waiting = {};
    }, 6000);
    waiting[key] = { ok: ok, no: no, timer: timer };
    worker.postMessage({ key: key, doc: doc, extra: extra || [] });
  }).then(function (d) {
    var g = new Vox.Grid(d.w, d.h, d.count);
    g.rgb = d.rgb; g.part = d.part; g.parts = d.parts; g.emissive = d.emissive;
    return { grid: g, errors: d.errors, changed: d.changed };
  });
}

// ---- screens ---------------------------------------------------------------------------------------------------------
function show(screen) {
  S.screen = screen;
  ["start", "object", "versions", "changes"].forEach(function (id) { $(id).hidden = id !== screen; });
  var has = !!S.doc;
  $("slash").hidden = !has || screen === "start"; $("name").textContent = has && screen !== "start" ? S.doc.id : "";
  $("openChanges").hidden = !(has && screen === "object"); $("export").hidden = !(has && (screen === "object" || screen === "changes"));
  $("close").hidden = !(screen === "changes" || screen === "versions");
  $("close").textContent = screen === "versions" ? "Cancel" : "Close";
  if (has) { var n = S.doc.changes.filter(function (c) { return !c.off; }).length; $("openChanges").textContent = n + (n === 1 ? " change" : " changes"); }
  $("chatHint").textContent = screen === "start" ? "ask for an object in the chat beside this page" : screen === "versions" ? "not quite? say in the chat what to push further"
    : S.sel ? "say in the chat what to do here" : "say in the chat what to change · select first to change only that";
  chip();
  if (screen === "object") { fit(); draw(); }
  if (screen === "changes") changes();
}
function chip() {
  if (S.screen === "object") $("chatHint").textContent = S.sel ? "say in the chat what to do here" : "say in the chat what to change · select first to change only that";
  var on = !!S.sel && (S.screen === "object" || S.screen === "versions");
  $("sel").hidden = !on;
  if (on) $("selName").textContent = S.sel.label;
}

// ---- the start screen ------------------------------------------------------------------------------------------------
function start() {
  S.doc = null; S.sel = null; say("");
  show("start");
  api("GET", "/api/list").then(function (list) {
    S.list = list;
    var box = $("saved"); box.textContent = "";
    list.saved.forEach(function (o) {
      var b = document.createElement("button"); b.type = "button"; b.className = "chip"; b.textContent = o.id;
      var s = document.createElement("small"); s.textContent = o.changes + (o.changes === 1 ? " change" : " changes"); b.appendChild(s);
      b.onclick = function () { api("GET", "/api/sculpt/" + o.id).then(open).catch(fail); };
      box.appendChild(b);
    });
    var more = document.createElement("button"); more.type = "button"; more.className = "chip"; more.textContent = "open one from art/";
    more.setAttribute("aria-expanded", "false");
    more.onclick = function () { $("art").hidden = !$("art").hidden; more.setAttribute("aria-expanded", String(!$("art").hidden)); };
    box.appendChild(more);
    var art = $("art"); art.textContent = "";
    list.art.forEach(function (o) {
      var b = document.createElement("button"); b.type = "button"; b.className = "chip"; b.textContent = o.name;
      var s = document.createElement("small"); s.textContent = o.size.join(" × "); b.appendChild(s);
      b.onclick = function () {
        api("GET", "/api/art?page=" + encodeURIComponent(o.page) + "&id=" + encodeURIComponent(o.id)).then(function (a) {
          var doc = { id: freeId(o.id), name: a.name, w: a.w, h: a.h, count: a.count,
                      changes: [{ id: "c1", where: "all", prompt: "Opened from " + a.from, data: a.data }] };
          if (a.solid !== undefined) doc.solid = a.solid;
          if (a.sway !== undefined) doc.sway = a.sway;
          return open(doc).then(save);
        }).catch(fail);
      };
      art.appendChild(b);
    });
  }).catch(fail);
}
function fail(e) { say(String(e && e.message || e), true); }
function freeId(base) {
  var taken = (S.list ? S.list.saved : []).map(function (o) { return o.id; }), id = base, n = 2;
  while (taken.indexOf(id) >= 0) id = base + "-" + n++;
  return id;
}
function slug(text) {
  var words = text.toLowerCase().replace(/[^a-z0-9 ]+/g, " ").split(" ").filter(function (w) { return w && ["a", "an", "the", "with", "of", "and", "that", "some"].indexOf(w) < 0; });
  return freeId((words.slice(0, 3).join("-") || "object").slice(0, 32).replace(/-+$/, ""));
}

// ---- the object ------------------------------------------------------------------------------------------------------
function open(doc) {
  return replay(doc).then(function (r) {
    S.doc = doc; S.grid = r.grid; S.view = new View(r.grid, true); S.sel = null; S.rect = null;
    S.layer = Math.min(r.grid.count - 1, (Vox.bounds(r.grid, null) || { max: [0, 0, 0] }).max[2] + 1); S.depth = 0;
    setMode("turn");
    show("object");
    if (r.errors.length) say("A change could not be replayed and was skipped: " + r.errors[0].error, true); else say("");
  });
}
function save() { return api("PUT", "/api/sculpt/" + S.doc.id, S.doc).catch(fail); }
function reload() {
  var sel = S.sel;
  return replay(S.doc).then(function (r) { S.grid = r.grid; S.view.set(r.grid, S.mode !== "space"); S.sel = null; if (sel) say(""); });
}

function fit() {
  var c = $("canvas"), n = S.view.size, room = Math.min(window.innerWidth - 48, window.innerHeight - 330);
  var k = Math.max(1, Math.floor(room / n));
  if (c.width !== n) { c.width = n; c.height = n; }
  c.style.width = c.style.height = n * k + "px";
  $("over").setAttribute("viewBox", "0 0 " + n + " " + n);
}
function paint(canvas, view, buf) {
  var ctx = canvas.getContext("2d"), img = ctx.createImageData(view.size, view.size);
  img.data.set(buf); ctx.putImageData(img, 0, 0);
}
function draw() {
  if (S.screen !== "object" || !S.view) return;
  var opts = {};
  if (S.sel) { opts.mask = S.sel.mask; opts.dim = true; opts.ghost = GOLD; }
  else if (S.mode === "space") { opts.mask = new Uint8Array(S.grid.rgb.length); opts.dim = true; }
  if (S.mode === "space" && S.plane === "flat") opts.cut = Math.max(S.layer + (S.rect ? S.thick : 0) - 1, S.layer - 1);
  S.view.tilt(S.tilt);
  paint($("canvas"), S.view, S.view.draw(S.turn, opts));
  overlay();
}

// The build box and the plane inside it, drawn over the picture.
function overlay() {
  var svg = $("over"), g = S.grid, v = S.view, t = S.turn, d = "";
  if (S.mode !== "space") { svg.innerHTML = ""; return; }
  function P(x, y, z) { var p = v.project(x, y, z, t); return p[0].toFixed(1) + " " + p[1].toFixed(1); }
  function quad(a, b, c, e) { return "M" + P.apply(null, a) + "L" + P.apply(null, b) + "L" + P.apply(null, c) + "L" + P.apply(null, e) + "Z"; }
  var W = g.w, H = g.h, C = g.count;
  d += quad([0, 0, 0], [W, 0, 0], [W, H, 0], [0, H, 0]) + quad([0, 0, C], [W, 0, C], [W, H, C], [0, H, C]);
  [[0, 0], [W, 0], [W, H], [0, H]].forEach(function (c) { d += "M" + P(c[0], c[1], 0) + "L" + P(c[0], c[1], C); });
  var plane, grid = "", k;
  if (S.plane === "flat") {
    var z = S.layer;
    plane = quad([0, 0, z], [W, 0, z], [W, H, z], [0, H, z]);
    for (k = 4; k < W; k += 4) grid += "M" + P(k, 0, z) + "L" + P(k, H, z);
    for (k = 4; k < H; k += 4) grid += "M" + P(0, k, z) + "L" + P(W, k, z);
  } else {
    var f = v.facing(t), at = wallAt() + (f[1] > 0 ? 0 : 1);
    if (f[0] === 1) { plane = quad([0, at, 0], [W, at, 0], [W, at, C], [0, at, C]); for (k = 4; k < W; k += 4) grid += "M" + P(k, at, 0) + "L" + P(k, at, C); for (k = 4; k < C; k += 4) grid += "M" + P(0, at, k) + "L" + P(W, at, k); }
    else { plane = quad([at, 0, 0], [at, H, 0], [at, H, C], [at, 0, C]); for (k = 4; k < H; k += 4) grid += "M" + P(at, k, 0) + "L" + P(at, k, C); for (k = 4; k < C; k += 4) grid += "M" + P(at, 0, k) + "L" + P(at, H, k); }
  }
  var box = "";
  if (S.rect) {
    var b = spaceBox(), x0 = b[0], y0 = b[1], z0 = b[2], x1 = b[3] + 1, y1 = b[4] + 1, z1 = b[5] + 1;
    box = quad([x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]) + quad([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]);
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].forEach(function (c) { box += "M" + P(c[0], c[1], z0) + "L" + P(c[0], c[1], z1); });
  }
  svg.innerHTML = '<path d="' + d + '" fill="none" stroke="#a3acbb" stroke-opacity="0.5" stroke-width="0.4"/>' +
    '<path d="' + plane + '" fill="rgba(236,190,96,0.12)" stroke="#ecbe60" stroke-width="0.6"/>' +
    '<path d="' + grid + '" fill="none" stroke="#ecbe60" stroke-opacity="0.25" stroke-width="0.3"/>' +
    (box ? '<path d="' + box + '" fill="none" stroke="#ecbe60" stroke-width="0.8" stroke-dasharray="2 1.5"/>' : "");
}
// The upright plane stands `depth` voxels in from the side that faces the viewer.
// Where the upright plane starts: just in front of the object, on the side that faces the viewer.
function nearDepth() {
  var f = S.view.facing(S.turn), g = S.grid, b = Vox.bounds(g, null), size = f[0] === 1 ? g.h : g.w;
  if (!b) return 0;
  return Math.max(0, f[1] > 0 ? size - 2 - b.max[f[0]] : b.min[f[0]] - 1);
}
function wallAt() {
  var f = S.view.facing(S.turn), size = f[0] === 1 ? S.grid.h : S.grid.w;
  return f[1] > 0 ? size - 1 - S.depth : S.depth;
}
// The marked space as voxel corners [x0, y0, z0, x1, y1, z1]. rect is two corners on the plane.
function spaceBox() {
  var b = rawBox(), g = S.grid, top = [g.w - 1, g.h - 1, g.count - 1];
  for (var i = 0; i < 3; i++) { b[i] = Math.max(0, Math.min(top[i], b[i])); b[i + 3] = Math.max(0, Math.min(top[i], b[i + 3])); }
  return b;
}
function rawBox() {
  var r = S.rect, g = S.grid, lo = Math.min, hi = Math.max;
  if (S.plane === "flat") return [lo(r[0], r[2]), lo(r[1], r[3]), S.layer, hi(r[0], r[2]), hi(r[1], r[3]), S.layer + S.thick - 1];
  var f = S.view.facing(S.turn), at = wallAt(), far = at + f[1] * (S.thick - 1), a0 = lo(r[0], r[2]), a1 = hi(r[0], r[2]), z0 = lo(r[1], r[3]), z1 = hi(r[1], r[3]);
  return f[0] === 1 ? [a0, lo(at, far), z0, a1, hi(at, far), z1] : [lo(at, far), a0, z0, hi(at, far), a1, z1];
}
function setSpace() {
  if (!S.rect) { S.sel = null; chip(); return; }
  var b = spaceBox(), g = S.grid;
  var mask = Vox.boxMask(g, b[0], b[1], b[2], b[3], b[4], b[5], true), box = Vox.bounds(g, mask);
  if (!box) { S.sel = null; say("That space is already full. Mark somewhere empty."); chip(); return; }
  S.sel = { kind: "new", label: "new space", mask: mask };
  say("new · " + (b[3] - b[0] + 1) + " × " + (b[4] - b[1] + 1) + " × " + (b[5] - b[2] + 1));
  chip();
}

function setMode(mode) {
  S.mode = mode;
  if (mode !== "turn" && S.sel && S.sel.kind !== (mode === "space" ? "new" : mode)) { S.sel = null; S.rect = null; }
  if (mode !== "space") S.rect = null;
  document.querySelectorAll("[data-mode]").forEach(function (b) { b.setAttribute("aria-pressed", String(b.dataset.mode === mode)); });
  document.querySelectorAll("[data-plane]").forEach(function (b) { b.setAttribute("aria-pressed", String(b.dataset.plane === S.plane)); });
  $("planes").hidden = $("stepA").hidden = $("stepB").hidden = mode !== "space";
  $("stage").className = "stage " + (mode === "turn" ? "turn" : "pick");
  if (S.view) { S.view.set(S.grid, mode !== "space"); if (S.screen === "object") fit(); }
  steps();
  $("hint").textContent = mode === "turn" ? "drag to turn and tilt" : mode === "part" ? "click a part: only it will change · drag turns"
    : mode === "area" ? "paint over what should change · Alt takes away · drag beside it to turn" : "drag on the plane to mark empty space · drag beside it to turn";
  chip();
  if (S.screen === "object") draw();
}
function steps() {
  var flat = S.plane === "flat";
  $("stepAName").textContent = flat ? "layer" : "depth"; $("stepAVal").textContent = flat ? S.layer : S.depth;
  $("stepBName").textContent = flat ? "height" : "out"; $("stepBVal").textContent = S.thick;
}
function step(which, by) {
  var g = S.grid;
  if (which === "a") {
    if (S.plane === "flat") S.layer = Math.max(0, Math.min(g.count - 1, S.layer + by));
    else { var f = S.view.facing(S.turn); S.depth = Math.max(0, Math.min((f[0] === 1 ? g.h : g.w) - 1, S.depth + by)); }
  } else S.thick = Math.max(1, Math.min(Math.max(g.w, g.h, g.count), S.thick + by));
  steps(); setSpace(); draw();
}

// ---- the pointer on the object ---------------------------------------------------------------------------------------
var drag = null;
function at(e) {
  var c = $("canvas"), r = c.getBoundingClientRect();
  return [(e.clientX - r.left) * c.width / r.width, (e.clientY - r.top) * c.height / r.height];
}
function dab(p, e) {
  var v = S.view.under(p[0], p[1]);
  if (!v) return;
  if (!S.sel || S.sel.kind !== "area") S.sel = { kind: "area", label: "area", mask: new Uint8Array(S.grid.rgb.length) };
  Vox.ball(S.grid, S.sel.mask, v[0], v[1], v[2], BRUSH, e.altKey ? 0 : 1);
}
function planeCell(p) {
  var g = S.grid, c;
  if (S.plane === "flat") { c = S.view.cell(p[0], p[1] , S.layer, S.turn); return [Math.max(0, Math.min(g.w - 1, c[0])), Math.max(0, Math.min(g.h - 1, c[1]))]; }
  var f = S.view.facing(S.turn);
  c = S.view.wall(p[0], p[1], f[0], wallAt() + (f[1] > 0 ? 0 : 1), S.turn);
  return [Math.max(0, Math.min((f[0] === 1 ? g.w : g.h) - 1, c[0])), Math.max(0, Math.min(g.count - 1, c[1]))];
}
// Is the pointer on the plane? Beside it, a drag turns the view instead of marking.
function onPlane(p) {
  var g = S.grid, c, f;
  if (S.plane === "flat") { c = S.view.cell(p[0], p[1], S.layer, S.turn); return c[0] >= 0 && c[1] >= 0 && c[0] < g.w && c[1] < g.h; }
  f = S.view.facing(S.turn); c = S.view.wall(p[0], p[1], f[0], wallAt() + (f[1] > 0 ? 0 : 1), S.turn);
  return c[0] >= 0 && c[1] >= 0 && c[0] < (f[0] === 1 ? g.w : g.h) && c[1] < g.count;
}
// Turning with an upright plane up: it moves to the side that now faces the viewer.
function turned(was) {
  if (S.mode !== "space" || S.plane !== "up") return;
  var f = S.view.facing(S.turn);
  if (was && f[0] === was[0] && f[1] === was[1]) return;
  S.rect = null; S.depth = nearDepth(); steps(); setSpace();
}
$("stage").addEventListener("pointerdown", function (e) {
  if (S.screen !== "object") return;
  e.preventDefault(); $("stage").setPointerCapture(e.pointerId);
  var p = at(e);
  // a drag moves the view, unless it starts on something the mode marks: the object for Area, the plane for Space
  var nav = S.mode === "turn" || S.mode === "part" || (S.mode === "area" ? !S.view.under(p[0], p[1]) : !onPlane(p));
  drag = { x: e.clientX, y: e.clientY, turn: S.turn, tilt: S.tilt, moved: false, nav: nav, facing: S.view.facing(S.turn) };
  if (nav) return;
  if (S.mode === "area") { dab(p, e); draw(); }
  if (S.mode === "space") { var c = planeCell(p); S.rect = [c[0], c[1], c[0], c[1]]; setSpace(); draw(); }
});
$("stage").addEventListener("dblclick", function () { if (S.screen === "object" && S.mode === "turn") { S.tilt = 0.75; draw(); } });
$("stage").addEventListener("pointermove", function (e) {
  if (!drag) return;
  var p = at(e);
  if (Math.abs(e.clientX - drag.x) > 3 || Math.abs(e.clientY - drag.y) > 3) drag.moved = true;
  if (drag.nav) {
    if (!drag.moved) return;
    S.turn = drag.turn + (e.clientX - drag.x) * 0.012;
    S.tilt = Math.max(0.3, Math.min(0.96, drag.tilt + (e.clientY - drag.y) * 0.004));
    turned(drag.facing); drag.facing = S.view.facing(S.turn);
    return draw();
  }
  if (S.mode === "area") dab(p, e);
  if (S.mode === "space" && S.rect) { var c = planeCell(p); S.rect[2] = c[0]; S.rect[3] = c[1]; setSpace(); }
  draw();
});
$("stage").addEventListener("pointerup", function (e) {
  if (!drag) return;
  var p = at(e);
  if (S.mode === "part" && !drag.moved) {
    var v = S.view.under(p[0], p[1]), name = v ? S.grid.parts[S.grid.part[S.grid.at(v[0], v[1], v[2])]] : "";
    if (!v) { S.sel = null; say(""); }
    else if (!name) { S.sel = null; say("This has no named parts here. Use Area to paint what should change."); }
    else { S.sel = { kind: "part", label: name, part: name, mask: Vox.partMask(S.grid, name, MARGIN) }; say("only the " + name + " will change"); }
  }
  if (S.mode === "area" && !drag.nav && S.sel && !Vox.bounds(S.grid, S.sel.mask)) S.sel = null;
  drag = null;
  chip();
  draw();
});
$("stage").addEventListener("wheel", function (e) {
  if (S.screen !== "object" || S.mode !== "space") return;
  e.preventDefault(); step(e.shiftKey ? "b" : "a", e.deltaY < 0 ? 1 : -1);
}, { passive: false });
document.addEventListener("keydown", function (e) {
  if (S.screen !== "object" || e.target.tagName === "INPUT") return;
  if (e.key === "ArrowLeft" || e.key === "ArrowRight") { S.turn += (e.key === "ArrowLeft" ? -1 : 1) * Math.PI / 12; turned(null); draw(); e.preventDefault(); }
  if (e.key === "ArrowUp" || e.key === "ArrowDown") { S.tilt = Math.max(0.3, Math.min(0.96, S.tilt + (e.key === "ArrowUp" ? -0.08 : 0.08))); draw(); e.preventDefault(); }
  if (e.key === "Escape") { S.sel = null; S.rect = null; say(""); chip(); draw(); }
});
document.querySelectorAll("[data-mode]").forEach(function (b) { b.onclick = function () { say(""); setMode(b.dataset.mode === S.mode ? "turn" : b.dataset.mode); }; });   // pressing the mode that is on goes back to Turn
document.querySelectorAll("[data-plane]").forEach(function (b) { b.onclick = function () { S.plane = b.dataset.plane; S.rect = null; S.sel = null; say(""); if (S.plane === "up") S.depth = nearDepth(); setMode("space"); }; });
document.querySelectorAll("[data-step]").forEach(function (b) { b.onclick = function () { step(b.dataset.step, +b.dataset.by); }; });
$("selClear").onclick = function () { S.sel = null; S.rect = null; say(""); if (S.screen === "object") { show("object"); } else chip(); };
window.addEventListener("resize", function () { if (S.screen === "object") { fit(); draw(); } });

// ---- what an agent is told ----------------------------------------------------------------------------------------------------------
// The open object and what is selected, in the words tools/sculptor/AGENT.md explains.
function describe() {
  var g = S.grid, sel = S.sel, all = Vox.bounds(g, null);
  var box = sel ? Vox.bounds(g, sel.mask) : all, r = {
    object: Vox.describe(g),
    changes: S.doc.changes.filter(function (c) { return !c.off; }).map(function (c) {
      return { prompt: c.prompt, where: c.where, code: c.code || "(voxels opened from an art page: there is no code for this line)" };
    }),
    where: { kind: sel ? sel.kind : "all", from: box ? box.min : [0, 0, 0], to: box ? box.max : [g.w - 1, g.h - 1, g.count - 1] }
  };
  if (sel && sel.part) r.where.part = sel.part;
  if (box) {
    var pad = sel ? 3 : 0, b = { min: [Math.max(0, box.min[0] - pad), Math.max(0, box.min[1] - pad), Math.max(0, box.min[2] - pad)],
                                   max: [Math.min(g.w - 1, box.max[0] + pad), Math.min(g.h - 1, box.max[1] + pad), Math.min(g.count - 1, box.max[2] + pad)] };
    var size = (b.max[0] - b.min[0] + 1) * (b.max[1] - b.min[1] + 1) * (b.max[2] - b.min[2] + 1);
    var coded = S.doc.changes.every(function (c) { return c.off || c.code; });
    // the whole of a large object as text is long: it is sent only when there is no code that says the same
    if (size <= 30000 || !coded) r.slices = Vox.picture(g, b);
  }
  return r;
}
// ---- an agent beside the page ------------------------------------------------------------------------------------------
// The server is told what is open and selected whenever that changes, so an agent in a chat beside this page can read
// it (node tools/sculpt.js --state). Versions it pushes arrive here and are shown like any others.
var told = "", rev = 0, offerN = null;
function count(mask) { var n = 0; for (var i = 0; i < mask.length; i++) n += mask[i]; return n; }
function tell() {
  var d = S.doc, sel = S.sel && d ? S.sel : null;
  var sig = [S.screen, d ? d.id : "", d ? d.changes.map(function (c) { return c.id + (c.off ? "-" : "+"); }).join("") : "", sel ? sel.kind + sel.label + count(sel.mask) : ""].join("|");
  if (sig === told) return;
  told = sig; rev++;
  var body = { rev: rev, screen: S.screen, id: d ? d.id : null };
  if (d) {
    var r = describe();
    body.object = r.object; body.changes = r.changes; body.where = r.where; body.slices = r.slices;
    if (sel) { body.selection = { kind: sel.kind, label: sel.label, voxels: count(sel.mask) }; body.mask = Vox.maskText(sel.mask); }
  }
  if (S.screen === "versions" && S.asked) body.choosing = { prompt: S.asked.prompt, versions: S.takes.map(function (t) { return t.error ? "failed: " + t.error : t.note || "ok"; }) };
  api("POST", "/api/state", body).catch(function () { told = ""; });
}
function listen() {
  api("GET", "/api/offer" + (offerN === null ? "" : "?after=" + offerN)).then(function (j) {
    if (!j.known) told = "";   // the server was started again: tell it what is open
    var o = j.offer; offerN = o ? o.n : offerN === null ? j.n : offerN;
    if (!o) return;
    if (o.fresh) { S.doc = null; S.sel = null; S.rect = null; }
    else if (!S.doc) return;
    if (o.part && !o.fresh) S.sel = { kind: "part", label: o.part.name, part: o.part.name, mask: Vox.partMask(S.grid, o.part.name, o.part.grow) };
    S.asked = { prompt: o.prompt, sel: S.sel };
    say("");
    return versions(o.takes);
  }).catch(function () {});
}
setInterval(tell, 300);
setInterval(listen, 1000);

// ---- versions --------------------------------------------------------------------------------------------------------
function versions(takes) {
  var a = S.asked, n = S.doc ? S.doc.changes.length + 1 : 1;
  var jobs = takes.map(function (t) {
    var change = { id: "c" + n, where: a.sel ? (a.sel.kind === "part" ? a.sel.part : a.sel.kind === "new" ? "new" : "area") : "all", prompt: a.prompt, code: t.code };
    if (t.note) change.note = t.note;
    if (a.sel) change.mask = Vox.maskText(a.sel.mask);
    var doc = S.doc || { id: slug(a.prompt), name: a.prompt.slice(0, 60), w: (t.size || [48, 48, 48])[0], h: (t.size || [48, 48, 48])[1], count: (t.size || [48, 48, 48])[2], changes: [] };
    return replay(doc, [change]).then(function (r) {
      var mine = r.errors.filter(function (e) { return e.id === change.id; })[0];
      return { change: change, doc: doc, grid: r.grid, note: t.note, error: mine ? mine.error : !r.grid.filled() ? "it drew nothing" : !r.changed[r.changed.length - 1] ? "it changed nothing inside the selection" : null };
    }, function (e) { return { change: change, doc: doc, grid: null, note: t.note, error: String(e.message || e) }; });
  });
  return Promise.all(jobs).then(function (list) {
    S.takes = list;
    var said = $("said"); said.textContent = "";
    if (a.sel) { var b = document.createElement("b"); b.textContent = a.sel.label; said.appendChild(b); }
    said.appendChild(document.createTextNode(a.prompt));
    var box = $("takes"); box.textContent = "";
    list.forEach(function (t, i) {
      var card = document.createElement("div"); card.className = "take";
      if (t.grid) { t.view = new View(t.grid, true); t.canvas = document.createElement("canvas"); t.canvas.width = t.canvas.height = t.view.size; card.appendChild(t.canvas); }
      var note = document.createElement("div"); note.className = "note" + (t.error ? " bad" : ""); note.textContent = t.error ? "Version " + (i + 1) + ": " + t.error : (t.note || "");
      card.appendChild(note);
      var foot = document.createElement("div"); foot.className = "foot";
      var num = document.createElement("span"); num.className = "mono"; num.textContent = i + 1; foot.appendChild(num);
      var keep = document.createElement("button"); keep.type = "button"; keep.className = "btn" + (i === 0 && !t.error ? " solid" : ""); keep.textContent = "Keep";
      keep.disabled = !t.grid || !!t.error; keep.onclick = function () { keepTake(t); };
      foot.appendChild(keep); card.appendChild(foot); box.appendChild(card);
    });
    show("versions"); spin();
  });
}
var spinning = 0;
function spin() {
  var id = ++spinning, t0 = performance.now();
  (function frame(now) {
    if (id !== spinning || S.screen !== "versions") return;
    var turn = S.turn + (still ? 0 : (now - t0) * 0.0006);
    S.takes.forEach(function (t) {
      if (!t.view) return;
      var opts = S.asked.sel && S.doc ? { mask: S.asked.sel.mask, dim: false } : {};
      paint(t.canvas, t.view, t.view.draw(turn, opts));
    });
    if (!still) requestAnimationFrame(frame);
  })(t0);
}
function keepTake(t) {
  var doc = t.doc;
  doc.changes.push(t.change);
  var first = !S.doc;
  (first ? open(doc) : (S.doc = doc, reload().then(function () { S.rect = null; setMode("turn"); show("object"); }))).then(save).then(function () {
    if (first && S.list) S.list.saved.push({ id: doc.id });
  }).catch(fail);
}

// ---- changes ---------------------------------------------------------------------------------------------------------
function changes() {
  var c = $("small"), v = S.view, n = v.size, k = Math.max(1, Math.floor(Math.min(420, window.innerWidth - 48) / n));
  c.width = c.height = n; c.style.width = c.style.height = n * k + "px";
  paint(c, v, v.draw(S.turn, {}));
  var list = $("list"); list.textContent = "";
  S.doc.changes.forEach(function (ch, i) {
    var li = document.createElement("li"); if (ch.off) li.className = "off";
    function span(cls, text) { var s = document.createElement("span"); s.className = cls; s.textContent = text; li.appendChild(s); }
    span("n mono", i + 1); span("w mono" + (ch.where === "all" ? " all" : ""), ch.where); span("t", ch.prompt);
    if (i > 0) {
      var b = document.createElement("button"); b.type = "button"; b.textContent = ch.off ? "Put back" : "Remove";
      b.onclick = function () { ch.off = !ch.off; if (!ch.off) delete ch.off; reload().then(function () { show("changes"); return save(); }).catch(fail); };
      li.appendChild(b);
    }
    list.appendChild(li);
  });
}
$("openChanges").onclick = function () { show("changes"); };
$("close").onclick = function () { S.sel = S.screen === "versions" && S.asked ? S.asked.sel : S.sel; show(S.doc ? "object" : "start"); };
$("home").onclick = start;
$("export").onclick = function () {
  api("POST", "/api/export/" + S.doc.id, { doc: S.doc, baked: Vox.bake(S.grid) }).then(function (j) {
    var el = $("say"); el.className = "mono"; el.textContent = "Wrote " + j.page + ". To put it in a game: ";
    var code = document.createElement("code"); code.textContent = j.command; el.appendChild(code);
  }).catch(fail);
};

start();
})();
