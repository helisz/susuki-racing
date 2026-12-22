//! The GPU side. One frame is four or five passes over a low-res picture, then an optional stretch to the window:
//!
//! 1. `slices`   every slice of every object, one instanced quad each, into colour + info + depth; then the solid
//!               flat sprites (characters and their blob shadows) into the same three targets
//! 2. `effects`  only when there are any: blended flat sprites, tested against that depth, into `fx` + `glow`
//! 3. `lamps`    1/8 size: which blocks hold glowing pixels
//! 4. `spread`   1/8 size: the same, widened, so the next pass knows where a halo can reach
//! 5. `light`    lighting, outline, halo, ground and shadows, per pixel, with the effects laid over the result
//!
//! Objects that are tinted, see-through or tilted (`Extras`) are drawn by a pipeline of their own, `slabs`: the solid
//! ones in pass 1, the see-through ones after the effects into two pictures of their own, which a second light
//! pipeline lays over the solid picture. A frame without any runs exactly the passes above.
//!
//! The picture is low-res on purpose: one picture pixel is one slice pixel, as in the skill's viewer.

mod stacks;

use crate::assets::{Assets, ATLAS_W};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// The formats of what a frame is drawn into, for a game that draws a pass of its own (`Renderer::draw_with`).
pub const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const INFO: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Uint;
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const LAMPS: wgpu::TextureFormat = wgpu::TextureFormat::R8Uint;

/// Lifts are divided by this to make a depth, so nothing may be raised further than this many px.
pub const DEPTH_RANGE: f32 = 1024.0;
pub const FLAG_SHADOW: i16 = 256;
/// `Instance::misc[3]`: the object is drawn at a scale other than 1. Its `rot` then carries the scale: the first
/// pair is cos, sin times the scale, the second pair cos, sin divided by it.
pub const FLAG_SCALED: i16 = i16::MIN;
/// Room in `Globals` for things that push swaying objects aside.
pub const MAX_PUSHERS: usize = 16;
/// Lights the light pass can shine at once: the scene's nearest to the camera.
pub const MAX_LIGHTS: usize = 16;
/// `Instance::misc[3]` bits for a flash of 0..1: 63 steps toward white, above the shadow bit.
pub fn flash_flags(flash: f32) -> i16 {
    ((flash.clamp(0.0, 1.0) * 63.0 + 0.5) as i16) << 9
}

/// `SpriteInstance::misc[3]` bits.
pub const SPRITE_ADDITIVE: i16 = 1;
pub const SPRITE_GLOW: i16 = 2;
/// A blob shadow: `misc[0..2]` are its radii and nothing is read from the atlas.
pub const SPRITE_BLOB: i16 = 4;

/// One flat sprite on screen (a character, its blob shadow, an effect or a particle). 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SpriteInstance {
    /// The ground point in the world.
    pub anchor: [f32; 2],
    /// Px above the ground (for a blob shadow: how far it slides), scale, spin on screen in radians, and px added
    /// to the depth so an effect is not cut by the thing it sits on.
    pub lss: [f32; 4],
    /// x, y in the sprite atlas and width, height of the cell.
    pub rect: [u16; 4],
    /// The cell's pivot x, y (blob: radii x, y), the height the lighting sees, flags.
    pub misc: [i16; 4],
    /// Multiplies the colour; the last byte is the opacity (effects only).
    pub tint: [u8; 4],
    /// Flash toward white 0..255, then unused.
    pub extra: [u8; 4],
}

/// One slice on screen. 64 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    /// The object's place in the world.
    pub anchor: [f32; 2],
    /// This slice's pivot relative to the object's pivot, in slice px (zero for the body).
    pub part: [f32; 2],
    /// cos, sin of the object's turn on screen, then cos, sin of this slice's turn.
    pub rot: [f32; 4],
    /// Lift in px (for a shadow: its offset), the object's animation time, depth, and bend: how many px this slice
    /// moves sideways when the wind or a pusher leans its object right over (0 for anything that does not sway).
    pub ltd: [f32; 4],
    /// x, y in the atlas and width, height of the trimmed slice.
    pub rect: [u16; 4],
    /// Trimmed rectangle's corner relative to the pivot (x, y), height, flags: blink base | light scale << 6 | shadow
    /// | `flash_flags`.
    pub misc: [i16; 4],
}

/// One slice of an object that is tinted, see-through or tilted. 100 bytes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Slab {
    /// As for any slice. Of a tilted object: `rot` is cos, sin of the object's turn on screen times its scale, then
    /// unused; `ltd` is its shadow's offset in px, the animation time, a depth bias for parts and unused.
    pub slice: Instance,
    /// Multiplies the colour; the last byte is the opacity.
    pub tint: [u8; 4],
    /// Pitch and roll in radians (both 0: upright), how far above the object's base the point it tilts about is, in
    /// world px, and which slice this is, counted from the base.
    pub tilt: [f32; 4],
    /// cos, sin of this part's own turn, how thick a slice is in world px, and px the base is raised on screen
    /// (altitude and bob). Unused for an upright object.
    pub more: [f32; 4],
}

