// Flat sprites: upright pictures that stand on a ground point. One instanced quad each, two uses:
//
//   fs_solid  characters, in the same pass as the slices: colour + info + depth, so they are lit, outlined and
//             hidden by (or hide) stacked objects like anything else. Also their blob shadows.
//   fs_fx     effects, in a pass of their own: tested against the scene's depth but not written to it, blended
//             into an `fx` picture the light pass lays over the finished scene, plus a `glow` picture of the
//             pixels that shine, which the halo pass treats as lamps.
//
// Depth follows the slices' rule. A slice raised L px wins over one raised less. A sprite pixel R px above the
// sprite's ground point is, on screen, where a slice raised R px over that same ground line would be, so its depth
// is R (plus how high the sprite floats): whatever stands in front of the ground line covers it, whatever stands
// behind is covered by it.

// The start of the Globals in slices.wgsl; nothing further down is used here.
struct Globals {
  view: vec4<f32>,     // width, height of the low-res picture, squash, unused
  cam: vec4<f32>,      // centre x, y in the world, cos and sin of the camera turn
  shake: vec4<f32>,    // whole px the picture is knocked aside this frame (x, y), unused
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;

const DEPTH_RANGE: f32 = 1024.0;
const OBJECT: u32 = 16u;
const SHADOW_INFO: u32 = 8u;
// instance flags
const ADDITIVE: i32 = 1;
const GLOW: i32 = 2;
const BLOB: i32 = 4;       // a blob shadow: misc.xy are its radii, nothing is read from the atlas

struct Instance {
  @location(0) anchor: vec2<f32>,   // the ground point in the world
  @location(1) lss: vec4<f32>,      // lift in px (blob: its slide), scale, spin on screen in radians, depth bias in px
  @location(2) rect: vec4<u32>,     // x, y in the atlas and width, height of the cell
  @location(3) misc: vec4<i32>,     // pivot x, y in the cell (blob: radii), height for the lighting, flags
  @location(4) tint: vec4<f32>,     // multiplies the colour; a is the opacity
  @location(5) extra: vec4<f32>,    // flash 0..1 toward white, unused
}

struct Varying {
  @builtin(position) pos: vec4<f32>,
  @location(0) local: vec2<f32>,                      // px from the cell's corner (blob: from its centre)
  @location(1) rise: f32,                             // px above the ground point on screen
  @location(2) @interpolate(flat) rect: vec4<u32>,
  @location(3) @interpolate(flat) misc: vec4<i32>,
  @location(4) @interpolate(flat) tint: vec4<f32>,
  @location(5) @interpolate(flat) more: vec4<f32>,    // flash, lift, depth bias, unused
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, in: Instance) -> Varying {
  let squash = g.view.z;
  let rel = in.anchor - g.cam.xy;
  let turned = vec2<f32>(rel.x * g.cam.z - rel.y * g.cam.w, rel.x * g.cam.w + rel.y * g.cam.z);
  // whole pixels, as objects snap
  var c = floor(vec2<f32>(turned.x + g.view.x * 0.5, turned.y * squash + g.view.y * 0.5) + 0.5) + g.shake.xy;
  let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
  var out: Varying;
  out.rect = in.rect;
  out.misc = in.misc;
  out.tint = in.tint;
  out.more = vec4<f32>(in.extra.x, in.lss.x, in.lss.w, 0.0);
  var s: vec2<f32>;
  if ((in.misc.w & BLOB) != 0) {
    let radii = vec2<f32>(in.misc.xy);
    let r = mix(-radii, radii, corner);
    s = c + vec2<f32>(in.lss.x, in.lss.x * 0.5) + r;
    out.local = r;
    out.rise = 0.0;
  } else {
    c.y -= floor(in.lss.x + 0.5);
    let lo = -vec2<f32>(in.misc.xy);
    let r = mix(lo, lo + vec2<f32>(in.rect.zw), corner);
    let cs = cos(in.lss.z);
    let sn = sin(in.lss.z);
    let q = vec2<f32>(r.x * cs - r.y * sn, r.x * sn + r.y * cs) * in.lss.y;
    s = c + q;
    out.local = r - lo;
    out.rise = -q.y;
  }
  out.pos = vec4<f32>(s.x / g.view.x * 2.0 - 1.0, 1.0 - s.y / g.view.y * 2.0, 0.0, 1.0);
  return out;
}

fn depth_of(in: Varying) -> f32 {
  return (max(in.more.y + in.rise, 0.0) + 1.0 + in.more.z) / DEPTH_RANGE;
}

// The cell pixel under this screen pixel; a is 0 outside the cell.
fn texel_of(in: Varying) -> vec4<f32> {
  let cell = vec2<i32>(floor(in.local));
  if (cell.x < 0 || cell.y < 0 || cell.x >= i32(in.rect.z) || cell.y >= i32(in.rect.w)) { return vec4<f32>(0.0); }
  return textureLoad(atlas, vec2<i32>(in.rect.xy) + cell, 0);
}

struct Solid {
  @location(0) colour: vec4<f32>,
  @location(1) info: vec4<u32>,
  @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_solid(in: Varying) -> Solid {
  var out: Solid;
  if ((in.misc.w & BLOB) != 0) {
    let e = in.local / vec2<f32>(in.misc.xy);
    if (dot(e, e) > 1.0) { discard; }
    out.colour = vec4<f32>(0.0, 0.0, 0.0, in.tint.a);
    out.info = vec4<u32>(0u, SHADOW_INFO, 0u, 0u);
    out.depth = 0.5 / DEPTH_RANGE;
    return out;
  }
  let texel = texel_of(in);
  if (texel.a < 0.5) { discard; }
  // the opacity is 1 for every solid sprite; a see-through one is drawn into pictures of its own (see_through.wgsl)
  out.colour = vec4<f32>(texel.rgb * in.tint.rgb, in.tint.a);
  // light scale 1; the flash rides in the high byte and is applied after the lighting
  out.info = vec4<u32>(u32(in.misc.z), OBJECT | 1u | (u32(in.more.x * 255.0 + 0.5) << 8u), 0u, 0u);
  out.depth = depth_of(in);
  return out;
}

struct Fx {
  @location(0) fx: vec4<f32>,      // colour times opacity, and how much of the scene behind it hides
  @location(1) glow: vec4<f32>,    // the same colour again if it shines, else nothing
  @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_fx(in: Varying) -> Fx {
  let texel = texel_of(in);
  let a = texel.a * in.tint.a;
  if (a <= 0.0) { discard; }
  let rgb = mix(texel.rgb * in.tint.rgb, vec3<f32>(1.0), in.more.x) * a;
  var out: Fx;
  out.fx = vec4<f32>(rgb, select(a, 0.0, (in.misc.w & ADDITIVE) != 0));
  out.glow = select(vec4<f32>(0.0), vec4<f32>(rgb, a), (in.misc.w & GLOW) != 0);
  out.depth = depth_of(in);
  return out;
}
