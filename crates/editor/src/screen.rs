//! The screen: Neovim's grids, where each is shown, and how floating and external windows look. From it come the layers
//! to draw, stacked as Neovim's own compositor would, and what's under the mouse pointer.

mod external_hit;
mod grid_position;
mod place;
mod placed_panel;
mod placement;
mod pointer;
mod viewport;

use external_hit::ExternalHit;
pub use grid_position::GridPosition;
pub use place::{Anchor, Place, Relative};
pub(crate) use placed_panel::PlacedPanel;
pub(crate) use placement::Placement;
pub use pointer::Pointer;
pub(crate) use viewport::Viewport;

use std::collections::{HashMap, HashSet};

use renderer::{Decoration, Edges, Layer, LayerShadow, Rect, RenderCell, Scroll};
use rpc::neovim::{CellText, Grid, GridCell as NvimGridCell, WinViewportEvent, Window};
use rpc::sarthi::{PanelId, ScrollAnimationSettings};
use smart_default::SmartDefault;
use text::{CellSize, FontId};
use ui::Panel;

use crate::cursor::CursorStyle;
use crate::decoration::Decorations;
use crate::grid::GridState;
use crate::highlight::HighlightState;
use crate::preedit::Preedit;

/// Neovim's grids, where each is shown, and how the windows they belong to look and scroll.
#[derive(Debug, SmartDefault)]
pub(crate) struct Screen {
	/// Neovim's grids (`:help ui-multigrid`). The global grid, [`Grid::GLOBAL`], is the screen. It holds what isn't in a
	/// window, like window separators, status lines and the command line, and the windows' grids are placed on it.
	grids: HashMap<Grid, GridState>,

	/// Where each grid other than grid 1 is shown. Grids without one aren't shown yet.
	placements: HashMap<Grid, Placement>,

	/// How each window's text scrolls, by grid.
	viewports: HashMap<Grid, Viewport>,

	/// How each window's text moves when it scrolls, if not as the renderer's other scrolled text does. It moves as
	/// its scroll animation settings say, or jumps to its new place for `None`.
	scroll_animations: HashMap<Window, Option<ScrollAnimationSettings>>,

	/// Whether the window is see-through, so the default background isn't drawn in cells (see
	/// [`Screen::see_through_cells`]).
	see_through: bool,

	/// How floating and external windows look besides their cells.
	decorations: Decorations,

	/// Size of the screen's cells, in pixels, which places the layers in the window. Until set, a cell is a pixel.
	#[default(CellSize { width: 1, height: 1 })]
	cell: CellSize,

	/// The `order` of the next external window shown (see [`Placement::External`]).
	external_order: u64,

	/// Where external windows go, by window. They're centered unless placed (see [`Screen::set_external_place`]).
	places: HashMap<Window, Place>,

	/// Rows of the command line at the bottom of the screen (`'cmdheight'`), which external windows stay above. There
	/// are none until Lua says.
	command_rows: u32,

	/// The fonts of external windows that have their own, and the size of their cells, by window (see
	/// [`Screen::set_external_font`]).
	external_fonts: HashMap<Window, (FontId, CellSize)>,

	/// The panels shown, by id (see [`Screen::set_panel`]).
	panels: HashMap<PanelId, PlacedPanel>,

	/// The panel each window in a slot is in, which places it instead of its own place.
	slots: HashMap<Window, PanelId>,
}

impl Screen {
	/// Sets the size of the screen's cells, in pixels, and gives whether it changed.
	pub fn set_cell_size(&mut self, cell: CellSize) -> bool {
		let changed = self.cell != cell;
		self.cell = cell;
		changed
	}

	/// How `win`'s text moves when it scrolls (see [`crate::Editor::set_scroll_animation`]).
	pub fn set_scroll_animation(&mut self, win: Window, animation: Option<ScrollAnimationSettings>) {
		self.scroll_animations.insert(win, animation);
	}

	/// Whether the window is see-through, and whether that changed.
	pub fn set_see_through(&mut self, see_through: bool) -> bool {
		let changed = self.see_through != see_through;
		self.see_through = see_through;
		changed
	}

	/// How floating and external windows look besides their cells.
	pub fn decorations_mut(&mut self) -> &mut Decorations {
		&mut self.decorations
	}

	/// Draws external window `win`'s text with the fonts of set `font`, in cells of `cell`, or with the main fonts for
	/// `None`, and gives whether that changed.
	pub fn set_external_font(&mut self, win: Window, font: Option<(FontId, CellSize)>) -> bool {
		match font {
			Some(font) => self.external_fonts.insert(win, font) != Some(font),
			None => self.external_fonts.remove(&win).is_some(),
		}
	}

