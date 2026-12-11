//! Shapes rows of cells and lines of spans into glyphs with harfrust: which glyphs their text is drawn with, in which
//! faces, and where.

mod glyph;
mod line;
mod segment;
mod shaped_glyph;

pub use glyph::{Cell, Glyph, GlyphKey, Span};
pub use line::Line;
use segment::Segment;
use shaped_glyph::ShapedGlyph;

use crate::fonts::{FaceId, FontId, Fonts};
use crate::rasterizer::Canvas;

/// Shapes rows of cells and lines of spans into glyphs.
#[derive(Default)]
pub struct Shaper {
	/// harfrust's buffer, kept between rows so its memory is reused.
	buffer: Option<harfrust::Buffer>,

	/// The glyphs of the segment shaped last, kept between segments so their memory is reused.
	shaped: Vec<ShapedGlyph>,
}

impl Shaper {
	pub fn new() -> Self {
		Self::default()
	}

	/// The glyphs of a row of `cells` in set `font`'s text, placed from the row's top left. Glyphs of the main font sit
	/// on their cells, and a glyph wider than its cells keeps its size and draws over the cells after it. Cells sarthi
	/// draws itself, like box drawing, get a glyph that fills the cell exactly.
	pub fn shape(&mut self, fonts: &mut Fonts, font: FontId, cells: &[Cell<'_>]) -> Vec<Glyph> {
		let cell = fonts.cell_size(font);
		let thickness = fonts.line_metrics(font).thickness;
		let mut glyphs: Vec<Glyph> = (0..)
			.zip(cells)
			.filter_map(|(col, cell_text)| {
				let c = Canvas::builtin_char(cell_text.text)?;
				let key =
					GlyphKey::Builtin { c, width: cell.width, height: cell.height, thickness: thickness.to_bits() };
				Some(Glyph { key, x: (col * cell.width) as f32, y: 0.0, source: col })
			})
			.collect();

		let cell_width = cell.width as f32;
		for segment in Segment::split(cells, |text| fonts.run_of(font, text)) {
			// Each cluster starts at its own cell, and its glyphs follow each other from there.
			let (mut cluster, mut pen) = (usize::MAX, 0.0);
			for shaped in self.shape_segment(fonts, font, &segment) {
				if shaped.cluster != cluster {
					(cluster, pen) = (shaped.cluster, 0.0);
				}
				let col = segment.source_of(shaped.cluster);
				let x = col as f32 * cell_width + pen + shaped.offset;
				glyphs.push(Glyph { key: shaped.key, x, y: shaped.y, source: col });
				pen += shaped.advance;
			}
		}
		glyphs
	}

	/// A line of `spans` in set `font`'s text, each glyph placed after the one before it by its advance, so a
	/// proportional font is drawn as it's meant to be. A glyph's source is the index of its span.
	///
	/// If it's wider than `max_width`, it's cut after the last whole cluster that leaves room for an ellipsis, which
	/// ends it in the style of the text before it. If not even the ellipsis fits, the line is empty.
	pub fn shape_line(&mut self, fonts: &mut Fonts, font: FontId, spans: &[Span<'_>], max_width: Option<f32>) -> Line {
		let (line, cuts) = self.lay_out(fonts, font, spans);
		match max_width {
			Some(max_width) if line.width > max_width => self.cut(fonts, font, spans, line, &cuts, max_width),
			_ => line,
		}
	}

	/// A line of `spans` as [`Shaper::shape_line`] lays it out before it's cut, and where it may be cut: before each
	/// cluster, as the number of glyphs before it and their width.
	fn lay_out(&mut self, fonts: &mut Fonts, font: FontId, spans: &[Span<'_>]) -> (Line, Vec<(usize, f32)>) {
		let (mut line, mut cuts) = (Line::default(), Vec::new());
		let face_of = |text: &str| match fonts.face_of(font, text) {
			Some(face) => (Some(face), None),
			// Drawn with the system's font that has its first character, as `shape_segment` does.
			None => (None, text.chars().next().and_then(|c| fonts.fallback_family(c))),
		};
		for segment in Segment::split_spans(spans, face_of) {
			let mut cluster = None;
			for shaped in self.shape_segment(fonts, font, &segment) {
				if cluster != Some(shaped.cluster) {
					cluster = Some(shaped.cluster);
					cuts.push((line.glyphs.len(), line.width));
				}
				let source = segment.source_of(shaped.cluster);
				line.glyphs
					.push(Glyph { key: shaped.key, x: line.width + shaped.offset, y: shaped.y, source });
				line.width += shaped.advance;
			}
		}
		(line, cuts)
	}

	/// `line` of `spans` cut at the last of `cuts` that leaves room for an ellipsis within `max_width`, and ended with
	/// one in the style of the last glyph kept. It's empty if not even the ellipsis fits.
	fn cut(
		&mut self,
		fonts: &mut Fonts,
		font: FontId,
		spans: &[Span<'_>],
		line: Line,
		cuts: &[(usize, f32)],
		max_width: f32,
	) -> Line {
		for &(kept, width) in cuts.iter().rev() {
			// The ellipsis only makes text wider, so text that doesn't fit alone isn't shaped with one.
			if width > max_width {
				continue;
			}
			let source = line.glyphs[..kept]
				.last()
				.or(line.glyphs.first())
				.map_or(0, |glyph| glyph.source);
			let ellipsis = self.ellipsis(fonts, font, spans.get(source as usize));
			if width + ellipsis.width <= max_width {
				let mut glyphs = line.glyphs;
				glyphs.truncate(kept);
				glyphs.extend(
					ellipsis
						.glyphs
						.iter()
						.map(|glyph| Glyph { x: width + glyph.x, source, ..*glyph }),
				);
				return Line { glyphs, width: width + ellipsis.width };
			}
		}
		Line::default()
	}

	/// An ellipsis in set `font`'s text, in the style of `span`, as `…`, or as `...` if no font has `…`.
	fn ellipsis(&mut self, fonts: &mut Fonts, font: FontId, span: Option<&Span<'_>>) -> Line {
		let (bold, italic) = span.map_or((false, false), |span| (span.bold, span.italic));
		let (ellipsis, _) = self.lay_out(fonts, font, &[Span { text: "…", bold, italic }]);
		if !ellipsis.glyphs.is_empty() {
			return ellipsis;
		}
		self.lay_out(fonts, font, &[Span { text: "...", bold, italic }]).0
	}

	/// The glyphs of `segment` in set `font`'s text, in the order they're drawn. It's shaped a span at a time, since
	/// each span may be drawn with another face.
	fn shape_segment(&mut self, fonts: &mut Fonts, font: FontId, segment: &Segment) -> &[ShapedGlyph] {
		let mut shaped = std::mem::take(&mut self.shaped);
		shaped.clear();
		self.shape_spans(fonts, font, segment, &mut shaped);
		self.shaped = shaped;
		&self.shaped
	}

	/// Adds the glyphs of `segment`'s spans to `shaped` (see [`Shaper::shape_segment`]).
	fn shape_spans(&mut self, fonts: &mut Fonts, font: FontId, segment: &Segment, shaped: &mut Vec<ShapedGlyph>) {
		let set = fonts.set(font);
		// On a whole pixel, so hinted glyphs stay sharp. Rounding down, like cosmic-text did, keeps descenders clear of
		// underlines, which are placed from the exact baseline.
		let baseline = set.baseline().floor();
		let font_size = set.size.font_size;
		let family = match segment.face {
			Some(face) => Some(set.family(Some(face)).to_owned()),
			None => segment.text.chars().next().and_then(|c| fonts.fallback_family(c)),
		};
		let Some(family) = family else { return };

		for (range, bold, italic) in &segment.spans {
			let Some((face, weight)) = fonts.variant(&family, *bold, *italic) else { continue };
			let text = &segment.text[range.clone()];
			self.shape_span(fonts, face, weight, text, |cluster, advance, glyph, offset| {
				shaped.push(ShapedGlyph {
					key: GlyphKey::Font { face, glyph, size: font_size.to_bits(), weight },
					cluster: range.start + cluster,
					advance: advance * font_size,
					offset: offset.0 * font_size,
					y: baseline - offset.1 * font_size,
				});
			});
		}
	}

	/// Shapes `text` in `face` at `weight`, calling `place` with each glyph's cluster (its byte in `text`), its
	/// advance, its id and its offset, the distances at a font size of 1 pixel.
	fn shape_span(
		&mut self,
		fonts: &mut Fonts,
		face: FaceId,
		weight: u16,
		text: &str,
		mut place: impl FnMut(usize, f32, u16, (f32, f32)),
	) {
		let Some(loaded) = fonts.loaded(face) else { return };
		let em = f32::from(loaded.font_ref().metrics(&[]).units_per_em);
		let Some(shaping) = loaded.shaping(weight) else { return };

		let mut buffer = self.buffer.take().unwrap_or_default();
		buffer.push_str(text);
		buffer.guess_segment_properties();
		let shaped = harfrust::shape(&harfrust::ShaperFont::new(shaping), &mut buffer, harfrust::ShapeOptions::new());
		if shaped.is_ok() {
			for (info, position) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
				let offset = (position.x_offset as f32 / em, position.y_offset as f32 / em);
				place(info.cluster as usize, position.x_advance as f32 / em, info.glyph_id as u16, offset);
			}
		}
		buffer.clear();
		self.buffer = Some(buffer);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::TextSize;

	fn row(texts: &[&'static str]) -> Vec<Cell<'static>> {
		texts.iter().map(|&text| Cell { text, bold: false, italic: false }).collect()
	}

	/// Spans of `texts`, each as (text, bold).
	fn spans(texts: &[(&'static str, bool)]) -> Vec<Span<'static>> {
		texts.iter().map(|&(text, bold)| Span { text, bold, italic: false }).collect()
	}

	/// A set of the proportional test face, then JetBrains Mono for what it lacks.
	fn sans(fonts: &mut Fonts) -> FontId {
		fonts
			.add(&["Liberation Sans".into(), "JetBrains Mono".into()], TextSize::new(20.0))
			.unwrap()
	}

	fn face(glyph: &Glyph) -> FaceId {
		match glyph.key {
			GlyphKey::Font { face, .. } => face,
			GlyphKey::Builtin { .. } => panic!("a line has no builtin glyphs"),
		}
	}

	#[test]
	fn a_line_advances_by_its_glyphs() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		let line = shaper.shape_line(&mut fonts, font, &spans(&[("il", false), ("WM", false)]), None);
		let x: Vec<f32> = line.glyphs.iter().map(|glyph| glyph.x).collect();
		assert!(x[1] - x[0] < x[3] - x[2]);
		assert!(line.width > x[3]);
		assert_eq!(line.glyphs.iter().map(|glyph| glyph.source).collect::<Vec<_>>(), [0, 0, 1, 1]);
	}

	#[test]
	fn kerning_is_applied() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		let mut width = |text| shaper.shape_line(&mut fonts, font, &spans(&[(text, false)]), None).width;
		assert!(width("AV") < width("A") + width("V"));
	}

	#[test]
	fn spaces_move_what_follows() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		let spaced = shaper.shape_line(&mut fonts, font, &spans(&[("a b", false)]), None);
		let joined = shaper.shape_line(&mut fonts, font, &spans(&[("ab", false)]), None);
		assert!(spaced.glyphs.last().unwrap().x > joined.glyphs.last().unwrap().x);
		assert!(shaper.shape_line(&mut fonts, font, &spans(&[("  ", false)]), None).width > 0.0);
	}

	#[test]
	fn characters_the_first_family_lacks_fall_back_within_the_line() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		// JetBrains Mono has ⌘, and Liberation Sans hasn't.
		assert_eq!(fonts.face_of(font, "⌘"), Some(1));
		let line = shaper.shape_line(&mut fonts, font, &spans(&[("a⌘b", false)]), None);
		assert_ne!(face(&line.glyphs[0]), face(&line.glyphs[1]));
		assert_eq!(face(&line.glyphs[0]), face(&line.glyphs[2]));
		assert!(line.glyphs[0].x < line.glyphs[1].x && line.glyphs[1].x < line.glyphs[2].x);
	}

	#[test]
	fn bold_spans_are_drawn_at_their_weight() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let line = shaper.shape_line(&mut fonts, FontId::MAIN, &spans(&[("a", false), ("b", true)]), None);
		assert!(matches!(line.glyphs[1].key, GlyphKey::Font { weight: 700, .. }));
	}

	#[test]
	fn no_text_is_an_empty_line() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		for spans in [vec![], spans(&[("", false), ("", true)])] {
			let line = shaper.shape_line(&mut fonts, FontId::MAIN, &spans, None);
			assert!(line.glyphs.is_empty());
			assert_eq!(line.width, 0.0);
		}
	}

	#[test]
	fn a_line_that_fits_is_left_whole() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		let whole = shaper.shape_line(&mut fonts, font, &spans(&[("Hello world", false)]), None);
		let fitted = shaper.shape_line(&mut fonts, font, &spans(&[("Hello world", false)]), Some(whole.width));
		assert_eq!(fitted, whole);
	}

	#[test]
	fn a_long_line_is_cut_with_an_ellipsis() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		let whole = shaper.shape_line(&mut fonts, font, &spans(&[("Hello world", false)]), None);
		let max = whole.width * 0.6;
		let cut = shaper.shape_line(&mut fonts, font, &spans(&[("Hello world", false)]), Some(max));
		let ellipsis = shaper.shape_line(&mut fonts, font, &spans(&[("…", false)]), None);
		assert!(cut.width <= max);
		assert_eq!(cut.glyphs.last().unwrap().key, ellipsis.glyphs[0].key);
		// What's kept is whole glyphs of the uncut line, in place.
		let kept = &cut.glyphs[..cut.glyphs.len() - 1];
		assert!(!kept.is_empty());
		assert_eq!(kept, &whole.glyphs[..kept.len()]);
	}

	#[test]
	fn the_ellipsis_takes_the_style_and_span_of_the_last_kept_glyph() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let row = spans(&[("aaaa", false), ("bbbb", true)]);
		let whole = shaper.shape_line(&mut fonts, FontId::MAIN, &row, None);
		let cut = shaper.shape_line(&mut fonts, FontId::MAIN, &row, Some(whole.width * 0.8));
		let ellipsis = shaper.shape_line(&mut fonts, FontId::MAIN, &spans(&[("…", true)]), None);
		assert!(cut.width <= whole.width * 0.8);
		let last = cut.glyphs.last().unwrap();
		assert_eq!(last.source, 1);
		assert_eq!(last.key, ellipsis.glyphs[0].key);
		assert!(matches!(last.key, GlyphKey::Font { weight: 700, .. }));
	}

