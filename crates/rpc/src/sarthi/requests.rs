//! Sarthi's API: what Lua asks of Sarthi, decoded straight from Neovim's requests. The method is the variant's name in
//! snake case, e.g. `rpcrequest(channel, "nvim_open_win", buf, enter, config)`, and the arguments are decoded in order
//! into the variant's struct. `runtime/lua/sarthi/` only wraps these calls.
//!
//! The Lua module and the window functions:
//!
#![doc = include_str!("doc/lua.md")]
//!
#![doc = include_str!("doc/api.md")]

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::{Buffer, DeserializeTaggedEnum, PanelId, Register, Settings, Window};

/// What Lua asks of Sarthi: a variant each, named like its Rust method in snake case. Some are the Lua
/// module's functions, which call them.
#[derive(Debug, DeserializeTaggedEnum)]
#[cfg_attr(test, derive(PartialEq))]
pub enum Request {
	/// Sets Sarthi's settings: those given, and the defaults of the rest, in place of what an earlier call gave.
	/// Applies at once, so it can be called again later, e.g. from a keymap. A mistake is an error at the call.
	Setup(SetupArgs),

	/// The settings in effect: those given to `setup()`, and the defaults of the rest, e.g. to place a window past
	/// another's padding when it has the user's. A copy: changing it changes nothing.
	GetSettings(GetSettingsArgs),

	/// Sets the font size, in points (4 to 96), by setting `:h` in `guifont`. Window fonts with a size of their own keep
	/// it.
	SetFontSize(SetFontSizeArgs),

	/// Get current font size set in `guifont`.
	GetFontSize,

	/// Makes the font `delta` points bigger, or smaller if negative, by setting `:h` in `guifont`, and each window font
	/// with a size of its own (`sarthi.font.size`) too. Sizes stay within 4 to 96 points.
	ChangeFontSize(ChangeFontSizeArgs),

	/// Like `vim.api.nvim_open_win()`, with a `sarthi` table in `config` ([`WindowConfig`](#sarthi.WindowConfig)).
	/// Managed even without one: it has the settings' outline, corners and padding. A mistake in the `sarthi` table
	/// closes the window again, so the call does nothing but fail.
	NvimOpenWin(NvimOpenWinArgs),

	/// Like `vim.api.nvim_win_set_config()`, with a `sarthi` table in `config`: what it gives replaces what was given
	/// before, key by key, and a section's values key by key too.
	NvimWinSetConfig(NvimWinSetConfigArgs),

	/// Like `vim.api.nvim_win_get_config()`, with the window's `sarthi` table: its `w:sarthi`, and what else was given.
	NvimWinGetConfig(NvimWinGetConfigArgs),

	/// Opens a panel with `config` ([`PanelConfig`](crate::PanelConfig)), and returns its id.
	PanelOpen(PanelOpenArgs),

	/// Merges `config` into what a panel was given, like `nvim_win_set_config()`. Each key given replaces its value, the
	/// sections merge key by key, and `child` replaces the whole tree.
	PanelSetConfig(PanelSetConfigArgs),

	/// What a panel was given, merged, without the defaults filled in.
	PanelGetConfig(PanelGetConfigArgs),

	/// Closes a panel and every window in its slots.
	PanelClose(PanelCloseArgs),

	/// The clipboard provider copying to `+` or `*`.
	SetClipboard(SetClipboardArgs),

	/// The clipboard provider pasting from `+` or `*`.
	GetClipboard(GetClipboardArgs),

	/// A method sarthi doesn't know.
	Other {
		/// Its name.
		method: String,

		/// Its arguments, skipped.
		value: IgnoredAny,
	},
}

/// The arguments of [`Request::Setup`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct SetupArgs {
	/// The settings ([Settings](#sarthi-settings)); left out, all the defaults.
	// Boxed: the settings are large, and other messages shouldn't take their room.
	pub settings: Option<Box<Settings>>,
}

/// The arguments of [`Request::GetSettings`]: none.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct GetSettingsArgs {}

/// The arguments of [`Request::SetFontSize`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct SetFontSizeArgs {
	/// Size in points.
	pub points: f32,
}

/// The arguments of [`Request::ChangeFontSize`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct ChangeFontSizeArgs {
	/// Points to add, or to take away if negative.
	pub delta: f32,
}

/// The arguments of [`Request::NvimOpenWin`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct NvimOpenWinArgs {
	/// The buffer it shows.
	pub buf: Buffer,

	/// Whether it becomes the current window.
	pub enter: bool,

	/// Neovim's window config, with a `sarthi` table in it.
	pub config: rmpv::Value,
}

/// The arguments of [`Request::NvimWinSetConfig`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct NvimWinSetConfigArgs {
	/// The window, or 0 for the current one.
	#[serde(deserialize_with = "Window::from_number")]
	pub win: Window,

	/// Neovim's window config, with a `sarthi` table in it.
	pub config: rmpv::Value,
}

