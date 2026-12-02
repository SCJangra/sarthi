//! What Neovim drew to a grid: its cells and cursor, kept up to date from `grid_*` events.

use renderer::{BarOrientation, Cursor, Decoration, Layer, RenderCell, TextStyle};
use rpc::neovim::{CellText, CursorShape, GridCell as NvimGridCell, HlId};
use text::{CellSize, FontId};

use crate::cursor::CursorStyle;
use crate::highlight::HighlightState;

/// A cell of a grid: its text and highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridCell {
	/// A character, or a grapheme cluster; empty for the right half of a double-width character.
	pub text: CellText,
	/// Highlight from `hl_attr_define`; 0 is the default highlight.
	pub hl_id: HlId,
}

impl GridCell {
	/// An empty cell, shown as a space
	///
	/// # Panics
	///
	/// Never: a space fits in a cell.
	pub fn blank() -> Self {
		Self { text: CellText::from(" ").expect("a space fits in a cell"), hl_id: HlId::DEFAULT }
	}
}

/// What Neovim drew to a grid: its cells, and the cursor's place in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridState {
	/// Columns.
	pub width: u32,
	/// Rows.
	pub height: u32,
	/// The cells, a row after another.
	pub cells: Vec<GridCell>,
	/// The cursor's row, where Neovim last put it in this grid.
	pub cursor_row: u32,
	/// The cursor's column.
	pub cursor_col: u32,
}

impl GridState {
	/// A blank grid of `width` × `height` cells.
	pub fn new(width: u32, height: u32) -> Self {
		let mut grid = Self { width: 0, height: 0, cells: Vec::new(), cursor_row: 0, cursor_col: 0 };
		grid.resize(width, height);
		grid
	}

	/// Resizes the grid, keeping the cells that still fit; new cells are blank. Neovim only redraws what changed
	/// afterwards, e.g. after a split shrinks a window, so the rest must stay.
	pub fn resize(&mut self, width: u32, height: u32) {
		let mut cells = vec![GridCell::blank(); width as usize * height as usize];
		let kept = self.width.min(width) as usize;
		for row in 0..self.height.min(height) {
			let (old, new) = (self.cell_index(row, 0), row as usize * width as usize);
			cells[new..new + kept].copy_from_slice(&self.cells[old..old + kept]);
		}

		self.cells = cells;
		self.width = width;
		self.height = height;
		self.cursor_row = self.cursor_row.min(height.saturating_sub(1));
		self.cursor_col = self.cursor_col.min(width.saturating_sub(1));
	}

	/// Blanks every cell and puts the cursor at the top left (`grid_clear`).
	pub fn clear(&mut self) {
		self.cells.fill(GridCell::blank());
		self.cursor_row = 0;
		self.cursor_col = 0;
	}

	/// Sets the cells of row `row` from column `col_start` on (`grid_line`).
	pub fn set_line(&mut self, row: u32, col_start: u32, cells: &[NvimGridCell]) {
		if row >= self.height || self.width == 0 {
			return;
		}

		let mut col = col_start;

		// Cells only carry `hl_id` when it changes; the rest reuse the last one seen.
		let mut hl_id = HlId::DEFAULT;

		for cell in cells {
			hl_id = cell.hl_id.unwrap_or(hl_id);

			for _ in 0..cell.repeat.unwrap_or(1) {
				if col >= self.width {
					return;
				}
				let index = self.cell_index(row, col);
				self.cells[index] = GridCell { text: cell.text, hl_id };
				col += 1;
			}
		}
	}

	/// Moves the cells in rows `top..bot` and columns `left..right` up by `rows`, or down if `rows` is negative
	/// (`grid_scroll`). The rows that open up keep their old cells: Neovim redraws them right after.
	pub fn scroll(&mut self, top: u32, bot: u32, left: u32, right: u32, rows: i32) {
		let (bot, right) = (bot.min(self.height), right.min(self.width));
		if rows == 0 || left >= right {
			return;
		}

		let distance = rows.unsigned_abs();
		let copy_row = |grid: &mut Self, dst: u32| {
			let src = if rows > 0 { dst + distance } else { dst - distance };
			let (start, dst) = (grid.cell_index(src, left), grid.cell_index(dst, left));
			grid.cells.copy_within(start..start + (right - left) as usize, dst);
		};

		// Each row is read before it's overwritten: moving up copies top to bottom, moving down bottom to top.
		if rows > 0 {
			(top..bot.saturating_sub(distance)).for_each(|dst| copy_row(self, dst));
		} else {
			(top + distance..bot).rev().for_each(|dst| copy_row(self, dst));
		}
	}

