//! Shapes rows of cells into glyphs with harfrust: which glyphs a row's text is drawn with, in which faces, and where.

mod glyph;
mod segment;

pub use glyph::{Cell, Glyph, GlyphKey};
use segment::Segment;

use crate::fonts::{FaceId, FontId, Fonts};
use crate::rasterizer::Canvas;

/// Shapes rows of cells into glyphs.
#[derive(Default)]
pub struct Shaper {
	/// harfrust's buffer, kept between rows so its memory is reused.
	buffer: Option<harfrust::Buffer>,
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

		for segment in Segment::split(cells, |text| fonts.run_of(font, text)) {
			self.shape_segment(fonts, font, &segment, &mut glyphs);
		}
		glyphs
	}

	/// Shapes `segment` a span at a time, since each span may be drawn with another face, and adds its glyphs.
	fn shape_segment(&mut self, fonts: &mut Fonts, font: FontId, segment: &Segment, glyphs: &mut Vec<Glyph>) {
		let set = fonts.set(font);
		// On a whole pixel, so hinted glyphs stay sharp. Rounding down, like cosmic-text did, keeps descenders clear of
		// underlines, which are placed from the exact baseline.
		let baseline = set.baseline().floor();
		let (font_size, cell_width) = (set.size.font_size, set.cell_size().width as f32);
		let family = match segment.face {
			Some(face) => Some(set.family(Some(face)).to_owned()),
			None => segment.text.chars().next().and_then(|c| fonts.fallback_family(c)),
		};
		let Some(family) = family else { return };

		for (range, bold, italic) in &segment.spans {
			let Some((face, weight)) = fonts.variant(&family, *bold, *italic) else { continue };
			let text = &segment.text[range.clone()];
			self.shape_span(fonts, face, weight, text, |cluster, advance, glyph, offset| {
				let index = range.start + cluster;
				let col = segment.source_of(index);
				let key = GlyphKey::Font { face, glyph, size: font_size.to_bits(), weight };
				let x = col as f32 * cell_width + advance * font_size + offset.0 * font_size;
				glyphs.push(Glyph { key, x, y: baseline - offset.1 * font_size, source: col });
			});
		}
	}

	/// Shapes `text` in `face` at `weight`, calling `place` with each glyph's cluster (its byte in `text`), how far it
	/// is from the start of its cluster, its id and its offset, the distances at a font size of 1 pixel.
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
			// Distance from the start of the glyph's cluster, so each cluster starts at its own cell.
			let (mut cluster, mut advance) = (u32::MAX, 0.0);
			for (info, position) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
				if info.cluster != cluster {
					(cluster, advance) = (info.cluster, 0.0);
				}
				let offset = (position.x_offset as f32 / em, position.y_offset as f32 / em);
				place(info.cluster as usize, advance, info.glyph_id as u16, offset);
				advance += position.x_advance as f32 / em;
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
