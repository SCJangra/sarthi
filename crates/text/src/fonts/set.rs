//! A set of fonts chosen to draw text with, at a size.

use rustc_hash::FxHashMap;

use super::FontError;
use super::face::FaceId;
use super::faces::{Bundled, Faces};
use super::metrics::{CellSize, EmMetrics, LineMetrics, TextSize};

/// Fonts chosen to draw text with, at a size, and what's known about them.
pub(crate) struct FontSet {
	/// The families asked for, as named.
	pub families: Vec<String>,

	/// The chosen fonts in order, the set's main font first, as the regular face of each family and its name.
	faces: Vec<(String, FaceId)>,

	/// Which of `faces` have each character seen so far, as a bit per face.
	coverage: FxHashMap<char, u32>,

	/// Whether the main font draws each character seen so far exactly one cell wide.
	one_cell: FxHashMap<char, bool>,

	/// Metrics of the main font at a font size of 1 pixel.
	em: EmMetrics,

	pub size: TextSize,

	/// Changes whenever the fonts or their size do, so text laid out with the old ones is laid out again.
	pub generation: u32,
}

/// Where a cell's text goes when a row is laid out (see [`FontSet::run_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Run {
	/// Into a run of the main font's text.
	Main,

	/// Into a run of its own, drawn with chosen font `face`, or the system's fonts for `None`.
	Alone(Option<u8>),
}

impl FontSet {
	/// Most families a set can name.
	pub const MAX_FAMILIES: usize = 32;

	/// The fonts of `families` at `size`. The first family that's installed draws all text it has the characters for,
	/// and the others, in order, the characters it lacks. Families that aren't installed are skipped, like in a list of
	/// alternatives, and `monospace` or no family at all is the bundled font.
	pub fn new(faces: &mut Faces, families: &[String], size: TextSize) -> Result<Self, FontError> {
		if families.len() > Self::MAX_FAMILIES {
			return Err(FontError::TooMany);
		}
		let names: Vec<&str> = match families {
			[] => vec![Bundled::FAMILY],
			families => families.iter().map(String::as_str).collect(),
		};
		let chosen: Vec<(String, FaceId)> = names
			.iter()
			.map(|name| if name.eq_ignore_ascii_case("monospace") { Bundled::FAMILY } else { name })
			.filter_map(|name| {
				let family = faces.family(name)?;
				let face = faces.find(&family, 400, false)?;
				Some((family, face.id))
			})
			.collect();
		let Some((family, main)) = chosen.first() else { return Err(FontError::NotFound(names.join(", "))) };
		let em = faces
			.loaded(*main)
			.and_then(|face| EmMetrics::measure(&face.font_ref()))
			.ok_or_else(|| FontError::NoMetrics(family.clone()))?;

		Ok(Self {
			families: families.to_vec(),
			faces: chosen,
			coverage: FxHashMap::default(),
			one_cell: FxHashMap::default(),
			em,
			size,
			generation: 0,
		})
	}

	/// See [`Fonts::cell_size`](crate::Fonts::cell_size).
	pub fn cell_size(&self) -> CellSize {
		let size = self.size;
		let font_height = (self.em.cell_height * size.font_size).ceil() as i64;
		CellSize {
			width: ((self.em.cell_width * size.font_size).round() as u32).max(1),
			height: (font_height + i64::from(size.line_space)).clamp(1, i64::from(u32::MAX)) as u32,
		}
	}

	/// Distance of the baseline from the top of a cell. The font's ascent and descent are centered in the line, so line
	/// space goes half above the text and half below.
	pub fn baseline(&self) -> f32 {
		let (cell_height, font_size) = (self.cell_size().height as f32, self.size.font_size);
		(cell_height - (self.em.ascent + self.em.descent) * font_size) / 2.0 + self.em.ascent * font_size
	}

	/// See [`Fonts::line_metrics`](crate::Fonts::line_metrics).
	pub fn line_metrics(&self) -> LineMetrics {
		let em = &self.em;
		let (cell_height, font_size) = (self.cell_size().height as f32, self.size.font_size);
		let baseline = self.baseline();

		// Whole pixels, so lines are sharp, and inside the cell.
		let line = |top: f32, thickness: f32| {
			let thickness = thickness.round().clamp(1.0, cell_height);
			(top.round().clamp(0.0, cell_height - thickness), thickness)
		};
		let underlines = self.size.underlines;
		let (offset, thickness) = em.underline;
		let (underline_top, thickness) = line(
			baseline - offset * font_size + underlines.offset,
			underlines.thickness.unwrap_or(thickness * font_size),
		);
		let (offset, strikeout_thickness) = em.strikeout;
		let strikeout_thickness = underlines.thickness.unwrap_or(strikeout_thickness * font_size);
		let (strikeout_top, strikeout_thickness) = line(baseline - offset * font_size, strikeout_thickness);

		// The wave swings as many whole pixels above the underline as below it, so its middle stays on the line's
		// pixels. Half a pixel each way leaves one row of pixels to draw it, a flat line with dips.
		let swing = ((underlines.wave_height - 1.0) * thickness / 2.0).round();
		let swing = swing.clamp(0.0, ((cell_height - thickness) / 2.0).floor());
		LineMetrics {
			underline_top,
			thickness,
			wave_height: thickness + 2.0 * swing,
			ink_gaps: underlines.ink_gaps,
			strikeout_top,
			strikeout_thickness,
		}
	}

	/// The family of chosen font `face`, or of the main font for `None`.
	pub fn family(&self, face: Option<u8>) -> &str {
		&self.faces[usize::from(face.unwrap_or(0)).min(self.faces.len() - 1)].0
	}

	/// Where `text`, one cell's characters, goes when a row is laid out. It goes into a run of the main font's text if
	/// the main font draws it exactly one cell wide, and otherwise into a run of its own, at its own cell. Some glyphs of
	/// a monospace font are wider, like Iosevka's ➜ (two cells), while Neovim gives the character one cell, so in a run
	/// everything after it would move.
	pub fn run_of(&mut self, faces: &mut Faces, text: &str) -> Run {
		match self.face_of(faces, text) {
			Some(0) if self.one_cell(faces, text) => Run::Main,
			face => Run::Alone(face),
		}
	}

	/// Which chosen font draws `text`, one cell's characters. It is the index of the first that has them all, or
	/// `None` if none has, for the system's fonts.
	fn face_of(&mut self, faces: &mut Faces, text: &str) -> Option<u8> {
		let chosen = &self.faces;
		let coverage = text.chars().fold(u32::MAX, |coverage, c| {
			coverage
				& *self.coverage.entry(c).or_insert_with(|| {
					(0..)
						.zip(chosen)
						.filter(|(_, (_, id))| faces.loaded(*id).is_some_and(|face| face.has(c)))
						.fold(0, |bits, (index, _)| bits | 1 << index)
				})
		});
		(coverage != 0).then(|| coverage.trailing_zeros() as u8)
	}

	/// Whether the main font draws `text` exactly one cell wide, judged by its first character, which combining ones
	/// follow.
	fn one_cell(&mut self, faces: &mut Faces, text: &str) -> bool {
		let Some(c) = text.chars().next() else { return true };
		let (main, cell_width) = (self.faces[0].1, self.em.cell_width);
		*self.one_cell.entry(c).or_insert_with(|| {
			let advance = faces.loaded(main).and_then(|face| face.advance(c));
			advance.is_some_and(|advance| (advance - cell_width).abs() < 1e-4)
		})
	}
}
