//! Where underlines and strikethroughs go in a cell.

/// Where underlines and strikethroughs go in a cell, in pixels from its top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
	/// Top of underlines.
	pub underline_top: f32,

	/// Thickness of underlines and overlines.
	pub thickness: f32,

	/// Height of an undercurl's wave, centered on the underline.
	pub wave_height: f32,

	/// Space kept between underlines and the text's ink, if they break around it (see [`crate::UnderlineSize::ink_gaps`]).
	pub ink_gaps: Option<f32>,

	/// Top of strikethroughs.
	pub strikeout_top: f32,

	/// Thickness of strikethroughs.
	pub strikeout_thickness: f32,
}
