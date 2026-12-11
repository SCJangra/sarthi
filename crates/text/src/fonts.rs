//! The fonts text is drawn with, in sets. Each set is the fonts of a list of families at a size, and the system's fonts
//! stand in for characters a set doesn't have.

mod cell_size;
mod em_metrics;
mod error;
mod face;
mod faces;
mod id;
mod line_metrics;
mod set;
mod text_size;

pub use cell_size::CellSize;
pub(crate) use em_metrics::EmMetrics;
pub use error::FontError;
pub(crate) use face::{FaceId, LoadedFace};
use faces::Faces;
pub use id::FontId;
pub use line_metrics::LineMetrics;
pub(crate) use set::{FontSet, Run};
pub use text_size::{TextSize, UnderlineSize};

/// The fonts text is drawn with, in sets.
///
/// The main set is the bundled font unless chosen otherwise. Any others, e.g. external windows', each have their own
/// size. The system's fonts, once loaded, are the fallback for characters a set doesn't have, like CJK and emoji.
pub struct Fonts {
	faces: Faces,

	/// By [`FontId`], the main set first.
	sets: Vec<FontSet>,
}

impl Fonts {
	/// Fonts with only the bundled font, whose main set is the bundled font at 14 pixels until chosen and sized
	/// otherwise.
	///
	/// # Panics
	///
	/// Never, since the bundled font is part of the binary.
	pub fn new() -> Self {
		let mut faces = Faces::new();
		let main = FontSet::new(&mut faces, &[], TextSize::new(14.0)).expect("the bundled font is loaded");
		Self { faces, sets: vec![main] }
	}

	/// Adds the fonts installed on the system, which takes a few milliseconds.
	pub fn load_system_fonts(&mut self) {
		self.faces.load_system_fonts();
	}

	/// Draws the main set's text with `families`. The first draws all text it has the characters for, the others, in
	/// order, the characters it lacks, and the system's fonts what none of them has. No families is the bundled font.
	/// Families that aren't installed are skipped, like in a list of alternatives, and `monospace` is the bundled font.
	///
	/// # Errors
	///
	/// Fails, changing nothing, if none of the fonts is installed or the main one has no usable metrics.
	pub fn choose(&mut self, families: &[String]) -> Result<(), FontError> {
		let main = &self.sets[0];
		let (size, generation) = (main.size, main.generation.wrapping_add(1));
		let mut set = FontSet::new(&mut self.faces, families, size)?;
		set.generation = generation;
		self.sets[0] = set;
		Ok(())
	}

	/// A set of `families` at `size`, chosen like [`Fonts::choose`] does, or an equal set if there's one already.
	///
	/// # Errors
	///
	/// Fails like [`Fonts::choose`], or if there are as many sets as [`FontId`] can number.
	pub fn add(&mut self, families: &[String], size: TextSize) -> Result<FontId, FontError> {
		if let Some(index) = self.sets.iter().position(|set| set.families == families && set.size == size) {
			return Ok(FontId(index as u16));
		}
		let id = u16::try_from(self.sets.len()).map_err(|_| FontError::TooManySets)?;
		let set = FontSet::new(&mut self.faces, families, size)?;
		self.sets.push(set);
		Ok(FontId(id))
	}

	/// Draws text of set `font` at `size` from now on.
	pub fn set_size(&mut self, font: FontId, size: TextSize) {
		let set = self.set_mut(font);
		if set.size != size {
			set.size = size;
			set.generation = set.generation.wrapping_add(1);
		}
	}

	/// How large set `font`'s text is drawn.
	pub fn text_size(&self, font: FontId) -> TextSize {
		self.set(font).size
	}

	/// Size of a grid cell of set `font`'s text. The width is the advance of `M`, and the height fits the font's ascent,
	/// descent and line gap, plus the line space. Both are whole pixels, so cells line up with the pixel grid. The
	/// width is rounded, and the font's height rounded up so descenders aren't cut off.
	pub fn cell_size(&self, font: FontId) -> CellSize {
		self.set(font).cell_size()
	}

	/// Where underlines and strikethroughs go in a cell of set `font`'s text.
	pub fn line_metrics(&self, font: FontId) -> LineMetrics {
		self.set(font).line_metrics()
	}