	/// Puts the cursor at `row`, `col`, if that's in the grid (`grid_cursor_goto`).
	pub fn set_cursor(&mut self, row: u32, col: u32) {
		if row >= self.height || col >= self.width {
			return;
		}
		self.cursor_row = row;
		self.cursor_col = col;
	}

	fn cell_index(&self, row: u32, col: u32) -> usize {
		row as usize * self.width as usize + col as usize
	}
}

impl GridState {
	/// A snapshot of the grid for the renderer, with every cell's highlight resolved.
	///
	/// Its cells are the main fonts' cells of `cell`; unless `cursor` is `None`, the cursor is at the grid's cursor
	/// position. It's at the window's top-left corner with id 0, until placed and named.
	pub fn layer(&self, highlights: &HighlightState, cursor: Option<CursorStyle>, cell: CellSize) -> Layer {
		let cells = self
			.cells
			.iter()
			.map(|cell| {
				let style = highlights.resolve(cell.hl_id);
				RenderCell {
					text: cell.text,
					style: TextStyle { foreground: style.foreground, bold: style.bold, italic: style.italic },
					background: style.background,
					blend: style.blend,
					decoration: Decoration {
						underline: style.underline,
						strikethrough: style.strikethrough,
						overline: style.overline,
						underline_color: style.special,
					},
				}
			})
			.collect();

		let mut layer = Layer {
			id: 0,
			x: 0,
			y: 0,
			font: FontId::MAIN,
			cell,
			width: self.width,
			height: self.height,
			cells,
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: renderer::Edges::default(),
			padding_background: (highlights.defaults().background, 0),
			corner_radius: 0.0,
		};
		if let Some(style) = cursor {
			Self::draw_cursor(&mut layer, self.cursor_row, self.cursor_col, style, highlights);
		}
		layer
	}
}

impl GridState {
	/// Gives `layer` its cursor, at `row`, `col`, in `style`. The colors come from the cursor's highlight, or are the
	/// cell's swapped when it has none (`:help ui-event-mode_info_set`).
	fn draw_cursor(layer: &mut Layer, row: u32, col: u32, style: CursorStyle, highlights: &HighlightState) {
		let width = layer.width;
		let index = layer.index(row, col);
		let Some(&cell) = layer.cells.get(index).filter(|_| col < width) else { return };

		// A double-width character also covers the next cell, which is empty.
		let double_width = col + 1 < width && layer.cells[index + 1].text.is_empty();

		let (text_color, color) = if style.attr_id == HlId::DEFAULT {
			(cell.background, cell.style.foreground)
		} else {
			let colors = highlights.resolve(style.attr_id);
			(colors.foreground, colors.background)
		};

		let bar = |orientation| renderer::CursorShape::Bar { orientation, percentage: style.percentage };
		let shape = match style.shape {
			CursorShape::Block if style.outline => renderer::CursorShape::Outline,
			CursorShape::Block => renderer::CursorShape::Block,
			CursorShape::Vertical => bar(BarOrientation::Vertical),
			CursorShape::Horizontal => bar(BarOrientation::Horizontal),
		};

		let width = if double_width { 2 } else { 1 };
		layer.cursor = Some(Cursor { row, col, width, shape, color, text_color, motion: None });
	}
}

#[cfg(test)]
mod tests {
	use super::{GridCell, GridState};
	use rpc::neovim::{CellText, GridCell as NvimGridCell, HlId};

	#[test]
	fn new_grid() {
		let grid = GridState::new(3, 2);

		assert_eq!(grid.width, 3);
		assert_eq!(grid.height, 2);
		assert_eq!(grid.cells.len(), 6);
		assert!(grid.cells.iter().all(|cell| *cell == GridCell::blank()));
	}

	#[test]
	fn resize_keeps_the_cells_that_fit() {
		let mut grid = grid_of(&["abc", "def", "ghi"]);
		grid.set_cursor(2, 2);

		grid.resize(2, 2);
		assert_eq!(rows_of(&grid), ["ab", "de"]);
		assert_eq!((grid.cursor_row, grid.cursor_col), (1, 1));

		// Growing again, the new cells are blank.
		grid.resize(4, 3);
		assert_eq!(rows_of(&grid), ["ab  ", "de  ", "    "]);
	}

