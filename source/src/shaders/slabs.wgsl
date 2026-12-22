// Objects that are tinted, see-through or tilted. This file is added to the end of slices.wgsl for a second pipeline
// that draws only them, so that everything else is drawn by slices.wgsl exactly as before.
//
// An object that stands upright is placed and painted by slices.wgsl's own functions and then tinted: it looks as it
// always did, pixel for pixel. Its opacity goes out in the colour's alpha; the light pass blends with it.
//
// A tilted object (pitch and roll) cannot be drawn as flat slices: seen from the side a flat slice is nothing at all.
// Each of its slices is drawn as a slab instead, one slice thick, with the slice's pixels standing in it as little
// blocks. For every screen pixel over the slab the line of sight is followed through it, from the camera's side
// down, until it meets a block. That block's own height above the ground is the pixel's depth, which is the rule
// slices.wgsl has as well (the higher of two things over one pixel is the nearer), so the parts of a tilted object
// hide each other, and upright neighbours, correctly whichever way it has rolled.
//
// The same walk with a line that goes straight down gives the tilted object's shadow on the ground.

struct Slab {
  @location(0) anchor: vec2<f32>,   // these six are slices.wgsl's Instance
  @location(1) part: vec2<f32>,
  @location(2) rot: vec4<f32>,      // tilted: cos, sin of the object's turn on screen times its scale; the rest unused
  @location(3) ltd: vec4<f32>,      // tilted: the shadow's offset in px, the object's animation time, a depth bias, unused
  @location(4) rect: vec4<u32>,
  @location(5) misc: vec4<i32>,
  @location(6) tint: vec4<f32>,     // multiplies the colour; a is the opacity
  @location(7) tilt: vec4<f32>,     // pitch, roll in radians (both 0: upright), how high above the object's base the
                                    // point it tilts about is, in world px, and which slice this is, counted from the base
  @location(8) more: vec4<f32>,     // cos, sin of this part's own turn, how thick a slice is in world px, and px the
                                    // base is raised on screen (altitude and bob)
}

struct SlabVarying {
  @builtin(position) pos: vec4<f32>,
  @location(0) @interpolate(flat) centre: vec4<f32>,   // upright: as in slices.wgsl. Tilted: the pivot on screen, the depth bias
  @location(1) @interpolate(flat) rect: vec4<u32>,
  @location(2) @interpolate(flat) misc: vec4<i32>,
  @location(3) @interpolate(flat) time: f32,
  @location(4) @interpolate(flat) trodden: f32,
  @location(5) @interpolate(flat) lift: f32,
  @location(6) @interpolate(flat) hides: u32,
  @location(7) @interpolate(flat) tint: vec4<f32>,
  // Tilted only. The place in the slab (x, y in slice px from the slice's pivot, z in slices: the slab is -1..0) that
  // is seen at a screen pixel `e` px from the pivot and `h` world px above it is v0 + vx * e.x + vy * e.y + vz * h.
  @location(8) @interpolate(flat) v0: vec4<f32>,       // w: the lowest h that is above the ground
  @location(9) @interpolate(flat) vx: vec4<f32>,       // w: px the pivot is above the ground on screen
  @location(10) @interpolate(flat) vy: vec4<f32>,      // w: px on screen for a world px of height
  @location(11) @interpolate(flat) vz: vec4<f32>,      // w: 1 for a tilted slab, 0 for an upright slice
}

const DEPTH_RANGE: f32 = 1024.0;

// How an object's own space lies on the screen. A place in it is x, y in px from the point it tilts about (x to the
// right of the art, y toward its bottom edge, the object's front) and z px above that point.
struct Frame {
  pivot: vec2<f32>,     // where the point it tilts about is on screen
  squash: f32,
  rise: f32,            // px up the screen for a px of height: 0 for the shadow, which lies on the ground
  turn: vec2<f32>,      // cos, sin of the object's turn on screen
  scale: f32,
  thick: f32,           // world px a slice is thick
  tilt: vec4<f32>,      // sin, cos of the pitch, sin, cos of the roll
  at: vec2<f32>,        // this part's pivot from the object's, in slice px
  part: vec2<f32>,      // cos, sin of this part's own turn
  about: f32,           // world px from the object's base up to the point it tilts about
  z: f32,               // this slice's number: its top is this many slices above the base
}

// Roll first, about the line from the object's back to its front: the top goes toward the right of the art. Then
// pitch, about the line from its left to its right: the top goes toward the front.
fn tilt_fwd(o: vec3<f32>, t: vec4<f32>) -> vec3<f32> {
  let a = vec3<f32>(o.x * t.w + o.z * t.z, o.y, -o.x * t.z + o.z * t.w);
  return vec3<f32>(a.x, a.y * t.y + a.z * t.x, -a.y * t.x + a.z * t.y);
}
fn tilt_inv(q: vec3<f32>, t: vec4<f32>) -> vec3<f32> {
  let a = vec3<f32>(q.x, q.y * t.y - q.z * t.x, q.y * t.x + q.z * t.y);
  return vec3<f32>(a.x * t.w - a.z * t.z, a.y, a.x * t.z + a.z * t.w);
}

