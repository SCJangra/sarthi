//! `require('sarthi').api`: Neovim's window functions that take a window config, taking a `sarthi` table in it too.
//!
//! The `sarthi` table gives a window its own values of the settings' sections about windows, kept in its `w:sarthi`
//! (marked `managed`, so the settings' outline, corners and padding apply to it too), and for external windows its
//! place and fonts, which Sarthi keeps itself. Neovim's own config goes to Neovim as given.
//!
//! The tables are Lua's, as Neovim sends them, so they're handled as msgpack values ([`LuaTable`]), not typed structs.
//! A window's `w:sarthi` is merged key by key with what's given, as plugins set it too, and Neovim's own config keeps
//! keys sarthi doesn't know.

mod lua_table;

use lua_table::LuaTable;
use rmpv::Value;
use rpc::neovim::{Buffer, Window};
use rpc::sarthi::{Font, PlaceRelative, WindowOptions, WindowPlace};

use super::Ctx;
use crate::utils::lua::{decode, lua_type, truthy};
use crate::utils::place;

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

/// `sarthi.place` and `sarthi.font` as a window was last given them, as Lua gave them.
#[derive(Debug, Clone, Default)]
pub(super) struct Given {
	place: Option<Value>,
	font: Option<Value>,
}

/// Opens a window like `nvim_open_win()`, with a `sarthi` table in `config`. Managed even without one: it has the
/// settings' outline, corners and padding. A mistake in the `sarthi` table closes the window again, so the call does
/// nothing but fail.
pub(super) fn open(ctx: &Ctx, buf: Buffer, enter: bool, config: Value) -> Result<Window, String> {
	let (neovim, sarthi) = split(config)?;
	let external = neovim.get("external").is_some_and(truthy);
	let sarthi = sarthi.unwrap_or_else(|| Value::Map(Vec::new()));
	let options = check(ctx, Some(&sarthi), LuaTable::default(), external)?;
	let table = LuaTable::or_empty(sarthi);
	let given = Given { place: table.field("place"), font: table.field("font") };
	// What it's placed relative to, before entering it makes it the current window.
	let place = resolve(ctx, given.place.as_ref())?;

	let win = ctx.nvim.open_win(buf, enter, neovim.into_value()).map_err(Ctx::neovim_error)?;
	if let Err(mistake) = apply(ctx, win, given, place, options) {
		ctx.nvim.win_close(win, true).ok();
		return Err(mistake);
	}
	Ok(win)
}

/// Changes a window's config like `nvim_win_set_config()`, with a `sarthi` table in `config`: what it gives replaces
/// what was given before, key by key, and a section's values key by key too.
pub(super) fn set_config(ctx: &Ctx, win: Window, config: Value) -> Result<(), String> {
	let win = or_current(ctx, win)?;
	let (neovim, sarthi) = split(config)?;
	// External after this call: as given, or a float if given `relative`, or as it is.
	let external = match (neovim.get("external"), neovim.get("relative")) {
		(Some(external), _) => truthy(external),
		(None, None) => is_external(ctx, win)?,
		(None, Some(relative)) => relative.as_str() == Some("") && is_external(ctx, win)?,
	};
	let options = LuaTable::or_empty(ctx.nvim.win_get_var(win, "sarthi").map_err(Ctx::neovim_error)?);
	let options = check(ctx, sarthi.as_ref(), options, external)?;
	if !neovim.is_empty() {
		ctx.nvim.win_set_config(win, neovim.into_value()).map_err(Ctx::neovim_error)?;
	}

	let mut given = ctx.given().get(&win).cloned().unwrap_or_default();
	if let Some(sarthi) = sarthi.and_then(LuaTable::of) {
		given.place = sarthi.field("place").or(given.place);
		given.font = sarthi.field("font").or(given.font);
	}
	// No longer external: its place and fonts no longer apply.
	if !external {
		given = Given::default();
	}
	let place = resolve(ctx, given.place.as_ref())?;
	apply(ctx, win, given, place, options)
}