/// The arguments of [`Request::NvimWinGetConfig`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct NvimWinGetConfigArgs {
	/// The window, or 0 for the current one.
	#[serde(deserialize_with = "Window::from_number")]
	pub win: Window,
}

/// The arguments of [`Request::PanelOpen`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct PanelOpenArgs {
	/// The panel's config, kept as given so later configs can merge into it.
	pub config: rmpv::Value,
}

/// The arguments of [`Request::PanelSetConfig`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct PanelSetConfigArgs {
	/// The panel.
	pub panel: PanelId,

	/// What to merge into its config.
	pub config: rmpv::Value,
}

/// The arguments of [`Request::PanelGetConfig`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct PanelGetConfigArgs {
	/// The panel.
	pub panel: PanelId,
}

/// The arguments of [`Request::PanelClose`].
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct PanelCloseArgs {
	/// The panel.
	pub panel: PanelId,
}

/// The clipboard provider's copy.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct SetClipboardArgs {
	/// `+` or `*`.
	pub register: Register,
	/// The lines copied.
	pub lines: Vec<String>,

	/// `v`, `V` or a block like `^V10`.
	pub regtype: String,
}

/// The clipboard provider's paste.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct GetClipboardArgs {
	/// `+` or `*`.
	pub register: Register,
}

#[cfg(test)]
mod tests {
	use rmpv::Value;

	use super::{
		PanelCloseArgs, PanelGetConfigArgs, PanelOpenArgs, PanelSetConfigArgs, Request, SetClipboardArgs,
		SetFontSizeArgs,
	};
	use crate::{PanelId, Register};

	/// `[method, [args…]]`, the way Neovim sends a request after its id.
	fn decode(method: &str, args: Vec<Value>) -> Result<Request, String> {
		let request = Value::Array(vec![Value::from(method), Value::Array(args)]);
		rmpv::ext::from_value(request).map_err(|rmpv::ext::Error::Syntax(message)| message)
	}

	#[test]
	fn arguments_decode_in_order() {
		let lines = Value::Array(vec![Value::from("one"), Value::from("")]);
		let request = decode("set_clipboard", vec![Value::from("+"), lines, Value::from("V")]).unwrap();
		let Request::SetClipboard(SetClipboardArgs { register, lines, regtype }) = request else {
			panic!("{request:?}")
		};
		assert_eq!(
			(register, lines, regtype.as_str()),
			(Register::Clipboard, vec![String::from("one"), String::new()], "V")
		);

		let request = decode("get_clipboard", vec![Value::from("*")]).unwrap();
		assert!(matches!(&request, Request::GetClipboard(args) if args.register == Register::Primary), "{request:?}");

		// An empty Lua table arrives as an array: all settings at their defaults.
		let request = decode("setup", vec![Value::Array(Vec::new())]).unwrap();
		assert!(matches!(request, Request::Setup(_)), "{request:?}");

		// No settings: the defaults.
		let request = decode("setup", vec![Value::Nil]).unwrap();
		assert_eq!(request, Request::Setup(super::SetupArgs { settings: None }));

		// A Lua integer as a size.
		let request = decode("set_font_size", vec![Value::from(14)]).unwrap();
		let expected = SetFontSizeArgs { points: 14.0 };
		assert_eq!(request, Request::SetFontSize(expected));

		// No arguments.
		assert_eq!(decode("get_font_size", vec![]).unwrap(), Request::GetFontSize);
	}

	#[test]
	fn panel_requests() {
		let config = Value::Map(vec![(Value::from("gap"), Value::from(4))]);
		let request = decode("panel_open", vec![config.clone()]).unwrap();
		assert_eq!(request, Request::PanelOpen(PanelOpenArgs { config: config.clone() }));

		let request = decode("panel_set_config", vec![Value::from(2), config.clone()]).unwrap();
		assert_eq!(request, Request::PanelSetConfig(PanelSetConfigArgs { panel: PanelId(2), config }));

		let request = decode("panel_get_config", vec![Value::from(2)]).unwrap();
		assert_eq!(request, Request::PanelGetConfig(PanelGetConfigArgs { panel: PanelId(2) }));

		let request = decode("panel_close", vec![Value::from(3)]).unwrap();
		assert_eq!(request, Request::PanelClose(PanelCloseArgs { panel: PanelId(3) }));

		assert!(decode("panel_close", vec![Value::from("one")]).is_err());
	}

	#[test]
	fn mismatches() {
		let error = decode("get_clipboard", vec![Value::from("a")]).unwrap_err();
		assert_eq!(error, "no clipboard register `a`, expected `+` or `*`");

		let settings = Value::Map(vec![(Value::from("scrol"), Value::Array(Vec::new()))]);
		let error = decode("setup", vec![settings]).unwrap_err();
		assert!(error.contains("unknown field `scrol`"), "{error}");

		assert!(matches!(decode("get_settings", vec![]), Ok(Request::GetSettings(_))));

		let request = decode("unknown", vec![]).unwrap();
		assert!(matches!(&request, Request::Other { method, .. } if method == "unknown"), "{request:?}");
	}
}
