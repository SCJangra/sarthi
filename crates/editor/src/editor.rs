//! The editor: Neovim's UI state, kept up to date from its redraw events.

mod placement;
mod redraw;
mod viewport;

use std::collections::HashMap;

use rpc::neovim::{Grid, Window};
use rpc::sarthi::{CursorAnimationSettings, ScrollAnimationSettings};
use smart_default::SmartDefault;
use text::{CellSize, FontId};

pub(crate) use placement::Placement;
pub use redraw::Redraw;
pub(crate) use viewport::Viewport;

use crate::cursor::CursorState;
use crate::decoration::{Decorations, FloatStyle};
use crate::external::{Place, at_cursor};
use crate::grid::GridState;
use crate::highlight::HighlightState;
use crate::preedit::Preedit;

/// Neovim's UI state, kept up to date from its redraw events (`:help ui-events`).
#[derive(Debug, SmartDefault)]
pub struct Editor {
	/// Neovim's grids (`:help ui-multigrid`). The global grid, [`Grid::GLOBAL`], is the screen: it holds what isn't in
	/// a window, like window separators, status lines and the command line, and the windows' grids are placed on it.
	pub(crate) grids: HashMap<Grid, GridState>,

	/// Where each grid other than grid 1 is shown; grids without one aren't shown yet.
	pub(crate) placements: HashMap<Grid, Placement>,

	/// How each window's text scrolls, by grid.
	pub(crate) viewports: HashMap<Grid, Viewport>,

	/// How each window's text moves when it scrolls, if not as the renderer's other scrolled text does: as its scroll
	/// animation settings say, or jumping to its new place for `None`.
	pub(crate) scroll_animations: HashMap<Window, Option<ScrollAnimationSettings>>,

	/// Whether the window is see-through, so the default background isn't drawn in cells (see [`Editor::see_through_cells`]).
	pub(crate) see_through: bool,

	/// How floating and external windows look besides their cells.
	pub(crate) decorations: Decorations,

	pub(crate) highlights: HighlightState,
	pub(crate) cursor: CursorState,

	/// The grid the cursor is in.
	#[default(Grid::GLOBAL)]
	pub(crate) cursor_grid: Grid,

	/// The `guifont` option, as Neovim sent it, or empty while it's Neovim's default.
	pub(crate) guifont: String,

	/// Neovim's default `guifont`, the first value it sent.
	pub(crate) default_guifont: Option<String>,

	/// The `linespace` option: pixels added between rows, or taken away if negative.
	pub(crate) linespace: i64,

	/// Whether mouse input is on in the current mode (`mouse_on`, `mouse_off`).
	pub(crate) mouse: bool,

	/// Whether Neovim wants mouse moves without a button held (the `mousemoveevent` option).
	pub(crate) mouse_move_events: bool,

	/// Size of the screen's cells, in pixels, which places the layers in the window
	/// Until set, a cell is a pixel.
	#[default(CellSize { width: 1, height: 1 })]
	pub(crate) cell: CellSize,

	/// The `order` of the next external window shown (see [`Placement::External`]).
	pub(crate) external_order: u64,

	/// Where external windows go, by window; centered unless placed (see [`Editor::set_external_place`]).
	pub(crate) places: HashMap<Window, Place>,

	/// Rows of the command line at the bottom of the screen (`'cmdheight'`), which external windows stay above: none
	/// until Lua says.
	pub(crate) command_rows: u32,

	/// The fonts of external windows that have their own, and the size of their cells, by window (see
	/// [`Editor::set_external_font`]).
	pub(crate) external_fonts: HashMap<Window, (FontId, CellSize)>,

	/// The text an input method is composing, shown at the cursor.
	pub(crate) preedit: Option<Preedit>,

	/// Whether anything changed since the last `flush`, so it's drawn on the next one.
	pub(crate) stale: bool,
}

impl Editor {
	/// Sets the size of the screen's cells, in pixels: what the text is drawn with.
	pub fn set_cell_size(&mut self, cell: CellSize) {
		self.stale |= self.cell != cell;
		self.cell = cell;
	}

	/// Neovim's default background, as `0xRRGGBB`.
	pub fn background(&self) -> u32 {
		self.highlights.defaults().background
	}

	/// The `guifont` option (`:help 'guifont'`): which fonts to draw text with. Empty unless set to something other than
	/// Neovim's default (a list of common fonts, while sarthi has its own default font).
	pub fn guifont(&self) -> &str {
		&self.guifont
	}

	/// How `win`'s text moves when it scrolls: slides as `animation` says, or jumps to its new place for `None`.
	/// Applies from the next scroll, even one already applied but not yet flushed. Until set, it slides as the
	/// renderer's other text.
	pub fn set_scroll_animation(&mut self, win: Window, animation: Option<ScrollAnimationSettings>) {
		self.scroll_animations.insert(win, animation);
	}

	/// Whether the window is see-through: then cells in the default background draw none, outside floating windows.
	pub fn set_see_through(&mut self, see_through: bool) {
		self.stale |= self.see_through != see_through;
		self.see_through = see_through;
	}

