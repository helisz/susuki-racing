//! Instance repeated upright scenery without sending a separate copy of every
//! layer. A template lasts one frame so changing tilt, assets or draw order
//! never leaves stale layers. Wind, lighting and pushers use the normal shaders.
use super::{Instance, Pod, Zeroable};
use std::collections::HashMap;
use wgpu::util::DeviceExt;

const BLOCK: u32 = 16;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Layer {
    ltd: [f32; 4],
    rect: [u32; 4],
    misc: [i32; 4],
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Placement {
    pos: [f32; 2],
    turn: [f32; 2],
    time: f32,
    first: u32,
    count: u32,
}

#[derive(Default)]
pub(crate) struct Batch {
    models: HashMap<(usize, usize), (u32, u32)>,
    layers: Vec<Layer>,
    placements: Vec<Placement>,
    pub slices: usize,
    /// The object in view that ended the shared run, if one did: an index into `Scene::objects`.
    pub ended: Option<usize>,
}

impl Batch {
    pub fn clear(&mut self) {
        self.models.clear();
        self.layers.clear();
        self.placements.clear();
        self.slices = 0;
        self.ended = None;
    }
    pub fn add(
        &mut self,
        model: (usize, usize),
        pos: [f32; 2],
        angle: f32,
        time: f32,
        scratch: &mut Vec<Instance>,
        emit: impl FnOnce(&mut Vec<Instance>),
    ) {
        let (mut first, mut count) = *self.models.entry(model).or_insert_with(|| {
            let start = self.layers.len() as u32;
            scratch.clear();
            emit(scratch);
            self.layers.extend(scratch.iter().map(|s| Layer {
                ltd: s.ltd,
                rect: s.rect.map(u32::from),
                misc: s.misc.map(i32::from),
            }));
            (start, scratch.len() as u32)
        });
        let (s, c) = (angle as f64).sin_cos();
        self.slices += count as usize;
        while count != 0 {
            let n = count.min(BLOCK);
            self.placements.push(Placement {
                pos,
                turn: [c as f32, s as f32],
                time,
                first,
                count: n,
            });
            first += n;
            count -= n;
        }
    }
    // Reconstruct the vertex inputs of vs_stack for comparison with Scene::emit.
    #[cfg(test)]
    pub(crate) fn expand(&self) -> Vec<Instance> {
        let mut out = Vec::new();
        for p in &self.placements {
            assert!(p.count <= BLOCK);
            let [c, s] = p.turn;
            for i in p.first..p.first + p.count {
                let layer = self.layers[i as usize];
                let mut ltd = layer.ltd;
                ltd[1] = p.time;
                out.push(Instance {
                    anchor: p.pos,
                    part: [0.0; 2],
                    rot: [c, s, c, s],
                    ltd,
                    rect: layer.rect.map(|n| n as u16),
                    misc: layer.misc.map(|n| n as i16),
                });
            }
        }
        out
    }

    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(self.layers.as_slice())
            + std::mem::size_of_val(self.placements.as_slice())
    }
}

pub(super) struct Gpu {
    indices: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    data: Option<(wgpu::Buffer, wgpu::BindGroup)>,
    placements: Option<wgpu::Buffer>,
    count: u32,
}
impl Gpu {
    pub fn new(device: &wgpu::Device, slices: &wgpu::BindGroupLayout) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stack layers"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shared stacks"),
            bind_group_layouts: &[Some(slices), Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shared stacks"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/slices.wgsl"),
                    "\n",
                    include_str!("../shaders/stacks.wgsl")
                )
                .into(),
            ),
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Uint32, 4 => Uint32];
        let pipeline = super::slice_pipeline(
            device,
            &pl,
            &module,
            "vs_stack",
            wgpu::PrimitiveTopology::TriangleList,
            std::mem::size_of::<Placement>() as u64,
            &attrs,
        );
        // All placements share these quad indices. Keeping a partial block
        // padded in the vertex shader lets one draw preserve scene order.
        let indices: Vec<u16> = (0..BLOCK as u16)
            .flat_map(|i| [0, 1, 2, 2, 1, 3].map(|v| 4 * i + v))
            .collect();
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("stack indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            indices,
            pipeline,
            layout,
            data: None,
            placements: None,
            count: 0,
        }
    }
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, batch: &Batch) {
        self.count = batch.placements.len() as u32;
        if self.count == 0 {
            return;
        }
        let layers = bytemuck::cast_slice(&batch.layers);
        let placements = bytemuck::cast_slice(&batch.placements);
        let buffer = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                usage: usage | wgpu::BufferUsages::COPY_DST,
                size: size.next_power_of_two() as u64,
                mapped_at_creation: false,
            })
        };
        if self
            .data
            .as_ref()
            .is_none_or(|(b, _)| b.size() < layers.len() as u64)
        {
            let b = buffer("stack layers", layers.len(), wgpu::BufferUsages::STORAGE);
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("stack layers"),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.as_entire_binding(),
                }],
            });
            self.data = Some((b, bind));
        }
        if self
            .placements
            .as_ref()
            .is_none_or(|b| b.size() < placements.len() as u64)
        {
            self.placements = Some(buffer(
                "stack placements",
                placements.len(),
                wgpu::BufferUsages::VERTEX,
            ));
        }
        queue.write_buffer(&self.data.as_ref().unwrap().0, 0, layers);
        queue.write_buffer(self.placements.as_ref().unwrap(), 0, placements);
    }
    pub fn draw(&mut self, pass: &mut wgpu::RenderPass, atlas: &wgpu::BindGroup) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, atlas, &[]);
        pass.set_bind_group(1, &self.data.as_ref().unwrap().1, &[]);
        pass.set_vertex_buffer(0, self.placements.as_ref().unwrap().slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..6 * BLOCK, 0, 0..std::mem::take(&mut self.count));
    }
}