	/// The windows with fonts of their own.
	pub fn external_fonts(&self) -> impl Iterator<Item = Window> + '_ {
		self.external_fonts.keys().copied()
	}

	/// Where external window `win` goes, and whether that changed. One placed by the cursor goes where the cursor in
	/// grid `cursor_grid` is now.
	pub fn set_external_place(&mut self, win: Window, place: Place, cursor_grid: Grid) -> bool {
		let place = place.at_cursor(self.cursor_cell(cursor_grid));
		self.places.insert(win, place) != Some(place)
	}

	/// Shows panel `id`, laid out and framed as `panel` says and placed by `place`, in place of what it was, and gives
	/// whether that changed. The windows in its slots are placed by it from now on. One placed by the cursor goes where
	/// the cursor in grid `cursor_grid` is now.
	pub fn set_panel(&mut self, id: PanelId, place: Place, panel: Panel<Window>, cursor_grid: Grid) -> bool {
		let place = place.at_cursor(self.cursor_cell(cursor_grid));
		let leaving: Vec<Window> = self
			.slots
			.iter()
			.filter(|(win, of)| **of == id && !panel.leaves().contains(win))
			.map(|(win, _)| *win)
			.collect();
		self.pin(&leaving);
		self.slots.retain(|_, of| *of != id);
		for win in panel.leaves() {
			self.slots.insert(*win, id);
		}

		let placed = PlacedPanel { place, panel };
		self.panels.insert(id, placed.clone()) != Some(placed)
	}

	/// Stops showing panel `id`, and gives whether it was shown. The windows in its slots stay where they are.
	pub fn remove_panel(&mut self, id: PanelId) -> bool {
		let leaving: Vec<Window> = self.slots.iter().filter(|(_, of)| **of == id).map(|(win, _)| *win).collect();
		self.pin(&leaving);
		self.slots.retain(|_, of| *of != id);
		self.panels.remove(&id).is_some()
	}

	/// Keeps each of `windows` that's shown where its panel put it, as it leaves its slot, until it's given a place of
	/// its own.
	fn pin(&mut self, windows: &[Window]) {
		let scale = f64::from(self.decorations.scale());
		let corners: Vec<(Window, [u32; 2])> = windows
			.iter()
			.filter_map(|win| {
				let rect = self.external_rect(self.external_grid_of(*win)?, *win);
				let frame = self.decorations.frame_of(*win);
				Some((*win, [rect.x - frame.left, rect.y - frame.top]))
			})
			.collect();
		for (win, [x, y]) in corners {
			let offset = [f64::from(x) / scale, f64::from(y) / scale];
			let (relative, anchor) = (Relative::Editor, Anchor::NorthWest);
			let place = Place::Relative { relative, anchor, row: 0.0, col: 0.0, offset, fixed: true };
			self.places.insert(win, place);
		}
	}

	/// Sets how many rows the command line takes at the bottom of the screen, and gives whether that changed.
	pub fn set_command_rows(&mut self, rows: u32) -> bool {
		let changed = self.command_rows != rows;
		self.command_rows = rows;
		changed
	}

	/// Resizes grid `id`, which starts with its first resize.
	pub fn resize_grid(&mut self, id: Grid, width: u32, height: u32) {
		self.grids
			.entry(id)
			.or_insert_with(|| GridState::new(0, 0))
			.resize(width, height);
	}

	/// Applies `change` to grid `id`, and gives whether there was one. `event` names the event for the warning about an
	/// unknown grid.
	pub fn update_grid(&mut self, id: Grid, event: &str, change: impl FnOnce(&mut GridState)) -> bool {
		let Some(grid) = self.grids.get_mut(&id) else {
			tracing::warn!("{event}: unknown grid {id}");
			return false;
		};
		change(grid);
		true
	}

	/// Forgets `grid` and its window's styles, place and fonts (`grid_destroy`).
	pub fn destroy_grid(&mut self, grid: Grid) {
		self.grids.remove(&grid);
		if let Some(win) = self.viewports.remove(&grid).and_then(|viewport| viewport.win) {
			self.scroll_animations.remove(&win);
		}
		match self.placements.remove(&grid) {
			Some(Placement::Float { win, .. }) => self.decorations.remove(win),
			Some(Placement::External { win, .. }) => {
				self.places.remove(&win);
				self.external_fonts.remove(&win);
			},
			_ => (),
		}
	}

	pub fn place(&mut self, grid: Grid, placement: Placement) {
		self.placements.insert(grid, placement);
	}

	/// Shows `grid` as external window `win` (`win_external_pos`). It's sent again on resizes and tab switches, and the
	/// window keeps its place in the stack.
	pub fn place_external(&mut self, grid: Grid, win: Window) {
		let order = match self.placements.get(&grid) {
			Some(Placement::External { order, .. }) => *order,
			_ => {
				self.external_order += 1;
				self.external_order
			},
		};
		self.place(grid, Placement::External { win, order });
	}

	/// Adds a scroll of a window's text to the next redraw's (`win_viewport`). When the line count changes, the window
	/// likely shows another buffer, which Neovim also reports as a scroll, and that doesn't slide.
	pub fn set_viewport(&mut self, event: WinViewportEvent) {
		let viewport = self.viewports.entry(event.grid).or_default();
		let same_buffer = viewport.line_count == event.line_count;
		viewport.scrolled = if same_buffer { viewport.scrolled + event.scroll_delta } else { 0 };
		viewport.line_count = event.line_count;
		viewport.win = Some(event.win);
	}

	/// Sets the rows and columns at grid `id`'s edges that don't scroll (`win_viewport_margins`).
	pub fn set_margins(&mut self, id: Grid, margins: Edges<u32>) {
		self.viewports.entry(id).or_default().margins = margins;
	}

	/// Forgets the scrolls drawn, since a scroll belongs to the redraw it's part of.
	pub fn end_scrolls(&mut self) {
		for viewport in self.viewports.values_mut() {
			viewport.scrolled = 0;
		}
	}

	/// The layers in drawing order, grid 1 and then the grids shown over it (see [`Screen::stacked`]). Their cells are
	/// in `highlights`, the grid of `cursor` has it drawn, and `preedit` goes over the cursor.
	pub fn layers(
		&self,
		highlights: &HighlightState,
		cursor: Option<(Grid, CursorStyle)>,
		preedit: Option<&Preedit>,
	) -> Vec<Layer> {
		let screen_height = self.grids.get(&Grid::GLOBAL).map_or(0, |grid| grid.height);
		let placed = self.stacked();
		let layer = |id, row, col| self.layer(highlights, cursor, id, row, col);
		let see_through = |layer, origin, covered: &[Rect<u32>]| {
			self.see_through_cells(highlights.defaults().background, layer, origin, covered)
		};

		let mut shadows = self.float_shadows(&placed);
		shadows.extend(self.external_shadows(&placed));
		// What covers grid 1, and what covers the tiled windows, in cells.
		let screen_width = self.grids.get(&Grid::GLOBAL).map_or(0, |grid| grid.width);
		let area_of = |kind: fn(&Placement) -> Option<[u32; 2]>| -> Vec<Rect<u32>> {
			placed
				.iter()
				.filter_map(|(id, placement)| Some((self.grids.get(id)?, kind(placement)?)))
				.map(|(grid, [col, row])| Rect::new(col, row, grid.width, grid.height))
				.collect()
		};
		let tiled = area_of(|placement| match placement {
			Placement::Tiled { row, col } => Some([*col, *row]),
			_ => None,
		});
		let messages: Vec<Rect<u32>> = placed
			.iter()
			.filter_map(|(_, placement)| match placement {
				Placement::Message { row, .. } => {
					Some(Rect::new(0, *row, screen_width, screen_height.saturating_sub(*row)))
				},
				_ => None,
			})
			.collect();
		let under_windows: Vec<Rect<u32>> = tiled.iter().chain(&messages).copied().collect();

		let mut layers = Vec::with_capacity(placed.len() + 2);
		let mut panels_drawn = HashSet::new();
		if self.grids.contains_key(&Grid::GLOBAL) {
			layers.push(see_through(layer(Grid::GLOBAL, 0, 0), (0, 0), &under_windows));
		}
		for (id, placement) in placed {
			match placement {
				Placement::Tiled { row, col } => {
					layers.push(see_through(layer(id, *row, *col), (*row, *col), &messages))
				},
				// Placed by Neovim in its cells, with a shadow but no frame (outline, corners, padding), which Neovim
				// wouldn't leave room for.
				Placement::Float { row, col, .. } => {
					let mut layer = layer(id, *row, *col);
					layer.shadow = shadows.remove(&id);
					layers.push(layer);
				},
				Placement::Message { row, separator, .. } => {
					if let Some(separator) = separator {
						layers.push(self.separator(highlights, *row - 1, *separator));
					}
					let mut layer = layer(id, *row, 0);
					// The message grid is as tall as the screen, and only its rows from `row` down show.
					Self::clip_rows(&mut layer, screen_height.saturating_sub(*row));
					layers.push(see_through(layer, (*row, 0), &[]));
				},
				Placement::External { win, .. } => {
					// A panel goes right under the first of its windows, so all of them are over it.
					if let Some(&panel) = self.slots.get(win)
						&& panels_drawn.insert(panel)
					{
						layers.extend(self.panel_layer(panel));
					}
					let mut layer = layer(id, 0, 0);
					self.frame_external(&mut layer, highlights, id, *win, shadows.remove(&id));
					layers.push(layer);
				},
				Placement::Hidden => (),
			}
		}
		if let Some(preedit) = preedit
			&& let Some(layer) = preedit.layer(&mut layers)
		{
			layers.push(layer);
		}
		layers
	}

	/// The grid shown at `x`, `y` in pixels from the window's top-left corner, and the cell of it there. It's the
	/// topmost grid there that takes the mouse, so not a float made with `mouse = false` (`:help ui-multigrid`).
	pub fn grid_at(&self, x: f64, y: f64) -> Option<GridPosition> {
		match self.external_at(x, y) {
			Some(ExternalHit::Window(grid)) => {
				let (row, col) = self.grid_cell(grid, x, y)?;
				return Some(GridPosition { grid, row: row as u32, col: col as u32 });
			},
			Some(ExternalHit::Panel) => return None,
			None => (),
		}
		let (row, col) = self.screen_cell(x, y)?;
		self.grid_at_cell(row, col)
	}

	/// The cell of grid `id` at `x`, `y` in pixels from the window's top-left corner, as (row, column). It's negative or
	/// past the grid's edges when outside it, like while dragging, and `None` if the grid isn't shown.
	pub fn grid_cell(&self, id: Grid, x: f64, y: f64) -> Option<(i64, i64)> {
		let ([left, top], cell) = match self.placements.get(&id) {
			Some(Placement::External { win, .. }) => {
				let rect = self.external_rect(id, *win);
				([f64::from(rect.x), f64::from(rect.y)], self.cell_of(id))
			},
			_ => {
				let (row, col) = self.grid_origin(id)?;
				([f64::from(col * self.cell.width), f64::from(row * self.cell.height)], self.cell)
			},
		};

		let row = ((y - top) / f64::from(cell.height)).floor() as i64;
		let col = ((x - left) / f64::from(cell.width)).floor() as i64;
		Some((row, col))
	}

	/// How the mouse pointer looks at `x`, `y` in pixels. It's text in windows, a resize arrow over separators and
	/// status lines, which can be dragged, and an arrow elsewhere.
	pub fn pointer_at(&self, x: f64, y: f64) -> Pointer {
		match self.grid_at(x, y) {
			Some(GridPosition { grid: Grid::GLOBAL, row, col }) => self.border_at(row, col),
			Some(_) => Pointer::Text,
			None => Pointer::Arrow,
		}
	}

	/// The fonts grid `id` is drawn with, and the size of its cells, which are an external window's own or the main
	/// ones.
	fn font_of(&self, id: Grid) -> (FontId, CellSize) {
		match self.placements.get(&id) {
			Some(Placement::External { win, .. }) => self.external_fonts.get(win).copied(),
			_ => None,
		}
		.unwrap_or((FontId::MAIN, self.cell))
	}

	/// Size of grid `id`'s cells, in pixels (see [`Screen::font_of`]).
	fn cell_of(&self, id: Grid) -> CellSize {
		self.font_of(id).1
	}

	/// The grids shown over grid 1, in Neovim's drawing order, like its own compositor (`:help
	/// ui-event-win_float_pos`). The windows come first, then floating windows and the message grid by `compindex`, and
	/// over all of them the external windows in their order. Grids that aren't placed aren't shown.
	fn stacked(&self) -> Vec<(Grid, &Placement)> {
		// Tiled windows, floats and messages, then external windows, and within each by drawing order or grid id.
		let mut placed: Vec<(Grid, &Placement)> =
			self.placements.iter().map(|(&id, placement)| (id, placement)).collect();
		placed.retain(|(id, placement)| *placement != &Placement::Hidden && self.grids.contains_key(id));
		placed.sort_by_key(|&(id, placement)| match placement {
			Placement::Tiled { .. } | Placement::Hidden => (0, 0, id),
			Placement::Float { compindex, .. } | Placement::Message { compindex, .. } => (1, u64::from(*compindex), id),
			Placement::External { order, .. } => (2, *order, id),
		});
		placed
	}

	/// `layer`, a tiled window, grid 1 or the message grid, with cells in the default `background` drawing no
	/// background of their own while the window is see-through, so what's behind the window shows. Floating windows
	/// keep theirs, or what's under them would show.
	///
	/// Its cells under `covered` (in cells of the screen), what other grids show over it, are left blank then. Like in
	/// Neovim's own compositor, a screen cell shows only its top grid. Neovim leaves old separators and status lines in
	/// grid 1 under the windows, which opaque windows hide. The layer is at `origin`, a row and column of the screen.
	fn see_through_cells(&self, background: u32, mut layer: Layer, origin: (u32, u32), covered: &[Rect<u32>]) -> Layer {
		if !self.see_through {
			return layer;
		}
		for cell in layer.cells.iter_mut().filter(|cell| cell.background == background) {
			cell.blend = 100;
		}

		let blank = CellText::from(" ").expect("a space fits in a cell");
		let (width, height, (origin_row, origin_col)) = (layer.width, layer.height, origin);
		for cover in covered {
			// In the layer's cells.
			let (left, top) = (cover.x.saturating_sub(origin_col).min(width), cover.y.saturating_sub(origin_row));
			let right = cover.right().saturating_sub(origin_col).clamp(left, width);
			let bottom = cover.bottom().saturating_sub(origin_row).min(height);
			for layer_row in top..bottom {
				let start = layer.index(layer_row, 0);
				for cell in &mut layer.cells[start + left as usize..start + right as usize] {
					*cell = RenderCell { text: blank, blend: 100, decoration: Decoration::default(), ..*cell };
				}
			}
		}
		layer
	}

	/// Grid `id` as a layer at `row`, `col` of the screen, in `highlights`, with the cursor if `cursor` is in this grid.
	fn layer(
		&self,
		highlights: &HighlightState,
		cursor: Option<(Grid, CursorStyle)>,
		id: Grid,
		row: u32,
		col: u32,
	) -> Layer {
		let cursor = cursor.filter(|(grid, _)| *grid == id).map(|(_, style)| style);
		let (font, cell) = self.font_of(id);
		let mut layer = self.grids[&id].layer(highlights, cursor, cell);
		// The grid's handle identifies its layer.
		(layer.id, layer.font) = (u64::from(id.0), font);
		(layer.x, layer.y) = (col * self.cell.width, row * self.cell.height);
		layer.scroll = self.scroll(id, layer.width, layer.height);
		layer
	}

	/// Puts `layer`, external window `win`'s grid `id`, where it's placed (see [`Screen::set_external_place`]), framed
	/// as its style says, with `shadow`, the shadow drawn with it (see [`Screen::external_shadows`]).
	fn frame_external(
		&self,
		layer: &mut Layer,
		highlights: &HighlightState,
		id: Grid,
		win: Window,
		shadow: Option<LayerShadow>,
	) {
		let rect = self.external_rect(id, win);
		(layer.x, layer.y) = (rect.x, rect.y);
		layer.shadow = shadow;
		self.decorations.decorate(win, highlights, layer);
	}

	/// How the text of grid `id`, `width` × `height` cells, scrolled since the last flush, if it did.
	fn scroll(&self, id: Grid, width: u32, height: u32) -> Option<Scroll> {
		let viewport = self.viewports.get(&id).filter(|viewport| viewport.scrolled != 0)?;
		let lines = viewport.scrolled.unsigned_abs().try_into().unwrap_or(u32::MAX);
		let motion = match viewport.win.and_then(|win| self.scroll_animations.get(&win)) {
			// It jumps, as it also does for a curve of `none`.
			Some(None) => return None,
			Some(Some(animation)) => Some(crate::motion(animation.curve_for(lines))?),
			None => None,
		};

		let Edges { top, right, bottom, left } = viewport.margins;
		Some(Scroll {
			rows: viewport.scrolled.clamp(i32::MIN.into(), i32::MAX.into()) as i32,
			top,
			bottom: height.saturating_sub(bottom),
			left,
			right: width.saturating_sub(right),
			motion,
		})
	}

	/// The line the TUI draws above messages that scrolled over the windows, `separator` across the screen at `row` in
	/// the `MsgSeparator` highlight.
	fn separator(&self, highlights: &HighlightState, row: u32, separator: CellText) -> Layer {
		let width = self.grids.get(&Grid::GLOBAL).map_or(0, |grid| grid.width);
		let mut line = GridState::new(width, 1);
		let hl_id = Some(highlights.group("MsgSeparator"));
		line.set_line(0, 0, &[NvimGridCell { text: separator, hl_id, repeat: Some(width) }]);

		let mut layer = line.layer(highlights, None, self.cell);
		// An id no grid has, since Neovim's grid ids are 32-bit.
		(layer.id, layer.y) = (u64::from(u32::MAX) + 1, row * self.cell.height);
		layer
	}

	/// The shadows under the floating windows among `placed`, by the grid of the window each is drawn with. Floats at
	/// one `zindex` with the same shadow share it, so the windows of a plugin's UI read as one, and a float attached to
	/// another counts at that float's level. A level's first shadow is drawn with its first window, under all of them.
	/// Another, for windows with a shadow of their own, is drawn with the first window casting it.
	fn float_shadows(&self, placed: &[(Grid, &Placement)]) -> HashMap<Grid, LayerShadow> {
		let floats: Vec<(Grid, Window, u32, [u32; 2])> = placed
			.iter()
			.filter_map(|&(id, placement)| match placement {
				Placement::Float { win, row, col, zindex, .. } => Some((id, *win, *zindex, [*col, *row])),
				_ => None,
			})
			.collect();
		let zindex: HashMap<Window, u32> = floats.iter().map(|&(_, win, zindex, _)| (win, zindex)).collect();
		let parent = |win: &Window| self.decorations.parent(*win).filter(|parent| zindex.contains_key(parent));
		// Up to the float it's attached to, if any, and on from there, at most once per float so a loop ends.
		let level = |mut win: Window| {
			for _ in 0..floats.len() {
				let Some(next) = parent(&win) else { break };
				win = next;
			}
			zindex[&win]
		};

		// By level and shadow, in the order of their first windows, as the level, the grid it's drawn with, and the
		// shadow.
		let mut groups: Vec<(u32, Grid, LayerShadow)> = Vec::new();
		let mut first_of_level: HashMap<u32, Grid> = HashMap::new();
		for &(id, win, _, [col, row]) in &floats {
			let level = level(win);
			let first = *first_of_level.entry(level).or_insert(id);
			let Some(shadow) = self.decorations.shadow_of(win) else { continue };
			let (grid, cell) = (&self.grids[&id], self.cell);
			let [width, height] = [grid.width * cell.width, grid.height * cell.height];
			// Its cells', since a float has no frame.
			let rect = Rect::new(col * cell.width, row * cell.height, width, height);
			let same = groups
				.iter_mut()
				.find(|(group_level, _, group)| *group_level == level && group.shadow == shadow);
			match same {
				Some((_, _, group)) => group.area.push(rect),
				None => {
					let carrier = if groups.iter().any(|(group_level, ..)| *group_level == level) { id } else { first };
					// Square, like its cells.
					groups.push((level, carrier, LayerShadow { shadow, area: vec![rect], radius: 0.0 }));
				},
			}
		}
		groups.into_iter().map(|(_, carrier, group)| (carrier, group)).collect()
	}

	/// The shadows under the external windows among `placed`, by the grid of the window each is drawn with. Like
	/// attached floats, external windows placed relative to another external window, and so on, share its shadow if
	/// it's the same, so windows put together read as one. It's drawn with the first of them, under all of them.
	fn external_shadows(&self, placed: &[(Grid, &Placement)]) -> HashMap<Grid, LayerShadow> {
		let grid_of = |win: Window| self.external_grid_of(win);
		// The external window it's placed relative to, if any, and on from there, a few at most so a loop ends.
		let root = |mut win: Window| {
			for _ in 0..8 {
				let Some(Place::Relative { relative: Relative::Win(next), .. }) = self.places.get(&win) else { break };
				if grid_of(*next).is_none() {
					break;
				}
				win = *next;
			}
			win
		};

		// By root and shadow, in the order of their first windows, as the root, the grid it's drawn with, and the
		// shadow.
		let mut groups: Vec<(Window, Grid, LayerShadow)> = Vec::new();
		for &(id, placement) in placed {
			let Placement::External { win, .. } = placement else { continue };
			let Some(shadow) = self.decorations.shadow_of(*win) else { continue };
			let rect = self.decorations.shadow_area(*win, self.external_rect(id, *win));
			let (root, radius) = (root(*win), self.decorations.shadow_radius(*win));
			match groups
				.iter_mut()
				.find(|(group_root, _, group)| *group_root == root && group.shadow == shadow)
			{
				Some((_, _, group)) => {
					group.area.push(rect);
					group.radius = group.radius.max(radius);
				},
				None => groups.push((root, id, LayerShadow { shadow, area: vec![rect], radius })),
			}
		}
		groups.into_iter().map(|(_, carrier, group)| (carrier, group)).collect()
	}

	/// Where external window `win`, grid `id`, is, in pixels.
	fn external_rect(&self, id: Grid, win: Window) -> Rect<u32> {
		self.external_rect_within(id, win, 0)
	}

	/// [`Screen::external_rect`], `depth` external windows away from the one asked for, so windows placed relative to
	/// one another can't go round in a loop.
	fn external_rect_within(&self, id: Grid, win: Window, depth: u32) -> Rect<u32> {
		let (grid, cell) = (&self.grids[&id], self.cell_of(id));
		let size = [grid.width * cell.width, grid.height * cell.height];
		// Placed with its frame, like Neovim places a floating window with its border, its cells inside it.
		let frame = self.decorations.frame_of(win);
		let outer = [size[0] + frame.left + frame.right, size[1] + frame.top + frame.bottom];
		let in_slot = self.slots.get(&win).and_then(|panel| self.slot_corner(*panel, win, depth));
		let [x, y] = in_slot.unwrap_or_else(|| {
			let place = self.places.get(&win).copied().unwrap_or(Place::Center);
			self.place_box(place, outer, depth)
		});
		Rect::new(x + frame.left, y + frame.top, size[0], size[1])
	}

	/// Where window `win`, in a slot of panel `id`, is placed by the panel, as its frame's top-left corner, if the
	/// panel's shown. `depth` is as for [`Screen::external_rect_within`].
	fn slot_corner(&self, id: PanelId, win: Window, depth: u32) -> Option<[u32; 2]> {
		let PlacedPanel { place, panel } = self.panels.get(&id)?;
		let (size_of, scale) = (|win: &Window| self.slot_size(*win), self.decorations.scale());
		let corner = self.place_box(*place, panel.size(&size_of, scale), depth);
		let placed = panel.place(corner, &size_of, scale);
		placed.into_iter().find(|(slot, _)| **slot == win).map(|(_, corner)| corner)
	}

	/// Panel `id`'s outer box, its frame included, in pixels, if it's shown.
	fn panel_box(&self, id: PanelId) -> Option<Rect<u32>> {
		let PlacedPanel { place, panel } = self.panels.get(&id)?;
		let (size_of, scale) = (|win: &Window| self.slot_size(*win), self.decorations.scale());
		if !panel.is_shown(&size_of) {
			return None;
		}

		let size = panel.size(&size_of, scale);
		let [x, y] = self.place_box(*place, size, 0);
		Some(Rect::new(x, y, size[0], size[1]))
	}

	/// The layer that draws panel `id`'s frame, with its shadow, if the panel's shown.
	fn panel_layer(&self, id: PanelId) -> Option<Layer> {
		let outer = self.panel_box(id)?;
		let PlacedPanel { panel, .. } = self.panels.get(&id)?;
		let (size_of, scale) = (|win: &Window| self.slot_size(*win), self.decorations.scale());

		let corner = [outer.x, outer.y];
		// Counted down from the last id, away from the grids' handles, which identify their layers.
		let mut layer = panel.layer(u64::MAX - id.0, corner, &size_of, scale);
		let style = panel.style();
		layer.shadow = style.shadow(scale).map(|shadow| {
			let area = style.shadow_area(panel.content_box(corner, &size_of, scale), scale);
			LayerShadow { shadow, area: vec![area], radius: style.shadow_radius(scale) }
		});
		Some(layer)
	}

	/// The size of external window `win` with its frame, in pixels, as a panel lays it out, if it's shown.
	fn slot_size(&self, win: Window) -> Option<[u32; 2]> {
		let id = self.external_grid_of(win)?;
		let (grid, cell, frame) = (&self.grids.get(&id)?, self.cell_of(id), self.decorations.frame_of(win));
		Some([grid.width * cell.width + frame.left + frame.right, grid.height * cell.height + frame.top + frame.bottom])
	}

	/// The grid of external window `win`, if it's shown.
	fn external_grid_of(&self, win: Window) -> Option<Grid> {
		let (&grid, _) = self.viewports.iter().find(|(_, viewport)| viewport.win == Some(win))?;
		matches!(self.placements.get(&grid), Some(Placement::External { .. })).then_some(grid)
	}

	/// Where a box `outer` pixels large, an external window or a panel with its frame, goes at `place`, as its frame's
	/// top-left corner. A window it's placed relative to counts from that window's text, inside its frame, border and
	/// winbar, like Neovim's floats do. `depth` is as for [`Screen::external_rect_within`].
	fn place_box(&self, place: Place, outer: [u32; 2], depth: u32) -> [u32; 2] {
		// Above the command line, like Neovim keeps floating windows.
		let screen = self.grids.get(&Grid::GLOBAL).map_or([0, 0], |grid| {
			let rows = (grid.height).saturating_sub(self.command_rows);
			[grid.width * self.cell.width, rows * self.cell.height]
		});

		// A window's text's top-left corner and cells, by its grid, since every window has a viewport.
		let origin = |win: Window| {
			let (&grid, viewport) = self.viewports.iter().find(|(_, viewport)| viewport.win == Some(win))?;
			let Edges { top, left, .. } = viewport.margins;
			let (corner, cell) = match self.placements.get(&grid) {
				// In its own cells, where it's placed, and past a few in a row as if not shown.
				Some(Placement::External { win, .. }) => {
					let rect = (depth < 8).then(|| self.external_rect_within(grid, *win, depth + 1))?;
					([rect.x, rect.y], self.cell_of(grid))
				},
				_ => {
					let (row, col) = self.grid_origin(grid)?;
					([col * self.cell.width, row * self.cell.height], self.cell)
				},
			};
			Some(([corner[0] + left * cell.width, corner[1] + top * cell.height], cell))
		};

		place.position(outer, screen, self.cell, f64::from(self.decorations.scale()), origin)
	}

	/// The grid shown at cell `row`, `col` of the screen, and that cell in it, among the grids on the screen's cells
	/// (not the external windows).
	fn grid_at_cell(&self, row: u32, col: u32) -> Option<GridPosition> {
		let screen_height = self.grids.get(&Grid::GLOBAL).map_or(0, |grid| grid.height);
		let covers = |id: Grid, top: u32, left: u32, bottom: u32| {
			let grid = &self.grids[&id];
			let right = left + grid.width;
			(top..bottom).contains(&row) && (left..right).contains(&col)
		};

		let over = self.stacked().into_iter().rev().find_map(|(id, placement)| {
			let (top, left, bottom) = match placement {
				Placement::Tiled { row, col } => (*row, *col, row + self.grids[&id].height),
				Placement::Float { row, col, mouse: true, .. } => (*row, *col, row + self.grids[&id].height),
				// Only its rows from `row` down show.
				Placement::Message { row, .. } => (*row, 0, screen_height),
				// An external window isn't on the screen's cells.
				Placement::Float { .. } | Placement::External { .. } | Placement::Hidden => return None,
			};
			covers(id, top, left, bottom).then_some((id, top, left))
		});
		let (grid, top, left) =
			over.or_else(|| covers(Grid::GLOBAL, 0, 0, screen_height).then_some((Grid::GLOBAL, 0, 0)))?;
		Some(GridPosition { grid, row: row - top, col: col - left })
	}

	/// The topmost external window at `x`, `y` in pixels, by its grid.
	fn external_at(&self, x: f64, y: f64) -> Option<ExternalHit> {
		let placed = self.stacked();
		// Each panel is drawn right under the first of its windows, so from the top it's met right after that one.
		let mut first_slots: HashMap<PanelId, Grid> = HashMap::new();
		for (id, placement) in &placed {
			if let Placement::External { win, .. } = placement
				&& let Some(panel) = self.slots.get(win)
			{
				first_slots.entry(*panel).or_insert(*id);
			}
		}
		let inside = |rect: Rect<u32>| {
			(f64::from(rect.x)..f64::from(rect.right())).contains(&x)
				&& (f64::from(rect.y)..f64::from(rect.bottom())).contains(&y)
		};

		placed.into_iter().rev().find_map(|(id, placement)| {
			let Placement::External { win, .. } = placement else { return None };
			if inside(self.external_rect(id, *win)) {
				return Some(ExternalHit::Window(id));
			}
			let panel = self.slots.get(win).filter(|panel| first_slots.get(panel) == Some(&id))?;
			inside(self.panel_box(*panel)?).then_some(ExternalHit::Panel)
		})
	}

	/// The cell of the screen at `x`, `y` in pixels, as (row, column), if it's on the screen's side of the window's
	/// top-left corner.
	fn screen_cell(&self, x: f64, y: f64) -> Option<(u32, u32)> {
		let row = (y / f64::from(self.cell.height)).floor();
		let col = (x / f64::from(self.cell.width)).floor();
		(row >= 0.0 && col >= 0.0).then_some((row as u32, col as u32))
	}

	/// What grid 1's cell `row`, `col` is, which is a window's separator right of it, or its status line below it.
	fn border_at(&self, row: u32, col: u32) -> Pointer {
		let windows = self.placements.iter().filter_map(|(id, placement)| match placement {
			Placement::Tiled { row, col } => Some((*row, *col, self.grids.get(id)?)),
			_ => None,
		});

		let mut pointer = Pointer::Arrow;
		for (top, left, grid) in windows {
			let (bottom, right) = (top + grid.height, left + grid.width);
			// A status line wins where it meets a separator.
			if row == bottom && (left..=right).contains(&col) {
				return Pointer::ResizeRows;
			}
			if col == right && (top..bottom).contains(&row) {
				pointer = Pointer::ResizeColumns;
			}
		}
		pointer
	}

	/// The cell of the screen where grid `id`'s top-left cell is shown, if the grid is shown on the screen's cells (an
	/// external window isn't).
	fn grid_origin(&self, id: Grid) -> Option<(u32, u32)> {
		if id == Grid::GLOBAL {
			return self.grids.contains_key(&Grid::GLOBAL).then_some((0, 0));
		}
		match self.placements.get(&id)? {
			Placement::Tiled { row, col } | Placement::Float { row, col, .. } => Some((*row, *col)),
			Placement::Message { row, .. } => Some((*row, 0)),
			Placement::External { .. } | Placement::Hidden => None,
		}
	}

	/// The cell of the screen the cursor in grid `cursor_grid` is in, or the top-left one if that grid isn't on the
	/// screen's cells.
	fn cursor_cell(&self, cursor_grid: Grid) -> (u32, u32) {
		let cursor = self.grids.get(&cursor_grid).and_then(|grid| {
			let (row, col) = self.grid_origin(cursor_grid)?;
			Some((row + grid.cursor_row, col + grid.cursor_col))
		});
		cursor.unwrap_or((0, 0))
	}
}

