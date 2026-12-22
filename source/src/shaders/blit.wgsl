// Stretches the finished low-res picture over the window.
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct Out {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
  let c = vec2<f32>(f32(i32(vi & 1u) * 2), f32(i32(vi >> 1u) * 2));
  var out: Out;
  out.pos = vec4<f32>(c * 2.0 - 1.0, 0.0, 1.0);
  out.uv = vec2<f32>(c.x, 1.0 - c.y);
  return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
  return textureSampleLevel(picture, samp, in.uv, 0.0);
}
