//! How large text is drawn.

mod underline;

pub use underline::UnderlineSize;

/// How large text and its underlines are drawn, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextSize {
	/// Size of the font, in physical pixels.
	pub font_size: f32,

	/// Added to the height of each row, or taken from it if negative (Neovim's `linespace`).
	pub line_space: i32,

	/// How thick underlines are, and where they go.
	pub underlines: UnderlineSize,
}

impl TextSize {
	/// Logical pixels in a point. A point is 1/72 inch, and a logical pixel 1/96.
	pub const PIXELS_PER_POINT: f32 = 96.0 / 72.0;

	/// Text of `font_size` pixels, without line space, with underlines as the font has them.
	pub fn new(font_size: f32) -> Self {
		Self { font_size, line_space: 0, underlines: UnderlineSize::default() }
	}

	/// Text of `points` points on a display of `scale` physical pixels per logical one, with `line_space` and
	/// `underlines` in logical pixels. The line space is rounded to whole physical pixels, so rows stay on the pixel
	/// grid.
	pub fn scaled(points: f32, line_space: i64, underlines: UnderlineSize, scale: f64) -> Self {
		let line_space = (line_space as f64 * scale)
			.round()
			.clamp(f64::from(i32::MIN), f64::from(i32::MAX));
		Self {
			font_size: points * Self::PIXELS_PER_POINT * scale as f32,
			line_space: line_space as i32,
			underlines: underlines.scaled(scale as f32),
		}
	}

	/// The points in `pixels` logical pixels.
	pub fn points(pixels: f32) -> f32 {
		pixels / Self::PIXELS_PER_POINT
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn points_are_scaled_to_physical_pixels() {
		let size = TextSize::scaled(12.0, 3, UnderlineSize::default(), 1.5);
		assert_eq!(size.font_size, 24.0);
		// 4.5 pixels of line space, rounded to whole ones.
		assert_eq!(size.line_space, 5);
		assert_eq!(TextSize::points(16.0), 12.0);
	}
}
