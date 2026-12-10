//! Sarthi's API: the requests of `require('sarthi')`, answered on a thread pool so the main thread never waits on
//! Neovim.
//!
//! Each request runs on a pool thread, which calls Neovim as it needs to, blocking only itself; Neovim waits for the
//! answer meanwhile, but still answers Sarthi's calls. What only the main thread can do (the settings, fonts, the
//! editor, the clipboard) runs there as a [`MainTask`], and the request waits for its result. Those tasks are queued
//! before the request is answered, so whatever they change is in place before Neovim redraws.
//!
//! `require('sarthi').api` has Neovim's window functions that take a window config, taking a `sarthi` table in it too.
//!
//! The `sarthi` table gives a window its own values of the settings' sections about windows, kept in its `w:sarthi`
//! (marked `managed`, so the settings' outline, corners and padding apply to it too), and for external windows its
//! place and fonts, which Sarthi keeps itself. Neovim's own config goes to Neovim as given.
//!
//! The tables are Lua's, as Neovim sends them, so they're handled as msgpack values ([`LuaTable`]), not typed structs.
//! A window's `w:sarthi` is merged key by key with what's given, as plugins set it too, and Neovim's own config keeps
//! keys sarthi doesn't know.

mod given;
mod lua_table;
mod main_task;
mod panels;

use given::Given;
use lua_table::LuaTable;
pub use main_task::MainTask;
use panels::Panels;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use editor::{Place, Relative};
use rmpv::Value;
use rpc::client::{Error as NvimError, IncomingRequest, NvimHandle, RpcError};
use rpc::neovim::{Buffer, Window};
use rpc::sarthi::{
	ChangeFontSizeArgs, Copied, Font, GetClipboardArgs, NvimOpenWinArgs, NvimWinGetConfigArgs, NvimWinSetConfigArgs,
	PanelCloseArgs, PanelConfig, PanelGetConfigArgs, PanelId, PanelOpenArgs, PanelSetConfigArgs, PlaceRelative,
	Request, SetClipboardArgs, SetFontSizeArgs, Settings, SetupArgs, WindowOptions, WindowPlace,
};
use winit::event_loop::EventLoopProxy;

use crate::app::{App, AppEvent};
use crate::utils::guifont;
use crate::utils::lua::{decode, lua_type, truthy};
use crate::utils::{panel, place, settings};

/// What a request works with: Neovim, the main thread, and what the API keeps about windows. Cheap to clone, one for
/// each request.
#[derive(Clone)]
pub struct Api {
	nvim: NvimHandle,
	main: EventLoopProxy<AppEvent>,

	/// `sarthi.place` and `sarthi.font` as each window was last given them, which aren't in its `w:sarthi`.
	given: Arc<Mutex<HashMap<Window, Given>>>,

	/// The open panels, with their configs as given.
	panels: Arc<Mutex<Panels>>,
}

impl Api {
	/// The sections of the settings a window can have its own values of, kept in `w:sarthi`.
	const OPTIONS: [&str; 5] = ["shadow", "outline", "rounded_corners", "padding", "scroll_animation"];

	/// What only external windows take, and why.
	const EXTERNAL_ONLY: [(&str, &str); 5] = [
		("place", "floating windows are placed by Neovim"),
		("font", "floating windows share the main grid's cells"),
		("outline", "Neovim places floating windows without room for it"),
		("rounded_corners", "they'd cut a floating window's text"),
		("padding", "Neovim places floating windows without room for it"),
	];

	/// A context calling Neovim through `nvim`, and the main thread through `main`.
	pub fn new(nvim: NvimHandle, main: EventLoopProxy<AppEvent>) -> Self {
		Self { nvim, main, given: Arc::default(), panels: Arc::default() }
	}

	/// Forgets what the API kept about `win`, which closed, also as a window in a panel's slot.
	pub fn forget(&self, win: Window) {
		self.given().remove(&win);
		if self.panels().forget(win).is_some() {
			// Without waiting, since this is the thread that passes on the main thread's answers.
			let task = MainTask(Box::new(move |app| _ = app.slotted.remove(&win)));
			_ = self.main.send_event(AppEvent::Main(task));
		}
	}

	/// Shows every panel again, as the settings or the colorscheme changed. A panel the change made a mistake of is
	/// left as it was, and the mistake logged.
	pub fn refresh_panels(&self) {
		let ids = self.panels().ids();
		for id in ids {
			let Some(given) = self.panels().given(id).cloned() else { continue };
			if let Err(mistake) = self.show_panel(id, given, false) {
				tracing::warn!("panel {}: {mistake}", id.0);
			}
		}
	}

