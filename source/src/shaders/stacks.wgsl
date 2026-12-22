// Appended to slices.wgsl. The atlas, wind, projection, depth and fragment
// functions are shared with the single-slice path.
struct StackLayer {
  ltd: vec4<f32>,
  rect: vec4<u32>,
  misc: vec4<i32>,
}
@group(1) @binding(0) var<storage, read> stack_layers: array<StackLayer>;

@vertex
fn vs_stack(@builtin(vertex_index) vi: u32,
            @location(0) anchor: vec2<f32>, @location(1) rot: vec2<f32>,
            @location(2) time: f32, @location(3) first: u32, @location(4) count: u32) -> Varying {
  let index = vi >> 2u;
  if (index >= count) {
    var empty: Varying;
    empty.pos = vec4<f32>(0.,0.,2.,1.);
    return empty;
  }
  let layer = stack_layers[first + index];
  var ltd = layer.ltd;
  ltd.y = time;
  return stand(vi & 3u, Instance(anchor, vec2<f32>(0.), vec4<f32>(rot, rot), ltd, layer.rect, layer.misc));
}
