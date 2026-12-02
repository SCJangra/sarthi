//! The pieces a frame is drawn in.

use std::borrow::Cow;
use std::time::Instant;

use arrayvec::ArrayString;
use text::LineMetrics;

use super::LayerQuads;
use crate::animation::scroll::{ScrollAnimations, SlidingRegion};
use crate::quad::{FrameQuads, Quad};
use crate::text_pipeline::TextPipeline;
use crate::{Cursor, CursorShape, Decoration, Layer, Rect, RenderCell, TextStyle};

/// A cell layer as drawn in a frame: a whole layer, then over it the scrolling region of one whose text slides; and after
/// all layers, the cursor.
pub(crate) struct Piece<'a> {
	pub layer: Cow<'a, Layer>,

	/// Which part of its layer this is, which keeps its laid-out rows apart from the others'.
	pub kind: PieceKind,

	/// Pixels the layer is drawn below its row, or above if negative.
	pub offset: f32,

	/// What's drawn outside this rectangle of the window, in pixels, is cut off.
	pub clip: Rect<u32>,

	/// Its layer's rectangle with its padding, in pixels, and corner radius, if the corners are rounded: its
	/// quads are cut to them, whichever part of the layer it draws.
	pub round: Option<(Rect<f32>, f32)>,
}

/// Which part of a layer a [`Piece`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PieceKind {
	/// The whole layer, without its cursor.
	Layer,

	/// The scrolling region of a layer whose text slides.
	Region,

	/// The layer's cursor, where Neovim put it: drawn over text that's still sliding into place, so it never leaves the
	/// window or crosses `scrolloff`. Drawn last, over every layer.
	Cursor,
}

impl<'a> Piece<'a> {
	/// The pieces to draw `layers` at `now`, in order, on a `surface` of width × height pixels.
	pub fn all(layers: &'a [Layer], scrolls: &ScrollAnimations, surface: (u32, u32), now: Instant) -> Vec<Self> {
		// A rectangle in pixels, cut to the surface: a scissor rectangle can't reach outside it.
		let clip = |rect: Rect<u32>| {
			let (left, top) = (rect.x.min(surface.0), rect.y.min(surface.1));
			let (right, bottom) = (rect.right().min(surface.0), rect.bottom().min(surface.1));
			Rect::new(left, top, right - left, bottom - top)
		};

		let mut pieces = Vec::with_capacity(layers.len() + 1);
		let mut cursor_piece = None;
		for layer in layers {
			let whole = clip(layer.rect());
			let round = (layer.corner_radius > 0.0).then(|| (layer.outer_rect(), layer.corner_radius));
			let region = scrolls.region(layer, now);
			// The sliding text is drawn over the layer: where what's under shows through, the layer's own text would too.
			let see_through = layer.cells.iter().any(|cell| cell.blend > 0);
			let base = match &region {
				Some(region) if see_through => Cow::Owned(Self::without(layer, region)),
				_ => Cow::Borrowed(layer),
			};
			pieces.push(Piece { layer: base, kind: PieceKind::Layer, offset: 0.0, clip: whole, round });

			if let Some(region) = region {
				let clip = clip(Rect { height: region.height * layer.cell.height, ..region.layer.rect() });
				// Whole pixels keep the text sharp.
				let offset = (region.offset * layer.cell.height as f32).round();
				pieces.push(Piece { layer: Cow::Owned(region.layer), kind: PieceKind::Region, offset, clip, round });
			}

			if let Some(cursor) = layer.cursor {
				let layer = Cow::Owned(Self::cursor_layer(layer, cursor));
				cursor_piece = Some(Piece { layer, kind: PieceKind::Cursor, offset: 0.0, clip: whole, round });
			}
		}
		// Over everything, like in the TUI.
		pieces.extend(cursor_piece);
		pieces
	}

	/// The part of this cursor piece, within its clip, that the cursor's shape covers while on its way, with `corners` in
	/// pixels.
	pub fn covered(&self, corners: [[f32; 2]; 4]) -> Rect<u32> {
		let (clip, layer) = (self.clip, self.layer.rect());
		let (mut low, mut high) = ([clip.x, clip.y], [clip.right(), clip.bottom()]);
		let layer = [[layer.x, layer.y], [layer.right(), layer.bottom()]];

		for axis in 0..2 {
			let (least, most) = corners
				.iter()
				.fold((f32::MAX, f32::MIN), |(least, most), corner| (least.min(corner[axis]), most.max(corner[axis])));
			low[axis] = low[axis].max(layer[0][axis]).max(least.floor().max(0.0) as u32);
			high[axis] = high[axis].min(layer[1][axis]).min(most.ceil().max(0.0) as u32);
		}

		Rect::new(low[0], low[1], high[0].saturating_sub(low[0]), high[1].saturating_sub(low[1]))
	}

