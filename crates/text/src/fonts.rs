use std::sync::Arc;

use fontdb::{Database, Family, Query, Source, Style, Weight};

use crate::face::Face;

// The default fonts.
const FONTS: [&[u8]; 2] = [
	include_bytes!("../assets/fonts/JetBrainsMono[wght].ttf"),
	include_bytes!("../assets/fonts/JetBrainsMono-Italic[wght].ttf"),
];

/// All the font faces.
pub struct Fonts {
	/// Information about each font face.
	database: Database,
}

impl Fonts {
	pub fn new() -> Self {
		let mut database = Database::new();

		for font in FONTS {
			database.load_font_source(Source::Binary(Arc::new(font)));
		}

		Self { database }
	}

	pub fn load_system_fonts(&mut self) {
		self.database.load_system_fonts();
	}

	/// Find the face of a family closest to the given `weight` and `style`. Returns `None` if no face is found.
	pub fn find_face(&self, family: &str, weight: Weight, style: Style) -> Option<Face> {
		let families = &[Family::Name(family)];
		let id = self.database.query(&Query { families, weight, style, ..Default::default() })?;

		let wght = swash::tag_from_bytes(b"wght");

		let axis_weight = self.database.with_face_data(id, |data, index| {
			let font = swash::FontRef::from_index(data, index as usize)?;
			let axis = font.variations().find(|axis| axis.tag() == wght)?;
			let weight = f32::from(weight.0).clamp(axis.min_value(), axis.max_value());
			Some(Weight(weight as u16))
		});

		let weight = axis_weight
			.flatten()
			.or_else(|| self.database.face(id).map(|face| face.weight))?;

		Some(Face { id, weight })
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
	fn load_default_fonts() {
		let fonts = Fonts::new();

		let fonts = fonts
			.database
			.faces()
			.map(|face| (face.style, face.families.first().unwrap()))
			.map(|(style, (family, _))| (style, family.to_string()))
			.collect::<Vec<_>>();

		let expected_fonts =
			vec![(Style::Normal, "JetBrains Mono".to_string()), (Style::Italic, "JetBrains Mono".to_string())];

		assert_eq!(fonts, expected_fonts);
	}

	#[test]
	fn find_face() {
		let fonts = Fonts::new();
		let id = |style| fonts.database.faces().find(|face| face.style == style).unwrap().id;
		let face = |weight, style| fonts.find_face("JetBrains Mono", weight, style);

		assert_eq!(face(Weight::NORMAL, Style::Italic), Some(Face { id: id(Style::Italic), weight: Weight::NORMAL }));
		assert_eq!(face(Weight::BOLD, Style::Italic), Some(Face { id: id(Style::Italic), weight: Weight::BOLD }));
		assert_eq!(fonts.find_face("Not a font", Weight::NORMAL, Style::Italic), None);

		// Max weight axis is 800 for JetBrains Mono.
		assert_eq!(face(Weight::BLACK, Style::Normal), Some(Face { id: id(Style::Normal), weight: Weight(800) }));
	}
}
