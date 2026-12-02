//! A face of a font, and its bytes once they're loaded.

use std::sync::Arc;

use fontdb::{Database, ID};
use rustc_hash::FxHashMap;
use swash::{CacheKey, FontRef, Tag, tag_from_bytes};

/// Identifies a face among all the faces [`Fonts`](crate::Fonts) knows of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FaceId(pub(crate) ID);

/// A face, and the weight to draw it at. For a variable face this is the weight asked for, kept within its weight axis,
/// and for any other face it is the face's own weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Face {
	pub id: FaceId,
	pub weight: u16,
}

/// A face's bytes, kept in memory so it can be read again without opening its file.
pub(crate) struct LoadedFace {
	data: Arc<dyn AsRef<[u8]> + Send + Sync>,

	/// Which face in the file it is.
	index: u32,

	/// Where the face starts in `data`, and swash's id for it, so a [`FontRef`] is made without reading the file's
	/// header again.
	offset: u32,
	key: CacheKey,

	/// The range of the weight axis, or `None` for a face without one.
	weight_axis: Option<(u16, u16)>,

	/// The face as harfrust shapes it, by the weight it is drawn at.
	shaping: FxHashMap<u16, harfrust::Font>,
}

impl LoadedFace {
	/// The tag of a font's weight axis.
	pub const WGHT: Tag = tag_from_bytes(b"wght");

	/// Loads face `id`, or returns `None` if its file can't be read.
	pub fn load(database: &mut Database, id: FaceId) -> Option<Self> {
		// SAFETY: The face's file is mapped into memory, so if another program changes it while sarthi runs, reading it
		// may crash. Fonts are rarely changed while in use, and reading whole files instead would cost far more memory.
		let (data, index) = unsafe { database.make_shared_face_data(id.0) }?;
		let font = FontRef::from_index((*data).as_ref(), index as usize)?;

		let weight_axis = font
			.variations()
			.find(|axis| axis.tag() == Self::WGHT)
			.map(|axis| (axis.min_value() as u16, axis.max_value() as u16));

		let (offset, key) = (font.offset, font.key);
		Some(Self { data, index, offset, key, weight_axis, shaping: FxHashMap::default() })
	}

	/// The face as swash reads it.
	pub fn font_ref(&self) -> FontRef<'_> {
		FontRef { data: (*self.data).as_ref(), offset: self.offset, key: self.key }
	}

	/// The range of the face's weight axis, or `None` if it has none.
	pub fn weight_axis(&self) -> Option<(u16, u16)> {
		self.weight_axis
	}

	/// Whether the face has a glyph for `c`.
	pub fn has(&self, c: char) -> bool {
		self.font_ref().charmap().map(c) != 0
	}

	/// The advance of `c`'s glyph at a font size of 1 pixel, if the face has it.
	pub fn advance(&self, c: char) -> Option<f32> {
		let font = self.font_ref();
		let glyph = font.charmap().map(c);
		let em = f32::from(font.metrics(&[]).units_per_em);
		(glyph != 0 && em > 0.0).then(|| font.glyph_metrics(&[]).advance_width(glyph) / em)
	}

	/// The face as harfrust shapes it at `weight`, or `None` if harfrust can't read it.
	pub fn shaping(&mut self, weight: u16) -> Option<&harfrust::Font> {
		if !self.shaping.contains_key(&weight) {
			let font = harfrust::Font::new(self.data.clone(), self.index)?;
			let font = match self.weight_axis {
				Some(_) => font
					.instance_builder()
					.variations([(harfrust::Tag::new(b"wght"), f32::from(weight))])
					.build(),
				None => font,
			};
			self.shaping.insert(weight, font);
		}
		self.shaping.get(&weight)
	}
}
