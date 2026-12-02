//! Text of a layer that moved.

use crate::Motion;

/// Text of a [`crate::Layer`] that moved since the layer was last shown, e.g. a window that scrolled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scroll {
	/// Rows the text moved up, or down if negative.
	pub rows: i32,

	/// The cells that scroll, in cells from the layer's top-left corner: rows `top..bottom` and columns
	/// `left..right`. The rest, like a winbar or a border, stays in place.
	pub top: u32,
	/// Past the last row that scrolls.
	pub bottom: u32,
	/// The first column that scrolls.
	pub left: u32,
	/// Past the last column that scrolls.
	pub right: u32,

	/// How the text slides to its new place, if not as the renderer's other scrolled text does (see
	/// [`crate::Renderer::set_scroll_motion`]).
	pub motion: Option<Motion>,
}
