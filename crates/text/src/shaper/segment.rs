//! A run of a row's cells that's shaped together.

use std::ops::Range;

use super::glyph::Cell;
use crate::fonts::Run;
use crate::rasterizer::builtin;

/// A run of cells shaped together, starting at column `col`, in chosen font `face` (see [`Run`]).
#[derive(Debug, PartialEq)]
pub(crate) struct Segment {
	pub col: u32,
	pub face: Option<u8>,
	pub text: String,

	/// Ranges of `text` drawn bold, italic, both or neither, as (range, bold, italic).
	pub spans: Vec<(Range<usize>, bool, bool)>,

	/// Where each cell's text starts in `text`, and the cell's column, in order.
	pub cols: Vec<(usize, u32)>,
}

impl Segment {
	/// Splits a row into segments that each start at their own column. Most glyphs of the main font advance exactly
	/// one cell, so a segment of its text only ends after a cell that may not, a double-width character. A cell whose
	/// glyph may have another width, as `run_of` says, is a segment of its own, either one another font draws, or one
	/// the main font draws wider than a cell.
	///
	/// Spaces draw nothing, since cell backgrounds are drawn separately, so segments start and end with text. Leaving
	/// out the spaces that fill the rest of a row halves the time to shape it. Cells sarthi draws itself count as
	/// spaces.
	pub fn split(cells: &[Cell<'_>], mut run_of: impl FnMut(&str) -> Run) -> Vec<Self> {
		let mut segments = Vec::new();
		let mut current: Option<Self> = None;
		// Columns of the spaces after the current segment's text, added once more text follows.
		let mut spaces = 0..0;

		for (col, cell) in (0..).zip(cells) {
			match cell.text {
				// The right half of a double-width character, after which the next segment starts.
				"" => continue,
				text if text == " " || builtin::is_builtin(text) => {
					if spaces.is_empty() {
						spaces = col..col;
					}
					spaces.end = col + 1;
					continue;
				},
				_ => (),
			}

			if let Run::Alone(face) = run_of(cell.text) {
				segments.extend(current.take());
				spaces = 0..0;
				let mut segment = Self::new(col, face);
				segment.push(col, cell);
				segments.push(segment);
				continue;
			}

			if let Some(segment) = &mut current {
				segment.push_spaces(spaces.clone());
			}
			spaces = 0..0;

			let segment = current.get_or_insert_with(|| Self::new(col, Some(0)));
			segment.push(col, cell);

			let double_width = cells.get(col as usize + 1).is_some_and(|next| next.text.is_empty());
			if double_width {
				segments.extend(current.take());
			}
		}

		segments.extend(current);
		segments
	}

	/// The column of the cell whose text has byte `index` of `text`.
	pub fn col_of(&self, index: usize) -> u32 {
		let position = self.cols.partition_point(|&(start, _)| start <= index);
		self.cols[position.saturating_sub(1)].1
	}

	fn new(col: u32, face: Option<u8>) -> Self {
		Self { col, face, text: String::new(), spans: Vec::new(), cols: Vec::new() }
	}

	fn push(&mut self, col: u32, cell: &Cell<'_>) {
		let start = self.text.len();
		self.cols.push((start, col));
		self.text.push_str(cell.text);

		match self.spans.last_mut() {
			Some((range, bold, italic)) if (*bold, *italic) == (cell.bold, cell.italic) => range.end = self.text.len(),
			_ => self.spans.push((start..self.text.len(), cell.bold, cell.italic)),
		}
	}

	/// Adds a space for each of `cols` in the style of the text before them. Spaces draw nothing, so this keeps spans
	/// long.
	fn push_spaces(&mut self, cols: Range<u32>) {
		for col in cols {
			self.cols.push((self.text.len(), col));
			self.text.push(' ');
		}
		if let Some((range, ..)) = self.spans.last_mut() {
			range.end = self.text.len();
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn cells<'a>(texts: &[&'a str]) -> Vec<Cell<'a>> {
		texts.iter().map(|&text| Cell { text, bold: false, italic: false }).collect()
	}

	fn main_font(_: &str) -> Run {
		Run::Main
	}

	fn ascii_only(text: &str) -> Run {
		if text.is_ascii() { Run::Main } else { Run::Alone(None) }
	}

	#[test]
	fn plain_row_is_one_segment() {
		let segments = Segment::split(&cells(&["a", "b", "c"]), main_font);
		assert_eq!(segments.len(), 1);
		assert_eq!((segments[0].col, segments[0].text.as_str()), (0, "abc"));
		assert_eq!(segments[0].spans, [(0..3, false, false)]);
	}

	#[test]
	fn styles_split_spans() {
		let mut row = cells(&["a", "b", "c"]);
		row[1].bold = true;
		let segments = Segment::split(&row, main_font);
		assert_eq!(segments[0].spans, [(0..1, false, false), (1..2, true, false), (2..3, false, false)]);
	}

	#[test]
	fn double_width_character_ends_a_segment() {
		let segments = Segment::split(&cells(&["a", "日", "", "b"]), main_font);
		let texts: Vec<_> = segments.iter().map(|segment| (segment.col, segment.text.as_str())).collect();
		assert_eq!(texts, [(0, "a日"), (3, "b")]);
	}

	#[test]
	fn character_of_another_font_is_a_segment_of_its_own() {
		let segments = Segment::split(&cells(&["a", "→", "b"]), ascii_only);
		let texts: Vec<_> = segments
			.iter()
			.map(|segment| (segment.col, segment.face, segment.text.as_str()))
			.collect();
		assert_eq!(texts, [(0, Some(0), "a"), (1, None, "→"), (2, Some(0), "b")]);
	}

	#[test]
	fn leading_and_trailing_spaces_are_left_out() {
		let segments = Segment::split(&cells(&[" ", "a", " ", "b", " ", " "]), main_font);
		assert_eq!((segments[0].col, segments[0].text.as_str()), (1, "a b"));
	}

	#[test]
	fn builtin_characters_count_as_spaces() {
		let segments = Segment::split(&cells(&["a", "─", "b"]), main_font);
		assert_eq!(segments[0].text, "a b");
	}

	#[test]
	fn multibyte_text_maps_to_its_columns() {
		let segments = Segment::split(&cells(&["é", " ", "b"]), main_font);
		let segment = &segments[0];
		assert_eq!(segment.text, "é b");
		assert_eq!((segment.col_of(0), segment.col_of(2), segment.col_of(3)), (0, 1, 2));
	}

	#[test]
	fn empty_row() {
		assert!(Segment::split(&[], main_font).is_empty());
	}
}
