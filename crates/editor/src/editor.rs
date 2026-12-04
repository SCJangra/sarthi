//! The editor: Neovim's UI state, kept up to date from its redraw events (`:help ui-events`), drawn once a redraw ends.

mod redraw;

pub use redraw::Redraw;

use renderer::{Edges, Layer};
use rpc::neovim::{CellText, Grid, OptionSetEvent, OptionValue, RedrawNotification, Window};
use rpc::sarthi::{CursorAnimationSettings, PanelId, ScrollAnimationSettings};
use smart_default::SmartDefault;
use text::{CellSize, FontId};
use ui::Panel;

use crate::cursor::CursorState;
use crate::decoration::FloatStyle;
use crate::grid::GridState;
use crate::highlight::HighlightState;
use crate::preedit::Preedit;
use crate::screen::{GridPosition, Place, Placement, Pointer, Screen};

/// Neovim's UI state, kept up to date from its redraw events (`:help ui-events`).
#[derive(Debug, SmartDefault)]
pub struct Editor {
	/// Neovim's grids, where each is shown, and how the windows look.
	pub(crate) screen: Screen,

	highlights: HighlightState,
	cursor: CursorState,

	/// The grid the cursor is in.
	#[default(Grid::GLOBAL)]
	cursor_grid: Grid,

	/// The `guifont` option, as Neovim sent it, or empty while it's Neovim's default.
	guifont: String,

	/// Neovim's default `guifont`, the first value it sent.
	default_guifont: Option<String>,

	/// The `linespace` option, pixels added between rows, or taken away if negative.
	linespace: i64,

	/// Whether mouse input is on in the current mode (`mouse_on`, `mouse_off`).
	mouse: bool,

	/// Whether Neovim wants mouse moves without a button held (the `mousemoveevent` option).
	mouse_move_events: bool,

	/// The text an input method is composing, shown at the cursor.
	preedit: Option<Preedit>,

	/// Whether anything changed since the last flush, so it's drawn on the next one.
	stale: bool,
}

impl Editor {
	/// Applies a batch of redraw events in order. Neovim's state is only consistent once a redraw ends (`flush`), so
	/// that's when this returns what to draw, if anything changed.
	pub fn apply(&mut self, events: Vec<RedrawNotification>) -> Option<Redraw> {
		let mut redraw = None;
		for event in events {
			redraw = self.apply_event(event).or(redraw);
		}
		redraw
	}

	/// The layers to draw, if something set on sarthi's side changed since the last redraw, like the shadow, to show it
	/// without waiting for Neovim's next redraw. Call it between Neovim's redraws, as sarthi's Lua and settings arrive.
	pub fn refresh(&mut self) -> Option<Redraw> {
		self.flush()
	}

	/// Sets the size of the screen's cells, in pixels, which the text is drawn with.
	pub fn set_cell_size(&mut self, cell: CellSize) {
		self.stale |= self.screen.set_cell_size(cell);
	}

	/// Neovim's default background, as `0xRRGGBB`.
	pub fn background(&self) -> u32 {
		self.highlights.defaults().background
	}

	/// The default foreground color, as `0xRRGGBB`.
	pub fn foreground(&self) -> u32 {
		self.highlights.defaults().foreground
	}

	/// The `guifont` option (`:help 'guifont'`), which fonts to draw text with. It's empty unless set to something other
	/// than Neovim's default, a list of common fonts, while sarthi has its own default font.
	pub fn guifont(&self) -> &str {
		&self.guifont
	}

	/// How `win`'s text moves when it scrolls, sliding as `animation` says, or jumping to its new place for `None`.
	/// It applies from the next scroll, even one already applied but not yet flushed. Until set, it slides as the
	/// renderer's other text.
	pub fn set_scroll_animation(&mut self, win: Window, animation: Option<ScrollAnimationSettings>) {
		self.screen.set_scroll_animation(win, animation);
	}

	/// Whether the window is see-through. Then cells in the default background draw none, outside floating windows.
	pub fn set_see_through(&mut self, see_through: bool) {
		self.stale |= self.screen.set_see_through(see_through);
	}

	/// Whether the window has the focus. Without it, the cursor is drawn as an outline.
	pub fn set_focused(&mut self, focused: bool) {
		self.cursor.set_focused(focused);
		self.stale = true;
	}

	/// How the cursor's moves animate, from its next move on.
	pub fn set_cursor_animation(&mut self, animation: CursorAnimationSettings) {
		self.cursor.set_animation(animation);
	}