impl Screen {
	/// Keeps the first `height` rows of `layer`, if it's taller.
	fn clip_rows(layer: &mut Layer, height: u32) {
		let Layer { height: layer_height, width, cells, cursor, .. } = layer;
		if *layer_height <= height {
			return;
		}

		*layer_height = height;
		cells.truncate((height * *width) as usize);
		if cursor.is_some_and(|cursor| cursor.row >= height) {
			*cursor = None;
		}
	}
}

#[cfg(test)]
mod tests {
	use renderer::{Edges, Layer, Shadow};
	use rpc::neovim::{
		CellText, Grid, GridCell, GridDestroyEvent, GridLineEvent, HlAttrDefineEvent, HlAttrs, HlGroupSetEvent, HlId,
		RedrawNotification, WinCloseEvent, WinHideEvent, WinViewportMarginsEvent, Window,
	};
	use rpc::sarthi::{Animation, ScrollAnimationSettings, ScrollOverride, Span};
	use serde::de::IgnoredAny;
	use text::{CellSize, FontId};

	use crate::test_events::{
		CELL, FG, external, float, float_at_level, flush, goto, line, messages, middle, placement, resize, screen,
		scroll_of, shadow_of, viewport, win_of, win_pos,
	};
	use rpc::sarthi::PanelId;
	use ui::{Align, Container, Direction, FrameStyle, Node, Panel};

