/// One glyph to draw, as the glyph shader takes it.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GlyphInstance {
	/// Left, top, width and height on the surface, in pixels.
	pub rect: [f32; 4],

	/// Left, top, width and height in the atlas, in pixels.
	pub uv: [f32; 4],

	/// The text's color, which a mask is drawn in.
	pub color: [f32; 4],

	/// 1 for a color glyph, 0 for a mask.
	pub kind: f32,
}
