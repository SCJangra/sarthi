//! A row of a layer as shaped.

use std::ops::Range;

use text::Glyph;

use crate::RenderCell;

/// One row of a cell layer: its cells as last drawn, their glyphs, and where underlines break around the text's ink,
/// as sorted x ranges in pixels from the row's left.
#[derive(Default)]
pub(super) struct Row {
	pub(super) cells: Vec<RenderCell>,
	pub(super) glyphs: Vec<Glyph>,
	pub(super) ink: Vec<Range<f32>>,
}
