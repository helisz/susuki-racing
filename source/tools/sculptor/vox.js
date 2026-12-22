// The sculptor's object model. Runs in the page, in a worker (which replays an object's changes) and in Node (tests,
// the server). No packages.
//
// An object is a box of voxels, w wide (x, left to right), h deep (y, back to front) and count slices tall (z, ground
// up): the same thing as a slice sheet of the engine. It is stored as a list of changes, each a sentence and the code
// an agent wrote for it. Replaying the list from an empty box gives the voxels; taking a change out and replaying
// gives the object without it.
(function (root) {
"use strict";

function Grid(w, h, count) {
  this.w = w; this.h = h; this.count = count;
  var n = w * h * count;
  this.rgb = new Uint32Array(n);     // 0 empty, else 0xff000000 | r << 16 | g << 8 | b
  this.part = new Uint8Array(n);     // index into parts, 0 is "no part"
  this.parts = [""];
  this.emissive = [];                // colours that glow, as numbers like rgb's
}
Grid.prototype.at = function (x, y, z) { return (z * this.h + y) * this.w + x; };
Grid.prototype.inside = function (x, y, z) { return x >= 0 && y >= 0 && z >= 0 && x < this.w && y < this.h && z < this.count; };
Grid.prototype.copy = function () {
  var g = new Grid(this.w, this.h, this.count);
  g.rgb.set(this.rgb); g.part.set(this.part); g.parts = this.parts.slice(); g.emissive = this.emissive.slice();
  return g;
};
Grid.prototype.filled = function () { var n = 0; for (var i = 0; i < this.rgb.length; i++) if (this.rgb[i]) n++; return n; };

function pack(c) {
  var r = Math.max(0, Math.min(255, Math.round(c[0]))), g = Math.max(0, Math.min(255, Math.round(c[1]))), b = Math.max(0, Math.min(255, Math.round(c[2])));
  return (0xff000000 | r << 16 | g << 8 | b) >>> 0;
}
function unpack(v) { return [v >>> 16 & 255, v >>> 8 & 255, v & 255]; }

// ---- what a change's code may call ---------------------------------------------------------------------------------
// Everything an agent's code gets is in the object this returns. tools/sculptor/AGENT.md describes it; keep them in step.
function api(g) {
  var tag = 0;
  var S = {
    w: g.w, h: g.h, count: g.count,
    set: function (x, y, z, c) {
      x = Math.round(x); y = Math.round(y); z = Math.round(z);
      if (!g.inside(x, y, z)) return;
      var i = g.at(x, y, z); g.rgb[i] = pack(c); g.part[i] = tag;
    },
    clear: function (x, y, z) {
      x = Math.round(x); y = Math.round(y); z = Math.round(z);
      if (!g.inside(x, y, z)) return;
      var i = g.at(x, y, z); g.rgb[i] = 0; g.part[i] = 0;
    },
    get: function (x, y, z) {
      x = Math.round(x); y = Math.round(y); z = Math.round(z);
      if (!g.inside(x, y, z)) return null;
      var v = g.rgb[g.at(x, y, z)];
      return v ? unpack(v) : null;
    },
    partAt: function (x, y, z) {
      x = Math.round(x); y = Math.round(y); z = Math.round(z);
      return g.inside(x, y, z) ? g.parts[g.part[g.at(x, y, z)]] : "";
    },
    // every voxel from (x0, y0, z0) to (x1, y1, z1), ends included. c is a colour or a function of (x, y, z) that
    // returns a colour, or null to leave that voxel alone.
    box: function (x0, y0, z0, x1, y1, z1, c) {
      var f = typeof c === "function" ? c : null;
      for (var z = Math.round(z0); z <= Math.round(z1); z++) for (var y = Math.round(y0); y <= Math.round(y1); y++)
        for (var x = Math.round(x0); x <= Math.round(x1); x++) {
          var col = f ? f(x, y, z) : c;
          if (col) S.set(x, y, z, col);
        }
    },
    // like box, but only where inside(x, y, z) is true
    shape: function (x0, y0, z0, x1, y1, z1, inside, c) {
      S.box(x0, y0, z0, x1, y1, z1, function (x, y, z) { return inside(x, y, z) ? (typeof c === "function" ? c(x, y, z) : c) : null; });
    },
    erase: function (x0, y0, z0, x1, y1, z1, inside) {
      for (var z = Math.round(z0); z <= Math.round(z1); z++) for (var y = Math.round(y0); y <= Math.round(y1); y++)
        for (var x = Math.round(x0); x <= Math.round(x1); x++) if (!inside || inside(x, y, z)) S.clear(x, y, z);
    },
    // voxels set from here on belong to the part called name ("" for none)
    part: function (name) {
      name = String(name || "").slice(0, 24);
      var i = g.parts.indexOf(name);
      if (i < 0) { if (g.parts.length > 250) return; i = g.parts.push(name) - 1; }
      tag = i;
    },
    // this colour is a lamp: it stays bright in the dark and lights what is near it
    glow: function (c) { var v = pack(c); if (g.emissive.indexOf(v) < 0) g.emissive.push(v); },
    mul: function (c, f) { return [Math.min(255, c[0] * f), Math.min(255, c[1] * f), Math.min(255, c[2] * f)]; },
    mix: function (c, d, t) { return [c[0] + (d[0] - c[0]) * t, c[1] + (d[1] - c[1]) * t, c[2] + (d[2] - c[2]) * t]; },
    // 0..99, the same every time for the same three numbers: for speckle, moss, wear
    hash: function (a, b, c) {
      var n = Math.imul(a + 1, 73856093) ^ Math.imul(b + 1, 19349663) ^ Math.imul(c + 1, 83492791);
      n = Math.imul(n ^ (n >>> 13), 1274126177);
      return ((n ^ (n >>> 16)) >>> 0) % 100;
    }
  };
  return S;
}

// ---- storing voxels and masks as text ------------------------------------------------------------------------------
var B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
function toB64(bytes) {
  var s = "";
  for (var i = 0; i < bytes.length; i += 3) {
    var a = bytes[i], b = i + 1 < bytes.length ? bytes[i + 1] : 0, c = i + 2 < bytes.length ? bytes[i + 2] : 0;
    s += B64[a >> 2] + B64[(a & 3) << 4 | b >> 4] + (i + 1 < bytes.length ? B64[(b & 15) << 2 | c >> 6] : "=") + (i + 2 < bytes.length ? B64[c & 63] : "=");
  }
  return s;
}
function fromB64(s) {
  var out = [], v = 0, bits = 0;
  for (var i = 0; i < s.length; i++) {
    var k = B64.indexOf(s[i]);
    if (k < 0) continue;
    v = v << 6 | k; bits += 6;
    if (bits >= 8) { bits -= 8; out.push(v >> bits & 255); }
  }
  return out;
}
// runs of equal values: each run is its length and its value, as numbers of 7 bits a byte
function runs(values) {
  var out = [];
  function num(n) { while (n > 127) { out.push(n & 127 | 128); n = Math.floor(n / 128); } out.push(n); }
  for (var i = 0; i < values.length;) {
    var j = i;
    while (j < values.length && values[j] === values[i]) j++;
    num(j - i); num(values[i]);
    i = j;
  }
  return toB64(out);
}
function unruns(text, into) {
  var b = fromB64(text), p = 0, o = 0;
  function num() { var n = 0, m = 1; while (b[p] & 128) { n += (b[p++] & 127) * m; m *= 128; } return n + b[p++] * m; }
  while (p < b.length && o < into.length) {
    var len = num(), v = num();
    for (var k = 0; k < len && o < into.length; k++) into[o++] = v;
  }
  return into;
}

// A mask is one byte a voxel: 1 where a change may write.
function maskText(mask) { return runs(mask); }
function maskFrom(text, g) { return unruns(text, new Uint8Array(g.w * g.h * g.count)); }

// Voxels as they are, for an object opened from an art page (there is no code to replay).
function bake(g) {
  var pal = [0], idx = { 0: 0 }, v = new Uint32Array(g.rgb.length);
  for (var i = 0; i < g.rgb.length; i++) {
    var c = g.rgb[i];
    if (idx[c] === undefined) { idx[c] = pal.length; pal.push(c); }
    v[i] = idx[c];
  }
  return { palette: pal.slice(1).map(function (c) { return (c & 0xffffff).toString(16).padStart(6, "0"); }), voxels: runs(v),
           parts: g.parts.slice(1), part: runs(g.part), emissive: g.emissive.map(function (c) { return (c & 0xffffff).toString(16).padStart(6, "0"); }) };
}
function unbake(data, g) {
  var pal = [0].concat(data.palette.map(function (h) { return (0xff000000 | parseInt(h, 16)) >>> 0; }));
  var v = unruns(data.voxels, new Uint32Array(g.rgb.length));
  for (var i = 0; i < v.length; i++) g.rgb[i] = pal[v[i]] || 0;
  if (data.part) {
    var names = [""].concat(data.parts || []), p = unruns(data.part, new Uint8Array(g.part.length));
    for (i = 0; i < p.length; i++) {
      if (!p[i]) { g.part[i] = 0; continue; }
      var at = g.parts.indexOf(names[p[i]]);
      if (at < 0) at = g.parts.push(names[p[i]]) - 1;
      g.part[i] = at;
    }
  }
  (data.emissive || []).forEach(function (h) { var c = (0xff000000 | parseInt(h, 16)) >>> 0; if (g.emissive.indexOf(c) < 0) g.emissive.push(c); });
}

// ---- replaying -----------------------------------------------------------------------------------------------------
// Names an agent's code must not reach. It runs in a worker with no page and no files; these take the network away too.
var HIDE = ["self", "globalThis", "window", "fetch", "XMLHttpRequest", "WebSocket", "EventSource", "importScripts", "postMessage",
            "indexedDB", "caches", "navigator", "location", "Worker", "require", "process", "module"];

function run(code, g) {
  var S = api(g);
  var f = Function.apply(null, ["S"].concat(HIDE, ['"use strict";\n' + code]));
  f.call(null, S);
}

// One change on top of g. Its code works on a copy; only voxels inside the change's mask are taken over, so nothing
// outside a selection can change, whatever the code does. Returns how many voxels changed.
function apply(g, change) {
  var work = g.copy();
  if (change.data) unbake(change.data, work);
  else run(change.code || "", work);
  var mask = change.mask ? maskFrom(change.mask, g) : null, n = 0;
  for (var i = 0; i < g.rgb.length; i++) {
    if (mask && !mask[i]) continue;
    if (g.rgb[i] !== work.rgb[i]) n++;
    g.rgb[i] = work.rgb[i];
    g.part[i] = work.rgb[i] ? work.part[i] : 0;
  }
  g.parts = work.parts; g.emissive = work.emissive;
  return n;
}

// The whole object. Each change that fails is skipped and reported, so one bad line does not lose the rest.
function replay(doc, extra) {
  var g = new Grid(doc.w, doc.h, doc.count), errors = [], changed = [];
  var list = (doc.changes || []).filter(function (c) { return !c.off; }).concat(extra || []);
  list.forEach(function (c) {
    try { changed.push(apply(g, c)); }
    catch (e) { errors.push({ id: c.id, error: String(e && e.message || e) }); changed.push(0); }
  });
  return { grid: g, errors: errors, changed: changed };
}

// ---- selections ----------------------------------------------------------------------------------------------------
// A part with room round it to grow into: its voxels, and empty voxels within `margin` of them.
function partMask(g, name, margin) {
  var id = g.parts.indexOf(name), m = new Uint8Array(g.rgb.length), i;
  if (id < 1) return m;
  for (i = 0; i < m.length; i++) if (g.part[i] === id && g.rgb[i]) m[i] = 1;
  for (var step = 0; step < margin; step++) {
    var add = [];
    for (var z = 0; z < g.count; z++) for (var y = 0; y < g.h; y++) for (var x = 0; x < g.w; x++) {
      i = g.at(x, y, z);
      if (m[i] || g.rgb[i]) continue;
      if ((x > 0 && m[i - 1]) || (x < g.w - 1 && m[i + 1]) || (y > 0 && m[i - g.w]) || (y < g.h - 1 && m[i + g.w]) ||
          (z > 0 && m[i - g.w * g.h]) || (z < g.count - 1 && m[i + g.w * g.h])) add.push(i);
    }
    for (var k = 0; k < add.length; k++) m[add[k]] = 1;
  }
  return m;
}
// A ball of voxels round one voxel, filled or not: what one dab of the brush marks.
function ball(g, m, cx, cy, cz, r, value) {
  for (var z = Math.max(0, cz - r); z <= Math.min(g.count - 1, cz + r); z++) for (var y = Math.max(0, cy - r); y <= Math.min(g.h - 1, cy + r); y++)
    for (var x = Math.max(0, cx - r); x <= Math.min(g.w - 1, cx + r); x++)
      if ((x - cx) * (x - cx) + (y - cy) * (y - cy) + (z - cz) * (z - cz) <= r * r + 1) m[g.at(x, y, z)] = value;
}
// A box of space. With emptyOnly, voxels already filled are left out: the object stays as it is.
function boxMask(g, x0, y0, z0, x1, y1, z1, emptyOnly) {
  var m = new Uint8Array(g.rgb.length);
  for (var z = Math.max(0, z0); z <= Math.min(g.count - 1, z1); z++) for (var y = Math.max(0, y0); y <= Math.min(g.h - 1, y1); y++)
    for (var x = Math.max(0, x0); x <= Math.min(g.w - 1, x1); x++) { var i = g.at(x, y, z); if (!emptyOnly || !g.rgb[i]) m[i] = 1; }
  return m;
}
function bounds(g, m) {
  var b = [g.w, g.h, g.count, -1, -1, -1], n = 0;
  for (var z = 0; z < g.count; z++) for (var y = 0; y < g.h; y++) for (var x = 0; x < g.w; x++) {
    var i = g.at(x, y, z);
    if (m ? !m[i] : !g.rgb[i]) continue;
    n++;
    if (x < b[0]) b[0] = x; if (y < b[1]) b[1] = y; if (z < b[2]) b[2] = z;
    if (x > b[3]) b[3] = x; if (y > b[4]) b[4] = y; if (z > b[5]) b[5] = z;
  }
  return n ? { min: [b[0], b[1], b[2]], max: [b[3], b[4], b[5]], voxels: n } : null;
}

// ---- what an agent is told about the object ------------------------------------------------------------------------
// Slices as text, one character a voxel, for the part of the object a request is about. "." is empty; other characters
// are colours, listed beside it.
function picture(g, box) {
  var chars = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&*+=<>?@", key = {}, names = [], out = [];
  for (var z = box.min[2]; z <= box.max[2]; z++) {
    var rows = [];
    for (var y = box.min[1]; y <= box.max[1]; y++) {
      var s = "";
      for (var x = box.min[0]; x <= box.max[0]; x++) {
        var v = g.rgb[g.at(x, y, z)];
        if (!v) { s += "."; continue; }
        if (key[v] === undefined) { key[v] = chars[names.length % chars.length]; names.push(key[v] + " = [" + unpack(v).join(", ") + "]"); }
        s += key[v];
      }
      rows.push(s);
    }
    out.push("z = " + z + "\n" + rows.join("\n"));
  }
  return { key: names, slices: out.join("\n\n"), from: box.min, to: box.max };
}
function describe(g) {
  var parts = [];
  for (var p = 1; p < g.parts.length; p++) {
    var m = new Uint8Array(g.rgb.length), any = false;
    for (var i = 0; i < m.length; i++) if (g.part[i] === p && g.rgb[i]) { m[i] = 1; any = true; }
    if (any) { var b = bounds(g, m); parts.push({ name: g.parts[p], from: b.min, to: b.max, voxels: b.voxels }); }
  }
  var all = bounds(g, null);
  return { size: [g.w, g.h, g.count], filled: all ? { from: all.min, to: all.max, voxels: all.voxels } : null, parts: parts };
}

var Vox = { Grid: Grid, api: api, pack: pack, unpack: unpack, bake: bake, unbake: unbake, maskText: maskText, maskFrom: maskFrom,
            apply: apply, replay: replay, partMask: partMask, ball: ball, boxMask: boxMask, bounds: bounds, picture: picture, describe: describe };

if (typeof module !== "undefined" && module.exports) module.exports = Vox;
else root.Vox = Vox;

// In a worker: replay what the page sends and send the voxels back.
if (typeof WorkerGlobalScope !== "undefined" && root instanceof WorkerGlobalScope) {
  var send = root.postMessage.bind(root);
  // an agent's code gets no network, even if it finds its way to the worker's own names
  ["fetch", "XMLHttpRequest", "WebSocket", "EventSource", "importScripts", "indexedDB", "caches", "BroadcastChannel"].forEach(function (k) {
    try { Object.defineProperty(root, k, { value: undefined, configurable: false, writable: false }); } catch (e) {}
  });
  root.onmessage = function (e) {
    var r = replay(e.data.doc, e.data.extra);
    send({ key: e.data.key, w: r.grid.w, h: r.grid.h, count: r.grid.count, rgb: r.grid.rgb, part: r.grid.part, parts: r.grid.parts,
           emissive: r.grid.emissive, errors: r.errors, changed: r.changed }, [r.grid.rgb.buffer, r.grid.part.buffer]);
  };
}
})(typeof self !== "undefined" ? self : this);
