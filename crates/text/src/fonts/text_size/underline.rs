//! How underlines are drawn, as adjustments to what the font says.

use smart_default::SmartDefault;

/// How underlines are drawn, in pixels, as adjustments to what the font says. The default follows the font.
#[derive(Debug, Clone, Copy, PartialEq, SmartDefault)]
pub struct UnderlineSize {
	/// Moves underlines down from the font's position, or up if negative.
	pub offset: f32,

	/// Replaces the font's thickness of every line, which are underlines, overlines and strikethroughs.
	pub thickness: Option<f32>,

	/// Height of an undercurl's wave, in line thicknesses.
	#[default(2.0)]
	pub wave_height: f32,

	/// Space kept between underlines and the text's ink where it crosses them, like CSS's
	/// `text-decoration-skip-ink`. `None`, the default, draws underlines through the ink.
	pub ink_gaps: Option<f32>,
}

impl UnderlineSize {
	/// These sizes `scale` times larger, e.g. from logical to physical pixels. The wave height is in thicknesses, so it
	/// stays the same.
	pub fn scaled(self, scale: f32) -> Self {
		Self {
			offset: self.offset * scale,
			thickness: self.thickness.map(|thickness| thickness * scale),
			wave_height: self.wave_height,
			ink_gaps: self.ink_gaps.map(|clearance| clearance * scale),
		}
	}
}