	use crate::{Anchor, Editor, FloatStyle, GridPosition, OutlineStyle, Place, Pointer, Redraw, Relative};

	#[test]
	fn windows_are_drawn_once_placed() {
		let mut editor = screen();
		assert_eq!(placement(&flush(&mut editor, vec![])), [(1, 0, 0, 5)]);
		assert_eq!(placement(&flush(&mut editor, vec![win_pos(2, 0, 6)])), [(1, 0, 0, 5), (2, 0, 6, 3)]);
	}

	#[test]
	fn floats_come_after_windows_in_neovims_order() {
		let mut editor = screen();
		let events = vec![
			resize(6, 3, 2),
			resize(7, 3, 2),
			resize(9, 2, 2),
			float(6, 1, 1, 2),
			float(7, 2, 2, 1),
			win_pos(9, 3, 0),
			win_pos(2, 0, 6),
		];

		let ids: Vec<u64> = placement(&flush(&mut editor, events)).iter().map(|(id, ..)| *id).collect();
		assert_eq!(ids, [1, 2, 9, 7, 6]);
	}

	#[test]
	fn message_grid_shows_from_its_row_down() {
		let mut editor = screen();
		// Like Neovim, the message grid is as large as the screen.
		editor.apply(vec![resize(3, 10, 5), line(3, 0, "hello")]);
		assert_eq!(placement(&flush(&mut editor, vec![messages(4, false, 1)])), [(1, 0, 0, 5), (3, 4, 0, 1)]);

		// Scrolled up over the windows: a separator line in MsgSeparator above the messages.
		let separator = HlAttrs { foreground: Some(0x00FF00), ..crate::highlight::tests::attrs() };
		let events = vec![
			RedrawNotification::HlAttrDefine(vec![HlAttrDefineEvent {
				id: HlId(9),
				rgb_attr: separator.clone(),
				cterm_attr: separator,
				info: vec![],
			}]),
			RedrawNotification::HlGroupSet(vec![HlGroupSetEvent {
				name: String::from("MsgSeparator"),
				hl_id: HlId(9),
			}]),
			messages(2, true, 1),
		];
		let redraw = flush(&mut editor, events);
		let separator_id = u64::from(u32::MAX) + 1;
		assert_eq!(placement(&redraw), [(1, 0, 0, 5), (separator_id, 1, 0, 1), (3, 2, 0, 3)]);

		let Layer { cells, .. } = &redraw.layers[1];
		assert!(
			cells
				.iter()
				.all(|cell| cell.text.as_str() == "─" && cell.style.foreground == 0x00FF00)
		);
		assert_eq!(cells.len(), 10);
	}

	#[test]
	fn hidden_closed_and_destroyed_grids() {
		let mut editor = screen();
		flush(&mut editor, vec![win_pos(2, 0, 6)]);

		let hide = RedrawNotification::WinHide(vec![WinHideEvent { grid: Grid(2) }]);
		assert_eq!(placement(&flush(&mut editor, vec![hide])), [(1, 0, 0, 5)]);
		assert_eq!(placement(&flush(&mut editor, vec![win_pos(2, 1, 6)])), [(1, 0, 0, 5), (2, 1, 6, 3)]);

		let close = RedrawNotification::WinClose(vec![WinCloseEvent { grid: Grid(2) }]);
		let destroy = RedrawNotification::GridDestroy(vec![GridDestroyEvent { grid: Grid(2) }]);
		assert_eq!(placement(&flush(&mut editor, vec![close, destroy])), [(1, 0, 0, 5)]);
		// A destroyed grid takes events no more.
		assert_eq!(editor.apply(vec![line(2, 0, "x"), RedrawNotification::Flush]), None);
	}

	#[test]
	fn cursor_is_drawn_in_its_window() {
		let mut editor = screen();
		let redraw = flush(&mut editor, vec![win_pos(2, 0, 6), line(2, 0, "ab"), goto(2, 0, 1)]);

		let cursor = |index: usize| {
			let layer = &redraw.layers[index];
			layer.cursor.map(|cursor| (cursor.row, cursor.col))
		};
		// On "b" in the window, and not in grid 1.
		assert_eq!((cursor(0), cursor(1)), (None, Some((0, 1))));
	}

	#[test]
	fn a_scroll_is_part_of_its_redraw() {
		let mut editor = screen();
		flush(&mut editor, vec![win_pos(2, 0, 0), viewport(2, 100, 0)]);

		// Scrolls add up until the redraw ends.
		let redraw = flush(&mut editor, vec![viewport(2, 100, 2), viewport(2, 100, 1), line(2, 0, "a")]);
		assert_eq!(scroll_of(&redraw, 2), Some((3, 0, 3, 0, 4)));
		assert_eq!(scroll_of(&redraw, 1), None);

		// The next redraw didn't scroll.
		assert_eq!(scroll_of(&flush(&mut editor, vec![line(2, 0, "b")]), 2), None);

		// A redraw without changes drops its scroll, so the next one doesn't slide.
		editor.apply(vec![viewport(2, 100, 1), RedrawNotification::Flush]);
		assert_eq!(scroll_of(&flush(&mut editor, vec![line(2, 0, "c")]), 2), None);
	}

	#[test]
	fn margins_dont_scroll() {
		let mut editor = screen();
		let margins = WinViewportMarginsEvent { grid: Grid(2), win: IgnoredAny, top: 1, bottom: 0, left: 1, right: 1 };
		flush(
			&mut editor,
			vec![win_pos(2, 0, 0), RedrawNotification::WinViewportMargins(vec![margins]), viewport(2, 9, 0)],
		);

		let redraw = flush(&mut editor, vec![viewport(2, 9, -1), line(2, 1, "a")]);
		assert_eq!(scroll_of(&redraw, 2), Some((-1, 1, 3, 1, 3)));
	}

	#[test]
	fn another_buffer_doesnt_scroll() {
		let mut editor = screen();
		// Neovim reports the first viewport of a window, and switching buffers, as scrolls.
		let redraw = flush(&mut editor, vec![win_pos(2, 0, 0), viewport(2, 500, 243)]);
		assert_eq!(scroll_of(&redraw, 2), None);
		let redraw = flush(&mut editor, vec![viewport(2, 300, -294), line(2, 0, "a")]);
		assert_eq!(scroll_of(&redraw, 2), None);
	}

	#[test]
	fn a_see_through_window_shows_through_the_default_background() {
		let blends = |redraw: &Redraw, id: u64| {
			let layer = redraw.layers.iter().find(|layer| layer.id == id).unwrap();
			layer.cells.iter().map(|cell| cell.blend).collect::<Vec<_>>()
		};
		let mut editor = screen();
		flush(&mut editor, vec![resize(3, 2, 1), win_pos(2, 0, 0), float(3, 1, 1, 1)]);
		editor.set_see_through(true);
		// In the window, a cell with its own background stays opaque.
		let attrs = crate::highlight::tests::attrs;
		let rgb_attr = HlAttrs { background: Some(0x123456), ..attrs() };
		let colored = HlAttrDefineEvent { id: HlId(1), rgb_attr, cterm_attr: attrs(), info: vec![] };
		let cell = GridCell { text: CellText::from("a").unwrap(), hl_id: Some(HlId(1)), repeat: None };
		let line = GridLineEvent { grid: Grid(2), row: 0, col_start: 0, cells: vec![cell], wrap: false };
		let events = vec![RedrawNotification::HlAttrDefine(vec![colored]), RedrawNotification::GridLine(vec![line])];
		let redraw = flush(&mut editor, events);

		assert_eq!(&blends(&redraw, 2)[..2], [0, 100]);
		assert!(blends(&redraw, 1).iter().all(|blend| *blend == 100));
		// The float keeps its background.
		assert_eq!(blends(&redraw, 3), [0, 0]);

		editor.set_see_through(false);
		assert!(blends(&flush(&mut editor, vec![]), 1).iter().all(|blend| *blend == 0));
	}

	#[test]
	fn a_see_through_window_hides_what_grid_1_has_under_it() {
		// Neovim leaves an old separator in grid 1, where window 2 now is.
		let mut editor = screen();
		flush(&mut editor, vec![line(1, 0, "  |"), line(1, 4, "  |"), win_pos(2, 0, 0)]);
		let grid_1 = |redraw: &Redraw| {
			let layer = redraw.layers.iter().find(|layer| layer.id == 1).unwrap();
			layer
				.cells
				.iter()
				.take(3)
				.map(|cell| (cell.text.as_str().to_owned(), cell.blend))
				.collect::<Vec<_>>()
		};

		// Opaque, the window hides it.
		let redraw = flush(&mut editor, vec![line(2, 0, "a")]);
		assert_eq!(grid_1(&redraw)[2], (String::from("|"), 0));

		// See-through, grid 1 is blank under the window: only the window shows there.
		editor.set_see_through(true);
		let redraw = flush(&mut editor, vec![]);
		assert_eq!(grid_1(&redraw)[2], (String::from(" "), 100));
		// Outside the window, grid 1 keeps what it shows.
		let layer = redraw.layers.iter().find(|layer| layer.id == 1).unwrap();
		assert_eq!(layer.cells[4 * 10 + 2].text.as_str(), "|");
	}

