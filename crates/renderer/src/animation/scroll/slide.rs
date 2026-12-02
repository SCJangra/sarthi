//! Text of a layer sliding to its place.

use std::collections::BTreeMap;
use std::ops::Range;
use std::time::Instant;

use super::SlidingRegion;
use crate::animation::Approach;
use crate::{Decoration, Layer, RenderCell, Scroll};

/// Text of a layer sliding to its place.
pub(super) struct Animation {
	/// The layer's size and scrolling region; the animation ends if they change.
	pub(super) size: (u32, u32),
	pub(super) region: Scroll,

	/// Rows the text is drawn below its place, or above if negative, moving towards 0.
	pub(super) offset: Approach,

	/// Text from before the scroll that left the region but is still drawn while sliding out, by row relative to the
	/// region's top: above the region after scrolling up, below it after scrolling down. Rows of the region's width.
	pub(super) rows: BTreeMap<i32, Vec<RenderCell>>,
}

impl Animation {
	/// Whether this animation still fits `layer`, which scrolled within `scroll` if it did.
	pub(super) fn fits(&self, layer: &Layer, scroll: Option<&Scroll>) -> bool {
		let region = |scroll: &Scroll| (scroll.top, scroll.bottom, scroll.left, scroll.right);
		self.size == (layer.width, layer.height) && scroll.is_none_or(|scroll| region(scroll) == region(&self.region))
	}

	/// Rows the text is drawn below its place at `now`, or above if negative.
	pub(super) fn offset(&self, now: Instant) -> f32 {
		self.offset.value(now)
	}

	pub(super) fn height(&self) -> i32 {
		(self.region.bottom - self.region.top) as i32
	}

	/// Moves the text by `scroll.rows`, from where it's drawn at `now`, and moves on from there. The text slides at
	/// most the region's height: after a longer jump, the text of `previous` (the layer as shown until now) slides out
	/// and the new text slides in right behind it.
	pub(super) fn scroll(&mut self, previous: &Layer, scroll: Scroll, now: Instant) {
		let (offset, height) = (self.offset(now), self.height());
		let target = (offset + scroll.rows as f32).clamp(-height as f32, height as f32);
		let rows = (target - offset).round() as i32;

		let region_rows = Animation::region_rows(previous, &self.region).map(Vec::from);
		let mut moved: BTreeMap<i32, Vec<RenderCell>> = std::mem::take(&mut self.rows)
			.into_iter()
			.chain((0..).zip(region_rows))
			.map(|(row, cells)| (row - rows, cells))
			.collect();

		self.offset.add(rows as f32, now);
		let hidden = self.hidden_rows(offset + rows as f32);
		moved.retain(|row, _| hidden.contains(row));
		self.rows = moved;
	}

	/// The rows outside the region that show while the text is drawn `offset` rows below its place, relative to the
	/// region's top.
	pub(super) fn hidden_rows(&self, offset: f32) -> Range<i32> {
		let rows = offset.abs().ceil() as i32;
		if offset > 0.0 { -rows..0 } else { self.height()..self.height() + rows }
	}

	/// The region of `layer` while its text is drawn `offset` rows below its place.
	pub(super) fn region_layer(&self, layer: &Layer, offset: f32) -> SlidingRegion {
		let region = &self.region;
		let hidden = self.hidden_rows(offset);
		let first = hidden.start.min(0);
		let rows = first..hidden.end.max(self.height());

		let new_rows: Vec<&[RenderCell]> = Animation::region_rows(layer, region).collect();
		// A curve that overshoots shows rows past the text from before the scroll, or past the new text, which sarthi
		// doesn't have: they're blank, in the background of the row at that edge.
		let (above, below) = (Animation::blank(new_rows[0]), Animation::blank(new_rows[new_rows.len() - 1]));
		let cells: Vec<&[RenderCell]> = rows
			.map(|row| match self.rows.get(&row) {
				_ if (0..self.height()).contains(&row) => new_rows[row as usize],
				Some(cells) => cells,
				None if row < 0 => &above,
				None => &below,
			})
			.collect();
		let cells = cells.concat();

		let width = region.right - region.left;
		// The cursor doesn't slide: it's drawn where Neovim put it, over the region.
		let region_layer = Layer {
			id: layer.id,
			x: layer.x + region.left * layer.cell.width,
			y: layer.y + region.top * layer.cell.height,
			font: layer.font,
			cell: layer.cell,
			width,
			height: cells.len() as u32 / width,
			cells,
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: crate::Edges::default(),
			padding_background: (0, 0),
			corner_radius: 0.0,
		};
		let (offset, height) = (first as f32 + offset, self.height() as u32);
		SlidingRegion { layer: region_layer, offset, height, top: region.top, left: region.left }
	}
}

impl Animation {
	/// A row like `cells`, with nothing but their backgrounds.
	pub(super) fn blank(cells: &[RenderCell]) -> Vec<RenderCell> {
		let space = arrayvec::ArrayString::from(" ").expect("a space fits in a cell");
		cells
			.iter()
			.map(|cell| RenderCell { text: space, decoration: Decoration::default(), ..*cell })
			.collect()
	}

	/// The rows of `layer` in the scrolling region of `scroll`.
	pub(super) fn region_rows<'a>(layer: &'a Layer, scroll: &Scroll) -> impl Iterator<Item = &'a [RenderCell]> {
		let (left, right) = (scroll.left as usize, scroll.right as usize);
		layer
			.rows()
			.take(scroll.bottom as usize)
			.skip(scroll.top as usize)
			.map(move |row| &row[left..right])
	}
}