	/// Changes whenever set `font`'s fonts or size do, so text laid out with the old ones is laid out again.
	pub fn generation(&self, font: FontId) -> u32 {
		self.set(font).generation
	}

	/// Set `font`, or the main set if there's no such set.
	pub(crate) fn set(&self, font: FontId) -> &FontSet {
		self.sets.get(usize::from(font.0)).unwrap_or(&self.sets[0])
	}

	/// Where `text`, one cell's characters, goes when a row of set `font`'s text is laid out (see [`FontSet::run_of`]).
	pub(crate) fn run_of(&mut self, font: FontId, text: &str) -> Run {
		let index = self.index(font);
		self.sets[index].run_of(&mut self.faces, text)
	}

	/// Which chosen font of set `font` draws `text`, one grapheme, or `None` for the system's fonts (see
	/// [`FontSet::face_of`]).
	pub(crate) fn face_of(&mut self, font: FontId, text: &str) -> Option<u8> {
		let index = self.index(font);
		self.sets[index].face_of(&mut self.faces, text)
	}

	/// The face of `family` closest to `bold` and `italic`, and the weight to draw it at.
	pub(crate) fn variant(&mut self, family: &str, bold: bool, italic: bool) -> Option<(FaceId, u16)> {
		let face = self.faces.find(family, if bold { 700 } else { 400 }, italic)?;
		Some((face.id, face.weight))
	}

	/// The family of a face among the system's fonts that has `c`, or `None` if none has.
	pub(crate) fn fallback_family(&mut self, c: char) -> Option<String> {
		let id = self.faces.fallback(c)?;
		self.faces.family_of(id).map(str::to_owned)
	}

	/// The bytes of face `id`, or `None` if they can't be read.
	pub(crate) fn loaded(&mut self, id: FaceId) -> Option<&mut LoadedFace> {
		self.faces.loaded(id)
	}

	fn set_mut(&mut self, font: FontId) -> &mut FontSet {
		let index = self.index(font);
		&mut self.sets[index]
	}

	/// The index of set `font`, or of the main set if there's no such set.
	fn index(&self, font: FontId) -> usize {
		if usize::from(font.0) < self.sets.len() { usize::from(font.0) } else { 0 }
	}
}

impl Default for Fonts {
	fn default() -> Self {
		Self::new()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_main_set_is_the_bundled_font() {
		let fonts = Fonts::new();
		assert_eq!(fonts.set(FontId::MAIN).family(None), "JetBrains Mono");
		assert_eq!(fonts.cell_size(FontId::MAIN), CellSize { width: 8, height: 19 });
	}

	#[test]
	fn families_are_found_ignoring_case() {
		let mut fonts = Fonts::new();
		fonts.choose(&["jetbrains mono".to_owned()]).unwrap();
		assert_eq!(fonts.set(FontId::MAIN).family(None), "JetBrains Mono");
		assert_eq!(fonts.generation(FontId::MAIN), 1);
	}

	#[test]
	fn an_unknown_family_changes_nothing() {
		let mut fonts = Fonts::new();
		assert!(matches!(fonts.choose(&["No Such Font".to_owned()]), Err(FontError::NotFound(_))));
		assert_eq!(fonts.generation(FontId::MAIN), 0);
	}

	#[test]
	fn bold_and_italic_stay_in_the_family() {
		let mut fonts = Fonts::new();
		let regular = fonts.variant("JetBrains Mono", false, false).unwrap();
		let bold = fonts.variant("JetBrains Mono", true, false).unwrap();
		let italic = fonts.variant("JetBrains Mono", false, true).unwrap();
		assert_eq!((bold.0, bold.1), (regular.0, 700));
		assert_ne!(italic.0, regular.0);
	}

	#[test]
	fn equal_sets_are_shared() {
		let mut fonts = Fonts::new();
		let size = TextSize::new(20.0);
		let font = fonts.add(&[], size).unwrap();
		assert_eq!(fonts.add(&[], size).unwrap(), font);
		assert_ne!(font, FontId::MAIN);
		assert_eq!(fonts.text_size(font), size);
	}

	#[test]
	fn characters_the_main_font_draws_wider_are_runs_of_their_own() {
		let mut fonts = Fonts::new();
		assert_eq!(fonts.run_of(FontId::MAIN, "a"), Run::Main);
		assert_eq!(fonts.run_of(FontId::MAIN, "日"), Run::Alone(None));
	}
}
