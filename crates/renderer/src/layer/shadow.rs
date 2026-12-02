//! Shadows under layers.

use crate::Rect;

/// A shadow under an area of the window, made of rectangles that may overlap.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerShadow {
	/// How the shadow looks.
	pub shadow: Shadow,

	/// Rectangles in pixels from the window's top-left corner.
	pub area: Vec<Rect<u32>>,

	/// Radius of the area's rectangles' rounded corners, in pixels, each at most its own size: windows' with rounded
	/// corners. The shadow follows them, and is drawn under the cut-off corners too.
	pub radius: f32,
}

/// A soft shadow under a rectangle, like CSS's `box-shadow`, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
	/// How far the edge fades out, like CSS's blur radius: twice the Gaussian blur's standard deviation.
	pub blur: f32,

	/// How far the shadow is moved from the rectangle: right and down, or left and up if negative.
	pub offset: [f32; 2],

	/// As `0xRRGGBB` in sRGB.
	pub color: u32,

	/// From 0, invisible, to 1, as dark as `color` where fully shadowed.
	pub opacity: f32,
}