	fn given(&self) -> std::sync::MutexGuard<'_, HashMap<Window, Given>> {
		self.given.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn panels(&self) -> std::sync::MutexGuard<'_, Panels> {
		self.panels.lock().unwrap_or_else(PoisonError::into_inner)
	}

	/// Runs `task` on the main thread, and waits for its result.
	fn on_main<R: Send + 'static>(&self, task: impl FnOnce(&mut App) -> R + Send + 'static) -> Result<R, String> {
		let (reply, result) = flume::bounded(1);
		let task = MainTask(Box::new(move |app| _ = reply.send(task(app))));
		self.main.send_event(AppEvent::Main(task)).map_err(|_| Self::closing())?;
		result.recv().map_err(|_| Self::closing())
	}

	/// Answers `request` on the calling thread, which is one of the pool's.
	pub fn handle(&self, IncomingRequest { request, responder }: IncomingRequest) {
		match request {
			Request::Setup(SetupArgs { settings }) => {
				responder.respond(self.setup(settings.map_or_else(Settings::default, |settings| *settings)))
			},
			Request::GetSettings(_) => responder.respond(self.on_main(|app| app.settings.clone())),
			Request::SetFontSize(SetFontSizeArgs { points }) => {
				responder.respond(self.set_guifont(move |_, value| {
					guifont::parse(value)?;
					Ok(guifont::with_size(value, guifont::checked(points)?))
				}));
			},
			Request::GetFontSize => responder.respond(self.on_main(|app| app.main_font().1)),
			Request::ChangeFontSize(ChangeFontSizeArgs { delta }) => {
				responder.respond(self.set_guifont(move |app, value| {
					guifont::parse(value)?;
					app.change_window_font_sizes(delta);
					Ok(guifont::with_size(value, guifont::changed(app.main_font().1, delta)))
				}));
			},
			Request::NvimOpenWin(NvimOpenWinArgs { buf, enter, config }) => {
				responder.respond(self.open_win(buf, enter, config));
			},
			Request::NvimWinSetConfig(NvimWinSetConfigArgs { win, config }) => {
				responder.respond(self.win_set_config(win, config));
			},
			Request::NvimWinGetConfig(NvimWinGetConfigArgs { win }) => responder.respond(self.win_get_config(win)),
			Request::SetClipboard(SetClipboardArgs { register, lines, regtype }) => {
				let copied = Copied { lines, regtype };
				responder.respond(
					self.on_main(move |app| app.clipboard()?.copy(register, copied))
						.and_then(|copied| copied),
				);
			},
			Request::GetClipboard(GetClipboardArgs { register }) => {
				responder.respond(
					self.on_main(move |app| app.clipboard()?.paste(register))
						.and_then(|pasted| pasted),
				);
			},
			Request::PanelOpen(PanelOpenArgs { config }) => responder.respond(self.panel_open(config)),
			Request::PanelSetConfig(PanelSetConfigArgs { panel, config }) => {
				responder.respond(self.panel_set_config(panel, config));
			},
			Request::PanelGetConfig(PanelGetConfigArgs { panel }) => responder.respond(self.panel_get_config(panel)),
			Request::PanelClose(PanelCloseArgs { panel }) => responder.respond(self.panel_close(panel)),
			Request::Other { method, .. } => responder.respond::<()>(Err(format!("sarthi doesn't know {method}"))),
		}
	}

	/// Uses `settings` from now on, if their values make sense, and sends the floating windows open again, which get them
	/// too.
	fn setup(&self, settings: Settings) -> Result<(), String> {
		let highlight = settings.window.outline.highlight.clone();
		self.on_main(move |app| app.apply_settings(settings))??;
		self.refresh_panels();
		self.nvim
			.exec_lua::<()>("require('sarthi.floats').resend(...)", (highlight,))
			.map_err(Self::neovim_error)
	}

	/// Sets `guifont` to what `size` makes of it, as it is now, with Neovim's default left out.
	fn set_guifont(
		&self,
		size: impl FnOnce(&mut App, &str) -> Result<String, String> + Send + 'static,
	) -> Result<(), String> {
		let guifont = self.nvim.get_string_option("guifont").map_err(Self::neovim_error)?;
		let guifont = self.on_main(move |app| {
			let guifont = app.editor.strip_default_guifont(&guifont).to_owned();
			size(app, &guifont).map(|guifont| app.editor.with_default_guifont(guifont))
		})??;
		self.nvim.set_string_option("guifont", guifont).map_err(Self::neovim_error)
	}

	/// Opens a window like `nvim_open_win()`, with a `sarthi` table in `config`. Managed even without one: it has the
	/// settings' outline, corners and padding. A mistake in the `sarthi` table closes the window again, so the call does
	/// nothing but fail.
	fn open_win(&self, buf: Buffer, enter: bool, config: Value) -> Result<Window, String> {
		let (neovim, sarthi) = Self::split(config)?;
		let external = neovim.get("external").is_some_and(truthy);
		let sarthi = sarthi.unwrap_or_else(|| Value::Map(Vec::new()));
		let options = self.window_options(Some(&sarthi), LuaTable::default(), external)?;
		let table = LuaTable::or_empty(sarthi);
		let given = Given { place: table.field("place"), font: table.field("font") };
		// What it's placed relative to, before entering it makes it the current window.
		let place = self.resolve_place(given.place.as_ref(), "sarthi.place")?;

		let win = self
			.nvim
			.open_win(buf, enter, neovim.into_value())
			.map_err(Self::neovim_error)?;
		if let Err(mistake) = self.give_window(win, given, place, options) {
			self.nvim.win_close(win, true).ok();
			return Err(mistake);
		}
		Ok(win)
	}

	/// Changes a window's config like `nvim_win_set_config()`, with a `sarthi` table in `config`: what it gives replaces
	/// what was given before, key by key, and a section's values key by key too.
	fn win_set_config(&self, win: Window, config: Value) -> Result<(), String> {
		let win = self.or_current(win)?;
		let (neovim, sarthi) = Self::split(config)?;
		let placing = sarthi
			.clone()
			.and_then(LuaTable::of)
			.is_some_and(|sarthi| sarthi.field("place").is_some());
		if let Some(panel) = self.panels().panel_of(win).filter(|_| placing) {
			return Err(format!("window {} is in panel {}, which places it", win.0, panel.0));
		}
		// External after this call: as given, or a float if given `relative`, or as it is.
		let external = match (neovim.get("external"), neovim.get("relative")) {
			(Some(external), _) => truthy(external),
			(None, None) => self.is_external(win)?,
			(None, Some(relative)) => relative.as_str() == Some("") && self.is_external(win)?,
		};
		let options = LuaTable::or_empty(self.nvim.win_get_var(win, "sarthi").map_err(Self::neovim_error)?);
		let options = self.window_options(sarthi.as_ref(), options, external)?;
		if !neovim.is_empty() {
			self.nvim.win_set_config(win, neovim.into_value()).map_err(Self::neovim_error)?;
		}
		// Only external windows go in panels, so one made a float leaves its slot, and the panel lays out without it. The
		// window is a float by now, so a panel that can't be shown again is logged rather than failing the call.
		let taken_out = if external { None } else { self.panels().without(win) };
		if let Some((panel, given)) = taken_out
			&& let Err(mistake) = self.show_panel(panel, given, false)
		{
			tracing::warn!("panel {}: window {} left it, but it couldn't be shown again: {mistake}", panel.0, win.0);
			// It leaves all the same, so later refreshes of the panel don't fail on it.
			self.panels().forget(win);
			self.on_main(move |app| _ = app.slotted.remove(&win))?;
		}

		let mut given = self.given().get(&win).cloned().unwrap_or_default();
		if let Some(sarthi) = sarthi.and_then(LuaTable::of) {
			given.place = sarthi.field("place").or(given.place);
			given.font = sarthi.field("font").or(given.font);
		}
		// No longer external: its place and fonts no longer apply.
		if !external {
			given = Given::default();
		}
		let place = self.resolve_place(given.place.as_ref(), "sarthi.place")?;
		self.give_window(win, given, place, options)
	}

	/// A window's config like `nvim_win_get_config()`, with its `sarthi` table: its `w:sarthi`, and what else was given.
	fn win_get_config(&self, win: Window) -> Result<Value, String> {
		let win = self.or_current(win)?;

		let mut config = LuaTable::or_empty(self.nvim.win_get_config(win).map_err(Self::neovim_error)?);
		let mut sarthi = LuaTable::or_empty(self.nvim.win_get_var(win, "sarthi").map_err(Self::neovim_error)?);
		// It's not something to give back, since the API sets it.
		sarthi.remove("managed");

		let given = self.given().get(&win).cloned().unwrap_or_default();
		for (key, value) in [("place", given.place), ("font", given.font)] {
			if let Some(value) = value {
				sarthi.insert(key, value);
			}
		}

		if !sarthi.is_empty() {
			config.insert("sarthi", sarthi.into_value());
		}
		Ok(config.into_value())
	}

	/// Gives `win` its `w:sarthi`, `options`, and the place and fonts `given`, the place resolved to `place`; or what's
	/// wrong with them.
	fn give_window(&self, win: Window, given: Given, place: Option<WindowPlace>, options: Value) -> Result<(), String> {
		self.nvim.win_set_var(win, "sarthi", options).map_err(Self::neovim_error)?;
		// At once, so sarthi has the window's style before Neovim draws it.
		self.nvim
			.exec_lua::<()>("require('sarthi.floats').send(...)", (win.0,))
			.map_err(Self::neovim_error)?;

		let place = place::place(place.as_ref()).map_err(|mistake| format!("`sarthi.place`: {mistake}"))?;
		let font = given
			.font
			.clone()
			.map(decode::<Font>)
			.transpose()
			.map_err(|mistake| format!("`sarthi.font`: {mistake}"))?;
		self.on_main(move |app| {
			app.editor.set_external_place(win, place);
			app.refresh();
			app.set_window_font(win, font)
		})?
		.map_err(|mistake| format!("`sarthi.font`: {mistake}"))?;
		self.given().insert(win, given);
		Ok(())
	}

	/// The `w:sarthi` of a window that is `external` or not: `options`, its `w:sarthi` until now, with what `sarthi` gives
	/// merged in, key by key, and marked `managed`; or what's wrong with either. Unchanged without a `sarthi` table.
	fn window_options(&self, sarthi: Option<&Value>, options: LuaTable, external: bool) -> Result<Value, String> {
		let Some(sarthi) = sarthi else { return Ok(options.into_value()) };
		let Some(sarthi) = LuaTable::of(sarthi.clone()) else {
			return Err(format!("`sarthi` takes a table, not a {}", lua_type(sarthi)));
		};
		for (key, value) in sarthi.iter() {
			if !Self::OPTIONS.contains(&key) && !Self::EXTERNAL_ONLY.iter().any(|(only, _)| *only == key) {
				return Err(format!("`sarthi` has no `{key}`"));
			}
			if let Some((_, why)) = Self::EXTERNAL_ONLY.iter().find(|(only, _)| *only == key)
				&& !external && !value.is_nil()
			{
				return Err(format!("`sarthi.{key}` needs `external = true`: {why}"));
			}
			if LuaTable::of(value.clone()).is_none() {
				return Err(format!("`sarthi.{key}` takes a table, not a {}", lua_type(value)));
			}
		}

		let mut merged = options;
		merged.insert("managed", Value::Boolean(true));
		for section in Self::OPTIONS {
			if let Some(given) = sarthi.table(section) {
				let mut values = merged.table(section).unwrap_or_default();
				for (key, value) in given.iter() {
					values.insert(key, value.clone());
				}
				merged.insert(section, values.into_value());
			}
		}

		// Sarthi decodes and checks the options, against the settings they go over.
		let merged = merged.into_value();
		let options: WindowOptions = decode(merged.clone()).map_err(|mistake| format!("`sarthi`: {mistake}"))?;
		self.on_main(move |app| app.settings.window.with(&options).validate())?
			.map_err(|mistake| format!("`sarthi`: {mistake}"))?;
		Ok(merged)
	}

	/// `place` with what it's relative to as it is now, before a window is opened and maybe entered: the current window
	/// for `'win'` without one, and the cursor for `'cursor'`. A mistake in it is named by `key`, where it was given.
	fn resolve_place(&self, place: Option<&Value>, key: &str) -> Result<Option<WindowPlace>, String> {
		let Some(place) = place.filter(|place| !place.is_nil()) else { return Ok(None) };
		let mut place: WindowPlace = decode(place.clone()).map_err(|mistake| format!("`{key}`: {mistake}"))?;

		match place.relative {
			Some(PlaceRelative::Win) if place.win.is_none_or(|win| win.0 == 0) => {
				place.win = Some(self.nvim.current_win().map_err(Self::neovim_error)?);
			},
			// By the cursor where it is now, which sarthi only learns with Neovim's next redraw: relative to the current
			// window, at the cursor's cell of it, so in its own cells if it's an external window with fonts of its own.
			Some(PlaceRelative::Cursor) => {
				let win = self.nvim.current_win().map_err(Self::neovim_error)?;
				let line: f64 = self.nvim.call_function("winline", Vec::new()).map_err(Self::neovim_error)?;
				let col: f64 = self.nvim.call_function("wincol", Vec::new()).map_err(Self::neovim_error)?;
				place.relative = Some(PlaceRelative::Win);
				place.win = Some(win);
				place.row = Some(line - 1.0 + place.row.unwrap_or(0.0));
				place.col = Some(col - 1.0 + place.col.unwrap_or(0.0));
			},
			_ => (),
		}

		Ok(Some(place))
	}

	/// `win`, or the current window for 0.
	fn or_current(&self, win: Window) -> Result<Window, String> {
		if win.0 == 0 { self.nvim.current_win().map_err(Self::neovim_error) } else { Ok(win) }
	}

	/// Whether `win` is an external window now.
	fn is_external(&self, win: Window) -> Result<bool, String> {
		let config = LuaTable::or_empty(self.nvim.win_get_config(win).map_err(Self::neovim_error)?);
		Ok(config.get("external").is_some_and(truthy))
	}

	/// Opens a panel with `config`, and gives its id; or what's wrong with `config`, and nothing is opened.
	fn panel_open(&self, config: Value) -> Result<PanelId, String> {
		let config = Self::panel_table(config)?;
		if config.field("child").is_none() {
			return Err(String::from("`child` is needed: the slot, row or column the panel holds"));
		}
		let id = self.panels().next_id();
		self.show_panel(id, Panels::merged(LuaTable::default(), &config), true)?;
		Ok(id)
	}

	/// Merges `config` into what panel `id` was given (see [`Panels::merged`]); or what's wrong, and nothing changes.
	fn panel_set_config(&self, id: PanelId, config: Value) -> Result<(), String> {
		let config = Self::panel_table(config)?;
		let given = self.panels().given(id).cloned().ok_or_else(|| Self::no_panel(id))?;
		let new_place = config.get("place").is_some();
		self.show_panel(id, Panels::merged(given, &config), new_place)
	}

	/// What panel `id` was given, merged, without the defaults filled in.
	fn panel_get_config(&self, id: PanelId) -> Result<Value, String> {
		let given = self.panels().given(id).cloned().ok_or_else(|| Self::no_panel(id))?;
		Ok(given.into_value())
	}

	/// Closes panel `id` and every window in its slots.
	fn panel_close(&self, id: PanelId) -> Result<(), String> {
		let windows = {
			let panels = self.panels();
			panels.given(id).ok_or_else(|| Self::no_panel(id))?;
			panels.windows(id).to_vec()
		};

		let slotted = windows.clone();
		self.on_main(move |app| {
			app.editor.remove_panel(id);
			for win in &slotted {
				app.slotted.remove(win);
			}
			app.refresh();
		})?;
		self.panels().remove(id);
		// One that's closed already is left as it is.
		for win in windows {
			self.nvim.win_close(win, true).ok();
		}
		Ok(())
	}

	/// Shows panel `id` with config `given`, in place of what it had. It checks the config, places the panel, gets its
	/// colors from Neovim and gives it to the editor. Its place is resolved again if `new_place`, or the first time, and
	/// otherwise it keeps the one it has. A mistake changes nothing.
	fn show_panel(&self, id: PanelId, given: LuaTable, new_place: bool) -> Result<(), String> {
		let config: PanelConfig = decode(given.clone().into_value())?;
		config.validate()?;
		let windows = config.windows();
		for win in &windows {
			self.check_slot(id, *win)?;
		}

		// Resolved when given, so one by the cursor stays where the cursor was.
		let kept = self.panels().place(id).filter(|_| !new_place);
		let place = match kept {
			Some(place) => place,
			None => {
				let place = self.resolve_place(given.get("place"), "place")?;
				place::place(place.as_ref()).map_err(|mistake| format!("`place`: {mistake}"))?
			},
		};
		if let Place::Relative { relative: Relative::Win(win), .. } = place
			&& windows.contains(&win)
		{
			return Err(format!("`place` is relative to window {}, which the panel places", win.0));
		}

		let settings_outline = self.on_main(|app| app.settings.window.outline.highlight.clone())?;
		let outline = config.outline.as_ref().and_then(|outline| outline.highlight.clone());
		let outline_color = self.highlight_color(&outline.unwrap_or(settings_outline), "fg")?;
		let background = self.highlight_color(&config.highlight, "bg")?;

		let leaving = self.panels().windows(id).to_vec();
		let slotted = windows.clone();
		self.on_main(move |app| {
			let (outline_color, background) =
				(outline_color.unwrap_or(app.editor.foreground()), background.unwrap_or(app.editor.background()));
			let style = settings::panel_style(&app.settings, &config).frame(|_| outline_color, background);
			app.editor.set_panel(id, place, panel::panel(&config, style));
			for win in &leaving {
				app.slotted.remove(win);
			}
			app.slotted.extend(&slotted);
			app.refresh();
		})?;

		let mut changed: Vec<i64> = self.panels().windows(id).iter().chain(&windows).map(|win| win.0).collect();
		self.panels().keep(id, given, windows, place);
		// In a slot or out of one, a window's style changes, though nothing Lua sends about it does. The panel is shown
		// by now, so failing to send them only leaves their styles as they were, which isn't the call's mistake.
		changed.sort_unstable();
		changed.dedup();
		let sent = self.nvim.exec_lua::<()>("require('sarthi.floats').send_again(...)", (changed,));
		if let Err(error) = sent {
			tracing::warn!("panel {}: its windows' styles weren't updated: {}", id.0, Self::neovim_error(error));
		}
		Ok(())
	}

	/// Whether `win` can go in a slot of panel `id`, which it can if it's an external window, in no other panel's slot,
	/// without a place of its own.
	fn check_slot(&self, id: PanelId, win: Window) -> Result<(), String> {
		let external = self.is_external(win).map_err(|_| format!("window {} doesn't exist", win.0))?;
		if !external {
			return Err(format!("window {} isn't external: only external windows go in a panel", win.0));
		}
		if let Some(other) = self.panels().panel_of(win).filter(|other| *other != id) {
			return Err(format!("window {} is in panel {} already", win.0, other.0));
		}
		let placed = self.given().get(&win).is_some_and(|given| given.place.is_some());
		if placed {
			return Err(format!("window {} has a `sarthi.place` of its own, but a panel places it", win.0));
		}
		Ok(())
	}

	/// The color `attribute` (`fg` or `bg`) of highlight group `group`, as `0xRRGGBB`, if it has one.
	fn highlight_color(&self, group: &str, attribute: &str) -> Result<Option<u32>, String> {
		let code =
			"local group, attribute = ...\nreturn vim.api.nvim_get_hl(0, { name = group, link = false })[attribute]";
		self.nvim.exec_lua(code, (group, attribute)).map_err(Self::neovim_error)
	}
}

