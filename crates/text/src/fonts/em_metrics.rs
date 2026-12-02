//! Metrics of a font at a font size of 1 pixel.

use swash::FontRef;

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
