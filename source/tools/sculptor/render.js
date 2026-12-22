// Draws a box of voxels as the engine does: slices stacked from the ground up, turned and squashed, then lit and
// outlined by the art pages' own code (Core, served by tools/sculpt.js). It also remembers which voxel is under every
// pixel, so a click can be turned back into a place in the object.
(function () {
"use strict";
var SQUASH = 0.75;   // the engine's camera looks down at 48.6 degrees: sin of that
// The view can be tilted away from the engine's angle to look at an object from above or from the side: `squash` is how
// flat a slice is drawn (1 from straight above), and `step` how far apart slices are, 1 px at the engine's angle.
var FLAT = 0.3, STEEP = 0.96, RISE = Math.sqrt(1 - SQUASH * SQUASH);
function stepAt(squash) { return Math.sqrt(1 - squash * squash) / RISE; }

function View(grid, tight) {
  this.set(grid, tight);
}
// tight: the picture is only as large as the voxels that are filled, so a small object in a roomy box is not shown small.
View.prototype.set = function (grid, tight) {
  var g = this.grid = grid, reach = Math.ceil(Math.sqrt(g.w * g.w + g.h * g.h)), tall = g.count;
  var b = tight ? Vox.bounds(g, null) : null;
  if (b) {
    var hw = Math.floor(g.w / 2), hh = Math.floor(g.h / 2), rx = Math.max(hw - b.min[0], b.max[0] + 1 - hw), ry = Math.max(hh - b.min[1], b.max[1] + 1 - hh);
    reach = Math.ceil(2 * Math.sqrt(rx * rx + ry * ry)); tall = b.max[2] + 1;
  }
  // room for the tallest the object gets at any tilt, so that the picture does not change size while it is tilted
  var most = reach;
  for (var q = FLAT; q <= STEEP + 0.001; q += 0.03) most = Math.max(most, reach * q + tall * stepAt(q));
  this.size = Math.ceil(most) + 10;
  this.size += this.size & 1;
  this.px = this.size / 2;
  this.tall = tall;
  this.tilt(this.squash || SQUASH);
  this.buf = new Uint8ClampedArray(this.size * this.size * 4);
  this.height = new Uint16Array(this.size * this.size);
  this.pick = new Int32Array(this.size * this.size);
  // the sheet's colours, for the light pass to know which glow
  this.sheet = { emissive: g.emissive.map(function (c) { return [c >>> 16 & 255, c >>> 8 & 255, c & 255]; }), emSet: null };
};
View.prototype.tilt = function (squash) {
  this.squash = Math.max(FLAT, Math.min(STEEP, squash));
  this.step = stepAt(this.squash);
  this.py = Math.round(this.size / 2 + this.tall * this.step / 2 + 1);
};
// Where a point of the box lands on the picture. x, y, z are voxel coordinates and need not be whole.
View.prototype.project = function (x, y, z, turn) {
  var g = this.grid, dx = x - Math.floor(g.w / 2), dy = y - Math.floor(g.h / 2), c = Math.cos(turn), s = Math.sin(turn);
  return [this.px + dx * c - dy * s, this.py - z * this.step + (dx * s + dy * c) * this.squash];
};
// The voxel column a pixel of the picture looks at, on the slice z.
View.prototype.cell = function (sx, sy, z, turn) {
  var g = this.grid, c = Math.cos(turn), s = Math.sin(turn), ex = sx - this.px, ey = (sy - (this.py - z * this.step)) / this.squash;
  return [Math.floor(ex * c + ey * s + Math.floor(g.w / 2)), Math.floor(-ex * s + ey * c + Math.floor(g.h / 2))];
};
// Which of the box's four sides faces the viewer: [axis, sign]. axis 0 is x, 1 is y; sign 1 means the high side.
View.prototype.facing = function (turn) {
  var c = Math.cos(turn), s = Math.sin(turn);
  return Math.abs(c) >= Math.abs(s) ? [1, c > 0 ? 1 : -1] : [0, s > 0 ? 1 : -1];
};
// The place on an upright plane a pixel looks at. The plane is x = at or y = at (axis 0 or 1). Returns [along, z].
View.prototype.wall = function (sx, sy, axis, at, turn) {
  var g = this.grid, c = Math.cos(turn), s = Math.sin(turn), ex = sx - this.px, hw = Math.floor(g.w / 2), hh = Math.floor(g.h / 2), dx, dy;
  if (axis === 1) { dy = at - hh; dx = (ex + dy * s) / c; }
  else { dx = at - hw; dy = (dx * c - ex) / s; }
  var z = (this.py + (dx * s + dy * c) * this.squash - sy) / this.step;
  return [Math.floor(axis === 1 ? dx + hw : dy + hh), Math.floor(z)];
};

// opts: mask (Uint8Array, 1 where selected), dim (true: what is outside the mask is darkened), cut (hide what is above
// this slice), ghost (colour for selected voxels that are empty), light (compass degrees, default 315).
View.prototype.draw = function (turn, opts) {
  opts = opts || {};
  var g = this.grid, n = this.size, buf = this.buf, height = this.height, pick = this.pick;
  buf.fill(0); height.fill(0); pick.fill(0);
  var c = Math.cos(turn), s = Math.sin(turn), hw = Math.floor(g.w / 2), hh = Math.floor(g.h / 2), px = this.px;
  var R = Math.ceil(Math.sqrt(g.w * g.w + g.h * g.h) / 2) + 1, top = opts.cut === undefined ? g.count - 1 : Math.min(g.count - 1, opts.cut);
  var mask = opts.mask, ghost = opts.ghost, ghosts = ghost ? new Uint8Array(n * n) : null;
  var x0 = Math.max(0, Math.floor(px - R)), x1 = Math.min(n - 1, Math.ceil(px + R));
  var SQ = this.squash, step = this.step;
  // tilted toward the side, slices are more than 1 px apart: a slice is then drawn on every row up to the next one
  for (var z = 0; z < g.count; z++) for (var row = Math.round(z * step), last = Math.max(row, Math.round((z + 1) * step) - 1); row <= last; row++) {
    var cy = this.py - row, y0 = Math.max(0, Math.floor(cy - R * SQ)), y1 = Math.min(n - 1, Math.ceil(cy + R * SQ)), base = z * g.w * g.h;
    for (var y = y0; y <= y1; y++) {
      var ey = (y + 0.5 - cy) / SQ;
      for (var x = x0; x <= x1; x++) {
        var ex = x + 0.5 - px, vx = Math.floor(ex * c + ey * s + hw), vy = Math.floor(-ex * s + ey * c + hh);
        if (vx < 0 || vy < 0 || vx >= g.w || vy >= g.h) continue;
        var i = base + vy * g.w + vx, v = g.rgb[i], p = y * n + x;
        if (v && z <= top) {
          var d = p * 4;
          buf[d] = v >>> 16 & 255; buf[d + 1] = v >>> 8 & 255; buf[d + 2] = v & 255; buf[d + 3] = 255;
          height[p] = z + 1; pick[p] = i + 1;
          if (ghosts) ghosts[p] = 0;
        } else if (ghosts && mask && mask[i] && !v) ghosts[p] = 1;
      }
    }
  }
  Core.set(g.w, g.h, g.count, n);
  Core.lightStack(buf, height, this.sheet, opts.light === undefined ? 315 : opts.light, 1);
  Core.outlineStack(buf, [12, 12, 16]);
  if (mask && opts.dim) {
    for (p = 0; p < n * n; p++) {
      d = p * 4;
      if (!buf[d + 3] || (pick[p] && mask[pick[p] - 1])) continue;
      buf[d] = buf[d] * 0.3 + 18; buf[d + 1] = buf[d + 1] * 0.3 + 21; buf[d + 2] = buf[d + 2] * 0.3 + 27;
    }
  }
  if (ghosts) {
    for (p = 0; p < n * n; p++) {
      if (!ghosts[p]) continue;
      d = p * 4;
      var a = buf[d + 3] ? 0.2 : 1, k = buf[d + 3] ? 1 : 0.45;
      buf[d] = buf[d] * (1 - a) + ghost[0] * a * k; buf[d + 1] = buf[d + 1] * (1 - a) + ghost[1] * a * k; buf[d + 2] = buf[d + 2] * (1 - a) + ghost[2] * a * k;
      buf[d + 3] = buf[d + 3] ? 255 : 150;
    }
  }
  return buf;
};
// The voxel under a pixel: [x, y, z], or null where the picture is empty.
View.prototype.under = function (sx, sy) {
  sx = Math.floor(sx); sy = Math.floor(sy);
  if (sx < 0 || sy < 0 || sx >= this.size || sy >= this.size) return null;
  var i = this.pick[sy * this.size + sx] - 1, g = this.grid;
  if (i < 0) return null;
  return [i % g.w, Math.floor(i / g.w) % g.h, Math.floor(i / (g.w * g.h))];
};

window.View = View;
})();
