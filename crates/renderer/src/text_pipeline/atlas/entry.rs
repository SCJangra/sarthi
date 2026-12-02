//! Where a glyph is in the atlas.

/// Where a glyph's image is in the atlas, and how it's placed against the glyph's origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
	pub x: u32,
	pub y: u32,
	pub width: u32,
	pub height: u32,

	/// Pixels from the glyph's origin to the image's left edge, and up to its top edge.
	pub left: i32,
	pub top: i32,

	/// Whether the image is in color, or a mask drawn in the text's color.
	pub color: bool,
}