/// What a frame draws besides plain slices and sprites: `Scene::emit_with` and `Scene::emit_sprites_with` fill it,
/// `Renderer::set_extras` takes it. Keep one between frames, so that nothing is allocated.
#[derive(Default)]
pub struct Extras {
    pub(crate) batch: stacks::Batch,
    /// Slices of solid objects that are tinted or tilted.
    pub slabs: Vec<Slab>,
    /// Slices of see-through objects.
    pub see_through: Vec<Slab>,
    /// See-through flat sprites and their blob shadows.
    pub sprites: Vec<SpriteInstance>,
    /// Kept between objects so that `Scene::emit_with` allocates nothing.
    pub(crate) scratch: Vec<Instance>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.batch.slices == 0 && self.slabs.is_empty() && self.see_through.is_empty() && self.sprites.is_empty()
    }
    /// Logical layer count and upload size of the shared scenery.
    pub fn shared(&self) -> (usize, usize) {
        (self.batch.slices, self.batch.bytes())
    }
    /// The object in view that ended the shared scenery, an index into `Scene::objects`: it and what is stored after
    /// it were drawn the ordinary way. `None` when everything that could be shared was, or nothing is shared.
    pub fn shared_ended(&self) -> Option<usize> {
        self.batch.ended
    }
    /// Slices in all extra draws, including the shared scenery.
    pub fn slices(&self) -> usize {
        self.slabs.len() + self.see_through.len() + self.batch.slices
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Globals {
    /// Picture width, height, squash, unused.
    pub view: [f32; 4],
    /// Camera centre x, y in the world, cos and sin of its turn.
    pub cam: [f32; 4],
    /// Screen shake: whole px the picture is knocked aside this frame (x, y), then how far the ground has moved across the
    /// screen since the first frame, which `Renderer::draw` fills in.
    pub shake: [f32; 4],
    /// Light direction x, y on screen, outline on, lighting on.
    pub light: [f32; 4],
    /// 0 flat colour / 1 city streets / 2 meadow. Streets: street pitch x, y, unused. Meadow: how far the path
    /// swings either side, the length of one swing, half the path's width, all in px.
    pub ground: [f32; 4],
    /// Streets: block width, height, unused. Meadow: the yard's middle x, y and radius (the path runs south from it).
    pub ground2: [f32; 4],
    /// Flat ground colour, 0..255.
    pub bg: [f32; 4],
    /// World width, height.
    pub world: [f32; 4],
    /// Wind direction x, y in the world (length 1), strength (how far a full gust leans a swaying top, 0..1), time in seconds.
    pub wind: [f32; 4],
    /// Gust length in px (crest to crest), gust speed in px a second, number of pushers in use, unused.
    pub wind2: [f32; 4],
    /// Things swaying objects lean away from: x, y in the world, radius in px, strength (1 leans a top right over).
    pub pushers: [[f32; 4]; MAX_PUSHERS],
    pub blink: [[f32; 4]; 128],
    /// The time of day's colour: every pixel but a lamp's is multiplied by rgb (w: 1 if there is a grade at all)...
    pub grade_mul: [f32; 4],
    /// ...and has this added, 0..255 (w: number of lights in use).
    pub grade_add: [f32; 4],
    /// Lights: x, y in the world, radius in px, strength 0..1 (how far it takes what it lights back to its own colours).
    pub lights: [[f32; 4]; MAX_LIGHTS],
    /// Their colours, 0..1.
    pub light_col: [[f32; 4]; MAX_LIGHTS],
    /// A stream across the meadow: the y it runs along, how far it swings either side, the px one swing takes, and
    /// half its width (0: no stream).
    pub water: [f32; 4],
    /// Rain 0..1, fog 0..1, the dither pattern's size (0: noise), steps of brightness in a light.
    pub weather: [f32; 4],
    /// The ground's tile layer, which `Renderer::draw` fills in from the map given to `Renderer::set_tiles`: the
    /// map's corner x, y in the world, px along a tile (0: no tiles), tiles in a row of the sheet.
    pub tiles: [f32; 4],
    /// The same: cells across and down the map, tiles on the sheet, unused.
    pub tiles2: [f32; 4],
    /// Shadows on the ground: px either side of a shadow's edge that are dithered (0: a hard edge), unused.
    pub shadow: [f32; 4],
}

/// When in a frame a game's own pass is asked for (`Renderer::draw_with`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stage {
    /// After the objects and solid sprites, before the light: what is drawn into `colour`, `info` and `depth` now
    /// is lit, outlined and shadowed like the engine's own things.
    Scene,
    /// After the light and the effects, before the UI: what is drawn into `picture` now is seen as it is drawn.
    /// `depth` still holds the scene's, to test against.
    Picture,
}

/// What a game's own pass may draw into. Begin a render pass with `LoadOp::Load` and `StoreOp::Store` on what
/// you use, or the engine's work is lost.
pub struct Views<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    /// The low-res picture's width and height.
    pub size: (u32, u32),
    /// Every object pixel's own colour, before light (`COLOUR`).
    pub colour: &'a wgpu::TextureView,
    /// Height and flags of every pixel, as `shaders/slices.wgsl` describes them (`INFO`): red is the height above
    /// the ground plus one, green 16 for an object's pixel, and 0, 0 is bare ground, which the light pass paints.
    pub info: &'a wgpu::TextureView,
    /// The depth the engine tests with (`DEPTH`): greater is nearer, 0 is the bare ground, and an object's slice has
    /// what `Instance::ltd[2]` says.
    pub depth: &'a wgpu::TextureView,
    /// The finished picture (`COLOUR`). Only at `Stage::Picture` is there anything in it.
    pub picture: &'a wgpu::TextureView,
}

/// The passes `Renderer::pass_times` reports, in order.
pub const PASSES: usize = 5;

pub async fn open_gpu(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| format!("no graphics adapter: {e}"))?;
    // pass timing is read back by waiting on the GPU, which a browser does not allow
    let features = if cfg!(target_arch = "wasm32") { wgpu::Features::empty() } else { adapter.features() & wgpu::Features::TIMESTAMP_QUERY };
    let limits = wgpu::Limits { max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d, ..Default::default() };
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor { label: None, required_features: features, required_limits: limits, ..Default::default() })
        .await
        .map_err(|e| format!("no graphics device: {e}"))?;
    Ok((adapter, device, queue))
}

struct Targets {
    size: (u32, u32),
    colour: wgpu::TextureView,
    info: wgpu::TextureView,
    depth: wgpu::TextureView,
    lamps: wgpu::TextureView,
    spread: wgpu::TextureView,
    fx: wgpu::TextureView,
    glow: wgpu::TextureView,
    picture: wgpu::Texture,
    picture_view: wgpu::TextureView,
    /// The see-through things' colour (with their opacity) and info.
    st_colour: wgpu::TextureView,
    st_info: wgpu::TextureView,
    lamps_bind: wgpu::BindGroup,
    spread_bind: wgpu::BindGroup,
    light_bind: wgpu::BindGroup,
    blit_bind: [wgpu::BindGroup; 2],
}

