//! Text in one face that's shaped together, from a row's cells or a line's spans.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::glyph::{Cell, Span};
use crate::fonts::Run;
use crate::rasterizer::Canvas;

/// Text shaped together, in chosen font `face` (see [`Run`]), from a row's cells or a line's spans.
#[derive(Debug, PartialEq)]
pub(crate) struct Segment {
	pub face: Option<u8>,
	pub text: String,

	/// Ranges of `text` drawn bold, italic, both or neither, as (range, bold, italic).
	pub spans: Vec<(Range<usize>, bool, bool)>,

	/// Where each source's text starts in `text`, and the source's index (a cell's column or a span's index), in
	/// order.
	pub sources: Vec<(usize, u32)>,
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
				text if text == " " || Canvas::is_builtin(text) => {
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
				let mut segment = Self::new(face);
				segment.push(col, cell.text, cell.bold, cell.italic);
				segments.push(segment);
				continue;
			}

			if let Some(segment) = &mut current {
				segment.push_spaces(spaces.clone());
			}
			spaces = 0..0;

			let segment = current.get_or_insert_with(|| Self::new(Some(0)));
			segment.push(col, cell.text, cell.bold, cell.italic);

			let double_width = cells.get(col as usize + 1).is_some_and(|next| next.text.is_empty());
			if double_width {
				segments.extend(current.take());
			}
		}

		segments.extend(current);
		segments
	}

	/// Splits a line of spans into segments, starting a new one wherever the face that draws its text changes. For
	/// each grapheme, the characters seen as one, `face_of` says which chosen font draws it, and for one none has, the
	/// family of the system's font that does, so text of different system fonts isn't drawn with one of them. Spaces
	/// are kept, since in a line they move what follows.
	pub fn split_spans(spans: &[Span<'_>], mut face_of: impl FnMut(&str) -> (Option<u8>, Option<String>)) -> Vec<Self> {
		let mut segments = Vec::new();
		let mut current: Option<Self> = None;
		// The system's font that draws the current segment, if no chosen font does.
		let mut current_fallback = None;

		for (source, span) in (0..).zip(spans) {
			for grapheme in span.text.graphemes(true) {
				let (face, fallback) = face_of(grapheme);
				let same_face =
					current.as_ref().is_some_and(|segment| segment.face == face) && current_fallback == fallback;
				if !same_face {
					segments.extend(current.take());
					current_fallback = fallback;
				}
				let segment = current.get_or_insert_with(|| Self::new(face));
				segment.push(source, grapheme, span.bold, span.italic);
			}
		}

		segments.extend(current);
		segments
	}

	/// The index of the source whose text has byte `index` of `text`.
	pub fn source_of(&self, index: usize) -> u32 {
		let position = self.sources.partition_point(|&(start, _)| start <= index);
		self.sources[position.saturating_sub(1)].1
	}

	pub fn new(face: Option<u8>) -> Self {
		Self { face, text: String::new(), spans: Vec::new(), sources: Vec::new() }
	}

	/// Adds `text` of source `source`, drawn `bold` and `italic`. A source's text may be added in pieces, so a source
	/// is mapped only where it starts.
	pub fn push(&mut self, source: u32, text: &str, bold: bool, italic: bool) {
		let start = self.text.len();
		if self.sources.last().is_none_or(|&(_, last)| last != source) {
			self.sources.push((start, source));
		}
		self.text.push_str(text);

		match self.spans.last_mut() {
			Some((range, last_bold, last_italic)) if (*last_bold, *last_italic) == (bold, italic) => {
				range.end = self.text.len()
			},
			_ => self.spans.push((start..self.text.len(), bold, italic)),
		}
	}

	/// Adds a space for each of `cols` in the style of the text before them. Spaces draw nothing, so this keeps spans
	/// long.
	fn push_spaces(&mut self, cols: Range<u32>) {
		for col in cols {
			self.sources.push((self.text.len(), col));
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
		assert_eq!((segments[0].source_of(0), segments[0].text.as_str()), (0, "abc"));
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
		let texts: Vec<_> = segments
			.iter()
			.map(|segment| (segment.source_of(0), segment.text.as_str()))
			.collect();
		assert_eq!(texts, [(0, "a日"), (3, "b")]);
	}

	#[test]
	fn character_of_another_font_is_a_segment_of_its_own() {
		let segments = Segment::split(&cells(&["a", "→", "b"]), ascii_only);
		let texts: Vec<_> = segments
			.iter()
			.map(|segment| (segment.source_of(0), segment.face, segment.text.as_str()))
			.collect();
		assert_eq!(texts, [(0, Some(0), "a"), (1, None, "→"), (2, Some(0), "b")]);
	}

	#[test]
	fn leading_and_trailing_spaces_are_left_out() {
		let segments = Segment::split(&cells(&[" ", "a", " ", "b", " ", " "]), main_font);
		assert_eq!((segments[0].source_of(0), segments[0].text.as_str()), (1, "a b"));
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
		assert_eq!((segment.source_of(0), segment.source_of(2), segment.source_of(3)), (0, 1, 2));
	}

	#[test]
	fn a_combining_mark_stays_with_its_letter() {
		let spans = [Span { text: "e\u{301}x", bold: false, italic: false }];
		let segments = Segment::split_spans(&spans, |text| ((text != "x").then_some(1), None));
		assert_eq!(segments[0].text, "e\u{301}");
		assert_eq!(segments[1].text, "x");
	}

	#[test]
	fn text_of_each_system_font_is_a_segment_of_its_own() {
		let spans = [Span { text: "⌘⌘日x", bold: false, italic: false }];
		let segments = Segment::split_spans(&spans, |text| match text {
			"⌘" => (None, Some("Symbols".to_owned())),
			"日" => (None, Some("CJK".to_owned())),
			_ => (Some(0), None),
		});
		let texts: Vec<_> = segments.iter().map(|segment| (segment.face, segment.text.as_str())).collect();
		assert_eq!(texts, [(None, "⌘⌘"), (None, "日"), (Some(0), "x")]);
	}

	#[test]
	fn text_of_one_source_is_mapped_once() {
		let mut segment = Segment::new(Some(0));
		segment.push(0, "a", false, false);
		segment.push(0, "b", false, false);
		segment.push(1, "c", true, false);
		assert_eq!(segment.sources, [(0, 0), (2, 1)]);
		assert_eq!((segment.source_of(1), segment.source_of(2)), (0, 1));
		assert_eq!(segment.spans, [(0..2, false, false), (2..3, true, false)]);
	}

	#[test]
	fn empty_row() {
		assert!(Segment::split(&[], main_font).is_empty());
	}
}
