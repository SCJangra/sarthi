//! A layer's text as shaped, row by row.

use text::FontId;

use super::Row;

/// The rows of a piece, and the fonts they were shaped with, as the set and its generation, so they're shaped again
/// when the piece's fonts or their size change.
#[derive(Default)]
pub(super) struct Shaped {
	pub(super) fonts: (FontId, u32),
	pub(super) rows: Vec<Row>,
}
