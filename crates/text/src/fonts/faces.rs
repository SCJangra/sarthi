//! Every face sarthi knows of: finding the one for a family, weight and style, loading its bytes, and finding a face
//! among the system's fonts for characters the chosen fonts lack.

use std::sync::Arc;

use fontdb::{Database, Family, Query, Source, Style, Weight};
use rustc_hash::FxHashMap;
use swash::FontRef;

use super::face::{Face, FaceId, LoadedFace};

/// sarthi draws text with JetBrains Mono unless told otherwise, bundled so it looks the same everywhere (license:
/// `assets/fonts/OFL.txt`). Both faces are variable fonts, so every weight is available.
pub(crate) struct Bundled;

impl Bundled {
	pub const FAMILY: &str = "JetBrains Mono";
	const FACES: [&[u8]; 2] = [
		include_bytes!("../../assets/fonts/JetBrainsMono[wght].ttf"),
		include_bytes!("../../assets/fonts/JetBrainsMono-Italic[wght].ttf"),
	];

	/// A proportional face, Liberation Sans, for tests of text laid out at its fonts' own advances (license:
	/// `assets/fonts/tests/LICENSE`).
	#[cfg(test)]
	pub const TEST_FACE: &[u8] = include_bytes!("../../assets/fonts/tests/LiberationSans-Regular.ttf");
}

/// The faces sarthi knows of, and what's been found and loaded of them.
pub(crate) struct Faces {
	/// Where each face is, and its family, weight and style.
	database: Database,

	/// The faces found so far by family, then by weight and italic, including the ones that weren't found.
	found: FxHashMap<String, FxHashMap<(u16, bool), Option<Face>>>,

	/// The faces whose bytes were asked for, including the ones that couldn't be loaded.
	loaded: FxHashMap<FaceId, Option<LoadedFace>>,

	/// The face of the system's fonts that draws each character no chosen font has, if any does.
	fallbacks: FxHashMap<char, Option<FaceId>>,

	/// Faces that drew a fallback character before, asked first for the next one, since characters of one script
	/// usually share a face.
	recent: Vec<FaceId>,
}

impl Faces {
	/// The bundled faces, without the system's.
	pub fn new() -> Self {
		let mut database = Database::new();
		for face in Bundled::FACES {
			database.load_font_source(Source::Binary(Arc::new(face)));
		}
		#[cfg(test)]
		database.load_font_source(Source::Binary(Arc::new(Bundled::TEST_FACE)));
		Self {
			database,
			found: FxHashMap::default(),
			loaded: FxHashMap::default(),
			fallbacks: FxHashMap::default(),
			recent: Vec::new(),
		}
	}

	/// Adds the faces installed on the system. What wasn't found before may be found now, so those answers are
	/// forgotten.
	pub fn load_system_fonts(&mut self) {
		self.database.load_system_fonts();
		self.found.clear();
		self.fallbacks.clear();
	}

	/// The name of a family as its fonts spell it, found ignoring case, or `None` if no face is of that family.
	pub fn family(&self, name: &str) -> Option<String> {
		self.database
			.faces()
			.flat_map(|face| &face.families)
			.find(|(family, _)| family.eq_ignore_ascii_case(name))
			.map(|(family, _)| family.clone())
	}

	/// The family of face `id`.
	pub fn family_of(&self, id: FaceId) -> Option<&str> {
		Some(self.database.face(id.0)?.families.first()?.0.as_str())
	}

	/// The face of `family` closest to `weight` and `italic`, or `None` if no face is of that family. `family` is
	/// spelled as its fonts spell it (see [`Faces::family`]).
	pub fn find(&mut self, family: &str, weight: u16, italic: bool) -> Option<Face> {
		if let Some(&face) = self.found.get(family).and_then(|faces| faces.get(&(weight, italic))) {
			return face;
		}
		let face = self.query(family, weight, italic);
		self.found.entry(family.to_owned()).or_default().insert((weight, italic), face);
		face
	}

	/// The bytes of face `id`, loaded the first time they're asked for, or `None` if they can't be read.
	pub fn loaded(&mut self, id: FaceId) -> Option<&mut LoadedFace> {
		let database = &mut self.database;
		self.loaded.entry(id).or_insert_with(|| LoadedFace::load(database, id)).as_mut()
	}

	/// A face among the system's fonts that has `c`, or `None` if none has.
	pub fn fallback(&mut self, c: char) -> Option<FaceId> {
		if let Some(&face) = self.fallbacks.get(&c) {
			return face;
		}

		let recent = self
			.recent
			.clone()
			.into_iter()
			.find(|&id| self.loaded(id).is_some_and(|face| face.has(c)));
		let face = recent.or_else(|| {
			let face = self.search(c)?;
			self.recent.push(face);
			Some(face)
		});

		self.fallbacks.insert(c, face);
		face
	}
}

impl Faces {
	fn query(&mut self, family: &str, weight: u16, italic: bool) -> Option<Face> {
		let style = if italic { Style::Italic } else { Style::Normal };
		let families = &[Family::Name(family)];
		let query = Query { families, weight: Weight(weight), style, ..Query::default() };

		let id = FaceId(self.database.query(&query)?);
		let own = self.database.face(id.0)?.weight.0;

		let weight = match self.loaded(id)?.weight_axis() {
			Some((min, max)) => weight.clamp(min, max),
			None => own,
		};
		Some(Face { id, weight })
	}

	/// Searches every upright face for one that has `c`. Monospace faces are asked first, since they fit the grid best,
	/// and for emoji the faces of emoji fonts are.
	fn search(&self, c: char) -> Option<FaceId> {
		let emoji = matches!(c, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}');
		let rank = |face: &fontdb::FaceInfo| {
			let is_emoji = face.families.iter().any(|(family, _)| family.contains("Emoji"));
			(emoji && !is_emoji, !face.monospaced)
		};

		let mut faces: Vec<_> = self.database.faces().filter(|face| face.style == Style::Normal).collect();
		faces.sort_by_key(|face| rank(face));

		faces.into_iter().map(|face| FaceId(face.id)).find(|&id| {
			self.database
				.with_face_data(id.0, |data, index| {
					FontRef::from_index(data, index as usize).is_some_and(|font| font.charmap().map(c) != 0)
				})
				.unwrap_or(false)
		})
	}
}