	#[test]
	fn too_narrow_for_the_ellipsis_is_an_empty_line() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		for max in [1.0, 0.0, -5.0] {
			let line = shaper.shape_line(&mut fonts, font, &spans(&[("Hello", false)]), Some(max));
			assert!(line.glyphs.is_empty());
			assert_eq!(line.width, 0.0);
		}
	}

	#[test]
	fn system_font_text_after_a_character_no_font_has_is_drawn() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		// Liberation Sans lacks ⌘, which JetBrains Mono, among the system's fonts here, has.
		let font = fonts.add(&["Liberation Sans".into()], TextSize::new(20.0)).unwrap();
		let with = shaper.shape_line(&mut fonts, font, &spans(&[("\u{10FFFD}⌘⌘", false)]), None);
		let without = shaper.shape_line(&mut fonts, font, &spans(&[("⌘⌘", false)]), None);
		assert_eq!(with.glyphs.len(), 2);
		assert_eq!(with.width, without.width);
		assert!(without.width > 0.0);
	}

	#[test]
	fn a_character_no_font_has_takes_no_space() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let font = sans(&mut fonts);
		let with = shaper.shape_line(&mut fonts, font, &spans(&[("a\u{10FFFD}b", false)]), None);
		let without = shaper.shape_line(&mut fonts, font, &spans(&[("ab", false)]), None);
		assert_eq!(with.glyphs.len(), 2);
		assert_eq!(with.width, without.width);
	}

	#[test]
	fn glyphs_sit_on_their_cells() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let glyphs = shaper.shape(&mut fonts, FontId::MAIN, &row(&["a", "b", " ", "c"]));
		let places: Vec<_> = glyphs.iter().map(|glyph| (glyph.source, glyph.x)).collect();
		assert_eq!(places, [(0, 0.0), (1, 8.0), (2, 16.0), (3, 24.0)]);
		assert!(glyphs.iter().all(|glyph| glyph.y > 0.0 && glyph.y < 19.0));
	}

	#[test]
	fn ligatures_keep_a_glyph_per_cell() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let glyphs = shaper.shape(&mut fonts, FontId::MAIN, &row(&["-", ">"]));
		let plain = shaper.shape(&mut fonts, FontId::MAIN, &row(&["-", "x"]));
		assert_eq!(glyphs.iter().map(|glyph| glyph.source).collect::<Vec<_>>(), [0, 1]);
		assert_ne!(glyphs[1].key, plain[1].key);
	}

	#[test]
	fn bold_text_is_drawn_at_its_weight() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let mut cells = row(&["a"]);
		cells[0].bold = true;
		let glyphs = shaper.shape(&mut fonts, FontId::MAIN, &cells);
		assert!(matches!(glyphs[0].key, GlyphKey::Font { weight: 700, .. }));
	}

	#[test]
	fn shaped_glyphs_carry_their_clusters_and_advances() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let mut segment = Segment::new(Some(0));
		segment.push(0, "ab", false, false);
		let shaped = shaper.shape_segment(&mut fonts, FontId::MAIN, &segment);
		assert_eq!(shaped.iter().map(|glyph| glyph.cluster).collect::<Vec<_>>(), [0, 1]);
		// JetBrains Mono advances 0.6 em, at 14 pixels.
		assert!(shaped.iter().all(|glyph| (glyph.advance - 8.4).abs() < 0.01));
	}

	#[test]
	fn builtin_characters_fill_their_cells() {
		let (mut fonts, mut shaper) = (Fonts::new(), Shaper::new());
		let glyphs = shaper.shape(&mut fonts, FontId::MAIN, &row(&["a", "─"]));
		let builtin = glyphs
			.iter()
			.find(|glyph| matches!(glyph.key, GlyphKey::Builtin { .. }))
			.unwrap();

		assert_eq!((builtin.source, builtin.x, builtin.y), (1, 8.0, 0.0));
		assert!(matches!(builtin.key, GlyphKey::Builtin { c: '─', width: 8, height: 19, .. }));
	}
}
