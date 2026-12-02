//! How large text is drawn, and the font measurements cells and lines are sized from.

use smart_default::SmartDefault;
use swash::FontRef;

/// Size of a grid cell, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellSize {
	/// Width, in physical pixels.
	pub width: u32,
	/// Height, in physical pixels. It is the font's line height plus the line space.
	pub height: u32,
}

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

/// How underlines are drawn, in pixels, as adjustments to what the font says. The default follows the font.
#[derive(Debug, Clone, Copy, PartialEq, SmartDefault)]
pub struct UnderlineSize {
	/// Moves underlines down from the font's position, or up if negative.
	pub offset: f32,

	/// Replaces the font's thickness of every line, which are underlines, overlines and strikethroughs.
	pub thickness: Option<f32>,

	/// Height of an undercurl's wave, in line thicknesses.
	#[default(2.0)]
	pub wave_height: f32,

	/// Space kept between underlines and the text's ink where it crosses them, like CSS's
	/// `text-decoration-skip-ink`. `None`, the default, draws underlines through the ink.
	pub ink_gaps: Option<f32>,
}

impl UnderlineSize {
	/// These sizes `scale` times larger, e.g. from logical to physical pixels. The wave height is in thicknesses, so it
	/// stays the same.
	pub fn scaled(self, scale: f32) -> Self {
		Self {
			offset: self.offset * scale,
			thickness: self.thickness.map(|thickness| thickness * scale),
			wave_height: self.wave_height,
			ink_gaps: self.ink_gaps.map(|clearance| clearance * scale),
		}
	}
}

/// Where underlines and strikethroughs go in a cell, in pixels from its top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineMetrics {
	/// Top of underlines.
	pub underline_top: f32,

	/// Thickness of underlines and overlines.
	pub thickness: f32,

	/// Height of an undercurl's wave, centered on the underline.
	pub wave_height: f32,

	/// Space kept between underlines and the text's ink, if they break around it (see [`UnderlineSize::ink_gaps`]).
	pub ink_gaps: Option<f32>,

	/// Top of strikethroughs.
	pub strikeout_top: f32,

	/// Thickness of strikethroughs.
	pub strikeout_thickness: f32,
}

/// Metrics of a font at a font size of 1 pixel, at its default weight, since a monospace font is equally wide at every
/// weight. Distances from the baseline are positive upwards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EmMetrics {
	/// Advance of `M`.
	pub cell_width: f32,

	/// Ascent, descent and line gap.
	pub cell_height: f32,

	pub ascent: f32,

	/// Below the baseline, as a positive distance.
	pub descent: f32,

	/// Offset of the top edge from the baseline, and thickness.
	pub underline: (f32, f32),
	pub strikeout: (f32, f32),
}

impl EmMetrics {
	/// The metrics of `font`, or `None` if it lacks what cells are sized from.
	pub fn measure(font: &FontRef<'_>) -> Option<Self> {
		let metrics = font.metrics(&[]);
		let em = f32::from(metrics.units_per_em);
		let glyph = font.charmap().map('M');
		if em == 0.0 || glyph == 0 || metrics.stroke_size <= 0.0 {
			return None;
		}
		let width = font.glyph_metrics(&[]).advance_width(glyph);
		let thickness = metrics.stroke_size / em;

		Some(Self {
			cell_width: width / em,
			cell_height: (metrics.ascent + metrics.descent + metrics.leading) / em,
			ascent: metrics.ascent / em,
			descent: metrics.descent / em,
			underline: (metrics.underline_offset / em, thickness),
			strikeout: (metrics.strikeout_offset / em, thickness),
		})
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