	#[test]
	fn clear() {
		let mut grid = GridState::new(2, 2);

		grid.cells[0] = GridCell { text: CellText::from("x").unwrap(), hl_id: HlId(1) };
		grid.cells[3] = GridCell { text: CellText::from("y").unwrap(), hl_id: HlId(2) };
		grid.clear();

		assert!(grid.cells.iter().all(|cell| *cell == GridCell::blank()));
	}

	#[test]
	fn set_line() {
		let mut grid = GridState::new(5, 2);
		let cells = vec![
			NvimGridCell { text: CellText::from("a").unwrap(), hl_id: Some(HlId(1)), repeat: Some(2) },
			NvimGridCell { text: CellText::from("b").unwrap(), hl_id: None, repeat: None },
			NvimGridCell { text: CellText::from("c").unwrap(), hl_id: Some(HlId(3)), repeat: Some(10) },
		];

		grid.set_line(1, 1, &cells);

		let expected = vec![
			GridCell::blank(),
			GridCell::blank(),
			GridCell::blank(),
			GridCell::blank(),
			GridCell::blank(),
			GridCell::blank(),
			GridCell { text: CellText::from("a").unwrap(), hl_id: HlId(1) },
			GridCell { text: CellText::from("a").unwrap(), hl_id: HlId(1) },
			GridCell { text: CellText::from("b").unwrap(), hl_id: HlId(1) },
			GridCell { text: CellText::from("c").unwrap(), hl_id: HlId(3) },
		];

		assert_eq!(grid.cells, expected);
	}

	#[test]
	fn set_line_reuses_last_hl_id() {
		let mut grid = GridState::new(6, 1);
		let cells = vec![
			NvimGridCell { text: CellText::from("a").unwrap(), hl_id: Some(HlId(4)), repeat: None },
			NvimGridCell { text: CellText::from("b").unwrap(), hl_id: None, repeat: Some(2) },
			NvimGridCell { text: CellText::from("c").unwrap(), hl_id: None, repeat: None },
			NvimGridCell { text: CellText::from("d").unwrap(), hl_id: Some(HlId(0)), repeat: None },
			NvimGridCell { text: CellText::from("e").unwrap(), hl_id: None, repeat: None },
		];

		grid.set_line(0, 0, &cells);

		let hl_ids: Vec<u32> = grid.cells.iter().map(|cell| cell.hl_id.0).collect();
		assert_eq!(hl_ids, [4, 4, 4, 4, 0, 0]);
	}

	/// A grid with one row per string, one character per cell.
	fn grid_of(rows: &[&str]) -> GridState {
		let mut grid = GridState::new(rows[0].len() as u32, rows.len() as u32);
		for (row, text) in (0..).zip(rows) {
			let cells: Vec<_> = text
				.chars()
				.map(|c| NvimGridCell { text: CellText::from(&c.to_string()).unwrap(), hl_id: None, repeat: None })
				.collect();
			grid.set_line(row, 0, &cells);
		}
		grid
	}

	fn rows_of(grid: &GridState) -> Vec<String> {
		grid.cells
			.chunks(grid.width as usize)
			.map(|row| row.iter().map(|cell| cell.text.as_str()).collect())
			.collect()
	}

	#[test]
	fn scroll_up() {
		let mut grid = grid_of(&["abc", "def", "ghi", "jkl"]);
		grid.scroll(0, 4, 0, 3, 1);
		// The last row opened up and keeps its cells until Neovim redraws it.
		assert_eq!(rows_of(&grid), ["def", "ghi", "jkl", "jkl"]);
	}

	#[test]
	fn scroll_down() {
		let mut grid = grid_of(&["abc", "def", "ghi", "jkl"]);
		grid.scroll(0, 4, 0, 3, -2);
		assert_eq!(rows_of(&grid), ["abc", "def", "abc", "def"]);
	}

	#[test]
	fn scroll_partial_region() {
		let mut grid = grid_of(&["abcd", "efgh", "ijkl", "mnop"]);
		// Rows 1..3, columns 1..3, up by one: like a window next to a split, above the status line.
		grid.scroll(1, 3, 1, 3, 1);
		assert_eq!(rows_of(&grid), ["abcd", "ejkh", "ijkl", "mnop"]);

		let mut grid = grid_of(&["abcd", "efgh", "ijkl", "mnop"]);
		grid.scroll(1, 4, 1, 3, -1);
		assert_eq!(rows_of(&grid), ["abcd", "efgh", "ifgl", "mjkp"]);
	}