pub struct Renderer {
    /// Where the camera looked in the last frame, and how far the ground has moved across the screen (`Globals::shake`).
    looked_at: Option<[f32; 2]>,
    moved: [f32; 2],
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    globals: wgpu::Buffer,
    instances: wgpu::Buffer,
    capacity: usize,
    slices_bind: wgpu::BindGroup,
    slices: wgpu::RenderPipeline,
    slices_layout: wgpu::BindGroupLayout,
    stacks: Option<stacks::Gpu>,
    /// Solid sprites then effects, each with room for `.1` instances.
    sprite_buffers: [(wgpu::Buffer, usize); 2],
    sprites_bind: wgpu::BindGroup,
    sprite_atlas: wgpu::Texture,
    sprites: wgpu::RenderPipeline,
    effects: wgpu::RenderPipeline,
    lamps: wgpu::RenderPipeline,
    spread: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    /// The lamps and light passes for a frame with effects: they read the effects pass's two pictures as well.
    lamps_fx: wgpu::RenderPipeline,
    light_fx: wgpu::RenderPipeline,
    /// Tinted, see-through and tilted objects: their pipeline, their slices (solid first, then see-through) and the
    /// see-through sprites, each buffer with how many it has room for, and the light pass that lays the see-through
    /// pictures over the solid one, without and with effects.
    slabs: wgpu::RenderPipeline,
    slab_buffer: (wgpu::Buffer, usize),
    st_sprites: (wgpu::Buffer, usize),
    light_st: [wgpu::RenderPipeline; 2],
    /// What `set_extras` left for the next `draw`: solid slabs, see-through slabs, see-through sprites.
    extras: [usize; 3],
    blit: Option<wgpu::RenderPipeline>,
    /// Where in the window the picture is drawn (x, y, width, height in screen px); `None` stretches it over all of it.
    pub blit_area: Option<[f32; 4]>,
    layouts: [wgpu::BindGroupLayout; 4],
    samplers: [wgpu::Sampler; 2],
    targets: Targets,
    /// Whether the last frame had an effects pass.
    fx_drawn: bool,
    /// The UI: its pipeline, the font, the quads and how many there is room for and how many to draw.
    ui: (wgpu::RenderPipeline, wgpu::BindGroup, wgpu::Buffer, usize, usize),
    /// The ground's tile layer: bind group 1 of the light pass.
    tiles: crate::tiles::TileGpu,
    /// Timestamp queries around the passes, when the adapter has them.
    timing: Option<(wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer)>,
    pub max_size: u32,
    /// The font picture, for a second UI.
    font: wgpu::TextureView,
    /// A UI drawn at the window's resolution over the stretched picture: made the first time `set_hud` is given one.
    hud: Option<Hud>,
    /// The format of what the picture is stretched onto: the window's, or the picture's own without a window.
    screen_format: wgpu::TextureFormat,
    /// Without a window: the stretched picture with the HUD over it that `read_screen` made last.
    screen: Option<(wgpu::Texture, wgpu::TextureView)>,
}

/// A UI at the resolution of the window (`Renderer::set_hud`).
struct Hud {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    /// The UI's width and height in its own px, where the picture's UI reads the picture's size.
    size: wgpu::Buffer,
    quads: wgpu::Buffer,
    capacity: usize,
    count: usize,
}

/// The UI's bind group layout (a size and the font) and its pipeline for a target of this format.
fn ui_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ui"),
        entries: &[uniform_entry(), tex_entry(1, wgpu::TextureSampleType::Float { filterable: false })],
    });
    let module = device.create_shader_module(wgpu::include_wgsl!("shaders/ui.wgsl"));
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ui"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("ui"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<crate::ui::UiQuad>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm8x4],
            })],
        },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::COLOR })],
        }),
        multiview_mask: None,
        cache: None,
    });
    (layout, pipeline)
}

fn tex_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

fn uniform_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn target(format: wgpu::TextureFormat) -> Option<wgpu::ColorTargetState> {
    Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
}

fn full_screen(
    device: &wgpu::Device, label: &str, layout: &wgpu::BindGroupLayout, module: &wgpu::ShaderModule, entry: &str, format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pl),
        vertex: wgpu::VertexState { module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[target(format)] }),
        multiview_mask: None,
        cache: None,
    })
}

fn colour_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder, view: &'a wgpu::TextureView, timing: &'a Option<(wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer)>, slot: u32,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: stamps(timing, slot),
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

fn stamps(timing: &Option<(wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer)>, slot: u32) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
    timing.as_ref().map(|(set, _, _)| wgpu::RenderPassTimestampWrites {
        query_set: set,
        beginning_of_pass_write_index: Some(slot * 2),
        end_of_pass_write_index: Some(slot * 2 + 1),
    })
}