	#[test]
	fn the_pointer_follows_whats_under_it() {
		// A 4×3 window at the top-left of the 10×5 screen: its separator is column 4, its status line row 3.
		let mut editor = screen();
		flush(&mut editor, vec![win_pos(2, 0, 0)]);
		let (x, y) = middle(0, 0);
		assert_eq!(editor.pointer_at(x, y), Pointer::Arrow, "the mouse is off");

		editor.apply(vec![RedrawNotification::MouseOn]);
		let at = |row, col| {
			let (x, y) = middle(row, col);
			editor.pointer_at(x, y)
		};
		assert_eq!((at(0, 0), at(2, 3)), (Pointer::Text, Pointer::Text));
		assert_eq!((at(0, 4), at(2, 4)), (Pointer::ResizeColumns, Pointer::ResizeColumns));
		assert_eq!((at(3, 0), at(3, 3)), (Pointer::ResizeRows, Pointer::ResizeRows));
		// Where they meet, and away from both.
		assert_eq!((at(3, 4), at(4, 8), at(1, 7)), (Pointer::ResizeRows, Pointer::Arrow, Pointer::Arrow));
	}

	#[test]
	fn external_windows_are_centered_over_everything() {
		let mut editor = screen();
		editor.set_default_float_style(FloatStyle {
			shadow: Some(Shadow { blur: 8.0, offset: [0.0, 0.0], color: 0, opacity: 0.5 }),
			..FloatStyle::default()
		});
		// A float and a 4×2 external window: the screen is 80×80 pixels, the window 32×32.
		let events = vec![resize(3, 2, 1), float(3, 0, 0, 5), resize(4, 4, 2), external(4)];
		let redraw = flush(&mut editor, events);
		let ids: Vec<u64> = redraw.layers.iter().map(|layer| layer.id).collect();
		assert_eq!(ids, [1, 3, 4]);
		let window = &redraw.layers[2];
		assert_eq!((window.x, window.y), (24, 24));
		// Its own shadow, under it.
		assert_eq!(shadow_of(&redraw, 4), Some(vec![[3, 1, 4, 2]]));

		// A larger window is centered again.
		let redraw = flush(&mut editor, vec![resize(4, 8, 4), external(4)]);
		let window = &redraw.layers[2];
		assert_eq!((window.x, window.y), (8, 8));
	}

	#[test]
	fn external_windows_go_where_placed() {
		let mut editor = screen();
		let at = |redraw: &Redraw| {
			let layer = redraw.layers.iter().find(|layer| layer.id == 4).unwrap();
			(layer.x, layer.y)
		};
		// A 2×1 external window a row below window 2's top-left corner.
		flush(&mut editor, vec![win_pos(2, 1, 6), viewport(2, 10, 0), resize(4, 2, 1), external(4)]);
		let below = Place::Relative {
			relative: Relative::Win(win_of(2)),
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(4), below);
		assert_eq!(at(&editor.refresh().expect("placed")), (6 * 8, 2 * 16));

		// It follows the window.
		assert_eq!(at(&flush(&mut editor, vec![win_pos(2, 2, 0)])), (0, 3 * 16));

		// Placed by the cursor, it goes where the cursor is, and stays there.
		flush(&mut editor, vec![goto(1, 3, 4)]);
		let cursor = Place::Relative {
			relative: Relative::Cursor,
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(4), cursor);
		assert_eq!(at(&editor.refresh().expect("placed")), (4 * 8, 4 * 16));
		assert_eq!(at(&flush(&mut editor, vec![goto(1, 0, 0)])), (4 * 8, 4 * 16));

		// Relative to external window 5, at the top left with cells of its own (10×20): in those cells.
		let events = vec![viewport(5, 10, 0), resize(5, 2, 1), external(5)];
		flush(&mut editor, events);
		editor.set_external_font(win_of(5), Some((FontId::MAIN, CellSize { width: 10, height: 20 })));
		let top_left = Place::Relative {
			relative: Relative::Editor,
			anchor: Anchor::NorthWest,
			row: 0.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(5), top_left);
		let below = Place::Relative {
			relative: Relative::Win(win_of(5)),
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 2.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(4), below);
		assert_eq!(at(&editor.refresh().expect("placed")), (2 * 10, 20));
		// Counted from 5's text, inside its padding, like from inside a float's border.
		editor.set_float_style(win_of(5), FloatStyle { padding: Some(Edges::all(4.0)), ..FloatStyle::default() });
		assert_eq!(at(&editor.refresh().expect("padded")), (2 * 10 + 4, 20 + 4));

		// Placed relative to each other: no loop, centered past a few.
		editor.set_external_place(
			win_of(5),
			Place::Relative {
				relative: Relative::Win(win_of(4)),
				anchor: Anchor::NorthWest,
				row: 0.0,
				col: 0.0,
				offset: [0.0; 2],
				fixed: false,
			},
		);
		let _ = editor.refresh();
	}

	#[test]
	fn the_mouse_over_an_external_window() {
		let mut editor = screen();
		// A 4×2 external window, centered at (24, 24) on the 80×80 pixel screen, over window grid 2.
		flush(&mut editor, vec![win_pos(2, 0, 0), resize(4, 4, 2), external(4), RedrawNotification::MouseOn]);
		let cell = |grid, row, col| Some(GridPosition { grid: Grid(grid), row, col });
		assert_eq!(editor.grid_at(24.0, 24.0), cell(4, 0, 0));
		assert_eq!(editor.grid_at(24.0 + 3.0 * 8.0 + 1.0, 24.0 + 16.0 + 1.0), cell(4, 1, 3));
		assert_eq!(editor.pointer_at(30.0, 30.0), Pointer::Text);
		// Next to it, what's below it.
		assert_eq!(editor.grid_at(23.0, 24.0), cell(2, 1, 2));

		// Its cells reach past it, e.g. for a drag: two rows and three columns before its top-left corner.
		assert_eq!(editor.grid_cell(Grid(4), 0.0, 0.0), Some((-2, -3)));
		assert_eq!(editor.grid_cell(Grid(2), 8.0, 16.0), Some((1, 1)));
		assert_eq!(editor.grid_cell(Grid(9), 0.0, 0.0), None);
	}

	#[test]
	fn an_external_window_in_fonts_of_its_own() {
		let mut editor = screen();
		flush(&mut editor, vec![resize(4, 4, 2), external(4)]);
		// Cells of 10×20 pixels: 40×40 for its 4×2 cells, centered on the 80×80 pixel screen.
		let cell = CellSize { width: 10, height: 20 };
		editor.set_external_font(win_of(4), Some((FontId::MAIN, cell)));
		assert_eq!(editor.external_fonts().collect::<Vec<_>>(), [win_of(4)]);
		let redraw = editor.refresh().expect("its cells changed");
		let window = redraw.layers.iter().find(|layer| layer.id == 4).unwrap();
		assert_eq!((window.x, window.y, window.cell), (20, 20, cell));
		// The mouse goes by its cells too.
		assert_eq!(editor.grid_at(20.0 + 10.0 + 1.0, 20.0 + 1.0), Some(GridPosition { grid: Grid(4), row: 0, col: 1 }));

		// Back to the main fonts.
		editor.set_external_font(win_of(4), None);
		let redraw = editor.refresh().expect("its cells changed");
		let window = redraw.layers.iter().find(|layer| layer.id == 4).unwrap();
		assert_eq!(window.cell, CELL);
	}

	#[test]
	fn external_windows_keep_their_order() {
		let mut editor = screen();
		let events = vec![resize(4, 2, 1), resize(5, 2, 1), external(4), external(5)];
		flush(&mut editor, events);
		// Neovim sends the first again, e.g. after a tab switch: it stays under the second.
		let redraw = flush(&mut editor, vec![external(4)]);
		let ids: Vec<u64> = redraw.layers.iter().map(|layer| layer.id).collect();
		assert_eq!(ids, [1, 4, 5]);

		// Closed, it's gone.
		let closed = RedrawNotification::WinClose(vec![WinCloseEvent { grid: Grid(4) }]);
		let redraw = flush(&mut editor, vec![closed]);
		assert_eq!(redraw.layers.len(), 2);
	}

	#[test]
	fn layers_are_placed_in_pixels() {
		let mut editor = screen();
		let redraw = flush(&mut editor, vec![win_pos(2, 1, 6)]);
		let window = &redraw.layers[1];
		assert_eq!((window.x, window.y, window.cell), (6 * 8, 16, CELL));

		// A new cell size moves and resizes them.
		let cell = CellSize { width: 10, height: 20 };
		editor.set_cell_size(cell);
		let redraw = editor.refresh().expect("the cell size changed");
		let window = &redraw.layers[1];
		assert_eq!((window.x, window.y, window.cell), (60, 20, cell));
		assert_eq!(editor.refresh(), None, "nothing changed since");
	}

	#[test]
	fn outlines_around_external_windows() {
		let mut editor = screen();
		let outline_of = |redraw: &Redraw, id: u64| {
			let layer = redraw.layers.iter().find(|layer| layer.id == id).unwrap();
			layer.outline
		};
		// A float and an external window; none until a style has one.
		let events = vec![resize(3, 2, 1), float(3, 0, 0, 1), resize(4, 2, 1), external(4)];
		let redraw = flush(&mut editor, events);
		assert_eq!((outline_of(&redraw, 3), outline_of(&redraw, 4)), (None, None));

		// In the highlight group's text color, here the default one, in physical pixels.
		let outline = |width| Some(OutlineStyle { width, highlight: String::from("FloatBorder"), color: None });
		editor.set_default_float_style(FloatStyle { outline: outline(2.0), ..FloatStyle::default() });
		editor.set_scale(1.5);
		let redraw = editor.refresh().expect("outlines changed");
		let drawn = Some(renderer::Outline { width: 3.0, color: FG });
		// Never around floats, which Neovim places without room for it, tiled windows or the screen.
		assert_eq!((outline_of(&redraw, 3), outline_of(&redraw, 4)), (None, drawn));
		assert_eq!(outline_of(&redraw, 1), None);

		// A window's own style: one of its own, or none; a float's own still none.
		editor.set_float_style(win_of(3), FloatStyle { outline: outline(3.0), ..FloatStyle::default() });
		editor.set_float_style(win_of(4), FloatStyle { outline: outline(3.0), ..FloatStyle::default() });
		let redraw = editor.refresh().expect("their styles changed");
		let thick = Some(renderer::Outline { width: 4.5, color: FG });
		assert_eq!((outline_of(&redraw, 3), outline_of(&redraw, 4)), (None, thick));
		editor.set_float_style(win_of(4), FloatStyle::default());
		assert_eq!(outline_of(&editor.refresh().expect("its style changed"), 4), None);

		// In the color Lua found for its group, which the editor may not know.
		let green = OutlineStyle { width: 1.0, highlight: String::from("Comment"), color: Some(0x00FF00) };
		editor.set_float_style(win_of(4), FloatStyle { outline: Some(green), ..FloatStyle::default() });
		let redraw = editor.refresh().expect("its style changed");
		assert_eq!(outline_of(&redraw, 4), Some(renderer::Outline { width: 1.5, color: 0x00FF00 }));
	}

