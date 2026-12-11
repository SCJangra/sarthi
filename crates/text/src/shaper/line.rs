//! A line of text laid out at its fonts' own advances.

use super::glyph::Glyph;

/// A line of text laid out at its fonts' own advances (see [`Shaper::shape_line`](crate::Shaper::shape_line)). It's
/// as tall as a cell of its set's text, with the baseline where a cell's is (see
/// [`Fonts::cell_size`](crate::Fonts::cell_size)).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
	/// Its glyphs, placed from the line's top left, each with the index of its span as its source.
	pub glyphs: Vec<Glyph>,

	/// How wide it is, in pixels.
	pub width: f32,
}