	/// Shows `preedit`, the text an input method is composing, at the cursor from the next redraw on, or nothing once
	/// it's committed or abandoned.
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
		self.stale |= self.screen.decorations_mut().set_scale(scale);
	}

	/// How floating and external windows look until they have a style of their own (see [`Editor::set_float_style`]).
	pub fn set_default_float_style(&mut self, style: FloatStyle) {
		self.stale |= self.screen.decorations_mut().set_default(style);
	}

	/// How floating or external window `win` looks besides its cells, until it closes.
	pub fn set_float_style(&mut self, win: Window, style: FloatStyle) {
		self.stale |= self.screen.decorations_mut().set(win, style);
	}

	/// Draws external window `win`'s text with the fonts of set `font`, in cells of `cell`, or with the main fonts for
	/// `None`, from now on until it closes.
	pub fn set_external_font(&mut self, win: Window, font: Option<(FontId, CellSize)>) {
		self.stale |= self.screen.set_external_font(win, font);
	}

	/// The windows with fonts of their own (see [`Editor::set_external_font`]).
	pub fn external_fonts(&self) -> impl Iterator<Item = Window> + '_ {
		self.screen.external_fonts()
	}

	/// Where external window `win` goes, from now on until it closes. One placed by the cursor goes where the cursor is
	/// now.
	pub fn set_external_place(&mut self, win: Window, place: Place) {
		self.stale |= self.screen.set_external_place(win, place, self.cursor_grid);
	}

	/// Shows panel `id`, laid out and framed as `panel` says and placed by `place`, in place of what it was. The
	/// external windows in its slots are placed by it from now on, not by their own places. One placed by the cursor
	/// goes where the cursor is now.
	pub fn set_panel(&mut self, id: PanelId, place: Place, panel: Panel<Window>) {
		self.stale |= self.screen.set_panel(id, place, panel, self.cursor_grid);
	}

	/// Stops showing panel `id`. The windows in its slots go back to their own places.
	pub fn remove_panel(&mut self, id: PanelId) {
		self.stale |= self.screen.remove_panel(id);
	}

	/// Sets how many rows the command line takes at the bottom of the screen (`'cmdheight'`).
	pub fn set_command_rows(&mut self, rows: u32) {
		self.stale |= self.screen.set_command_rows(rows);
	}

	/// A `guifont` value the way [`Editor::guifont`] gives it, empty if it's Neovim's default.
	pub fn strip_default_guifont<'a>(&self, value: &'a str) -> &'a str {
		if self.default_guifont.as_deref() == Some(value) { "" } else { value }
	}

	/// A `guifont` value to set, from one the way [`Editor::guifont`] gives it, Neovim's default if empty.
	pub fn with_default_guifont(&self, value: String) -> String {
		match &self.default_guifont {
			Some(default) if value.is_empty() => default.clone(),
			_ => value,
		}
	}

	/// The `linespace` option (`:help 'linespace'`), logical pixels added between rows, or taken away if negative.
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

	/// The grid shown at `x`, `y` in pixels from the window's top-left corner, and the cell of it there. It's the
	/// topmost grid there that takes the mouse, so not a float made with `mouse = false` (`:help ui-multigrid`).
	pub fn grid_at(&self, x: f64, y: f64) -> Option<GridPosition> {
		self.screen.grid_at(x, y)
	}

	/// The cell of grid `id` at `x`, `y` in pixels from the window's top-left corner, as (row, column). It's negative or
	/// past the grid's edges when outside it, like while dragging, and `None` if the grid isn't shown.
	pub fn grid_cell(&self, id: Grid, x: f64, y: f64) -> Option<(i64, i64)> {
		self.screen.grid_cell(id, x, y)
	}

	/// How the mouse pointer looks at `x`, `y` in pixels. It's text in windows, a resize arrow over separators and
	/// status lines, which can be dragged, and an arrow elsewhere or while Neovim's mouse is off.
	pub fn pointer_at(&self, x: f64, y: f64) -> Pointer {
		if self.mouse { self.screen.pointer_at(x, y) } else { Pointer::Arrow }
	}

	fn apply_event(&mut self, event: RedrawNotification) -> Option<Redraw> {
		let screen = &mut self.screen;
		match event {
			RedrawNotification::GridResize(resizes) => {
				for resize in resizes {
					screen.resize_grid(resize.grid, resize.width, resize.height);
					self.stale = true;
				}
			},
			RedrawNotification::GridDestroy(destroys) => {
				for destroy in destroys {
					screen.destroy_grid(destroy.grid);
					self.stale = true;
				}
			},
			RedrawNotification::GridClear(clears) => {
				for clear in clears {
					self.stale |= screen.update_grid(clear.grid, "grid_clear", GridState::clear);
				}
			},
			RedrawNotification::GridLine(lines) => {
				for line in lines {
					self.stale |= screen.update_grid(line.grid, "grid_line", |grid| {
						grid.set_line(line.row, line.col_start, &line.cells);
					});
				}
			},
			RedrawNotification::GridScroll(scrolls) => {
				for scroll in scrolls {
					self.stale |= screen.update_grid(scroll.grid, "grid_scroll", |grid| {
						grid.scroll(scroll.top, scroll.bot, scroll.left, scroll.right, scroll.rows);
					});
				}
			},
			RedrawNotification::GridCursorGoto(gotos) => {
				for goto in gotos {
					self.stale |= screen.update_grid(goto.grid, "grid_cursor_goto", |grid| {
						grid.set_cursor(goto.row, goto.col);
					});
					self.cursor_grid = goto.grid;
				}
			},
			RedrawNotification::WinPos(positions) => {
				for position in positions {
					let placement = Placement::Tiled { row: position.start_row, col: position.start_col };
					screen.place(position.grid, placement);
					self.stale = true;
				}
			},
			RedrawNotification::WinFloatPos(positions) => {
				for position in positions {
					let (row, col, compindex) = (position.screen_row, position.screen_col, position.compindex);
					let (win, zindex, mouse) = (position.win, position.zindex, position.mouse_enabled);
					screen.place(position.grid, Placement::Float { win, row, col, zindex, compindex, mouse });
					self.stale = true;
				}
			},
			RedrawNotification::WinExternalPos(positions) => {
				for position in positions {
					screen.place_external(position.grid, position.win);
					self.stale = true;
				}
			},
			RedrawNotification::WinHide(hides) => {
				for hide in hides {
					screen.place(hide.grid, Placement::Hidden);
					self.stale = true;
				}
			},
			RedrawNotification::WinClose(closes) => {
				for close in closes {
					screen.place(close.grid, Placement::Hidden);
					self.stale = true;
				}
			},
			RedrawNotification::MsgSetPos(positions) => {
				for position in positions {
					let separator = CellText::from(&position.sep_char)
						.ok()
						.filter(|_| position.scrolled && position.row > 0);
					let placement = Placement::Message { row: position.row, compindex: position.compindex, separator };
					screen.place(position.grid, placement);
					self.stale = true;
				}
			},
			RedrawNotification::WinViewport(viewports) => {
				for event in viewports {
					screen.set_viewport(event);
				}
			},
			RedrawNotification::WinViewportMargins(margins) => {
				for event in margins {
					let margins = Edges { top: event.top, right: event.right, bottom: event.bottom, left: event.left };
					screen.set_margins(event.grid, margins);
				}
			},
			RedrawNotification::HlAttrDefine(attrs) => {
				self.highlights.set_attrs(attrs);
				self.stale = true;
			},
			RedrawNotification::DefaultColorsSet(colors) => {
				self.highlights.set_default_colors(colors);
				self.stale = true;
			},
			RedrawNotification::HlGroupSet(groups) => self.highlights.set_hl_groups(groups),
			RedrawNotification::OptionSet(options) => {
				for option in options {
					self.set_option(option);
				}
			},
			RedrawNotification::ModeInfoSet(sets) => {
				if let Some(set) = sets.into_iter().last() {
					self.cursor.set_modes(set.cursor_style_enabled, set.mode_info);
					self.stale = true;
				}
			},
			RedrawNotification::ModeChange(changes) => {
				if let Some(change) = changes.last() {
					self.cursor.set_mode(change.mode_idx as usize, &change.mode);
					self.stale = true;
				}
			},
			RedrawNotification::BusyStart => {
				self.cursor.set_hidden(true);
				self.stale = true;
			},
			RedrawNotification::BusyStop => {
				self.cursor.set_hidden(false);
				self.stale = true;
			},
			RedrawNotification::MouseOn => self.mouse = true,
			RedrawNotification::MouseOff => self.mouse = false,
			RedrawNotification::Flush => return self.flush(),
			_ => (),
		}
		None
	}

	/// Keeps the options that change what's drawn (`option_set`). Other fonts or line space are drawn with the next
	/// flush.
	fn set_option(&mut self, option: OptionSetEvent) {
		match (option.name.as_str(), option.value) {
			("guifont", OptionValue::String(value)) => {
				// Neovim sends its default with the options at attach, before the user's config can set one.
				let default = self.default_guifont.get_or_insert_with(|| value.clone());
				let value = if value == *default { String::new() } else { value };
				if value != self.guifont {
					self.guifont = value;
					self.stale = true;
				}
			},
			("linespace", OptionValue::Number(value)) if value != self.linespace => {
				self.linespace = value;
				self.stale = true;
			},
			("mousemoveevent", OptionValue::Bool(value)) => self.mouse_move_events = value,
			_ => (),
		}
	}

	/// The layers to draw, if anything changed since the last flush.
	fn flush(&mut self) -> Option<Redraw> {
		let redraw = std::mem::take(&mut self.stale).then(|| {
			let cursor = self.cursor.style().map(|style| (self.cursor_grid, style));
			let layers = self.screen.layers(&self.highlights, cursor, self.preedit.as_ref());
			Redraw { background: self.background(), layers }
		});

		let redraw = redraw.map(|mut redraw| {
			self.move_cursor(&mut redraw.layers);
			redraw
		});

		self.screen.end_scrolls();
		redraw
	}

	/// Gives the cursor among `layers`, the first one's as the renderer draws it, how it moves there, and notes where
	/// it's drawn.
	fn move_cursor(&mut self, layers: &mut [Layer]) {
		let found = layers.iter_mut().find_map(|layer| {
			let (id, cell, x, y) = (layer.id, layer.cell, layer.x, layer.y);
			Some((id, cell, [x, y], layer.cursor.as_mut()?))
		});
		let Some((id, cell, [x, y], cursor)) = found else {
			return;
		};

		let at = [x + cursor.col * cell.width, y + cursor.row * cell.height];
		// The caret in what an input method composes moves at once.
		if id != Preedit::LAYER_ID {
			cursor.motion = self.cursor.motion_to(at, cell);
		}
		self.cursor.drawn(at);
	}
}

