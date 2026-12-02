//! Draws quads on the GPU.

use std::ops::Range;

use super::Quad;
use crate::stencil::Stencil;

/// Draws [`Quad`]s with instanced draw calls: all quads of a frame are uploaded at once, and drawn in ranges.
pub(crate) struct QuadPipeline {
	pipeline: wgpu::RenderPipeline,

	/// Writes the stencil's reference where each quad's rounded rectangle is, and no color (see [`crate::stencil`]).
	mask: wgpu::RenderPipeline,
	viewport: wgpu::Buffer,
	bind_group_layout: wgpu::BindGroupLayout,
	bind_group: wgpu::BindGroup,

	/// Instance buffer, grown when a frame needs more room.
	instances: wgpu::Buffer,

	/// The rectangles shadows leave out (left, top, width, height in pixels), grown like the instances.
	holes: wgpu::Buffer,
}

impl QuadPipeline {
	/// Room for one hole: a storage buffer can't be empty.
	const HOLE: u64 = size_of::<[f32; 4]>() as u64;

	pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
		let shader = device.create_shader_module(wgpu::include_wgsl!("../shaders/quad.wgsl"));

		let viewport = device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("sarthi-quad-viewport"),
			size: size_of::<[f32; 4]>() as u64,
			usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});

		let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("sarthi-quad-bind-group-layout"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::VERTEX,
					ty: wgpu::BindingType::Buffer {
						ty: wgpu::BufferBindingType::Uniform,
						has_dynamic_offset: false,
						min_binding_size: None,
					},
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Buffer {
						ty: wgpu::BufferBindingType::Storage { read_only: true },
						has_dynamic_offset: false,
						min_binding_size: None,
					},
					count: None,
				},
			],
		});

		let holes = Self::holes_buffer(device, Self::HOLE);
		let bind_group = Self::quad_bind_group(device, &bind_group_layout, &viewport, &holes);

		let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
			label: Some("sarthi-quad-pipeline-layout"),
			bind_group_layouts: &[Some(&bind_group_layout)],
			..Default::default()
		});

		let pipeline_with = |entry_point, write_mask, depth_stencil| {
			device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some(entry_point),
				layout: Some(&layout),
				vertex: wgpu::VertexState {
					module: &shader,
					entry_point: Some("vs_main"),
					buffers: &[Some(wgpu::VertexBufferLayout {
						array_stride: size_of::<Quad>() as u64,
						step_mode: wgpu::VertexStepMode::Instance,
						attributes: &wgpu::vertex_attr_array![
							0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x2, 4 => Float32x4, 5 => Uint32x2,
							6 => Float32x4, 7 => Float32x2
						],
					})],
					compilation_options: wgpu::PipelineCompilationOptions::default(),
				},
				fragment: Some(wgpu::FragmentState {
					module: &shader,
					entry_point: Some(entry_point),
					targets: &[Some(wgpu::ColorTargetState {
						format,
						blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
						write_mask,
					})],
					compilation_options: wgpu::PipelineCompilationOptions::default(),
				}),
				primitive: wgpu::PrimitiveState {
					topology: wgpu::PrimitiveTopology::TriangleStrip,
					..Default::default()
				},
				depth_stencil: Some(depth_stencil),
				multisample: wgpu::MultisampleState::default(),
				cache: None,
				multiview_mask: None,
			})
		};
		let pipeline = pipeline_with("fs_main", wgpu::ColorWrites::ALL, Stencil::ignored());
		// Only the stencil: where the quad's rounded rectangle is.
		let mask = pipeline_with("fs_mask", wgpu::ColorWrites::empty(), Stencil::writes());

		let instances = Self::instance_buffer(device, 0);
		Self { pipeline, mask, viewport, bind_group_layout, bind_group, instances, holes }
	}

	/// Uploads `quads` for a surface of `width` × `height` pixels, and the rectangles their shadows leave out, `holes`
	/// (left, top, width, height in pixels), which [`Quad::holes`] ranges over.
	pub fn prepare(
		&mut self,
		device: &wgpu::Device,
		queue: &wgpu::Queue,
		width: u32,
		height: u32,
		quads: &[Quad],
		holes: &[[f32; 4]],
	) {
		let size = size_of_val(holes) as u64;
		if size > self.holes.size() {
			self.holes = Self::holes_buffer(device, size.next_power_of_two());
			self.bind_group = Self::quad_bind_group(device, &self.bind_group_layout, &self.viewport, &self.holes);
		}
		queue.write_buffer(&self.holes, 0, bytemuck::cast_slice(holes));

		queue.write_buffer(&self.viewport, 0, bytemuck::cast_slice(&[width as f32, height as f32, 0.0, 0.0]));

		let size = size_of_val(quads) as u64;
		if size > self.instances.size() {
			self.instances = Self::instance_buffer(device, size.next_power_of_two());
		}
		queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(quads));
	}

	/// Draws the quads at `range` of those last prepared.
	pub fn render(&self, pass: &mut wgpu::RenderPass<'_>, range: Range<u32>) {
		if range.is_empty() {
			return;
		}
		pass.set_pipeline(&self.pipeline);
		pass.set_bind_group(0, &self.bind_group, &[]);
		pass.set_vertex_buffer(0, self.instances.slice(..));
		pass.draw(0..4, range);
	}

	/// Writes the stencil reference set on `pass` where each quad at `range` is, cut to its rounded corners.
	pub fn render_mask(&self, pass: &mut wgpu::RenderPass<'_>, range: Range<u32>) {
		if range.is_empty() {
			return;
		}
		pass.set_pipeline(&self.mask);
		pass.set_bind_group(0, &self.bind_group, &[]);
		pass.set_vertex_buffer(0, self.instances.slice(..));
		pass.draw(0..4, range);
	}
}
impl QuadPipeline {
	fn holes_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
		device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("sarthi-quad-holes"),
			size: size.max(Self::HOLE),
			usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		})
	}

	fn quad_bind_group(
		device: &wgpu::Device,
		layout: &wgpu::BindGroupLayout,
		viewport: &wgpu::Buffer,
		holes: &wgpu::Buffer,
	) -> wgpu::BindGroup {
		device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("sarthi-quad-bind-group"),
			layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: viewport.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: holes.as_entire_binding() },
			],
		})
	}

	fn instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
		device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("sarthi-quad-instances"),
			size,
			usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		})
	}
}