/// A window's config like `nvim_win_get_config()`, with its `sarthi` table: its `w:sarthi`, and what else was given.
pub(super) fn get_config(ctx: &Ctx, win: Window) -> Result<Value, String> {
	let win = or_current(ctx, win)?;

	let mut config = LuaTable::or_empty(ctx.nvim.win_get_config(win).map_err(Ctx::neovim_error)?);
	let mut sarthi = LuaTable::or_empty(ctx.nvim.win_get_var(win, "sarthi").map_err(Ctx::neovim_error)?);
	// It's not something to give back, since the API sets it.
	sarthi.remove("managed");

	let given = ctx.given().get(&win).cloned().unwrap_or_default();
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
fn apply(ctx: &Ctx, win: Window, given: Given, place: Option<WindowPlace>, options: Value) -> Result<(), String> {
	ctx.nvim.win_set_var(win, "sarthi", options).map_err(Ctx::neovim_error)?;
	// At once, so sarthi has the window's style before Neovim draws it.
	ctx.nvim
		.exec_lua::<()>("require('sarthi.floats').send(...)", (win.0,))
		.map_err(Ctx::neovim_error)?;

	let place = place::place(place.as_ref()).map_err(|mistake| format!("`sarthi.place`: {mistake}"))?;
	let font = given
		.font
		.clone()
		.map(decode::<Font>)
		.transpose()
		.map_err(|mistake| format!("`sarthi.font`: {mistake}"))?;
	ctx.on_main(move |app| {
		app.editor.set_external_place(win, place);
		app.refresh();
		app.set_window_font(win, font)
	})?
	.map_err(|mistake| format!("`sarthi.font`: {mistake}"))?;
	ctx.given().insert(win, given);
	Ok(())
}

/// The `w:sarthi` of a window that is `external` or not: `options`, its `w:sarthi` until now, with what `sarthi` gives
/// merged in, key by key, and marked `managed`; or what's wrong with either. Unchanged without a `sarthi` table.
fn check(ctx: &Ctx, sarthi: Option<&Value>, options: LuaTable, external: bool) -> Result<Value, String> {
	let Some(sarthi) = sarthi else { return Ok(options.into_value()) };
	let Some(sarthi) = LuaTable::of(sarthi.clone()) else {
		return Err(format!("`sarthi` takes a table, not a {}", lua_type(sarthi)));
	};
	for (key, value) in sarthi.iter() {
		if !OPTIONS.contains(&key) && !EXTERNAL_ONLY.iter().any(|(only, _)| *only == key) {
			return Err(format!("`sarthi` has no `{key}`"));
		}
		if let Some((_, why)) = EXTERNAL_ONLY.iter().find(|(only, _)| *only == key)
			&& !external
			&& !value.is_nil()
		{
			return Err(format!("`sarthi.{key}` needs `external = true`: {why}"));
		}
		if LuaTable::of(value.clone()).is_none() {
			return Err(format!("`sarthi.{key}` takes a table, not a {}", lua_type(value)));
		}
	}

	let mut merged = options;
	merged.insert("managed", Value::Boolean(true));
	for section in OPTIONS {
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
	ctx.on_main(move |app| app.settings.window.with(&options).validate())?
		.map_err(|mistake| format!("`sarthi`: {mistake}"))?;
	Ok(merged)
}

/// `place` with what it's relative to as it is now, before a window is opened and maybe entered: the current window
/// for `'win'` without one, and the cursor for `'cursor'`.
fn resolve(ctx: &Ctx, place: Option<&Value>) -> Result<Option<WindowPlace>, String> {
	let Some(place) = place.filter(|place| !place.is_nil()) else { return Ok(None) };
	let mut place: WindowPlace = decode(place.clone()).map_err(|mistake| format!("`sarthi.place`: {mistake}"))?;

	match place.relative {
		Some(PlaceRelative::Win) if place.win.is_none_or(|win| win.0 == 0) => {
			place.win = Some(ctx.nvim.current_win().map_err(Ctx::neovim_error)?);
		},
		// By the cursor where it is now, which sarthi only learns with Neovim's next redraw: relative to the current
		// window, at the cursor's cell of it, so in its own cells if it's an external window with fonts of its own.
		Some(PlaceRelative::Cursor) => {
			let win = ctx.nvim.current_win().map_err(Ctx::neovim_error)?;
			let line: f64 = ctx.nvim.call_function("winline", Vec::new()).map_err(Ctx::neovim_error)?;
			let col: f64 = ctx.nvim.call_function("wincol", Vec::new()).map_err(Ctx::neovim_error)?;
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
fn or_current(ctx: &Ctx, win: Window) -> Result<Window, String> {
	if win.0 == 0 { ctx.nvim.current_win().map_err(Ctx::neovim_error) } else { Ok(win) }
}

/// Whether `win` is an external window now.
fn is_external(ctx: &Ctx, win: Window) -> Result<bool, String> {
	let config = LuaTable::or_empty(ctx.nvim.win_get_config(win).map_err(Ctx::neovim_error)?);
	Ok(config.get("external").is_some_and(truthy))
}

/// `config` without its `sarthi` table, for Neovim, and the table.
fn split(config: Value) -> Result<(LuaTable, Option<Value>), String> {
	let Some(mut neovim) = LuaTable::of(config.clone()) else {
		return Err(format!("the config takes a table, not a {}", lua_type(&config)));
	};
	let sarthi = neovim.remove("sarthi");
	Ok((neovim, sarthi.filter(|sarthi| !sarthi.is_nil())))
}
