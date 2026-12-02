//! The cursor drawn in a layer.

/// The cursor in a cell of a [`crate::Layer`], drawn over the text.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cursor {
	/// Position of the cell, in cells from the layer's top-left corner.
	pub row: u32,
	/// Column of the cell.
	pub col: u32,

	/// Cells covered, 2 for a double-width character.
	pub width: u32,

	/// What the cursor looks like.
	pub shape: CursorShape,

	/// The cursor's color: a block's background, or a bar's color. As `0xRRGGBB` in sRGB.
	pub color: u32,

	/// Color of the character under a block cursor, so it stays readable. As `0xRRGGBB` in sRGB.
	pub text_color: u32,

	/// How the cursor moves here from where it was; without one it jumps here.
	pub motion: Option<crate::CursorMotion>,
}

/// What a [`Cursor`] looks like, from Neovim's `guicursor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
	/// The whole cell, with its character drawn again in the cursor's text color.
	Block,

	/// A bar covering `percentage` percent of the cell.
	Bar {
		/// Which edge of the cell it lies along.
		orientation: BarOrientation,

		/// How much of the cell it covers, from 1 to 100.
		percentage: u32,
	},

	/// The whole cell's outline, as thick as underlines, with its character in its own colors: e.g. while the window
	/// doesn't have the focus.
	Outline,
}

/// Which edge of the cell a bar cursor lies along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarOrientation {
	/// Along the left edge of the cell, e.g. in insert mode.
	Vertical,

	/// Along the bottom edge of the cells, e.g. in replace mode.
	Horizontal,
}
