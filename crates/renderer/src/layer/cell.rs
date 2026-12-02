//! A layer's cells: their text, colors and decorations.

use arrayvec::ArrayString;

/// A cell of a [`crate::Layer`], with its highlight resolved to colors and styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderCell {
	/// Empty for the right half of a double-width character.
	pub text: ArrayString<32>,
	/// How its text is drawn.
	pub style: TextStyle,

	/// As `0xRRGGBB` in sRGB.
	pub background: u32,

	/// How much of what's under the cell shows through its background: from 0, none, to 100, all of it, like Neovim's
	/// `winblend`.
	pub blend: u8,

	/// Lines drawn over its text.
	pub decoration: Decoration,
}

/// How a cell's text is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextStyle {
	/// As `0xRRGGBB` in sRGB.
	pub foreground: u32,
	/// Drawn in a bold face.
	pub bold: bool,
	/// Drawn in an italic face.
	pub italic: bool,
}

/// Lines drawn over a cell's text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Decoration {
	/// The line drawn under the text, if any.
	pub underline: Option<Underline>,

	/// Drawn in the text color.
	pub strikethrough: bool,

	/// Drawn in the text color.
	pub overline: bool,

	/// Color of the underline, as `0xRRGGBB` in sRGB (Neovim's `special` color).
	pub underline_color: u32,
}

/// The style of an underline, like Neovim's `underline`, `underdouble`, `undercurl`, `underdotted` and `underdashed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Underline {
	/// A straight line.
	Single,
	/// Two straight lines.
	Double,
	/// A wave.
	Curly,
	/// A line of dots.
	Dotted,
	/// A line of dashes.
	Dashed,
}
