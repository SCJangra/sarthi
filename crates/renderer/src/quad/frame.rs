//! A frame's quads.

use super::Quad;
use crate::{LayerShadow, Rect};

/// A frame's quads, and the rectangles their shadows leave out (see [`Quad::holes`]).
#[derive(Debug, Default)]
pub(crate) struct FrameQuads {
	pub quads: Vec<Quad>,
	pub holes: Vec<[f32; 4]>,
}

impl FrameQuads {
	pub fn clear(&mut self) {
		self.quads.clear();
		self.holes.clear();
	}

	/// Adds the quads of `shadow`. Its area is first cut into rectangles that don't overlap: a blur
	/// is linear, so the shadow of their union is the sum of theirs, and where the area's rectangles overlap (a window and
	/// its border, say) the shadow isn't drawn twice. Blending the pieces instead of summing them differs by well under 1%.
	///
	/// Like CSS's `box-shadow`, the shadow is only drawn outside the area: under a see-through window, it would darken it.
	/// The area's pieces are added to the frame's holes, which the shadow's quads leave out.
	///
	/// With rounded corners, an area of several rectangles is one quad over them all instead: the shader blurs their union,
	/// each rounded, by the distance to the nearest. The rectangles are its holes, then again moved by the shadow's offset,
	/// what casts it.
	pub fn area_shadow(&mut self, shadow: &LayerShadow, srgb_surface: bool) {
		if shadow.radius > 0.0 && shadow.area.len() > 1 {
			let rects: Vec<Rect<f32>> = shadow.area.iter().map(|rect| rect.to_f32()).collect();
			let [x, y] = shadow.shadow.offset;
			let range = [self.holes.len() as u32, rects.len() as u32];
			self.holes.extend(rects.iter().map(|&rect| <[f32; 4]>::from(rect)));
			self.holes.extend(
				rects
					.iter()
					.map(|&rect| <[f32; 4]>::from(Rect { x: rect.x + x, y: rect.y + y, ..rect })),
			);

			let left = rects.iter().map(|rect| rect.x).fold(f32::MAX, f32::min);
			let top = rects.iter().map(|rect| rect.y).fold(f32::MAX, f32::min);
			let right = rects.iter().map(Rect::right).fold(f32::MIN, f32::max);
			let bottom = rects.iter().map(Rect::bottom).fold(f32::MIN, f32::max);

			let mut quad =
				Quad::shadow([left, top, right - left, bottom - top], shadow.shadow, shadow.radius, srgb_surface);
			(quad.holes, quad.pattern[3]) = (range, 1.0);
			self.quads.push(quad);
			return;
		}

		let pieces: Vec<[f32; 4]> = Quad::disjoint(&shadow.area)
			.into_iter()
			.map(|rect| rect.to_f32().into())
			.collect();
		let range = [self.holes.len() as u32, pieces.len() as u32];
		self.holes.extend(&pieces);
		for rect in pieces {
			self.quads
				.push(Quad { holes: range, ..Quad::shadow(rect, shadow.shadow, shadow.radius, srgb_surface) });
		}
	}
}