fn slice_pipeline(
    device: &wgpu::Device, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, entry: &str,
    topology: wgpu::PrimitiveTopology, stride: u64, attributes: &[wgpu::VertexAttribute],
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("slices"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: stride,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes,
            })],
        },
        primitive: wgpu::PrimitiveState { topology, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[target(COLOUR), target(INFO)],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Renderer {
    pub fn new(
        adapter: &wgpu::Adapter, device: wgpu::Device, queue: wgpu::Queue, assets: &Assets, window_format: Option<wgpu::TextureFormat>, size: (u32, u32),
    ) -> Result<Self, String> {
        Self::with_lighting(adapter, device, queue, assets, window_format, size, include_str!("shaders/default.wgsl"))
    }

    /// Supply custom ground and colour functions for the light pass, as in shaders/default.wgsl.
    pub fn with_lighting(
        _adapter: &wgpu::Adapter, device: wgpu::Device, queue: wgpu::Queue, assets: &Assets, window_format: Option<wgpu::TextureFormat>, size: (u32, u32),
        lighting: &str,
    ) -> Result<Self, String> {
        let max_size = device.limits().max_texture_dimension_2d;
        if assets.atlas_h > max_size {
            return Err(format!("the atlas is {} px tall, this adapter allows {max_size}", assets.atlas_h));
        }
        let set = &assets.sprites;
        if set.atlas_w > max_size || set.atlas_h > max_size {
            return Err(format!("the sprite atlas is {} x {} px, this adapter allows {max_size}", set.atlas_w, set.atlas_h));
        }
        let float = wgpu::TextureSampleType::Float { filterable: false };
        let uint = wgpu::TextureSampleType::Uint;
        let bgl = |label: &str, entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
        let slices_layout = bgl("slices", &[uniform_entry(), tex_entry(1, float)]);
        let lamps_layout = bgl("lamps", &[tex_entry(2, uint), tex_entry(5, float)]);
        let spread_layout = bgl("spread", &[tex_entry(3, uint)]);
        // 6 and 7 are the see-through things' colour and info, which only the see-through light pipelines read
        let light_layout = bgl(
            "light",
            &[uniform_entry(), tex_entry(1, float), tex_entry(2, uint), tex_entry(3, uint), tex_entry(4, float), tex_entry(5, float), tex_entry(6, float), tex_entry(7, uint)],
        );
        let blit_layout = bgl(
            "blit",
            &[
                tex_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        );

        let slices_module = device.create_shader_module(wgpu::include_wgsl!("shaders/slices.wgsl"));
        let light_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Lighting and landscapes"),
            source: wgpu::ShaderSource::Wgsl(format!("{}\n{}\n{}", include_str!("shaders/light.wgsl"), include_str!("shaders/see_through.wgsl"), lighting).into()),
        });
        let blit_module = device.create_shader_module(wgpu::include_wgsl!("shaders/blit.wgsl"));

        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Uint16x4, 5 => Sint16x4];
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("slices"), bind_group_layouts: &[Some(&slices_layout)], immediate_size: 0 });
        let slices = slice_pipeline(&device, &pl, &slices_module, "vs", wgpu::PrimitiveTopology::TriangleStrip,
            std::mem::size_of::<Instance>() as u64, &attributes);
        // Tinted, see-through and tilted objects: slices.wgsl again with slabs.wgsl after it, which has their entry
        // points. They write the depth themselves, so the plain slices keep a pipeline that does not.
        let slabs_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("slabs"),
            source: wgpu::ShaderSource::Wgsl(format!("{}\n{}", include_str!("shaders/slices.wgsl"), include_str!("shaders/slabs.wgsl")).into()),
        });
        let slab_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Uint16x4, 5 => Sint16x4, 6 => Unorm8x4, 7 => Float32x4, 8 => Float32x4];
        let slabs = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("slabs"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &slabs_module,
                entry_point: Some("vs_slab"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Slab>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &slab_attributes,
                })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &slabs_module,
                entry_point: Some("fs_slab"),
                compilation_options: Default::default(),
                targets: &[target(COLOUR), target(INFO)],
            }),
            multiview_mask: None,
            cache: None,
        });
        // Flat sprites share the slices' bind group layout (globals + an atlas) and differ in what they write:
        // solid ones colour, info and depth like a slice; effects two blended pictures, reading depth only.
        let sprites_module = device.create_shader_module(wgpu::include_wgsl!("shaders/sprites.wgsl"));
        let sprite_attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4, 2 => Uint16x4, 3 => Sint16x4, 4 => Unorm8x4, 5 => Unorm8x4];
        let blended = |blend| Some(wgpu::ColorTargetState { format: COLOUR, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL });
        let adding = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let sprite_pipeline = |label: &str, entry: &str, write_depth: bool, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &sprites_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<SpriteInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &sprite_attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write_depth),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &sprites_module, entry_point: Some(entry), compilation_options: Default::default(), targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sprites = sprite_pipeline("sprites", "fs_solid", true, &[target(COLOUR), target(INFO)]);
        let effects = sprite_pipeline(
            "effects",
            "fs_fx",
            false,
            &[blended(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), blended(wgpu::BlendState { color: adding, alpha: adding })],
        );
        let lamps = full_screen(&device, "lamps", &lamps_layout, &light_module, "fs_lamps", LAMPS);
        let spread = full_screen(&device, "spread", &spread_layout, &light_module, "fs_spread", LAMPS);
        // the light pass has a second bind group, for the ground's tile layer
        let tiles = crate::tiles::TileGpu::new(&device, &queue);
        let lit = |label: &str, entry: &str| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(&light_layout), Some(&tiles.layout)], immediate_size: 0 });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &light_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &light_module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[target(COLOUR)] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let light = lit("light", "fs_light");
        let lamps_fx = full_screen(&device, "lamps fx", &lamps_layout, &light_module, "fs_lamps_fx", LAMPS);
        let light_fx = lit("light fx", "fs_light_fx");
        let light_st = ["fs_light_st", "fs_light_fx_st"].map(|entry| lit(entry, entry));
        let blit = window_format.map(|f| full_screen(&device, "blit", &blit_layout, &blit_module, "fs", f));

        let atlas = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("atlas"),
                size: wgpu::Extent3d { width: ATLAS_W, height: assets.atlas_h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &assets.atlas,
        );
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let slices_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("slices"),
            layout: &slices_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas.create_view(&Default::default())) },
            ],
        });
        let sprite_atlas = device.create_texture_with_data(
            &queue,
            &wgpu::TextureDescriptor {
                label: Some("sprite atlas"),
                size: wgpu::Extent3d { width: set.atlas_w, height: set.atlas_h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &set.atlas,
        );
        let sprites_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprites"),
            layout: &slices_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sprite_atlas.create_view(&Default::default())) },
            ],
        });
        let sprite_buffers = [(Self::sprite_buffer(&device, 1 << 10), 1 << 10), (Self::sprite_buffer(&device, 1 << 12), 1 << 12)];
        let sampler = |filter| {
            device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: filter, min_filter: filter, ..Default::default() })
        };
        let samplers = [sampler(wgpu::FilterMode::Nearest), sampler(wgpu::FilterMode::Linear)];
        let capacity = 1 << 16;
        let instances = Self::instance_buffer(&device, capacity);
        let timing = device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| {
            let set = device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count: PASSES as u32 * 2 });
            let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: None, size: PASSES as u64 * 16, usage, mapped_at_creation: false });
            (set, buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC), buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ))
        });
        let font_view;
        let ui = {
            let (w, h) = crate::ui::FONT_SIZE;
            let extent = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let font = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("font"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &font, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &crate::ui::font_picture(),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: Some(h) },
                extent,
            );
            font_view = font.create_view(&Default::default());
            let (layout, pipeline) = ui_pipeline(&device, COLOUR);
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ui"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&font_view) },
                ],
            });
            (pipeline, bind, Self::ui_buffer(&device, 1024), 1024, 0)
        };
        let layouts = [lamps_layout, spread_layout, light_layout, blit_layout];
        let slab_buffer = (Self::slab_buffer(&device, 1 << 10), 1 << 10);
        let st_sprites = (Self::sprite_buffer(&device, 1 << 6), 1 << 6);
        let targets = Self::targets(&device, &layouts, &globals, &samplers, size);
        Ok(Renderer {
            device,
            queue,
            globals,
            instances,
            capacity,
            slices_bind,
            slices,
            slices_layout,
            stacks: None,
            sprite_buffers,
            sprites_bind,
            sprite_atlas,
            sprites,
            effects,
            lamps,
            spread,
            light,
            lamps_fx,
            light_fx,
            slabs,
            slab_buffer,
            st_sprites,
            light_st,
            extras: [0; 3],
            blit,
            blit_area: None,
            layouts,
            samplers,
            targets,
            fx_drawn: false,
            looked_at: None,
            moved: [0.0; 2],
            ui,
            tiles,
            timing,
            max_size,
            font: font_view,
            hud: None,
            screen_format: window_format.unwrap_or(COLOUR),
            screen: None,
        })
    }

    fn ui_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui"),
            size: (capacity * std::mem::size_of::<crate::ui::UiQuad>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// The UI every frame from now on is drawn with, over the finished picture; an empty list for none.
    pub fn set_ui(&mut self, quads: &[crate::ui::UiQuad]) {
        if quads.len() > self.ui.3 {
            self.ui.3 = quads.len().next_power_of_two();
            self.ui.2 = Self::ui_buffer(&self.device, self.ui.3);
        }
        self.queue.write_buffer(&self.ui.2, 0, bytemuck::cast_slice(quads));
        self.ui.4 = quads.len();
    }

    /// A second UI, drawn at the resolution of the window over the stretched picture, so its text and shapes are
    /// as sharp as the screen however coarse the picture is. `size` is the UI's width and height in its own px
    /// (`Ui::size`): that much is laid over the whole window, bars beside the picture included. An empty list for
    /// none. It is seen in a window, and in what `read_screen` gives; the low-res picture itself never has it.
    pub fn set_hud(&mut self, quads: &[crate::ui::UiQuad], size: [f32; 2]) {
        if self.hud.is_none() {
            if quads.is_empty() {
                return;
            }
            let (layout, pipeline) = ui_pipeline(&self.device, self.screen_format);
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("hud size"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hud"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.font) },
                ],
            });
            self.hud = Some(Hud { pipeline, bind, size: buffer, quads: Self::ui_buffer(&self.device, 1024), capacity: 1024, count: 0 });
        }
        let Some(hud) = &mut self.hud else { return };
        if quads.len() > hud.capacity {
            hud.capacity = quads.len().next_power_of_two();
            hud.quads = Self::ui_buffer(&self.device, hud.capacity);
        }
        self.queue.write_buffer(&hud.size, 0, bytemuck::cast_slice(&[size[0].max(1.0), size[1].max(1.0), 0.0, 0.0]));
        self.queue.write_buffer(&hud.quads, 0, bytemuck::cast_slice(quads));
        hud.count = quads.len();
    }

    /// Draws the HUD, if there is one, over what is in `view`.
    fn hud_pass(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let Some(hud) = self.hud.as_ref().filter(|hud| hud.count > 0) else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hud"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&hud.pipeline);
        pass.set_bind_group(0, &hud.bind, &[]);
        pass.set_vertex_buffer(0, hud.quads.slice(..));
        pass.draw(0..4, 0..hud.count as u32);
    }

    /// What a window `scale` screen px to the picture px would show after the last `draw`: the picture, every px
    /// `scale` x `scale`, with the HUD of `set_hud` over it. RGBA bytes, then the width and height. Needs no
    /// window. Blocks. (The scale is made smaller if the adapter cannot hold a picture that large.)
    pub fn read_screen(&mut self, scale: u32) -> (Vec<u8>, u32, u32) {
        let (pw, ph) = self.targets.size;
        let scale = scale.clamp(1, (self.max_size / pw.max(ph)).max(1));
        let (w, h) = (pw * scale, ph * scale);
        if self.blit.is_none() {
            let module = self.device.create_shader_module(wgpu::include_wgsl!("shaders/blit.wgsl"));
            self.blit = Some(full_screen(&self.device, "blit", &self.layouts[3], &module, "fs", self.screen_format));
        }
        if self.screen.as_ref().is_none_or(|(t, _)| (t.width(), t.height()) != (w, h)) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("screen"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.screen_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&Default::default());
            self.screen = Some((texture, view));
        }
        let (Some((texture, view)), Some(blit)) = (&self.screen, &self.blit) else { unreachable!() };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = colour_pass(&mut encoder, view, &None, 0);
            pass.set_pipeline(blit);
            pass.set_bind_group(0, &self.targets.blit_bind[0], &[]);
            pass.draw(0..3, 0..1);
        }
        self.hud_pass(&mut encoder, view);
        self.queue.submit([encoder.finish()]);
        let mut out = self.read_back(texture, w, h);
        // a window may keep blue first
        if matches!(self.screen_format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb) {
            out.chunks_exact_mut(4).for_each(|px| px.swap(0, 2));
        }
        (out, w, h)
    }

    /// The ground's tile layer every frame from now on is drawn with; `None` for none. Call it every frame with
    /// `scene.tiles.as_ref()`: it costs nothing unless the map has changed since the last call. An error (a map or sheet
    /// larger than the adapter's textures) is given once, and no tiles are drawn.
    pub fn set_tiles(&mut self, map: Option<&crate::tiles::TileMap>) -> Result<(), String> {
        self.tiles.set(&self.device, &self.queue, self.max_size, map)
    }

    /// Stream one RGBA frame from a CPU sheet into an existing flat sprite cell.
    /// No new GPU allocations or pipeline changes. The destination belongs to the caller.
    pub fn write_sprite_cell(&self, cell: [u16; 4], rgba: &[u8], stride: u32) {
        let [x, y, width, height] = cell.map(u32::from);
        assert!(width > 0 && height > 0 && stride >= width * 4);
        assert!(x + width <= self.sprite_atlas.width() && y + height <= self.sprite_atlas.height());
        let bytes = (height as usize - 1) * stride as usize + width as usize * 4;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.sprite_atlas,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &rgba[..bytes],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }

    fn sprite_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprites"),
            size: (capacity * std::mem::size_of::<SpriteInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn slab_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("slabs"),
            size: (capacity * std::mem::size_of::<Slab>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Shared scenery, slabs and see-through sprites for the next `draw`. Call this before each frame that has any.
    pub fn set_extras(&mut self, extras: &Extras) {
        // Games using ordinary slices never compile the extra pipeline.
        if extras.batch.slices != 0 && self.stacks.is_none() {
            self.stacks = Some(stacks::Gpu::new(&self.device, &self.slices_layout));
        }
        if let Some(stacks) = &mut self.stacks {
            stacks.prepare(&self.device, &self.queue, &extras.batch);
        }
        if extras.slabs.is_empty() && extras.see_through.is_empty() && extras.sprites.is_empty() {
            self.extras = [0; 3];
            return;
        }
        let slabs = extras.slabs.len() + extras.see_through.len();
        if slabs > self.slab_buffer.1 {
            self.slab_buffer.1 = slabs.next_power_of_two();
            self.slab_buffer.0 = Self::slab_buffer(&self.device, self.slab_buffer.1);
        }
        self.queue.write_buffer(&self.slab_buffer.0, 0, bytemuck::cast_slice(&extras.slabs));
        self.queue.write_buffer(&self.slab_buffer.0, (extras.slabs.len() * std::mem::size_of::<Slab>()) as u64, bytemuck::cast_slice(&extras.see_through));
        if extras.sprites.len() > self.st_sprites.1 {
            self.st_sprites.1 = extras.sprites.len().next_power_of_two();
            self.st_sprites.0 = Self::sprite_buffer(&self.device, self.st_sprites.1);
        }
        self.queue.write_buffer(&self.st_sprites.0, 0, bytemuck::cast_slice(&extras.sprites));
        self.extras = [extras.slabs.len(), extras.see_through.len(), extras.sprites.len()];
    }

    fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (capacity * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn targets(device: &wgpu::Device, layouts: &[wgpu::BindGroupLayout; 4], globals: &wgpu::Buffer, samplers: &[wgpu::Sampler; 2], size: (u32, u32)) -> Targets {
        let make = |label: &str, format, w: u32, h: u32, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let (w, h) = size;
        let (sw, sh) = (w.div_ceil(8), h.div_ceil(8));
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let colour = view(&make("colour", COLOUR, w, h, drawn));
        let info = view(&make("info", INFO, w, h, drawn));
        let depth = view(&make("depth", DEPTH, w, h, wgpu::TextureUsages::RENDER_ATTACHMENT));
        let lamps = view(&make("lamps", LAMPS, sw, sh, drawn));
        let spread = view(&make("spread", LAMPS, sw, sh, drawn));
        let fx = view(&make("fx", COLOUR, w, h, drawn));
        let glow = view(&make("glow", COLOUR, w, h, drawn));
        let uniform = wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() };
        let picture = make("picture", COLOUR, w, h, drawn | wgpu::TextureUsages::COPY_SRC);
        let picture_view = view(&picture);
        fn tex(binding: u32, v: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }
        }
        let bind = |layout: &wgpu::BindGroupLayout, entries: &[wgpu::BindGroupEntry]| device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries });
        let lamps_bind = bind(&layouts[0], &[tex(2, &info), tex(5, &glow)]);
        let spread_bind = bind(&layouts[1], &[tex(3, &lamps)]);
        let st_colour = view(&make("see-through colour", COLOUR, w, h, drawn));
        let st_info = view(&make("see-through info", INFO, w, h, drawn));
        let light_bind = bind(&layouts[2], &[uniform, tex(1, &colour), tex(2, &info), tex(3, &spread), tex(4, &fx), tex(5, &glow), tex(6, &st_colour), tex(7, &st_info)]);
        let blit = |s: &wgpu::Sampler| bind(&layouts[3], &[tex(0, &picture_view), wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(s) }]);
        let blit_bind = [blit(&samplers[0]), blit(&samplers[1])];
        Targets { size, colour, info, depth, lamps, spread, fx, glow, picture, picture_view, st_colour, st_info, lamps_bind, spread_bind, light_bind, blit_bind }
    }

    /// Size of the low-res picture.
    pub fn size(&self) -> (u32, u32) {
        self.targets.size
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        let size = (size.0.clamp(1, self.max_size), size.1.clamp(1, self.max_size));
        if size != self.targets.size {
            self.targets = Self::targets(&self.device, &self.layouts, &self.globals, &self.samplers, size);
        }
    }

    /// Draws one frame into the low-res picture and, when `window` is given, stretches it over that view.
    /// `sprites` are the solid flat sprites and blob shadows, `effects` the blended ones, drawn in the order given.
    pub fn draw(
        &mut self, globals: &Globals, instances: &[Instance], sprites: &[SpriteInstance], effects: &[SpriteInstance], window: Option<(&wgpu::TextureView, bool)>,
    ) {
        self.draw_frame(globals, instances, sprites, effects, window, None);
    }

    /// `draw` for a game that draws something of its own into the frame, with its own pipelines: `own` is called
    /// twice, at `Stage::Scene` and at `Stage::Picture`, with the frame's command encoder and the engine's colour,
    /// info, depth and picture to begin a render pass on. The depth is then kept for the whole frame, which costs a
    /// little: use `draw` when there is nothing to add.
    pub fn draw_with(
        &mut self, globals: &Globals, instances: &[Instance], sprites: &[SpriteInstance], effects: &[SpriteInstance], window: Option<(&wgpu::TextureView, bool)>,
        own: &mut dyn FnMut(Stage, &mut wgpu::CommandEncoder, &Views),
    ) {
        self.draw_frame(globals, instances, sprites, effects, window, Some(own));
    }

    fn draw_frame(
        &mut self, globals: &Globals, instances: &[Instance], sprites: &[SpriteInstance], effects: &[SpriteInstance], window: Option<(&wgpu::TextureView, bool)>,
        mut own: Option<&mut dyn FnMut(Stage, &mut wgpu::CommandEncoder, &Views)>,
    ) {
        self.fx_drawn = !effects.is_empty();
        let [slabs, st_slabs, st_sprites] = std::mem::take(&mut self.extras);
        let see_through = st_slabs + st_sprites > 0;
        // The dither pattern moves with the ground. How far that went is added up move by move, so that a camera that
        // turns does so about the middle of the picture and not about a corner of the world far away.
        let [x, y, c, s] = globals.cam;
        let (dx, dy) = self.looked_at.map_or((0.0, 0.0), |[a, b]| (x - a, y - b));
        self.looked_at = Some([x, y]);
        self.moved[0] = (self.moved[0] + dx * c - dy * s).rem_euclid(1024.0);
        self.moved[1] = (self.moved[1] + (dx * s + dy * c) * globals.view[2]).rem_euclid(1024.0);
        let mut globals = *globals;
        [globals.shake[2], globals.shake[3]] = self.moved;
        [globals.tiles, globals.tiles2] = self.tiles.params;
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        if instances.len() > self.capacity {
            self.capacity = instances.len().next_power_of_two();
            self.instances = Self::instance_buffer(&self.device, self.capacity);
        }
        self.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(instances));
        for ((buffer, capacity), list) in self.sprite_buffers.iter_mut().zip([sprites, effects]) {
            if list.len() > *capacity {
                *capacity = list.len().next_power_of_two();
                *buffer = Self::sprite_buffer(&self.device, *capacity);
            }
            self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(list));
        }

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let t = &self.targets;
        let views = Views { device: &self.device, queue: &self.queue, size: t.size, colour: &t.colour, info: &t.info, depth: &t.depth, picture: &t.picture_view };
        {
            let clear = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("slices"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment { view: &t.colour, depth_slice: None, resolve_target: None, ops: clear }),
                    Some(wgpu::RenderPassColorAttachment { view: &t.info, depth_slice: None, resolve_target: None, ops: clear }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    // the depth is kept only when an effects, a see-through or a game's own pass is coming to test against it
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: if effects.is_empty() && own.is_none() && !see_through { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store } }),
                    stencil_ops: None,
                }),
                timestamp_writes: stamps(&self.timing, 0),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(stacks) = &mut self.stacks {
                stacks.draw(&mut pass, &self.slices_bind);
            }
            if !instances.is_empty() {
                pass.set_pipeline(&self.slices);
                pass.set_bind_group(0, &self.slices_bind, &[]);
                pass.set_vertex_buffer(0, self.instances.slice(..));
                pass.draw(0..4, 0..instances.len() as u32);
            }
            if slabs > 0 {
                pass.set_pipeline(&self.slabs);
                pass.set_bind_group(0, &self.slices_bind, &[]);
                pass.set_vertex_buffer(0, self.slab_buffer.0.slice(..));
                pass.draw(0..4, 0..slabs as u32);
            }
            if !sprites.is_empty() {
                pass.set_pipeline(&self.sprites);
                pass.set_bind_group(0, &self.sprites_bind, &[]);
                pass.set_vertex_buffer(0, self.sprite_buffers[0].0.slice(..));
                pass.draw(0..4, 0..sprites.len() as u32);
            }
        }
        if let Some(own) = &mut own {
            own(Stage::Scene, &mut encoder, &views);
        }
        if !effects.is_empty() {
            let clear = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("effects"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment { view: &t.fx, depth_slice: None, resolve_target: None, ops: clear }),
                    Some(wgpu::RenderPassColorAttachment { view: &t.glow, depth_slice: None, resolve_target: None, ops: clear }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: if own.is_none() && !see_through { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store } }),
                    stencil_ops: None,
                }),
                timestamp_writes: stamps(&self.timing, 4),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.effects);
            pass.set_bind_group(0, &self.sprites_bind, &[]);
            pass.set_vertex_buffer(0, self.sprite_buffers[1].0.slice(..));
            pass.draw(0..4, 0..effects.len() as u32);
        }
        if see_through {
            // The see-through things, after the effects (which they must not hide) and with the depth of all that is
            // solid: what is left in their two pictures is the nearest see-through surface that nothing solid covers.
            let clear = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("see-through"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment { view: &t.st_colour, depth_slice: None, resolve_target: None, ops: clear }),
                    Some(wgpu::RenderPassColorAttachment { view: &t.st_info, depth_slice: None, resolve_target: None, ops: clear }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if st_slabs > 0 {
                pass.set_pipeline(&self.slabs);
                pass.set_bind_group(0, &self.slices_bind, &[]);
                pass.set_vertex_buffer(0, self.slab_buffer.0.slice(..));
                pass.draw(0..4, slabs as u32..(slabs + st_slabs) as u32);
            }
            if st_sprites > 0 {
                pass.set_pipeline(&self.sprites);
                pass.set_bind_group(0, &self.sprites_bind, &[]);
                pass.set_vertex_buffer(0, self.st_sprites.0.slice(..));
                pass.draw(0..4, 0..st_sprites as u32);
            }
        }
        let light = if see_through { &self.light_st[self.fx_drawn as usize] } else if self.fx_drawn { &self.light_fx } else { &self.light };
        for (slot, view, pipeline, bind) in [
            (1, &t.lamps, if self.fx_drawn { &self.lamps_fx } else { &self.lamps }, &t.lamps_bind),
            (2, &t.spread, &self.spread, &t.spread_bind),
            (3, &t.picture_view, light, &t.light_bind),
        ] {
            let mut pass = colour_pass(&mut encoder, view, &self.timing, slot);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            if slot == 3 {
                pass.set_bind_group(1, &self.tiles.bind, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        if let Some(own) = &mut own {
            own(Stage::Picture, &mut encoder, &views);
        }
        if self.ui.4 > 0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.picture_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.ui.0);
            pass.set_bind_group(0, &self.ui.1, &[]);
            pass.set_vertex_buffer(0, self.ui.2.slice(..));
            pass.draw(0..4, 0..self.ui.4 as u32);
        }
        if let (Some((view, smooth)), Some(blit)) = (window, &self.blit) {
            let mut pass = colour_pass(&mut encoder, view, &None, 0);
            pass.set_pipeline(blit);
            if let Some([x, y, w, h]) = self.blit_area {
                pass.set_viewport(x, y, w, h, 0.0, 1.0);
            }
            pass.set_bind_group(0, &t.blit_bind[smooth as usize], &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some((view, _)) = window {
            self.hud_pass(&mut encoder, view);
        }
        if let Some((set, resolve, read)) = &self.timing {
            // the effects pass has the last two queries; a frame without one leaves them unwritten and unread
            let passes = if self.fx_drawn { PASSES } else { PASSES - 1 } as u32;
            encoder.resolve_query_set(set, 0..passes * 2, resolve, 0);
            encoder.copy_buffer_to_buffer(resolve, 0, read, 0, passes as u64 * 16);
        }
        self.queue.submit([encoder.finish()]);
    }

    /// Blocks until the GPU has finished everything submitted so far.
    pub fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Milliseconds the GPU spent in the slices (with the solid sprites), lamps, spread, light and effects passes
    /// of the last frame; 0 for effects when there were none. Blocks.
    pub fn pass_times(&self) -> Option<[f32; PASSES]> {
        let (_, _, read) = self.timing.as_ref()?;
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.wait();
        let mut out = [0f32; PASSES];
        {
            let view = read.slice(..).get_mapped_range().expect("timing buffer is mapped");
            let ticks: &[u64] = bytemuck::cast_slice(&view);
            let ns = self.queue.get_timestamp_period();
            let passes = if self.fx_drawn { PASSES } else { PASSES - 1 };
            for (n, o) in out.iter_mut().enumerate().take(passes) {
                *o = ticks[n * 2 + 1].wrapping_sub(ticks[n * 2]) as f32 * ns / 1e6;
            }
        }
        read.unmap();
        Some(out)
    }

    /// The finished low-res picture as RGBA bytes. Blocks.
    pub fn read_picture(&self) -> Vec<u8> {
        let (w, h) = self.targets.size;
        self.read_back(&self.targets.picture, w, h)
    }

    /// A texture of four bytes a px, as those bytes. Blocks.
    fn read_back(&self, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
        let stride = (w * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (stride * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.wait();
        let view = buffer.slice(..).get_mapped_range().expect("picture buffer is mapped");
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            out.extend_from_slice(&view[y * stride as usize..y * stride as usize + (w * 4) as usize]);
        }
        out
    }
}

pub fn write_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use wgpu::naga;

    /// Parses and validates a shader without a GPU; the error says where it is wrong.
    fn check(name: &str, source: &str) -> naga::Module {
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
        let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty());
        if let Err(e) = validator.validate(&module) {
            panic!("{name}: {}", e.emit_to_string(source));
        }
        module
    }

    #[test]
    fn slab_and_see_through_shaders_are_valid() {
        let slabs = check("slabs", &format!("{}\n{}", include_str!("shaders/slices.wgsl"), include_str!("shaders/slabs.wgsl")));
        for entry in ["vs", "fs", "vs_slab", "fs_slab"] {
            assert!(slabs.entry_points.iter().any(|e| e.name == entry), "slices.wgsl + slabs.wgsl has no {entry}");
        }
        let light = check("light", &format!("{}\n{}\n{}", include_str!("shaders/light.wgsl"), include_str!("shaders/see_through.wgsl"), include_str!("shaders/default.wgsl")));
        for entry in ["fs_light", "fs_light_fx", "fs_light_st", "fs_light_fx_st"] {
            assert!(light.entry_points.iter().any(|e| e.name == entry), "the light shader has no {entry}");
        }
        check("sprites", include_str!("shaders/sprites.wgsl"));
    }

    #[test]
    fn a_slab_is_a_slice_and_three_more_attributes() {
        // the offsets the slabs pipeline's vertex layout is built on
        assert_eq!(std::mem::size_of::<super::Instance>(), 64);
        assert_eq!(std::mem::size_of::<super::Slab>(), 100);
        assert_eq!(std::mem::offset_of!(super::Slab, tint), 64);
        assert_eq!(std::mem::offset_of!(super::Slab, tilt), 68);
        assert_eq!(std::mem::offset_of!(super::Slab, more), 84);
    }
}