	#[test]
	fn rounded_corners_of_external_windows() {
		let mut editor = screen();
		let shadow = Some(Shadow { blur: 8.0, offset: [0.0, 0.0], color: 0, opacity: 0.5 });
		editor.set_default_float_style(FloatStyle { shadow, ..FloatStyle::default() });
		let radius_of = |redraw: &Redraw, id: u64| {
			let layer = redraw.layers.iter().find(|layer| layer.id == id).unwrap();
			(layer.corner_radius, layer.shadow.as_ref().map(|shadow| shadow.radius))
		};
		// A lone float, two floats side by side at another level, and an external window.
		let events = vec![
			resize(3, 2, 1),
			float_at_level(3, 0, 0, 1, 50),
			resize(5, 2, 1),
			float_at_level(5, 2, 0, 2, 60),
			resize(6, 2, 1),
			float_at_level(6, 2, 2, 3, 60),
			resize(4, 2, 1),
			external(4),
		];
		let redraw = flush(&mut editor, events);
		assert_eq!(radius_of(&redraw, 3), (0.0, Some(0.0)), "square until a style rounds them");

		editor.set_default_float_style(FloatStyle { shadow, corners: Some(3.0), ..FloatStyle::default() });
		editor.set_scale(2.0);
		let redraw = editor.refresh().expect("corners changed");
		// In physical pixels, and the shadow too.
		assert_eq!(radius_of(&redraw, 4), (6.0, Some(6.0)));
		// Never floats', which Neovim places in its cells, alone or side by side, nor the screen's or tiled windows'.
		assert_eq!(radius_of(&redraw, 3), (0.0, Some(0.0)));
		assert_eq!((radius_of(&redraw, 5), radius_of(&redraw, 6)), ((0.0, Some(0.0)), (0.0, None)));
		assert_eq!(radius_of(&redraw, 1).0, 0.0);

		// A window's own radius, with the shadow round its outline.
		let outline = Some(OutlineStyle { width: 1.0, highlight: String::from("FloatBorder"), color: None });
		editor.set_float_style(
			win_of(4),
			FloatStyle { shadow, outline, corners: Some(5.0), padding: None, parent: None, ..FloatStyle::default() },
		);
		let redraw = editor.refresh().expect("their styles changed");
		assert_eq!(radius_of(&redraw, 4), (10.0, Some(12.0)));
	}

	#[test]
	fn padding_around_external_windows() {
		let mut editor = screen();
		let shadow = Some(Shadow { blur: 8.0, offset: [0.0, 0.0], color: 0, opacity: 0.5 });
		editor.set_default_float_style(FloatStyle { shadow, ..FloatStyle::default() });
		let padding_of = |redraw: &Redraw, id: u64| {
			let layer = redraw.layers.iter().find(|layer| layer.id == id).unwrap();
			let area = layer
				.shadow
				.as_ref()
				.map(|shadow| shadow.area.iter().map(|&rect| <[u32; 4]>::from(rect)).collect::<Vec<_>>());
			(<[u32; 4]>::from(layer.padding), area)
		};
		// A float at row 1, column 1, and an external window at the top left; none until a style has it.
		let events = vec![resize(3, 2, 1), float(3, 1, 1, 1), resize(4, 2, 1), external(4)];
		flush(&mut editor, events);
		let place = Place::Relative {
			relative: Relative::Editor,
			anchor: Anchor::NorthWest,
			row: 0.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(4), place);
		let redraw = editor.refresh().expect("placed");
		assert_eq!(padding_of(&redraw, 3), ([0; 4], Some(vec![[8, 16, 16, 16]])));
		assert_eq!(padding_of(&redraw, 4), ([0; 4], Some(vec![[0, 0, 16, 16]])));

		// In whole physical pixels; the shadow is cast from around it, and the outline around that.
		let outline = Some(OutlineStyle { width: 1.0, highlight: String::from("FloatBorder"), color: None });
		let style = FloatStyle { shadow, outline, padding: Some(Edges::all(3.0)), ..FloatStyle::default() };
		editor.set_default_float_style(style.clone());
		editor.set_scale(2.0);
		let redraw = editor.refresh().expect("padding changed");
		// The external window's cells move 8 pixels away from its anchor (NW), so its frame starts where it's placed.
		assert_eq!(padding_of(&redraw, 4), ([6; 4], Some(vec![[0, 0, 32, 32]])));
		// Never a float's, which Neovim places without room for it, nor the screen's or tiled windows'.
		assert_eq!(padding_of(&redraw, 3), ([0; 4], Some(vec![[8, 16, 16, 16]])));
		assert_eq!(padding_of(&redraw, 1).0, [0; 4]);

		// A window's own size, or none.
		editor.set_float_style(win_of(4), FloatStyle { padding: Some(Edges::all(1.0)), ..style.clone() });
		let redraw = editor.refresh().expect("its style changed");
		assert_eq!(padding_of(&redraw, 4).0, [2; 4]);

		// Each side its own: top 1, right 2, bottom 3, left 4, so 2, 4, 6 and 8 pixels, and the shadow grows by each
		// side's.
		editor.set_float_style(win_of(4), FloatStyle { padding: Some(Edges::from([1.0, 2.0, 3.0, 4.0])), ..style });
		let redraw = editor.refresh().expect("its padding changed");
		assert_eq!(padding_of(&redraw, 4), ([2, 4, 6, 8], Some(vec![[0, 0, 32, 28]])));
		editor.set_float_style(win_of(4), FloatStyle { shadow, ..FloatStyle::default() });
		assert_eq!(padding_of(&editor.refresh().expect("none"), 4).0, [0; 4]);

		// In the window's own background, whatever its cells', or Neovim's default one until known.
		let background_of = |redraw: &Redraw| {
			let layer = redraw.layers.iter().find(|layer| layer.id == 4).unwrap();
			layer.padding_background
		};
		editor.set_float_style(win_of(4), FloatStyle { padding: Some(Edges::all(1.0)), ..FloatStyle::default() });
		assert_eq!(background_of(&editor.refresh().expect("padded")), (editor.background(), 0));
		let own = FloatStyle {
			padding: Some(Edges::all(1.0)),
			background: Some(0x123456),
			blend: 30,
			..FloatStyle::default()
		};
		editor.set_float_style(win_of(4), own);
		assert_eq!(background_of(&editor.refresh().expect("its background")), (0x123456, 30));
	}

	#[test]
	fn external_windows_are_laid_out_like_floats_with_a_border() {
		let mut editor = screen();
		// Window 2 at row 1 with a winbar, and a 2×1 external window with 4 pixels of padding, on the 80×80 pixel
		// screen.
		let margins = WinViewportMarginsEvent { grid: Grid(2), win: IgnoredAny, top: 1, bottom: 0, left: 0, right: 0 };
		let events = vec![
			resize(2, 10, 3),
			win_pos(2, 1, 0),
			viewport(2, 9, 0),
			RedrawNotification::WinViewportMargins(vec![margins]),
			resize(4, 2, 1),
			external(4),
		];
		flush(&mut editor, events);
		editor.set_float_style(win_of(4), FloatStyle { padding: Some(Edges::all(4.0)), ..FloatStyle::default() });
		let at = |editor: &mut Editor, place| {
			editor.set_external_place(win_of(4), place);
			let redraw = editor.refresh().expect("placed");
			let layer = redraw.layers.iter().find(|layer| layer.id == 4).unwrap();
			(layer.x, layer.y)
		};
		let place = |relative, row, col, fixed| Place::Relative {
			relative,
			anchor: Anchor::NorthWest,
			row,
			col,
			offset: [0.0; 2],
			fixed,
		};

		// From window 2's text, below its winbar; its frame there, its cells inside it.
		assert_eq!(at(&mut editor, place(Relative::Win(win_of(2)), 0.0, 0.0, false)), (4, 2 * 16 + 4));
		// Kept on the screen with its frame: 24×24 pixels at most at 56, 56.
		assert_eq!(at(&mut editor, place(Relative::Editor, 4.0, 9.0, false)), (60, 60));
		// Above the command line.
		editor.set_command_rows(1);
		assert_eq!(at(&mut editor, place(Relative::Editor, 4.0, 9.0, false)), (60, 44));
		// `fixed`: not moved sideways, so cut off on the right.
		assert_eq!(at(&mut editor, place(Relative::Editor, 4.0, 9.0, true)), (9 * 8 + 4, 44));
	}

	#[test]
	fn external_windows_placed_together_share_a_shadow() {
		let mut editor = screen();
		let shadow = Shadow { blur: 8.0, offset: [0.0, 0.0], color: 0, opacity: 0.5 };
		editor.set_default_float_style(FloatStyle { shadow: Some(shadow), ..FloatStyle::default() });
		// 2×1 external windows: 4 at the top left, 5 just below it, and 6 on its own, centered.
		let mut events = vec![];
		for id in 4..=6 {
			events.extend([viewport(id, 10, 0), resize(id, 2, 1), external(id)]);
		}
		flush(&mut editor, events);
		let at = |relative, row| Place::Relative {
			relative,
			anchor: Anchor::NorthWest,
			row,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(4), at(Relative::Editor, 0.0));
		editor.set_external_place(win_of(5), at(Relative::Win(win_of(4)), 1.0));
		let redraw = editor.refresh().expect("placed");

		// One shadow under 4 and 5, drawn with 4, the first; 6 has its own.
		assert_eq!(shadow_of(&redraw, 4), Some(vec![[0, 0, 2, 1], [0, 1, 2, 1]]));
		assert_eq!(shadow_of(&redraw, 5), None);
		assert_eq!(shadow_of(&redraw, 6).map(|area| area.len()), Some(1));
	}

	#[test]
	fn a_float_stays_in_its_cells() {
		let mut editor = screen();
		let outline = Some(OutlineStyle { width: 2.0, highlight: String::from("FloatBorder"), color: None });
		editor.set_default_float_style(FloatStyle { outline, padding: Some(Edges::all(2.0)), ..FloatStyle::default() });

		// Placed at row 2, column 2: drawn there whatever its style, with no frame to move it.
		let redraw = flush(&mut editor, vec![resize(3, 2, 1), float(3, 2, 2, 1)]);
		let layer = redraw.layers.iter().find(|layer| layer.id == 3).unwrap();
		assert_eq!((layer.x, layer.y, layer.padding, layer.outline), (2 * 8, 2 * 16, Edges::default(), None));

		// The mouse finds its cells where Neovim placed them.
		assert_eq!(editor.grid_at(17.0, 33.0), Some(GridPosition { grid: Grid(3), row: 0, col: 0 }));
		assert_eq!(editor.grid_at(25.0, 33.0), Some(GridPosition { grid: Grid(3), row: 0, col: 1 }));
	}

	#[test]
	fn the_shadow_is_cast_from_the_outline() {
		let mut editor = screen();
		let shadow = Shadow { blur: 8.0, offset: [0.0, 0.0], color: 0, opacity: 0.5 };
		let outline = Some(OutlineStyle { width: 2.0, highlight: String::from("FloatBorder"), color: None });
		editor.set_default_float_style(FloatStyle {
			shadow: Some(shadow),
			outline,
			corners: None,
			padding: None,
			parent: None,
			..FloatStyle::default()
		});
		flush(&mut editor, vec![resize(3, 2, 1), external(3)]);
		let place = Place::Relative {
			relative: Relative::Editor,
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 1.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(3), place);
		let redraw = editor.refresh().expect("placed");

		// The external window's cells and 2 pixels around them, which the outline covers: it doesn't hide the shadow's
		// edge. The cells moved by those 2 pixels from where it's placed, so the outline starts there.
		let layer = redraw.layers.iter().find(|layer| layer.id == 3).unwrap();
		let area = layer.shadow.as_ref().map(|shadow| shadow.area.clone());
		assert_eq!(area, Some(vec![renderer::Rect::new(CELL.width, CELL.height, 2 * CELL.width + 4, CELL.height + 4)]));
	}

