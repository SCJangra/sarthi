//! What the renderer draws: [`Layer`]s of cells, with their cursor, scroll, shadow and frame.

mod cell;
mod cursor;
mod outline;
mod scroll;
mod shadow;

pub use cell::{Decoration, RenderCell, TextStyle, Underline};
pub use cursor::{BarOrientation, Cursor, CursorShape};
pub use outline::Outline;
pub use scroll::Scroll;
pub use shadow::{LayerShadow, Shadow};

use text::{CellSize, FontId};

use crate::{Edges, Rect};

/// A block of cells at a position in the window, e.g. one of Neovim's grids, each cell `cell` large.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
	/// Identifies the layer across frames, so unchanged rows aren't laid out again.
	pub id: u64,

	/// Position of the top-left cell, in pixels from the window's top-left corner.
	pub x: u32,
	/// Top edge, in pixels from the window's top.
	pub y: u32,

	/// The fonts its text is drawn with, which also give its cells' size.
	pub font: FontId,

	/// Size of each cell, in pixels: a layer's text is laid out in cells of this size.
	pub cell: CellSize,

	/// Size in cells.
	pub width: u32,
	/// Rows of cells.
	pub height: u32,

	/// Row by row, `width * height` cells.
	pub cells: Vec<RenderCell>,

	/// The cursor, drawn over the text where the layer's cells are, even while scrolled text slides.
	pub cursor: Option<Cursor>,

	/// How the text moved since the layer was last shown, so the renderer can slide it to its new place.
	pub scroll: Option<Scroll>,

	/// A shadow under the layer, and under others drawn with it: e.g. under the floating windows of one plugin's UI, drawn
	/// with the first of them.
	pub shadow: Option<LayerShadow>,

	/// A line around the layer, just outside its cells, so it takes none of them.
	pub outline: Option<Outline>,

	/// Pixels of its background around its cells, taking none of them. The outline, the
	/// rounded corners and the shadow go around it.
	pub padding: Edges<u32>,

	/// The background around its cells, the window's own as `0xRRGGBB`, and how see-through it is, like a cell's `blend`:
	/// its padding's, whatever the cells next to it are highlighted with.
	pub padding_background: (u32, u8),

	/// Radius of its rounded corners, in pixels; 0 for square ones. What's drawn in its cells is cut to them, except text.
	pub corner_radius: f32,
}

impl Layer {
	/// The layer's rectangle, in pixels from the window's top-left corner.
	pub fn rect(&self) -> Rect<u32> {
		Rect::new(self.x, self.y, self.width * self.cell.width, self.height * self.cell.height)
	}

	/// Its rectangle with its padding around it, in pixels, the left and top possibly past the window's edge.
	pub fn outer_rect(&self) -> Rect<f32> {
		self.rect().to_f32().outset(self.padding.map(|padding| padding as f32))
	}

	/// Where the cell at `row`, `col` is in [`Layer::cells`].
	pub fn index(&self, row: u32, col: u32) -> usize {
		row as usize * self.width as usize + col as usize
	}

	/// The cells, a row at a time.
	pub fn rows(&self) -> std::slice::ChunksExact<'_, RenderCell> {
		self.cells.chunks_exact((self.width as usize).max(1))
	}
}