// Where a place in the slab is on screen.
fn to_screen(f: Frame, v: vec3<f32>) -> vec2<f32> {
  let q = f.at + vec2<f32>(v.x * f.part.x - v.y * f.part.y, v.x * f.part.y + v.y * f.part.x);
  let o = tilt_fwd(vec3<f32>(q * f.scale, (f.z + v.z) * f.thick - f.about), f.tilt);
  let on_ground = vec2<f32>(o.x * f.turn.x - o.y * f.turn.y, o.x * f.turn.y + o.y * f.turn.x);
  return f.pivot + vec2<f32>(on_ground.x, on_ground.y * f.squash - o.z * f.rise);
}

// The place in the slab that is seen `e` px from the pivot on screen if it is `h` world px above the pivot.
fn to_slab(f: Frame, e: vec2<f32>, h: f32) -> vec3<f32> {
  let on_ground = vec2<f32>(e.x, (e.y + h * f.rise) / f.squash);
  let o = tilt_inv(vec3<f32>(on_ground.x * f.turn.x + on_ground.y * f.turn.y, -on_ground.x * f.turn.y + on_ground.y * f.turn.x, h), f.tilt);
  let q = o.xy / f.scale - f.at;
  return vec3<f32>(q.x * f.part.x + q.y * f.part.y, -q.x * f.part.y + q.y * f.part.x, (o.z + f.about) / f.thick - f.z);
}

@vertex
fn vs_slab(@builtin(vertex_index) vi: u32, in: Slab) -> SlabVarying {
  var out: SlabVarying;
  out.tint = in.tint;
  if (in.tilt.x == 0.0 && in.tilt.y == 0.0) {
    let v = stand(vi, Instance(in.anchor, in.part, in.rot, in.ltd, in.rect, in.misc));
    out.pos = v.pos;
    out.centre = v.centre;
    out.rect = v.rect;
    out.misc = v.misc;
    out.time = v.time;
    out.trodden = v.trodden;
    out.lift = v.lift;
    out.hides = v.hides;
    out.v0 = vec4<f32>(0.0);
    out.vx = vec4<f32>(0.0);
    out.vy = vec4<f32>(0.0);
    out.vz = vec4<f32>(0.0);
    return out;
  }
  let squash = g.view.z;
  // The camera looks down at an angle whose sine is the squash; a px of height shows as its cosine.
  let rise = sqrt(max(1.0 - squash * squash, 0.0));
  let rel = in.anchor - g.cam.xy;
  let turned = vec2<f32>(rel.x * g.cam.z - rel.y * g.cam.w, rel.x * g.cam.w + rel.y * g.cam.z);
  let anchor = floor(vec2<f32>(turned.x + g.view.x * 0.5, turned.y * squash + g.view.y * 0.5) + 0.5) + g.shake.xy;
  let shadow = (in.misc.w & 256) != 0;
  let raised = in.more.w;
  let about = in.tilt.z;

  var f: Frame;
  f.squash = squash;
  f.scale = length(in.rot.xy);
  f.turn = in.rot.xy / f.scale;
  f.thick = in.more.z;
  f.tilt = vec4<f32>(sin(in.tilt.x), cos(in.tilt.x), sin(in.tilt.y), cos(in.tilt.y));
  f.at = in.part;
  f.part = in.more.xy;
  f.about = about;
  f.z = in.tilt.w;
  if (shadow) {
    // every block falls straight down onto the ground, and the shadow slides aside as an upright object's does
    f.pivot = anchor + vec2<f32>(in.ltd.x);
    f.rise = 0.0;
  } else {
    f.pivot = anchor - vec2<f32>(0.0, raised + about * rise);
    f.rise = rise;
  }

  // the quad is the box round the slab's eight corners on screen, and a px more
  let lo = vec2<f32>(in.misc.xy);
  let hi = lo + vec2<f32>(in.rect.zw);
  var least = vec2<f32>(1e9);
  var most = vec2<f32>(-1e9);
  for (var i = 0u; i < 8u; i++) {
    let s = to_screen(f, vec3<f32>(select(lo.x, hi.x, (i & 1u) != 0u), select(lo.y, hi.y, (i & 2u) != 0u), -f32((i >> 2u) & 1u)));
    least = min(least, s);
    most = max(most, s);
  }
  let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
  let s = mix(floor(least) - 1.0, ceil(most) + 1.0, corner);
  out.pos = vec4<f32>(s.x / g.view.x * 2.0 - 1.0, 1.0 - s.y / g.view.y * 2.0, 0.5, 1.0);

  let v0 = to_slab(f, vec2<f32>(0.0), 0.0);
  // what is under the ground is not drawn and casts no shadow. (Looking straight down nothing has a height on screen.)
  var lowest = -1e9;
  if (rise > 1e-3) { lowest = -(about + raised / rise); }
  out.v0 = vec4<f32>(v0, lowest);
  out.vx = vec4<f32>(to_slab(f, vec2<f32>(1.0, 0.0), 0.0) - v0, raised + about * rise);
  out.vy = vec4<f32>(to_slab(f, vec2<f32>(0.0, 1.0), 0.0) - v0, rise);
  out.vz = vec4<f32>(to_slab(f, vec2<f32>(0.0), 1.0) - v0, 1.0);
  out.centre = vec4<f32>(f.pivot, in.ltd.z, 0.0);
  out.rect = in.rect;
  out.misc = in.misc;
  out.time = in.ltd.y;
  out.trodden = 0.0;
  out.lift = 0.0;
  out.hides = 0u;
  return out;
}

