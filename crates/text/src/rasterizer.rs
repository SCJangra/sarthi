//! Rasterizes glyphs with swash into images, once each.

mod canvas;
mod glyph_image;

pub(crate) use canvas::Canvas;
pub use glyph_image::GlyphImage;
use rustc_hash::FxHashMap;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::Format;

use crate::fonts::{Fonts, LoadedFace};
use crate::shaper::GlyphKey;

/// Rasterizes glyphs into images, and keeps them so each is rasterized once.
#[derive(Default)]
pub struct Rasterizer {
	context: ScaleContext,
	images: FxHashMap<GlyphKey, Option<GlyphImage>>,
}

impl Rasterizer {
	pub fn new() -> Self {
		Self::default()
	}

	/// The image of glyph `key`, or `None` for a glyph that draws nothing, like a space.
	pub fn image(&mut self, fonts: &mut Fonts, key: &GlyphKey) -> Option<&GlyphImage> {
		if !self.images.contains_key(key) {
			let image = match *key {
				GlyphKey::Font { face, glyph, size, weight } => fonts
					.loaded(face)
					.and_then(|face| Self::rasterize(&mut self.context, face, glyph, f32::from_bits(size), weight)),
				GlyphKey::Builtin { c, width, height, thickness } => {
					let data = Canvas::rasterize(c, width, height, f32::from_bits(thickness));
					data.map(|data| GlyphImage { left: 0, top: 0, width, height, color: false, data })
				},
			};
			self.images.insert(*key, image);
		}
		self.images.get(key)?.as_ref()
	}
}

impl Rasterizer {
	/// Rasterizes `glyph` of `face` at `size` pixels and `weight`, hinted so its stems are sharp. Color glyphs, like
	/// emoji, are drawn in their colors, and everything else as an alpha mask.
	fn rasterize(
		context: &mut ScaleContext,
		face: &LoadedFace,
		glyph: u16,
		size: f32,
		weight: u16,
	) -> Option<GlyphImage> {
		let mut scaler = context
			.builder(face.font_ref())
			.size(size)
			.hint(true)
			.variations([(LoadedFace::WGHT, f32::from(weight))])
			.build();

		let sources = [Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline];
		let image = Render::new(&sources).format(Format::Alpha).render(&mut scaler, glyph)?;

		let placement = image.placement;
		if placement.width == 0 || placement.height == 0 {
			return None;
		}
		Some(GlyphImage {
			left: placement.left,
			top: placement.top,
			width: placement.width,
			height: placement.height,
			color: image.content == swash::scale::image::Content::Color,
			data: image.data,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{Cell, FontId, Shaper};

	#[test]
	fn glyphs_are_masks_above_the_baseline() {
		let (mut fonts, mut shaper, mut rasterizer) = (Fonts::new(), Shaper::new(), Rasterizer::new());
		let glyphs = shaper.shape(&mut fonts, FontId::MAIN, &[Cell { text: "H", bold: false, italic: false }]);
		let image = rasterizer.image(&mut fonts, &glyphs[0].key).unwrap();
		assert!(!image.color && image.top > 0);
		assert_eq!(image.data.len(), (image.width * image.height) as usize);
	}

	#[test]
	fn builtin_glyphs_fill_the_cell() {
		let (mut fonts, mut rasterizer) = (Fonts::new(), Rasterizer::new());
		let key = GlyphKey::Builtin { c: '█', width: 8, height: 19, thickness: 1.0f32.to_bits() };
		let image = rasterizer.image(&mut fonts, &key).unwrap();
		assert_eq!((image.left, image.top, image.width, image.height), (0, 0, 8, 19));
		assert!(image.data.iter().all(|&alpha| alpha == 255));
	}
}
