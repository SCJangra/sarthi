//! The scrolling region of a layer while its text slides.

use crate::Layer;

/// The scrolling region of a layer while its text slides.
pub(crate) struct SlidingRegion {
	/// The region's text, from the first row that shows: the layer's text, with text from before the scroll above or
	/// below it.
	pub layer: Layer,

	/// Rows below the region's top to draw `layer`, or above if negative.
	pub offset: f32,

	/// The region's height in rows. What's drawn of `layer` outside it is cut off.
	pub height: u32,

	/// Where the region starts in its layer, in cells.
	pub top: u32,
	pub left: u32,
}
