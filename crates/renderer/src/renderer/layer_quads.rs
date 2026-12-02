//! A layer's ranges of a frame's quads, and how they're drawn.

use std::ops::Range;

use crate::Rect;
use crate::quad::QuadPipeline;
use crate::shape::ShapePipeline;
use crate::stencil::Stencil;
use crate::text_pipeline::TextPipeline;

/// A layer's ranges of the frame's quads: its shadow and outline, drawn first and uncut since they reach past the layer;
/// its backgrounds, drawn under its text, and its decorations and bar cursor, drawn over it; and the rectangle these and
/// the text are cut to.
pub(crate) struct LayerQuads {
	pub around: Range<u32>,
	pub under_text: Range<u32>,
	pub over_text: Range<u32>,

	/// Where its text may be drawn, for the stencil: its rounded rectangle, or all of it.
	pub mask: Range<u32>,
	pub clip: Rect<u32>,

	/// Whether the cursor's shape is drawn first, uncut: for the cursor on its way.
	pub shape: bool,
}

impl LayerQuads {
	/// Draws the layers one after another, each with its backgrounds, text, then decorations and cursor, so a later
	/// layer (e.g. a floating window) covers everything of the earlier ones. A layer's shadow and outline, and the cursor's
	/// shape drawn first for the cursor on its way, aren't cut to the layer: on a `surface` of width × height pixels, they reach past it.
	pub fn draw(
		pass: &mut wgpu::RenderPass<'_>,
		quads: &QuadPipeline,
		text: &TextPipeline,
		shape: &ShapePipeline,
		surface: (u32, u32),
		layers: &[Self],
	) {
		for (index, layer) in layers.iter().enumerate() {
			if !layer.around.is_empty() {
				pass.set_scissor_rect(0, 0, surface.0, surface.1);
				quads.render(pass, layer.around.clone());
			}
			if layer.shape {
				pass.set_scissor_rect(0, 0, surface.0, surface.1);
				shape.render(pass);
			}
			let Rect { x, y, width, height } = layer.clip;
			pass.set_scissor_rect(x, y, width, height);
			quads.render(pass, layer.under_text.clone());
			pass.set_stencil_reference(Stencil::reference(index));
			quads.render_mask(pass, layer.mask.clone());
			text.render(pass, index);
			quads.render(pass, layer.over_text.clone());
		}
	}
}