	/// Adds the quads of this piece to the `frame`'s, with underlines breaking where `text` laid out its text over them. With
	/// `moving`, this is the cursor on its way, drawn over its shape.
	pub fn quads(
		&self,
		frame: &mut FrameQuads,
		text: &TextPipeline,
		lines: LineMetrics,
		srgb: bool,
		moving: bool,
	) -> LayerQuads {
		let layer = &self.layer;
		let around = frame.quads.len();
		if self.kind == PieceKind::Layer {
			if let Some(layer_shadow) = &layer.shadow {
				frame.area_shadow(layer_shadow, srgb);
			}
			Quad::padding_quads(&mut frame.quads, layer, srgb);
			if let Some(outline) = layer.outline {
				frame
					.quads
					.push(Quad::outline_quad(layer.outer_rect(), outline, layer.corner_radius, srgb));
			}
		}

		let quads = &mut frame.quads;
		let start = quads.len();
		// The shape of a cursor on its way stands in for its background or bar.
		if !moving {
			Quad::cell_backgrounds(quads, layer, srgb);
		}
		let middle = quads.len();
		Quad::cell_decorations(quads, layer, lines, srgb, |row| text.ink(self, row));
		if self.kind == PieceKind::Cursor && !moving {
			Quad::cursor_quad(quads, layer, lines.thickness, srgb);
		}

		for quad in &mut quads[start..] {
			quad.rect[1] += self.offset;
			// Cut to the layer's rounded corners, which don't move with sliding text.
			if let Some((clip, radius)) = self.round {
				(quad.clip, quad.clip_radius) = (clip.into(), [radius, 0.0]);
			}
		}

		let end = quads.len();
		let (rect, radius) = self.round.unwrap_or((layer.rect().to_f32(), 0.0));
		quads.push(Quad { corner_radius: radius, ..Quad::fill(rect.into(), [0.0; 4]) });
		LayerQuads {
			around: around as u32..start as u32,
			under_text: start as u32..middle as u32,
			over_text: middle as u32..end as u32,
			mask: end as u32..quads.len() as u32,
			clip: self.clip,
			shape: moving,
		}
	}
}

impl Piece<'_> {
	/// `layer` without the text and backgrounds of its `region` that slides, which is drawn over it.
	fn without(layer: &Layer, region: &SlidingRegion) -> Layer {
		let (top, left) = (region.top, region.left);
		let Some(&first) = layer.cells.first() else { return layer.clone() };
		let text = ArrayString::from(" ").unwrap_or_default();
		let blank = RenderCell { text, blend: 100, decoration: Decoration::default(), ..first };

		let mut cells = layer.cells.clone();
		for row in top..(top + region.height).min(layer.height) {
			let start = layer.index(row, left);
			cells[start..start + region.layer.width as usize].fill(blank);
		}

		Layer { cells, cursor: None, scroll: None, shadow: layer.shadow.clone(), ..*layer }
	}

	/// The cursor of `layer` as a layer of its own. A block is the cells under it, in the cursor's colors, so its
	/// character stays readable; a bar or an outline is drawn over nothing.
	fn cursor_layer(layer: &Layer, cursor: Cursor) -> Layer {
		let (x, y) = (layer.x + cursor.col * layer.cell.width, layer.y + cursor.row * layer.cell.height);
		let empty =
			Layer { x, y, width: 0, height: 0, cells: Vec::new(), cursor: None, scroll: None, shadow: None, ..*layer };
		if cursor.shape != CursorShape::Block {
			return Layer { x: layer.x, y: layer.y, cursor: Some(cursor), ..empty };
		}

		let start = layer.index(cursor.row, cursor.col);
		let Some(cells) = layer.cells.get(start..start + cursor.width as usize) else { return empty };
		let cells = cells
			.iter()
			.map(|cell| RenderCell {
				style: TextStyle { foreground: cursor.text_color, ..cell.style },
				background: cursor.color,
				// The cursor stays opaque, also over a transparent window.
				blend: 0,
				..*cell
			})
			.collect();
		Layer { width: cursor.width, height: 1, cells, ..empty }
	}
}