	#[test]
	fn floating_windows_have_the_shadow() {
		let shadow = Shadow { blur: 8.0, offset: [0.0, 2.0], color: 0, opacity: 0.5 };
		let mut editor = screen();
		flush(&mut editor, vec![resize(3, 2, 1), win_pos(2, 0, 0), float(3, 1, 1, 1)]);

		// None until set.
		let redraw = flush(&mut editor, vec![line(3, 0, "a")]);
		assert_eq!(shadow_of(&redraw, 3), None);

		editor.set_default_float_style(FloatStyle {
			shadow: Some(shadow),
			outline: None,
			corners: None,
			padding: None,
			parent: None,
			..FloatStyle::default()
		});
		let redraw = flush(&mut editor, vec![line(3, 0, "b")]);
		// The float has it, under its own cells; the window doesn't.
		assert_eq!((shadow_of(&redraw, 3), shadow_of(&redraw, 2)), (Some(vec![[1, 1, 2, 1]]), None));

		// A float left out, until it isn't: either is a change to draw.
		editor.set_float_style(
			win_of(3),
			FloatStyle {
				shadow: None,
				outline: None,
				corners: None,
				padding: None,
				parent: None,
				..FloatStyle::default()
			},
		);
		assert_eq!(shadow_of(&flush(&mut editor, vec![]), 3), None);
		editor.set_float_style(
			win_of(3),
			FloatStyle {
				shadow: Some(shadow),
				outline: None,
				corners: None,
				padding: None,
				parent: None,
				..FloatStyle::default()
			},
		);
		assert!(shadow_of(&flush(&mut editor, vec![]), 3).is_some());

		// Changes on sarthi's side show without waiting for Neovim's next redraw, and only if there are any.
		assert_eq!(editor.refresh(), None);
		editor.set_float_style(
			win_of(3),
			FloatStyle {
				shadow: None,
				outline: None,
				corners: None,
				padding: None,
				parent: None,
				..FloatStyle::default()
			},
		);
		let redraw = editor.refresh().expect("the shadow changed");
		assert_eq!(shadow_of(&redraw, 3), None);

		// Forgotten with the float's grid.
		flush(&mut editor, vec![RedrawNotification::GridDestroy(vec![GridDestroyEvent { grid: Grid(3) }])]);
		let default = editor.screen.decorations.style_of(win_of(999));
		assert_eq!(editor.screen.decorations.style_of(win_of(3)), default);
	}

	#[test]
	fn floats_at_one_level_share_a_shadow() {
		let mut editor = screen();
		let shadow = Shadow { blur: 8.0, offset: [0.0, 0.0], color: 0, opacity: 0.5 };
		editor.set_default_float_style(FloatStyle {
			shadow: Some(shadow),
			outline: None,
			corners: None,
			padding: None,
			parent: None,
			..FloatStyle::default()
		});
		// 3 and 4 side by side at 50, like a picker's windows; 5 at 52 attached to 3, like a scrollbar; 6 at 100, a hover
		// over them; 7 at 50, fully transparent.
		let mut events: Vec<_> = (3..=7).map(|id| resize(id, 2, 1)).collect();
		events.extend([
			float_at_level(3, 1, 1, 1, 50),
			float_at_level(4, 1, 3, 2, 50),
			float_at_level(5, 1, 5, 3, 52),
			float_at_level(6, 0, 2, 4, 100),
			float_at_level(7, 3, 0, 5, 50),
		]);
		flush(&mut editor, events);
		editor.set_float_style(
			win_of(5),
			FloatStyle {
				shadow: Some(shadow),
				outline: None,
				corners: None,
				padding: None,
				parent: Some(win_of(3)),
				..FloatStyle::default()
			},
		);
		editor.set_float_style(
			win_of(7),
			FloatStyle {
				shadow: None,
				outline: None,
				corners: None,
				padding: None,
				parent: None,
				..FloatStyle::default()
			},
		);
		let redraw = flush(&mut editor, vec![]);

		// One shadow for 3, 4 and the attached 5, drawn with the first of them.
		assert_eq!(shadow_of(&redraw, 3), Some(vec![[1, 1, 2, 1], [3, 1, 2, 1], [5, 1, 2, 1]]));
		assert_eq!((shadow_of(&redraw, 4), shadow_of(&redraw, 5), shadow_of(&redraw, 7)), (None, None, None));
		// The hover has its own.
		assert_eq!(shadow_of(&redraw, 6), Some(vec![[2, 0, 2, 1]]));

		// 4 with a shadow of its own: one for it, drawn with it, over 3's.
		let own = Shadow { opacity: 0.8, ..shadow };
		editor.set_float_style(
			win_of(4),
			FloatStyle {
				shadow: Some(own),
				outline: None,
				corners: None,
				padding: None,
				parent: None,
				..FloatStyle::default()
			},
		);
		let redraw = flush(&mut editor, vec![]);
		assert_eq!(shadow_of(&redraw, 3), Some(vec![[1, 1, 2, 1], [5, 1, 2, 1]]));
		assert_eq!(shadow_of(&redraw, 4), Some(vec![[3, 1, 2, 1]]));
	}

	#[test]
	fn some_windows_jump_or_slide_their_own_way() {
		let mut editor = screen();
		let spring = Animation::Spring { stiffness: 100.0, damping: 20.0 };
		let far = ScrollOverride { lines: Span { min: Some(3), max: None }, curve: Some(Animation::None) };
		let animation = ScrollAnimationSettings { curve: spring, overrides: vec![far], ..Default::default() };
		flush(&mut editor, vec![win_pos(2, 0, 0), viewport(2, 100, 0)]);

		// Told before the redraw that scrolls, like `WinScrolled` does.
		editor.set_scroll_animation(win_of(2), None);
		let redraw = flush(&mut editor, vec![viewport(2, 100, 1), line(2, 0, "a")]);
		assert_eq!(scroll_of(&redraw, 2), None);

		editor.set_scroll_animation(win_of(2), Some(animation));
		let redraw = flush(&mut editor, vec![viewport(2, 100, 1), line(2, 0, "b")]);
		assert_eq!(scroll_of(&redraw, 2), Some((1, 0, 3, 0, 4)));
		let Some(layer) = redraw.layers.iter().find(|layer| layer.id == 2) else { panic!() };
		assert_eq!(layer.scroll.and_then(|scroll| scroll.motion), crate::motion(spring));
		// Farther, a jump as its override says.
		let redraw = flush(&mut editor, vec![viewport(2, 100, -3), line(2, 0, "c")]);
		assert_eq!(scroll_of(&redraw, 2), None);

		// Forgotten with the window's grid.
		editor.set_scroll_animation(win_of(2), None);
		flush(&mut editor, vec![RedrawNotification::GridDestroy(vec![GridDestroyEvent { grid: Grid(2) }])]);
		assert!(editor.screen.scroll_animations.is_empty());
	}

	#[test]
	fn the_grid_under_a_cell() {
		// The 10×5 screen, window grid 2 (4×3) at row 0, col 6, and float 6 (3×2) over it at row 1, col 5.
		let mut editor = screen();
		flush(&mut editor, vec![resize(6, 3, 2), win_pos(2, 0, 6), float(6, 1, 5, 1)]);
		let at = |editor: &Editor, row, col| {
			let (x, y) = middle(row, col);
			editor.grid_at(x, y)
		};
		let cell = |grid, row, col| Some(GridPosition { grid: Grid(grid), row, col });

		assert_eq!(at(&editor, 0, 7), cell(2, 0, 1));
		assert_eq!(at(&editor, 0, 2), cell(1, 0, 2));
		// The float covers the window.
		assert_eq!(at(&editor, 2, 6), cell(6, 1, 1));
		assert_eq!(at(&editor, 2, 9), cell(2, 2, 3));
		// Outside the screen.
		assert_eq!(at(&editor, 5, 0), None);
		assert_eq!(at(&editor, 0, 10), None);

		// A float made with `mouse = false` lets clicks through to the window below.
		let mut no_mouse = float(6, 1, 5, 1);
		let RedrawNotification::WinFloatPos(positions) = &mut no_mouse else { unreachable!() };
		positions[0].mouse_enabled = false;
		flush(&mut editor, vec![no_mouse]);
		assert_eq!(at(&editor, 2, 6), cell(2, 2, 0));

		assert_eq!(
			(
				editor.screen.grid_origin(Grid(1)),
				editor.screen.grid_origin(Grid(2)),
				editor.screen.grid_origin(Grid(6))
			),
			(Some((0, 0)), Some((0, 6)), Some((1, 5)))
		);
		assert_eq!(editor.screen.grid_origin(Grid(9)), None);
	}

	#[test]
	fn the_message_grid_covers_its_rows_only() {
		let mut editor = screen();
		flush(&mut editor, vec![resize(3, 10, 5), messages(3, false, 2)]);

		let at = |row, col| {
			let (x, y) = middle(row, col);
			editor.grid_at(x, y)
		};
		assert_eq!(at(3, 4), Some(GridPosition { grid: Grid(3), row: 0, col: 4 }));
		assert_eq!(at(2, 4), Some(GridPosition { grid: Grid(1), row: 2, col: 4 }));
		assert_eq!(editor.screen.grid_origin(Grid(3)), Some((3, 0)));
	}

	/// External windows 4 (2×1 cells) and 5 (3×1) of 8×16 cells, in a column panel 1 placed by `place`, 2 pixels apart
	/// and inside 2 pixels of padding, their right edges lined up.
	fn panel_of_two(editor: &mut Editor, place: Place) {
		let events =
			vec![viewport(4, 10, 0), resize(4, 2, 1), external(4), viewport(5, 10, 0), resize(5, 3, 1), external(5)];
		flush(editor, events);
		let style = FrameStyle { padding: Some(Edges::all(2.0)), ..FrameStyle::default() };
		let children = vec![Node::Leaf(win_of(4)), Node::Leaf(win_of(5))];
		editor.set_panel(PanelId(1), place, column_panel(children, style));
	}

	fn at_cell(row: f64, col: f64) -> Place {
		Place::Relative {
			relative: Relative::Editor,
			anchor: Anchor::NorthWest,
			row,
			col,
			offset: [0.0; 2],
			fixed: false,
		}
	}

	fn corner(redraw: &Redraw, id: u64) -> (u32, u32) {
		let layer = redraw.layers.iter().find(|layer| layer.id == id).expect("it's drawn");
		(layer.x, layer.y)
	}