	/// Whether the window has the focus: without it, the cursor is drawn as an outline.
	pub fn set_focused(&mut self, focused: bool) {
		self.cursor.set_focused(focused);
		self.stale = true;
	}

	/// How the cursor's moves animate, from its next move on.
	pub fn set_cursor_animation(&mut self, animation: CursorAnimationSettings) {
		self.cursor.set_animation(animation);
	}

	/// The layers to draw, if something set on sarthi's side changed since the last redraw, like the shadow: to show it
	/// without waiting for Neovim's next redraw. Call it between Neovim's redraws, as sarthi's Lua and settings arrive.
	pub fn refresh(&mut self) -> Option<Redraw> {
		self.flush()
	}

	/// Shows `preedit`, the text an input method is composing, at the cursor from the next redraw on; `None` once it's
	/// committed or abandoned.
	pub fn set_preedit(&mut self, preedit: Option<Preedit>) {
		let preedit = preedit.filter(|preedit| !preedit.text.is_empty());
		self.stale |= self.preedit != preedit;
		self.preedit = preedit;
	}

	/// Whether an input method is composing text, whose keys are its own.
	pub fn is_composing(&self) -> bool {
		self.preedit.is_some()
	}

	/// Physical pixels in a logical one, which the float styles are drawn in.
	pub fn set_scale(&mut self, scale: f32) {
		self.stale |= self.decorations.set_scale(scale);
	}

	/// How floating and external windows look until they have a style of their own (see [`Editor::set_float_style`]).
	pub fn set_default_float_style(&mut self, style: FloatStyle) {
		self.stale |= self.decorations.set_default(style);
	}

	/// Draws external window `win`'s text with the fonts of set `font`, in cells of `cell`, or with the main fonts for
	/// `None`: from now on until it closes.
	pub fn set_external_font(&mut self, win: Window, font: Option<(FontId, CellSize)>) {
		let changed = match font {
			Some(font) => self.external_fonts.insert(win, font) != Some(font),
			None => self.external_fonts.remove(&win).is_some(),
		};
		self.stale |= changed;
	}

	/// The windows with fonts of their own (see [`Editor::set_external_font`]).
	pub fn external_fonts(&self) -> impl Iterator<Item = Window> + '_ {
		self.external_fonts.keys().copied()
	}

	/// The fonts grid `id` is drawn with, and the size of its cells: an external window's own, or the main ones.
	pub(crate) fn font_of(&self, id: Grid) -> (FontId, CellSize) {
		match self.placements.get(&id) {
			Some(Placement::External { win, .. }) => self.external_fonts.get(win).copied(),
			_ => None,
		}
		.unwrap_or((FontId::MAIN, self.cell))
	}

	/// Size of grid `id`'s cells, in pixels (see [`Editor::font_of`]).
	pub(crate) fn cell_of(&self, id: Grid) -> CellSize {
		self.font_of(id).1
	}

	/// Where external window `win` goes, from now on until it closes. One placed by the cursor goes where the cursor is
	/// now.
	pub fn set_external_place(&mut self, win: Window, place: Place) {
		let cursor = self.grids.get(&self.cursor_grid).and_then(|grid| {
			let (row, col) = self.grid_origin(self.cursor_grid)?;
			Some((row + grid.cursor_row, col + grid.cursor_col))
		});
		let place = at_cursor(place, cursor.unwrap_or((0, 0)));
		self.stale |= self.places.insert(win, place) != Some(place);
	}

	/// Sets how many rows the command line takes at the bottom of the screen (`'cmdheight'`).
	pub fn set_command_rows(&mut self, rows: u32) {
		self.stale |= self.command_rows != rows;
		self.command_rows = rows;
	}

	/// How floating or external window `win` looks besides its cells, until it closes.
	pub fn set_float_style(&mut self, win: Window, style: FloatStyle) {
		self.stale |= self.decorations.set(win, style);
	}

	/// A `guifont` value the way [`Editor::guifont`] gives it: empty if it's Neovim's default.
	pub fn strip_default_guifont<'a>(&self, value: &'a str) -> &'a str {
		if self.default_guifont.as_deref() == Some(value) { "" } else { value }
	}

	/// A `guifont` value to set, from one the way [`Editor::guifont`] gives it: Neovim's default if empty.
	pub fn with_default_guifont(&self, value: String) -> String {
		match &self.default_guifont {
			Some(default) if value.is_empty() => default.clone(),
			_ => value,
		}
	}

	/// The `linespace` option (`:help 'linespace'`): logical pixels added between rows, or taken away if negative.
	pub fn linespace(&self) -> i64 {
		self.linespace
	}

	/// Whether mouse input is on in the current mode, as the `mouse` option says (`mouse_on`, `mouse_off`).
	pub fn mouse(&self) -> bool {
		self.mouse
	}

	/// Whether Neovim wants mouse moves without a button held (the `mousemoveevent` option).
	pub fn mouse_move_events(&self) -> bool {
		self.mouse_move_events
	}
}
