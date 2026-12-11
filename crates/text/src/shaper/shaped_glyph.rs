//! A glyph as shaping gives it, before it's placed in a row or a line.

use super::glyph::GlyphKey;

/// A glyph of a segment as shaping gives it, before it's placed. Distances are in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ShapedGlyph {
	/// The picture the glyph is drawn with.
	pub key: GlyphKey,

	/// The byte of the segment's text its cluster starts at. Glyphs of one cluster share it, and are drawn from one
	/// cell on the grid.
	pub cluster: usize,

	/// How far the glyph moves the pen.
	pub advance: f32,

	/// How far right of the pen the glyph is drawn.
	pub offset: f32,

	/// Pixels from the row's top to the glyph's origin on the baseline.
	pub y: f32,
}
