//! What the shaper takes, a row of cells or a line of spans, and what it gives, glyphs placed in the row or line.

use crate::fonts::FaceId;

/// One cell of a row, as the shaper needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell<'a> {
	/// The cell's characters. An empty string is the right half of a double-width character.
	pub text: &'a str,
	pub bold: bool,
	pub italic: bool,
}

/// A piece of a line's text in one style. Unlike a [`Cell`], it can hold any amount of text, and an empty one draws
/// nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span<'a> {
	pub text: &'a str,
	pub bold: bool,
	pub italic: bool,
}

/// A glyph placed in a row or a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
	/// The picture the glyph is drawn with, which [`Rasterizer::image`](crate::Rasterizer::image) makes.
	pub key: GlyphKey,

	/// Pixels from the row's or line's left edge to the glyph's origin.
	pub x: f32,

	/// Pixels from the row's or line's top to the glyph's origin, which is on the baseline for a font's glyph and
	/// at the cell's top for a glyph sarthi draws itself.
	pub y: f32,

	/// The index of the cell or span the glyph belongs to, so it's drawn in that one's color.
	pub source: u32,
}

/// Identifies the picture of a glyph, so it's rasterized once however often it's drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphKey {
	/// A glyph of a font's face.
	Font {
		face: FaceId,
		glyph: u16,

		/// The font size in pixels, as the bits of an `f32`.
		size: u32,

		/// The weight the face is drawn at.
		weight: u16,
	},

	/// A character sarthi draws itself to fill a cell exactly, like box drawing and powerline separators.
	Builtin {
		c: char,
		width: u32,
		height: u32,

		/// The thickness of light lines in pixels, as the bits of an `f32`.
		thickness: u32,
	},
}