#[cfg(test)]
mod tests {
	use renderer::{Cursor, CursorMotion, CursorShape};
	use rpc::neovim::{OptionValue, RedrawNotification};
	use rpc::sarthi::{Animation, CursorAnimationSettings};

	use crate::preedit::Preedit;
	use crate::test_events::{BG, FG, colors, flush, goto, line, option, resize, rows, screen};
	use crate::{Editor, Redraw};

	#[test]
	fn draws_only_when_a_redraw_ends() {
		let mut editor = Editor::default();
		assert_eq!(editor.apply(vec![colors(), resize(1, 3, 2), line(1, 0, "abc")]), None);

		let redraw = editor.apply(vec![line(1, 1, "def"), RedrawNotification::Flush]).unwrap();
		assert_eq!(redraw.background, BG);
		assert_eq!(rows(&redraw), ["abc", "def"]);
	}

	#[test]
	fn nothing_to_draw_without_changes() {
		let mut editor = Editor::default();
		assert!(editor.apply(vec![resize(1, 2, 1), RedrawNotification::Flush]).is_some());
		assert_eq!(editor.apply(vec![RedrawNotification::Flush]), None);
		// An unknown grid changes nothing.
		assert_eq!(editor.apply(vec![line(7, 0, "x"), RedrawNotification::Flush]), None);
	}

