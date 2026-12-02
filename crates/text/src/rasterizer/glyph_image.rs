/// The picture of a glyph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphImage {
	/// Pixels from the glyph's origin to the image's left edge.
	pub left: i32,

	/// Pixels from the glyph's origin up to the image's top edge.
	pub top: i32,

	pub width: u32,
	pub height: u32,

	/// Whether the image is in color, four bytes a pixel (RGBA, not premultiplied). Otherwise it is an alpha mask of
	/// one byte a pixel, drawn in the text's color.
	pub color: bool,

	/// The pixels, row by row.
	pub data: Vec<u8>,
}