	#[test]
	fn scroll_by_region_height_or_more_moves_nothing() {
		let mut grid = grid_of(&["abc", "def", "ghi"]);
		grid.scroll(0, 2, 0, 3, 2);
		grid.scroll(0, 3, 0, 3, -5);
		grid.scroll(0, 3, 0, 3, 0);
		assert_eq!(rows_of(&grid), ["abc", "def", "ghi"]);
	}

	#[test]
	fn scroll_clamps_region_to_grid() {
		let mut grid = grid_of(&["abc", "def", "ghi"]);
		grid.scroll(0, 10, 0, 10, 1);
		assert_eq!(rows_of(&grid), ["def", "ghi", "ghi"]);

		grid.scroll(0, 3, 5, 10, 1);
		assert_eq!(rows_of(&grid), ["def", "ghi", "ghi"]);
	}

	#[test]
	fn set_cursor() {
		let mut grid = GridState::new(3, 2);

		grid.set_cursor(1, 2);
		assert_eq!(grid.cursor_row, 1);
		assert_eq!(grid.cursor_col, 2);

		grid.set_cursor(5, 1);
		assert_eq!(grid.cursor_row, 1);
		assert_eq!(grid.cursor_col, 2);
	}

	use renderer::{BarOrientation, Cursor, TextStyle};
	use rpc::neovim::{CursorShape, DefaultColorsSetEvent, HlAttrDefineEvent, HlAttrs};
	use text::CellSize;

	use crate::cursor::CursorStyle;
	use crate::highlight::HighlightState;
	use crate::highlight::tests::attrs;

	const FG: u32 = 0xC7C7C7;
	const CELL: CellSize = CellSize { width: 8, height: 19 };
	const BG: u32 = 0x1C1C1C;
	const CURSOR_FG: u32 = 0x000001;
	const CURSOR_BG: u32 = 0x00FF00;

	fn highlights() -> HighlightState {
		let mut state = HighlightState::default();
		let colors = DefaultColorsSetEvent { rgb_fg: FG, rgb_bg: BG, rgb_sp: 0xFF0000, cterm_fg: 0, cterm_bg: 0 };
		state.set_default_colors(vec![colors]);

		let bold = HlAttrs { foreground: Some(0x112233), bold: true, ..attrs() };
		let reverse = HlAttrs { reverse: true, italic: true, ..attrs() };
		let cursor = HlAttrs { foreground: Some(CURSOR_FG), background: Some(CURSOR_BG), ..attrs() };
		state.set_attrs(vec![
			HlAttrDefineEvent { id: HlId(1), rgb_attr: bold.clone(), cterm_attr: bold, info: vec![] },
			HlAttrDefineEvent { id: HlId(2), rgb_attr: reverse.clone(), cterm_attr: reverse, info: vec![] },
			HlAttrDefineEvent { id: HlId(3), rgb_attr: cursor.clone(), cterm_attr: cursor, info: vec![] },
		]);
		state
	}

	fn cell(text: &str, hl_id: Option<u32>) -> NvimGridCell {
		NvimGridCell { text: CellText::from(text).unwrap(), hl_id: hl_id.map(HlId), repeat: None }
	}

	#[test]
	fn cells_get_resolved_styles() {
		let mut grid = GridState::new(3, 2);
		grid.set_line(1, 0, &[cell("a", None), cell("b", Some(1)), cell("c", Some(2))]);

		let layer = grid.layer(&highlights(), None, CELL);
		assert_eq!((layer.x, layer.y, layer.cell, layer.width, layer.height), (0, 0, CELL, 3, 2));
		assert_eq!(layer.cells.len(), 6);

		let plain = TextStyle { foreground: FG, bold: false, italic: false };
		assert_eq!(layer.cells[0].text.as_str(), " ");
		assert_eq!(layer.cells[0].style, plain);

		let row: Vec<_> = layer.cells[3..]
			.iter()
			.map(|cell| (cell.text.as_str(), cell.style, cell.background))
			.collect();
		assert_eq!(
			row,
			[
				("a", plain, BG),
				("b", TextStyle { foreground: 0x112233, bold: true, italic: false }, BG),
				// Reverse: the default colors swap.
				("c", TextStyle { foreground: BG, bold: false, italic: true }, FG),
			],
		);
	}