	#[test]
	fn the_last_redraw_of_a_batch_wins() {
		let mut editor = Editor::default();
		let events = vec![
			resize(1, 1, 1),
			line(1, 0, "a"),
			RedrawNotification::Flush,
			line(1, 0, "b"),
			RedrawNotification::Flush,
		];
		assert_eq!(rows(&editor.apply(events).unwrap()), ["b"]);
	}

	#[test]
	fn cursor_is_drawn_where_neovim_put_it() {
		let mut editor = Editor::default();
		let events = vec![colors(), resize(1, 2, 1), line(1, 0, "ab"), goto(1, 0, 1), RedrawNotification::Flush];
		let redraw = editor.apply(events).unwrap();
		let [layer] = redraw.layers.as_slice() else { panic!("expected one layer") };
		// A block cursor in the cell's swapped colors, on "b".
		let cursor =
			Cursor { row: 0, col: 1, width: 1, shape: CursorShape::Block, color: FG, text_color: BG, motion: None };
		assert_eq!(layer.cursor, Some(cursor));

		// Moving the cursor is a change to draw.
		assert!(editor.apply(vec![goto(1, 0, 0), RedrawNotification::Flush]).is_some());
	}

	#[test]
	fn an_input_methods_text_is_drawn_over_the_cursor_until_committed() {
		let mut editor = Editor::default();
		editor.apply(vec![colors(), resize(1, 4, 1), line(1, 0, "abcd"), goto(1, 0, 1), RedrawNotification::Flush]);

		editor.set_preedit(Some(Preedit { text: String::from("xy"), caret: None }));
		let redraw = editor.refresh().unwrap();
		let [grid, preedit] = redraw.layers.as_slice() else { panic!("expected two layers") };
		assert_eq!((grid.cursor, preedit.x, preedit.width), (None, grid.cell.width, 2));

		// The same text again changes nothing; none, once committed, leaves the grid as it was.
		editor.set_preedit(Some(Preedit { text: String::from("xy"), caret: None }));
		assert_eq!(editor.refresh(), None);
		editor.set_preedit(None);
		let redraw = editor.refresh().unwrap();
		assert_eq!(redraw.layers.len(), 1);
	}

