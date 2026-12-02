//! How a cell looks, with its highlight resolved.

use renderer::Underline;

/// How a cell looks, with every color resolved to `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellStyle {
	/// Text color.
	pub foreground: u32,
	/// Background color.
	pub background: u32,

	/// Color of underlines and undercurls.
	pub special: u32,

	/// Drawn in a bold face.
	pub bold: bool,
	/// Drawn in an italic face.
	pub italic: bool,

	/// The line drawn under the text, if any.
	pub underline: Option<Underline>,
	/// A line through the text.
	pub strikethrough: bool,
	/// A line over the text.
	pub overline: bool,

	/// How much of what's under the cell shows through its background, from 0 to 100 (`winblend`, `pumblend`).
	pub blend: u8,
}
