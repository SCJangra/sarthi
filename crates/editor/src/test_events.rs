//! Neovim's redraw events as the tests send them, and what they check in what's drawn.

use rpc::neovim::{
	CellText, DefaultColorsSetEvent, Grid, GridCell, GridCursorGotoEvent, GridLineEvent, GridResizeEvent,
	MsgSetPosEvent, OptionSetEvent, OptionValue, RedrawNotification, WinExternalPosEvent, WinFloatPosEvent,
	WinPosEvent, WinViewportEvent, Window,
};
use serde::de::IgnoredAny;
use text::CellSize;

use crate::{Editor, Redraw};

pub(crate) const FG: u32 = 0xC7C7C7;
pub(crate) const BG: u32 = 0x1C1C1C;
pub(crate) const CELL: CellSize = CellSize { width: 8, height: 16 };

pub(crate) fn resize(grid: u32, width: u32, height: u32) -> RedrawNotification {
	RedrawNotification::GridResize(vec![GridResizeEvent { grid: Grid(grid), width, height }])
}

pub(crate) fn line(grid: u32, row: u32, text: &str) -> RedrawNotification {
	let cells = text
		.chars()
		.map(|c| GridCell { text: CellText::from(&c.to_string()).unwrap(), hl_id: None, repeat: None })
		.collect();
	RedrawNotification::GridLine(vec![GridLineEvent { grid: Grid(grid), row, col_start: 0, cells, wrap: false }])
}

pub(crate) fn goto(grid: u32, row: u32, col: u32) -> RedrawNotification {
	RedrawNotification::GridCursorGoto(vec![GridCursorGotoEvent { grid: Grid(grid), row, col }])
}

pub(crate) fn colors() -> RedrawNotification {
	RedrawNotification::DefaultColorsSet(vec![DefaultColorsSetEvent {
		rgb_fg: FG,
		rgb_bg: BG,
		rgb_sp: 0xFF0000,
		cterm_fg: 0,
		cterm_bg: 0,
	}])
}

/// The text of each row of the only layer of `redraw`.
pub(crate) fn rows(redraw: &Redraw) -> Vec<String> {
	let [layer] = redraw.layers.as_slice() else { panic!("expected one layer") };
	layer
		.cells
		.chunks(layer.width as usize)
		.map(|row| row.iter().map(|cell| cell.text.as_str()).collect())
		.collect()
}

pub(crate) fn win_pos(grid: u32, row: u32, col: u32) -> RedrawNotification {
	let position =
		WinPosEvent { grid: Grid(grid), win: IgnoredAny, start_row: row, start_col: col, width: 0, height: 0 };
	RedrawNotification::WinPos(vec![position])
}

pub(crate) fn external(grid: u32) -> RedrawNotification {
	RedrawNotification::WinExternalPos(vec![WinExternalPosEvent { grid: Grid(grid), win: win_of(grid) }])
}

pub(crate) fn float(grid: u32, row: u32, col: u32, compindex: u32) -> RedrawNotification {
	float_at_level(grid, row, col, compindex, 50)
}

/// Like [`float`], at `zindex`.
pub(crate) fn float_at_level(grid: u32, row: u32, col: u32, compindex: u32, zindex: u32) -> RedrawNotification {
	RedrawNotification::WinFloatPos(vec![WinFloatPosEvent {
		grid: Grid(grid),
		win: win_of(grid),
		anchor: String::from("NW"),
		anchor_grid: Grid(1),
		anchor_row: f64::from(row),
		anchor_col: f64::from(col),
		mouse_enabled: true,
		zindex,
		compindex,
		screen_row: row,
		screen_col: col,
	}])
}

pub(crate) fn messages(row: u32, scrolled: bool, compindex: u32) -> RedrawNotification {
	let sep_char = String::from("─");
	RedrawNotification::MsgSetPos(vec![MsgSetPosEvent {
		grid: Grid(3),
		row,
		scrolled,
		sep_char,
		zindex: 200,
		compindex,
	}])
}

/// The middle of screen cell `row`, `col`, in pixels.
pub(crate) fn middle(row: u32, col: u32) -> (f64, f64) {
	((f64::from(col) + 0.5) * f64::from(CELL.width), (f64::from(row) + 0.5) * f64::from(CELL.height))
}

/// Where each layer of `redraw` is, in cells of the screen: (id, row, col, height).
pub(crate) fn placement(redraw: &Redraw) -> Vec<(u64, u32, u32, u32)> {
	redraw
		.layers
		.iter()
		.map(|layer| (layer.id, layer.y / CELL.height, layer.x / CELL.width, layer.height))
		.collect()
}

pub(crate) fn flush(editor: &mut Editor, mut events: Vec<RedrawNotification>) -> Redraw {
	events.push(RedrawNotification::Flush);
	editor.apply(events).expect("something changed")
}

/// An editor with a 10×5 screen (grid 1) of [`CELL`]s and a 4×3 window grid 2 that isn't placed yet.
pub(crate) fn screen() -> Editor {
	let mut editor = Editor::default();
	editor.set_cell_size(CELL);
	editor.apply(vec![colors(), resize(1, 10, 5), resize(2, 4, 3)]);
	editor
}

/// The window of grid `grid`, in these tests.
pub(crate) fn win_of(grid: u32) -> Window {
	Window(1000 + i64::from(grid))
}

pub(crate) fn viewport(grid: u32, line_count: u32, scroll_delta: i64) -> RedrawNotification {
	RedrawNotification::WinViewport(vec![WinViewportEvent {
		grid: Grid(grid),
		win: win_of(grid),
		topline: 0,
		botline: 0,
		curline: 0,
		curcol: 0,
		line_count,
		scroll_delta,
	}])
}

/// The scroll of grid `id`'s layer in `redraw`: (rows, top, bottom, left, right).
pub(crate) fn scroll_of(redraw: &Redraw, id: u64) -> Option<(i32, u32, u32, u32, u32)> {
	let layer = redraw.layers.iter().find(|layer| layer.id == id)?;
	layer
		.scroll
		.map(|scroll| (scroll.rows, scroll.top, scroll.bottom, scroll.left, scroll.right))
}

/// The area of the shadow drawn with grid `id`'s layer in `redraw`, in cells of the screen.
pub(crate) fn shadow_of(redraw: &Redraw, id: u64) -> Option<Vec<[u32; 4]>> {
	let layer = redraw.layers.iter().find(|layer| layer.id == id).unwrap();
	let cells =
		|[x, y, width, height]: [u32; 4]| [x / CELL.width, y / CELL.height, width / CELL.width, height / CELL.height];
	layer
		.shadow
		.as_ref()
		.map(|shadow| shadow.area.iter().map(|&rect| cells(rect.into())).collect())
}

pub(crate) fn option(name: &str, value: OptionValue) -> RedrawNotification {
	RedrawNotification::OptionSet(vec![OptionSetEvent { name: name.to_owned(), value }])
}
