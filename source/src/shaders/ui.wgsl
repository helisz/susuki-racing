// The UI: flat rectangles and letters, drawn over the finished low-res picture, so a UI pixel is a picture pixel.
struct Globals {
  view: vec4<f32>,     // width, height of the picture
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var font: texture_2d<f32>;

struct Quad {
  @location(0) rect: vec4<f32>,     // x, y, width, height in picture px, from the top left
  @location(1) uv: vec4<f32>,       // the letter's place in the font picture: x, y, width, height (width 0: a plain rectangle)
  @location(2) colour: vec4<f32>,
}
struct Varying {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) @interpolate(flat) plain: u32,
  @location(2) @interpolate(flat) colour: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, in: Quad) -> Varying {
  let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
  let p = in.rect.xy + corner * in.rect.zw;
  var out: Varying;
  out.pos = vec4<f32>(p.x / g.view.x * 2.0 - 1.0, 1.0 - p.y / g.view.y * 2.0, 0.0, 1.0);
  out.uv = in.uv.xy + corner * in.uv.zw;
  out.plain = u32(in.uv.z == 0.0);
  out.colour = in.colour;
  return out;
}

@fragment
fn fs(in: Varying) -> @location(0) vec4<f32> {
  if (in.plain == 0u && textureLoad(font, vec2<i32>(floor(in.uv)), 0).r < 0.5) { discard; }
  return in.colour;
}
