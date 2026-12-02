//! A line around a layer.

/// A line around a [`crate::Layer`], in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
	/// Thickness, in physical pixels.
	pub width: f32,

	/// As `0xRRGGBB` in sRGB.
	pub color: u32,
}
