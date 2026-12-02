//! The stencil buffer that cuts a layer's text to its rounded corners. Before the text, a quad over the layer writes the
//! layer's reference where its rounded rectangle is ([`QuadPipeline::render_mask`](crate::quad::QuadPipeline)), and the
//! text is drawn only where the stencil holds it. Everything else ignores the stencil, but every pipeline in a pass with
//! the stencil attached has to say so.

/// The stencil buffer of a surface.
pub(crate) struct Stencil {
	view: wgpu::TextureView,
}

impl Stencil {
	pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Stencil8;

	/// A stencil buffer for a surface of `width` × `height` pixels.
	pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
		let view = device
			.create_texture(&wgpu::TextureDescriptor {
				label: Some("sarthi-stencil"),
				size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: Self::FORMAT,
				usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
				view_formats: &[],
			})
			.create_view(&wgpu::TextureViewDescriptor::default());
		Self { view }
	}

	/// The buffer attached to a pass, cleared to 0, which no layer's reference is.
	pub fn attachment(&self) -> wgpu::RenderPassDepthStencilAttachment<'_> {
		wgpu::RenderPassDepthStencilAttachment {
			view: &self.view,
			depth_ops: None,
			stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
		}
	}
}

impl Stencil {
	/// Ignores the stencil.
	pub fn ignored() -> wgpu::DepthStencilState {
		Self::state(wgpu::CompareFunction::Always, wgpu::StencilOperation::Keep, 0)
	}

	/// Writes the reference wherever it draws.
	pub fn writes() -> wgpu::DepthStencilState {
		Self::state(wgpu::CompareFunction::Always, wgpu::StencilOperation::Replace, 0xFF)
	}

	/// Draws only where the stencil holds the reference.
	pub fn tested() -> wgpu::DepthStencilState {
		Self::state(wgpu::CompareFunction::Equal, wgpu::StencilOperation::Keep, 0)
	}

	/// The reference of the layer at `index`, from 1, wrapping past 255.
	pub fn reference(index: usize) -> u32 {
		(index % 255) as u32 + 1
	}

	fn state(
		compare: wgpu::CompareFunction,
		pass_op: wgpu::StencilOperation,
		write_mask: u32,
	) -> wgpu::DepthStencilState {
		let face = wgpu::StencilFaceState {
			compare,
			fail_op: wgpu::StencilOperation::Keep,
			depth_fail_op: wgpu::StencilOperation::Keep,
			pass_op,
		};
		wgpu::DepthStencilState {
			format: Self::FORMAT,
			depth_write_enabled: Some(false),
			depth_compare: Some(wgpu::CompareFunction::Always),
			stencil: wgpu::StencilState { front: face, back: face, read_mask: 0xFF, write_mask },
			bias: wgpu::DepthBiasState::default(),
		}
	}
}
