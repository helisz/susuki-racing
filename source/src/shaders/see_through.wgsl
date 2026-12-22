// See-through objects and sprites. This file is added to the end of light.wgsl.
//
// They are drawn after everything solid into a colour and an info picture of their own, tested against the solid
// things' depth and against each other. So each pixel of those pictures holds the front surface of the nearest
// see-through thing that no solid thing hides, with its opacity in the colour's alpha. `st_over` lights that surface
// the way `light` lights an object and lays it, once, over what `light` made of the solid picture. That is why a tall
// stack is evenly see-through, however many of its slices lie over one another on screen.
//
// Only frames that have something see-through use the entry points here; all others run fs_light and fs_light_fx.

@group(0) @binding(6) var st_colour_tex: texture_2d<f32>;   // colour, and how solid
@group(0) @binding(7) var st_info_tex: texture_2d<u32>;     // height and flags, as in info_tex

fn st_info_at(p: vec2<i32>) -> vec2<u32> {
  let size = vec2<i32>(textureDimensions(st_info_tex));
  if (p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y) { return vec2<u32>(0u); }
  return textureLoad(st_info_tex, p, 0).rg;
}
// The height the lighting compares with: of the see-through thing at a pixel or of the solid one, whichever is higher.
fn st_height_at(p: vec2<i32>) -> i32 { return max(i32(st_info_at(p).r), height_at(p)); }
// How solid the see-through object at a pixel is; 0 where there is none.
fn st_object_at(p: vec2<i32>) -> f32 {
  if ((st_info_at(p).g & OBJECT) == 0u) { return 0.0; }
  return textureLoad(st_colour_tex, p, 0).a;
}

// `under` (0..255) is the pixel `light` has made so far from the solid picture, whose info is `me`, before the time
// of day. Returns it with the outlines and shadows of the see-through things on it: they lie on the ground, so the
// time of day and the lights colour them with it.
fn st_under(p: vec2<i32>, under: vec3<f32>, me: vec2<u32>) -> vec3<f32> {
  let i = st_info_at(p);
  if ((i.g & OBJECT) != 0u || (me.g & OBJECT) != 0u) { return under; }
  // its outline, as see-through as the object is, on the ground and on shadows but not across solid things
  if (g.light.z > 0.5) {
    let a = max(max(st_object_at(p + vec2<i32>(-1, 0)), st_object_at(p + vec2<i32>(1, 0))), max(st_object_at(p + vec2<i32>(0, -1)), st_object_at(p + vec2<i32>(0, 1))));
    if (a > 0.0) { return mix(under, vec3<f32>(6.0, 8.0, 14.0), a); }
  }
  // its shadow, as much lighter than a solid thing's as the object is see-through. Where a solid thing's shadow lies
  // already the ground gets no darker.
  if ((i.g & SHADOW) != 0u && (me.g & SHADOW) == 0u) {
    return under * (1.0 - textureLoad(st_colour_tex, p, 0).a * 120.0 / 255.0);
  }
  return under;
}

// The time of day and the lights near by on a see-through pixel `height` px above the ground: what `light` does to
// a solid one, with the same numbers.
fn st_grade(colour: vec3<f32>, pos: vec2<f32>, height: f32) -> vec3<f32> {
  if (g.grade_mul.w <= 0.5) { return colour; }
  var out = colour * g.grade_mul.rgb + g.grade_add.rgb;
  let count = i32(g.grade_add.w);
  if (count > 0) {
    let w = world_at(pos + vec2<f32>(0.0, height));
    let speck = grain(pos, false);   // as for any object: its light is not dithered in a pattern
    var lit_by = vec3<f32>(0.0);
    var share = 0.0;
    for (var n = 0; n < count; n++) {
      let l = g.lights[n];
      let d = length(w - l.xy) / l.z;
      if (d >= 1.0) { continue; }
      let a = floor((1.0 - d) * (1.0 - d) * l.w * g.weather.w + 0.5 + (speck - 0.5) * 0.6) / g.weather.w;
      lit_by += g.light_col[n].rgb * a;
      share += a;
    }
    if (share > 0.0) { out = mix(out, colour * (lit_by / share) * 1.12, min(share, 1.0)); }
  }
  return out;
}

// `under` is the pixel `light` has made from the solid picture, with the time of day in it, and `acc` the lamps' halo
// there. Returns it with the see-through picture laid over it. The see-through pixel is shaded, lit and coloured by
// the time of day for itself, so a see-through lamp glows by night whatever is behind it, and what stands in front
// of a solid lamp is as dark as the night makes it.
fn st_over(pos: vec2<f32>, under: vec3<f32>, acc: vec3<f32>) -> vec3<f32> {
  let p = vec2<i32>(pos);
  let i = st_info_at(p);
  if ((i.g & OBJECT) == 0u) { return under; }
  let texel = textureLoad(st_colour_tex, p, 0);
  var colour = texel.rgb * 255.0;
  let lamp = (i.g & LAMP) != 0u;
  if (g.light.w > 0.5 && !lamp) {
    // the shading of `light`, with the same numbers
    let k = i32(i.g & 3u);
    let h = i32(i.r);
    let lx = g.light.x;
    let ly = g.light.y;
    let wx = abs(lx);
    var sx = 0;
    if (lx > 0.2) { sx = 1; } else if (lx < -0.2) { sx = -1; }
    var f = 1.0;
    if (st_height_at(p + vec2<i32>(0, -1)) > h) { f = 0.82 + 0.3 * ly; }
    if (sx != 0) {
      let toward = st_height_at(p + vec2<i32>(sx * 2 * k, 0));
      let away = st_height_at(p - vec2<i32>(sx * 2 * k, 0));
      if (toward >= h + 2 * k) { f *= 1.0 - 0.38 * wx; }
      else if (toward < h - k) { f *= 1.0 + 0.28 * wx; }
      if (away < h - k && toward >= h - k) { f *= 1.0 - 0.16 * wx; }
    }
    if (ly < -0.2 && st_height_at(p + vec2<i32>(0, -3 * k)) > h + 4 * k) { f *= 1.0 + 0.3 * ly; }
    if (ly > 0.2 && st_height_at(p + vec2<i32>(0, 3 * k)) > h + k) { f *= 1.0 - 0.3 * ly; }
    f *= 0.92;
    colour = px(colour * f * vec3<f32>(0.95, 1.0, 1.06));
  }
  if (!lamp) {
    if (max(acc.r, max(acc.g, acc.b)) >= 3.0) { colour = px(colour + acc); }
    colour = st_grade(colour, pos, f32(i.r));
  }
  let flash = i.g >> 8u;
  if (flash != 0u) { colour = mix(colour, vec3<f32>(255.0), f32(flash) / 255.0); }
  return mix(under, colour, texel.a);
}

@fragment
fn fs_light_st(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> { return light(pos, false, true); }

@fragment
fn fs_light_fx_st(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> { return light(pos, true, true); }
