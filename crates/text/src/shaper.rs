//! Shapes rows of cells into glyphs with harfrust: which glyphs a row's text is drawn with, in which faces, and where.

mod glyph;
mod segment;
mod shaped_glyph;

pub use glyph::{Cell, Glyph, GlyphKey};
use segment::Segment;
use shaped_glyph::ShapedGlyph;

use crate::fonts::{FaceId, FontId, Fonts};
use crate::rasterizer::Canvas;

/// Shapes rows of cells into glyphs.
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

	/// Shapes `text` in `face` at `weight`, calling `place` with each glyph's cluster (its byte in `text`), its advance,
	/// its id and its offset, the distances at a font size of 1 pixel.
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

	fn row(texts: &[&'static str]) -> Vec<Cell<'static>> {
		texts.iter().map(|&text| Cell { text, bold: false, italic: false }).collect()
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