	#[test]
	fn guifont_changes_are_drawn() {
		let mut editor = screen();
		// Neovim's default comes first, at attach.
		let default = || option("guifont", OptionValue::String(String::from("Source Code Pro,monospace")));
		flush(&mut editor, vec![default()]);
		assert_eq!(editor.guifont(), "");
		assert_eq!(editor.strip_default_guifont("Source Code Pro,monospace"), "");
		assert_eq!(editor.strip_default_guifont("Iosevka"), "Iosevka");

		let guifont = || option("guifont", OptionValue::String(String::from("Iosevka:h14")));
		assert!(editor.apply(vec![guifont(), RedrawNotification::Flush]).is_some());
		assert_eq!(editor.guifont(), "Iosevka:h14");

		// The same value again, or another option, changes nothing to draw.
		assert_eq!(editor.apply(vec![guifont(), RedrawNotification::Flush]), None);
		assert_eq!(editor.apply(vec![option("ttimeoutlen", OptionValue::Number(50)), RedrawNotification::Flush]), None);

		// Set back to the default, it counts as unset again.
		assert!(editor.apply(vec![default(), RedrawNotification::Flush]).is_some());
		assert_eq!(editor.guifont(), "");
	}

	#[test]
	fn linespace_changes_are_drawn() {
		let mut editor = screen();
		flush(&mut editor, vec![option("linespace", OptionValue::Number(0))]);
		assert_eq!(editor.linespace(), 0);

		let linespace = || option("linespace", OptionValue::Number(3));
		assert!(editor.apply(vec![linespace(), RedrawNotification::Flush]).is_some());
		assert_eq!(editor.linespace(), 3);
		assert_eq!(editor.apply(vec![linespace(), RedrawNotification::Flush]), None);
	}

	#[test]
	fn mouse_on_and_off() {
		let mut editor = screen();
		assert!(!editor.mouse());
		editor.apply(vec![RedrawNotification::MouseOn]);
		assert!(editor.mouse());
		editor.apply(vec![RedrawNotification::MouseOff]);
		assert!(!editor.mouse());

		assert!(!editor.mouse_move_events());
		editor.apply(vec![option("mousemoveevent", OptionValue::Bool(true))]);
		assert!(editor.mouse_move_events());
	}

	#[test]
	fn the_cursor_moves_as_its_animation_says() {
		let mut editor = screen();
		let motion = |redraw: &Redraw| redraw.layers.iter().find_map(|layer| layer.cursor).map(|cursor| cursor.motion);
		let moving = |curve| Some(Some(CursorMotion { motion: crate::motion(curve).unwrap(), trail: 1.0 }));

		// Its first place: at once.
		assert_eq!(motion(&flush(&mut editor, vec![goto(1, 0, 0)])), Some(None));
		// A column on, by default a short move; then a row down.
		assert_eq!(motion(&flush(&mut editor, vec![goto(1, 0, 1)])), moving(Animation::EaseOut { duration: 40.0 }));
		assert_eq!(
			motion(&flush(&mut editor, vec![goto(1, 1, 1)])),
			moving(Animation::Spring { stiffness: 700.0, damping: 53.0 })
		);

		// Off: at once.
		editor.set_cursor_animation(CursorAnimationSettings { enabled: false, ..Default::default() });
		assert_eq!(motion(&flush(&mut editor, vec![goto(1, 2, 1)])), Some(None));
	}
}
