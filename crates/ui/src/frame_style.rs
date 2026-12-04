use renderer::{Edges, Layer, Outline, Rect, Shadow};

/// How a framed box looks besides what's in it, in logical pixels, e.g. an external window or a panel. Its padding goes
/// around what's in it, in its background, and its outline around its padding.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameStyle {
	/// The shadow it casts from its outer edge, if any.
	pub shadow: Option<Shadow>,
	/// The line around its padding, if it has one.
	pub outline: Option<Outline>,
	/// The radius of its rounded corners, if they are: its padding's, which the outline goes around.
	pub corners: Option<f32>,
	/// The space around what's in it, if it has any.
	pub padding: Option<Edges<f32>>,
	/// Its background, as `0xRRGGBB`, which its padding is filled with.
	pub background: u32,
	/// How see-through its background is, from 0 to 100, like `winblend`.
	pub blend: u8,
}

impl FrameStyle {
	/// Its shadow at `scale` physical pixels per logical one.
	pub fn shadow(&self, scale: f32) -> Option<Shadow> {
		let shadow = self.shadow?;
		Some(Shadow { blur: shadow.blur * scale, offset: shadow.offset.map(|offset| offset * scale), ..shadow })
	}

	/// Its outline at `scale`.
	pub fn outline(&self, scale: f32) -> Option<Outline> {
		self.outline.map(|outline| Outline { width: outline.width * scale, ..outline })
	}

	/// The radius of its corners at `scale`, or 0 for square ones.
	pub fn corner_radius(&self, scale: f32) -> f32 {
		self.corners.map_or(0.0, |radius| radius * scale)
	}

	/// Its padding at `scale`, each side rounded to whole physical pixels once, so equal sides stay equal.
	pub fn padding(&self, scale: f32) -> Edges<u32> {
		let padding = self.padding.unwrap_or_default();
		padding.map(|size| (size * scale).round().max(0.0) as u32)
	}

	/// The width of its outline at `scale` in whole physical pixels, or 0 without one.
	pub fn outline_width(&self, scale: f32) -> u32 {
		let width = self.outline.map_or(0.0, |outline| outline.width * scale);
		width.round().max(0.0) as u32
	}

	/// How wide its frame is on each side at `scale`, which is its padding and outline.
	pub fn frame(&self, scale: f32) -> Edges<u32> {
		let outline = self.outline_width(scale);
		self.padding(scale).map(|padding| padding + outline)
	}

	/// What casts its shadow at `scale`, for what's in it at `rect`: its outer edge.
	pub fn shadow_area(&self, rect: Rect<u32>, scale: f32) -> Rect<u32> {
		rect.outset(self.frame(scale))
	}

	/// The radius of the corners of what casts its shadow at `scale` (see [`FrameStyle::shadow_area`]). Its outline goes
	/// around its rounded corners, so they're rounder by its width.
	pub fn shadow_radius(&self, scale: f32) -> f32 {
		let radius = self.corner_radius(scale);
		if radius > 0.0 { radius + self.outline_width(scale) as f32 } else { 0.0 }
	}

	/// Frames `layer` with it at `scale`: its outline, corners, padding and background. The shadow is left to the caller,
	/// since boxes put together can share one.
	pub fn decorate(&self, layer: &mut Layer, scale: f32) {
		layer.outline = self.outline(scale);
		layer.corner_radius = self.corner_radius(scale);
		layer.padding = self.padding(scale);
		layer.padding_background = (self.background, self.blend);
	}
}

#[cfg(test)]
mod tests {
	use renderer::{Edges, Layer, Outline, Rect, Shadow};
	use text::{CellSize, FontId};

	use super::FrameStyle;

	fn style() -> FrameStyle {
		FrameStyle {
			shadow: Some(Shadow { blur: 16.0, offset: [0.0, 4.0], color: 0, opacity: 0.9 }),
			outline: Some(Outline { width: 1.0, color: 0x454545 }),
			corners: Some(4.0),
			padding: Some(Edges { top: 3.0, right: 3.5, bottom: 3.0, left: 3.5 }),
			background: 0x252526,
			blend: 10,
		}
	}

	#[test]
	fn sizes_at_scale_1() {
		let style = style();

		assert_eq!(style.padding(1.0), Edges { top: 3, right: 4, bottom: 3, left: 4 });
		assert_eq!(style.outline_width(1.0), 1);
		assert_eq!(style.frame(1.0), Edges { top: 4, right: 5, bottom: 4, left: 5 });
		assert_eq!(style.corner_radius(1.0), 4.0);
		assert_eq!(style.shadow_radius(1.0), 5.0);
		assert_eq!(style.shadow_area(Rect::new(10, 10, 20, 20), 1.0), Rect::new(5, 6, 30, 28));
		assert_eq!(style.shadow(1.0), style.shadow);
	}

	#[test]
	fn sizes_at_scale_2() {
		let style = style();

		assert_eq!(style.padding(2.0), Edges { top: 6, right: 7, bottom: 6, left: 7 });
		assert_eq!(style.outline_width(2.0), 2);
		assert_eq!(style.frame(2.0), Edges { top: 8, right: 9, bottom: 8, left: 9 });
		assert_eq!(style.corner_radius(2.0), 8.0);
		assert_eq!(style.shadow_radius(2.0), 10.0);
		assert_eq!(style.outline(2.0), Some(Outline { width: 2.0, color: 0x454545 }));
		let shadow = style.shadow(2.0).expect("it has one");
		assert_eq!((shadow.blur, shadow.offset, shadow.opacity), (32.0, [0.0, 8.0], 0.9));
	}

	#[test]
	fn nothing_has_no_size() {
		let style = FrameStyle::default();

		assert_eq!(style.frame(2.0), Edges::all(0));
		assert_eq!((style.corner_radius(2.0), style.shadow_radius(2.0)), (0.0, 0.0));
		assert_eq!((style.shadow(2.0), style.outline(2.0)), (None, None));
	}

	#[test]
	fn square_corners_dont_round_the_shadow() {
		let style = FrameStyle { corners: None, ..style() };

		assert_eq!(style.shadow_radius(1.0), 0.0);
	}

	#[test]
	fn decorates_a_layer() {
		let mut layer = Layer {
			id: 1,
			x: 0,
			y: 0,
			font: FontId::default(),
			cell: CellSize { width: 9, height: 20 },
			width: 0,
			height: 0,
			cells: Vec::new(),
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: Edges::all(0),
			padding_background: (0, 0),
			corner_radius: 0.0,
		};

		style().decorate(&mut layer, 2.0);

		assert_eq!(layer.outline, Some(Outline { width: 2.0, color: 0x454545 }));
		assert_eq!((layer.corner_radius, layer.padding_background), (8.0, (0x252526, 10)));
		assert_eq!(layer.padding, Edges { top: 6, right: 7, bottom: 6, left: 7 });
		assert_eq!(layer.shadow, None);
	}
}