	fn style(shape: CursorShape, percentage: u32, attr_id: u32) -> CursorStyle {
		CursorStyle { shape, percentage, attr_id: HlId(attr_id), outline: false }
	}

	/// A 4×1 grid "ab漢" (the last cell is the right half of 漢) with the cursor at `col`.
	fn grid_with_cursor(col: u32) -> GridState {
		let mut grid = GridState::new(4, 1);
		grid.set_line(0, 0, &[cell("a", None), cell("b", Some(1)), cell("漢", Some(0)), cell("", None)]);
		grid.set_cursor(0, col);
		grid
	}

	fn colors(layer: &renderer::Layer) -> Vec<(u32, u32)> {
		layer
			.cells
			.iter()
			.map(|cell| (cell.style.foreground, cell.background))
			.collect()
	}

	fn cursor(col: u32, width: u32, shape: renderer::CursorShape, color: u32, text_color: u32) -> Option<Cursor> {
		Some(Cursor { row: 0, col, width, shape, color, text_color, motion: None })
	}

	#[test]
	fn block_cursor_swaps_the_cell_colors() {
		let layer = grid_with_cursor(1).layer(&highlights(), Some(style(CursorShape::Block, 0, 0)), CELL);
		// "b" is 0x112233 on the default background, so the cursor is the default background on 0x112233.
		assert_eq!(layer.cursor, cursor(1, 1, renderer::CursorShape::Block, 0x112233, BG));
		// The cells keep their own colors: the renderer draws the cursor over them.
		assert_eq!(colors(&layer), [(FG, BG), (0x112233, BG), (FG, BG), (FG, BG)]);
	}

	#[test]
	fn block_cursor_uses_its_highlight() {
		let layer = grid_with_cursor(0).layer(&highlights(), Some(style(CursorShape::Block, 0, 3)), CELL);
		assert_eq!(layer.cursor, cursor(0, 1, renderer::CursorShape::Block, CURSOR_BG, CURSOR_FG));
	}

	#[test]
	fn block_cursor_covers_both_halves_of_a_double_width_character() {
		let layer = grid_with_cursor(2).layer(&highlights(), Some(style(CursorShape::Block, 0, 3)), CELL);
		assert_eq!(layer.cursor.map(|cursor| (cursor.col, cursor.width)), Some((2, 2)));
	}

	#[test]
	fn an_unfocused_block_is_an_outline() {
		let outline = CursorStyle { outline: true, ..style(CursorShape::Block, 0, 0) };
		let layer = grid_with_cursor(1).layer(&highlights(), Some(outline), CELL);
		assert_eq!(layer.cursor.map(|cursor| cursor.shape), Some(renderer::CursorShape::Outline));

		// A bar stays a bar.
		let bar = CursorStyle { outline: true, ..style(CursorShape::Vertical, 25, 0) };
		let layer = grid_with_cursor(1).layer(&highlights(), Some(bar), CELL);
		assert!(matches!(layer.cursor.map(|cursor| cursor.shape), Some(renderer::CursorShape::Bar { .. })));
	}

	#[test]
	fn bar_cursors() {
		let bar = |orientation| renderer::CursorShape::Bar { orientation, percentage: 25 };
		let layer = grid_with_cursor(1).layer(&highlights(), Some(style(CursorShape::Vertical, 25, 0)), CELL);
		// The bar takes the swapped background, i.e. the cell's text color.
		assert_eq!(layer.cursor, cursor(1, 1, bar(BarOrientation::Vertical), 0x112233, BG));

		let layer = grid_with_cursor(2).layer(&highlights(), Some(style(CursorShape::Horizontal, 25, 3)), CELL);
		assert_eq!(layer.cursor, cursor(2, 2, bar(BarOrientation::Horizontal), CURSOR_BG, CURSOR_FG));
	}

	#[test]
	fn no_cursor_when_hidden_or_outside_the_grid() {
		assert_eq!(grid_with_cursor(1).layer(&highlights(), None, CELL).cursor, None);

		let mut grid = grid_with_cursor(0);
		grid.cursor_col = 7;
		assert_eq!(grid.layer(&highlights(), Some(style(CursorShape::Block, 0, 0)), CELL).cursor, None);
	}
}