	#[test]
	fn windows_in_a_panel_go_where_it_lays_them_out() {
		let mut editor = screen();
		panel_of_two(&mut editor, at_cell(1.0, 1.0));

		// The panel is 28×38 at (8, 16), so its content box starts at (10, 18). Window 5 is the widest, 4 is lined up
		// with its right edge, and 5 is 2 pixels below 4.
		let redraw = editor.refresh().expect("placed");
		assert_eq!((corner(&redraw, 4), corner(&redraw, 5)), ((18, 18), (10, 36)));

		// The mouse finds them where they are.
		assert_eq!(editor.grid_cell(Grid(5), 10.0 + 8.0, 36.0), Some((0, 1)));
		assert_eq!(editor.grid_cell(Grid(4), 18.0, 18.0), Some((0, 0)));

		// A window placed relative to a slotted one follows it.
		flush(&mut editor, vec![viewport(6, 10, 0), resize(6, 1, 1), external(6)]);
		let below = Place::Relative {
			relative: Relative::Win(win_of(5)),
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_external_place(win_of(6), below);
		assert_eq!(corner(&editor.refresh().expect("placed"), 6), (10, 52));

		// Without the panel, they stay where they were, until given places of their own.
		editor.remove_panel(PanelId(1));
		let redraw = editor.refresh().expect("removed");
		assert_eq!((corner(&redraw, 4), corner(&redraw, 5)), ((18, 18), (10, 36)));
		editor.set_external_place(win_of(4), Place::Center);
		assert_eq!(corner(&editor.refresh().expect("placed"), 4), (32, 32));

		// Taken out of a panel's slots, a window stays where it was too.
		editor.set_panel(PanelId(1), at_cell(1.0, 1.0), two_windows());
		let only_4 = vec![Node::Leaf(win_of(4))];
		let style = FrameStyle { padding: Some(Edges::all(2.0)), ..FrameStyle::default() };
		editor.set_panel(PanelId(1), at_cell(1.0, 1.0), column_panel(only_4, style));
		let redraw = editor.refresh().expect("placed");
		assert_eq!((corner(&redraw, 4), corner(&redraw, 5)), ((10, 18), (10, 36)));
	}

	#[test]
	fn panels_are_placed_like_external_windows() {
		let mut editor = screen();

		// Without a place, a 28×38 panel is centered on the 80×80 screen.
		panel_of_two(&mut editor, Place::Center);
		assert_eq!(corner(&editor.refresh().expect("placed"), 5), (26 + 2, 21 + 2 + 16 + 2));

		// Kept on the screen.
		editor.set_panel(PanelId(1), at_cell(0.0, 9.0), two_windows());
		assert_eq!(corner(&editor.refresh().expect("placed"), 5), (52 + 2, 2 + 16 + 2));

		// By the cursor, where it is when placed, and it stays there.
		flush(&mut editor, vec![win_pos(2, 0, 0), goto(2, 1, 2)]);
		let cursor = Place::Relative {
			relative: Relative::Cursor,
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		editor.set_panel(PanelId(1), cursor, two_windows());
		assert_eq!(corner(&editor.refresh().expect("placed"), 5), (2 * 8 + 2, 2 * 16 + 2 + 16 + 2));
		assert_eq!(corner(&flush(&mut editor, vec![goto(2, 0, 0)]), 5), (2 * 8 + 2, 2 * 16 + 2 + 16 + 2));
	}

	/// A panel of `children` in a column, 2 pixels apart and their right edges lined up.
	fn column_panel(children: Vec<Node<Window>>, style: FrameStyle) -> Panel<Window> {
		let column =
			Container { direction: Direction::Column, gap: 2.0, align: Align::End, children, ..Container::default() };
		Panel::new(Node::Container(column), style)
	}

	/// Panel 1 of [`panel_of_two`], to place again.
	fn two_windows() -> Panel<Window> {
		let style = FrameStyle { padding: Some(Edges::all(2.0)), ..FrameStyle::default() };
		let children = vec![Node::Leaf(win_of(4)), Node::Leaf(win_of(5))];
		column_panel(children, style)
	}

	#[test]
	fn a_panel_lays_out_again_when_its_windows_change() {
		let mut editor = screen();
		panel_of_two(&mut editor, at_cell(1.0, 1.0));
		let _ = editor.refresh();

		// 4 grows past 5, which now lines up with 4's right edge.
		let redraw = flush(&mut editor, vec![resize(4, 4, 1)]);
		assert_eq!((corner(&redraw, 4), corner(&redraw, 5)), ((10, 18), (18, 36)));

		// Hidden, 4 takes no space or gap.
		let hide = RedrawNotification::WinHide(vec![WinHideEvent { grid: Grid(4) }]);
		assert_eq!(corner(&flush(&mut editor, vec![hide]), 5), (10, 18));

		// Destroyed, the same.
		flush(&mut editor, vec![external(4)]);
		let destroy = RedrawNotification::GridDestroy(vec![GridDestroyEvent { grid: Grid(4) }]);
		assert_eq!(corner(&flush(&mut editor, vec![destroy]), 5), (10, 18));

		// At scale 2, its gap and padding are twice as many pixels.
		flush(&mut editor, vec![viewport(4, 10, 0), resize(4, 2, 1), external(4)]);
		editor.set_scale(2.0);
		let redraw = editor.refresh().expect("scaled");
		assert_eq!((corner(&redraw, 4), corner(&redraw, 5)), ((8 + 4 + 8, 16 + 4), (8 + 4, 16 + 4 + 16 + 4)));
	}

	/// The id of panel 1's layer.
	const PANEL_1: u64 = u64::MAX - 1;

	fn ids(redraw: &Redraw) -> Vec<u64> {
		redraw.layers.iter().map(|layer| layer.id).collect()
	}

	#[test]
	fn a_panel_is_drawn_as_a_frame_like_a_windows() {
		let mut editor = screen();
		panel_of_two(&mut editor, at_cell(1.0, 1.0));
		let shadow = Shadow { blur: 4.0, offset: [0.0, 2.0], color: 0, opacity: 0.5 };
		let style = FrameStyle {
			shadow: Some(shadow),
			outline: Some(renderer::Outline { width: 1.0, color: 0x00FF00 }),
			corners: Some(3.0),
			padding: Some(Edges::all(2.0)),
			background: 0x252526,
			blend: 10,
		};
		let children = vec![Node::Leaf(win_of(4)), Node::Leaf(win_of(5))];
		editor.set_panel(PanelId(1), at_cell(1.0, 1.0), column_panel(children, style));

		// A window framed the same way, to compare.
		flush(&mut editor, vec![viewport(6, 10, 0), resize(6, 1, 1), external(6)]);
		let outline = OutlineStyle { width: 1.0, highlight: String::from("FloatBorder"), color: Some(0x00FF00) };
		let window = FloatStyle {
			outline: Some(outline),
			corners: Some(3.0),
			padding: Some(Edges::all(2.0)),
			background: Some(0x252526),
			blend: 10,
			..FloatStyle::default()
		};
		editor.set_float_style(win_of(6), window);

		let redraw = editor.refresh().expect("placed");
		let layer_of = |id| redraw.layers.iter().find(|layer: &&Layer| layer.id == id).expect("it's drawn");
		let (panel, window) = (layer_of(PANEL_1), layer_of(6));

		// At (8, 16) with a 3 pixel frame, its content box 24×34 at (11, 19), which its padding covers too.
		assert_eq!((panel.x, panel.y, panel.width, panel.height), (11, 19, 0, 0));
		assert_eq!(panel.padding, Edges { top: 2, right: 24 + 2, bottom: 34 + 2, left: 2 });
		assert!(panel.cells.is_empty());
		assert_eq!((panel.outline, panel.corner_radius), (window.outline, window.corner_radius));
		assert_eq!(panel.padding_background, window.padding_background);
		assert_eq!((panel.padding.top, panel.padding.left), (window.padding.top, window.padding.left));

		// Its shadow is cast by its outer box, around its outline.
		let shadow = panel.shadow.as_ref().expect("it has one");
		assert_eq!((shadow.area.clone(), shadow.radius), (vec![renderer::Rect::new(8, 16, 30, 40)], 4.0));
	}

	#[test]
	fn a_panel_is_drawn_right_under_its_first_window() {
		let mut editor = screen();

		// An unrelated external window shown first stays under the panel, and its windows over it.
		flush(&mut editor, vec![viewport(6, 10, 0), resize(6, 1, 1), external(6)]);
		panel_of_two(&mut editor, at_cell(1.0, 1.0));
		let redraw = editor.refresh().expect("placed");
		let drawn = ids(&redraw);
		assert_eq!(drawn[drawn.len() - 4..], [6, PANEL_1, 4, 5]);

		// One shown after stays over them.
		let redraw = flush(&mut editor, vec![viewport(7, 10, 0), resize(7, 1, 1), external(7)]);
		assert_eq!(ids(&redraw)[ids(&redraw).len() - 4..], [PANEL_1, 4, 5, 7]);

		// Windows shown after their panel was opened are over it all the same.
		let children = vec![Node::Leaf(win_of(8)), Node::Leaf(win_of(9))];
		let panel = Panel::new(
			Node::Container(Container { direction: Direction::Row, children, ..Container::default() }),
			FrameStyle::default(),
		);
		editor.set_panel(PanelId(2), Place::Center, panel);
		let events =
			vec![viewport(8, 10, 0), resize(8, 1, 1), external(8), viewport(9, 10, 0), resize(9, 1, 1), external(9)];
		let redraw = flush(&mut editor, events);
		assert_eq!(ids(&redraw)[ids(&redraw).len() - 3..], [u64::MAX - 2, 8, 9]);
	}

	#[test]
	fn a_panel_without_a_shown_window_isnt_drawn() {
		let mut editor = screen();
		let _ = editor.refresh();

		let panel = Panel::new(Node::Leaf(win_of(4)), FrameStyle::default());
		editor.set_panel(PanelId(1), Place::Center, panel);
		assert!(!ids(&editor.refresh().expect("placed")).contains(&PANEL_1));

		let empty = Panel::new(Node::Container(Container::default()), FrameStyle::default());
		editor.set_panel(PanelId(1), Place::Center, empty);
		assert!(!ids(&editor.refresh().expect("placed")).contains(&PANEL_1));
	}

	#[test]
	fn a_panel_takes_the_mouse_between_its_windows() {
		let mut editor = screen();
		// Under it, window 2 on the screen's cells and an external window 6 shown before it, both at its top-left.
		let events =
			vec![win_pos(2, 0, 0), viewport(6, 10, 0), resize(6, 1, 1), external(6), RedrawNotification::MouseOn];
		flush(&mut editor, events);
		editor.set_external_place(win_of(6), at_cell(1.0, 1.0));
		panel_of_two(&mut editor, at_cell(1.0, 1.0));
		let _ = editor.refresh();
		let grid_at = |x, y| editor.grid_at(x, y).map(|hit| (hit.grid, hit.row, hit.col));

		// In its padding, in the gap between its windows, and beside the narrower one, no grid takes it and the pointer
		// is an arrow.
		for (x, y) in [(9.0, 17.0), (12.0, 35.0), (12.0, 20.0)] {
			assert_eq!((grid_at(x, y), editor.pointer_at(x, y)), (None, Pointer::Arrow), "at {x}, {y}");
		}

		// Its windows take it as usual.
		assert_eq!(grid_at(19.0, 20.0), Some((Grid(4), 0, 0)));
		assert_eq!(grid_at(10.0 + 17.0, 36.0), Some((Grid(5), 0, 2)));
		assert_eq!(editor.pointer_at(19.0, 20.0), Pointer::Text);

		// Outside it, what's under it does.
		assert_eq!(grid_at(1.0, 1.0), Some((Grid(2), 0, 0)));

		// An external window shown after it is over it, and takes it there.
		flush(&mut editor, vec![viewport(7, 10, 0), resize(7, 1, 1), external(7)]);
		editor.set_external_place(win_of(7), at_cell(1.0, 1.0));
		let _ = editor.refresh();
		assert_eq!(editor.grid_at(9.0, 17.0).map(|hit| hit.grid), Some(Grid(7)));
	}

	#[test]
	fn a_panel_follows_a_window_in_another_panel() {
		let mut editor = screen();
		panel_of_two(&mut editor, at_cell(1.0, 1.0));
		flush(&mut editor, vec![viewport(6, 10, 0), resize(6, 1, 1), external(6)]);
		let below_5 = Place::Relative {
			relative: Relative::Win(win_of(5)),
			anchor: Anchor::NorthWest,
			row: 1.0,
			col: 0.0,
			offset: [0.0; 2],
			fixed: false,
		};
		let panel = Panel::new(Node::Leaf(win_of(6)), FrameStyle::default());
		editor.set_panel(PanelId(2), below_5, panel.clone());

		// Window 5's text is at (10, 36) in panel 1, so panel 2 is a row below it.
		assert_eq!(corner(&editor.refresh().expect("placed"), 6), (10, 36 + 16));

		// Panel 1 moves a cell right, and panel 2 with it.
		editor.set_panel(PanelId(1), at_cell(1.0, 2.0), two_windows());
		assert_eq!(corner(&editor.refresh().expect("placed"), 6), (10 + 8, 36 + 16));
	}
}