struct SlabTargets {
  @location(0) colour: vec4<f32>,
  @location(1) info: vec4<u32>,
  @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_slab(in: SlabVarying) -> SlabTargets {
  let as_slice = Varying(in.pos, in.centre, in.rect, in.misc, in.time, in.trodden, in.lift, in.hides);
  var out: SlabTargets;
  if (in.vz.w == 0.0) {
    let t = paint(as_slice, slice_texel(as_slice));
    out.colour = t.colour * in.tint;
    out.info = t.info;
    out.depth = in.pos.z;
    return out;
  }

  // The line of sight through this pixel, as places in the slab: `start` where it is level with the pivot, `dir` for
  // every world px higher. The part of it inside the slab's box, and above the ground, is h0..h1.
  let e = in.pos.xy - in.centre.xy;
  let start = in.v0.xyz + in.vx.xyz * e.x + in.vy.xyz * e.y;
  let dir = in.vz.xyz;
  let lo = vec3<f32>(vec2<f32>(in.misc.xy), -1.0);
  let hi = vec3<f32>(vec2<f32>(in.misc.xy) + vec2<f32>(in.rect.zw), 0.0);
  var h0 = in.v0.w;
  var h1 = 1e9;
  for (var i = 0; i < 3; i++) {
    if (abs(dir[i]) < 1e-6) {
      if (start[i] < lo[i] || start[i] > hi[i]) { discard; }
    } else {
      let a = (lo[i] - start[i]) / dir[i];
      let b = (hi[i] - start[i]) / dir[i];
      h0 = max(h0, min(a, b));
      h1 = min(h1, max(a, b));
    }
  }
  if (h0 > h1) { discard; }

  // Walk it from the top (the end nearer the camera) down, from one slice pixel to the next, to the first that is
  // painted. A slab seen from above is crossed in a step or two; one seen from the side takes as many steps as the
  // slice is wide, but then it covers only a line of the screen.
  let cell_lo = in.misc.xy;
  let cell_hi = in.misc.xy + vec2<i32>(in.rect.zw) - 1;
  var cell = clamp(vec2<i32>(floor(start.xy + dir.xy * h1)), cell_lo, cell_hi);
  var stride = vec2<i32>(0);
  if (abs(dir.x) >= 1e-6) { stride.x = select(1, -1, dir.x > 0.0); }
  if (abs(dir.y) >= 1e-6) { stride.y = select(1, -1, dir.y > 0.0); }
  var h = h1;
  var texel = vec4<f32>(0.0);
  var found = false;
  let most = i32(in.rect.z + in.rect.w) + 2;
  for (var n = 0; n < most; n++) {
    texel = textureLoad(atlas, vec2<i32>(in.rect.xy) + cell - cell_lo, 0);
    if (texel.a * 255.0 >= 0.5) { found = true; break; }
    // the heights at which the line leaves this slice pixel sideways
    var hx = -2e9;
    var hy = -2e9;
    if (stride.x != 0) { hx = (f32(cell.x + max(stride.x, 0)) - start.x) / dir.x; }
    if (stride.y != 0) { hy = (f32(cell.y + max(stride.y, 0)) - start.y) / dir.y; }
    let next = max(hx, hy);
    if (next < h0) { break; }
    if (hx >= hy) { cell.x += stride.x; } else { cell.y += stride.y; }
    if (cell.x < cell_lo.x || cell.y < cell_lo.y || cell.x > cell_hi.x || cell.y > cell_hi.y) { break; }
    h = min(h, next);
  }
  if (!found) { discard; }

  let t = paint(as_slice, texel);
  out.colour = t.colour * in.tint;
  out.info = t.info;
  if ((in.misc.w & 256) != 0) {
    out.depth = 0.5 / DEPTH_RANGE;
  } else {
    // px above the ground on screen, as for an upright slice
    out.depth = clamp((in.vx.w + h * in.vy.w + 1.0) / DEPTH_RANGE + in.centre.z, 0.0, 1.0);
  }
  return out;
}