impl Api {
	/// Neovim's message for an error it raised, or what else went wrong.
	fn neovim_error(error: NvimError) -> String {
		match error {
			// Neovim's errors are `[type, message]`.
			NvimError::Rpc(RpcError::Response(rmpv::Value::Array(error))) => match error.as_slice() {
				[_, rmpv::Value::String(message)] => message.as_str().unwrap_or("Neovim raised an error").to_owned(),
				_ => String::from("Neovim raised an error"),
			},
			NvimError::Rpc(RpcError::RequestDropped | RpcError::SendRequest) => Self::closing(),
			error => error.to_string(),
		}
	}

	/// Why a request couldn't be answered when sarthi or Neovim is closing.
	fn closing() -> String {
		String::from("sarthi is closing")
	}

	/// `config` as a panel's config table, or what's wrong with it.
	fn panel_table(config: Value) -> Result<LuaTable, String> {
		LuaTable::of(config.clone()).ok_or_else(|| format!("the config takes a table, not a {}", lua_type(&config)))
	}

	/// The mistake of asking for panel `id`, which isn't open.
	fn no_panel(id: PanelId) -> String {
		format!("no panel {}", id.0)
	}

	/// `config` without its `sarthi` table, for Neovim, and the table.
	fn split(config: Value) -> Result<(LuaTable, Option<Value>), String> {
		let Some(mut neovim) = LuaTable::of(config.clone()) else {
			return Err(format!("the config takes a table, not a {}", lua_type(&config)));
		};
		let sarthi = neovim.remove("sarthi");
		Ok((neovim, sarthi.filter(|sarthi| !sarthi.is_nil())))
	}
}
