//! A handle to call Neovim from any thread.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{
	Buffer, CallFunction, ClientInfo, Error, ExecLua, GetChanInfo, GetCurrentWin, GetStringOption, Input, InputMouse,
	InputMouseParams, NoOpts, OpenWin, RpcHandle, SetClientInfo, SetStringOption, SetVar, UiAttach, UiAttachParams,
	UiSetFocus, UiTryResize, UiTryResizeGrid, UiTryResizeGridParams, UiTryResizeParams, WinClose, WinGetConfig,
	WinSetConfig, WinSetVar, Window,
};

/// The API functions sarthi calls, from any thread (see [`super::Nvim::handle`]).
#[derive(Clone)]
pub struct NvimHandle {
	pub(super) rpc: RpcHandle,
}

impl NvimHandle {
	/// The id of the channel sarthi and Neovim talk on, e.g. for Lua code that calls back with `rpcrequest()`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error.
	pub fn channel(&self) -> Result<u64, Error> {
		Ok(self.rpc.call::<GetChanInfo>([0]).map_err(Error::Rpc)?.id)
	}

	/// Sets the global variable `g:name` (`vim.g.name` in Lua) to `value`, without waiting for Neovim
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn set_var<V: Serialize>(&self, name: &str, value: V) -> Result<(), Error> {
		self.rpc.notify::<SetVar<V>>((name.to_owned(), value)).map_err(Error::Rpc)
	}

	/// Identifies the client to Neovim, e.g. for Lua code looking for its channel
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn set_client_info(&self, info: ClientInfo) -> Result<(), Error> {
		self.rpc.notify::<SetClientInfo>(info).map_err(Error::Rpc)
	}

	/// Shows `message` as an error in Neovim (`vim.notify()` at ERROR level), without waiting for it
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn show_error(&self, message: &str) -> Result<(), Error> {
		self.show("ERROR", message)
	}

	/// Shows `message` as a warning in Neovim (`vim.notify()` at WARN level), without waiting for it
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn show_warning(&self, message: &str) -> Result<(), Error> {
		self.show("WARN", message)
	}

	pub(super) fn show(&self, level: &str, message: &str) -> Result<(), Error> {
		let code = format!("vim.notify(..., vim.log.levels.{level})");
		self.rpc.notify::<ExecLua>((code, vec![message.into()])).map_err(Error::Rpc)
	}

	/// Runs Lua `code` in Neovim with `args`, a tuple (`()` for none) the code gets as `...`, and waits for its result
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error Also if the result doesn't
	/// decode as `R`.
	pub fn exec_lua<R: DeserializeOwned>(&self, code: &str, args: impl Serialize) -> Result<R, Error> {
		let args = match rmpv::ext::to_value(args).map_err(|error| Error::Rpc(error.into()))? {
			rmpv::Value::Array(args) => args,
			rmpv::Value::Nil => Vec::new(),
			arg => vec![arg],
		};
		let result = self.rpc.call::<ExecLua>((code.to_owned(), args)).map_err(Error::Rpc)?;
		rmpv::ext::from_value(result).map_err(|error| Error::Rpc(error.into()))
	}

	/// Attaches as a UI and waits until Neovim accepted it
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error.
	pub fn ui_attach(&self, params: UiAttachParams) -> Result<rmpv::Value, Error> {
		self.rpc.call::<UiAttach>(params).map_err(Error::Rpc)
	}

	/// Asks Neovim to resize the UI, without waiting for it: the new size arrives with the redraws
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn ui_try_resize(&self, params: UiTryResizeParams) -> Result<(), Error> {
		self.rpc.notify::<UiTryResize>(params).map_err(Error::Rpc)
	}

	/// Asks Neovim to resize the window of a grid, without waiting for it: the new size arrives with the redraws
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn ui_try_resize_grid(&self, params: UiTryResizeGridParams) -> Result<(), Error> {
		self.rpc.notify::<UiTryResizeGrid>(params).map_err(Error::Rpc)
	}

	/// Types `keys`, in `:help key-notation`, without waiting for Neovim to process them
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn input(&self, keys: &str) -> Result<(), Error> {
		self.rpc.notify::<Input>([keys.to_owned()]).map_err(Error::Rpc)
	}

	/// Asks Neovim to quit as `:confirm qa` does, like gVim's close button: it asks about unsaved changes first, and
	/// may not quit. Typed as keys, so Neovim takes it in any mode, without waiting for it.
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn ask_to_quit(&self) -> Result<(), Error> {
		self.input("<Cmd>confirm qa<CR>")
	}

	/// Sends a mouse event, without waiting for Neovim to process it
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn input_mouse(&self, params: InputMouseParams) -> Result<(), Error> {
		self.rpc.notify::<InputMouse>(params).map_err(Error::Rpc)
	}

	/// Tells Neovim whether the UI has focus, for `FocusGained` and `FocusLost` autocommands
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn ui_set_focus(&self, focused: bool) -> Result<(), Error> {
		self.rpc.notify::<UiSetFocus>([focused]).map_err(Error::Rpc)
	}

	/// The current window
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn current_win(&self) -> Result<Window, Error> {
		self.rpc.call::<GetCurrentWin>([]).map_err(Error::Rpc)
	}

	/// Calls Vimscript function `name`, e.g. `winline`, with `args`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, Neovim raises an error, or the result doesn't decode
	/// as `R`.
	pub fn call_function<R: DeserializeOwned>(&self, name: &str, args: Vec<rmpv::Value>) -> Result<R, Error> {
		self.rpc.call::<CallFunction<R>>((name.to_owned(), args)).map_err(Error::Rpc)
	}

	/// Opens a window showing `buf`, with Neovim's window `config`, entering it if `enter`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error, e.g. about the config.
	pub fn open_win(&self, buf: Buffer, enter: bool, config: rmpv::Value) -> Result<Window, Error> {
		self.rpc.call::<OpenWin>((buf, enter, config)).map_err(Error::Rpc)
	}

	/// Closes `win`, even with changes not written if `force`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error.
	pub fn win_close(&self, win: Window, force: bool) -> Result<(), Error> {
		self.rpc.call::<WinClose>((win, force)).map_err(Error::Rpc)
	}

	/// `win`'s config, as Neovim gives it
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error.
	pub fn win_get_config(&self, win: Window) -> Result<rmpv::Value, Error> {
		self.rpc.call::<WinGetConfig>((win,)).map_err(Error::Rpc)
	}

	/// Changes `win`'s config to `config`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error, e.g. about the config.
	pub fn win_set_config(&self, win: Window, config: rmpv::Value) -> Result<(), Error> {
		self.rpc.call::<WinSetConfig>((win, config)).map_err(Error::Rpc)
	}

	/// `win`'s variable `w:name`, or nil if it has none
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error.
	pub fn win_get_var(&self, win: Window, name: &str) -> Result<rmpv::Value, Error> {
		self.call_function("getwinvar", vec![rmpv::Value::from(win.0), rmpv::Value::from(name), rmpv::Value::Nil])
	}

	/// Sets `win`'s variable `w:name` to `value`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error.
	pub fn win_set_var(&self, win: Window, name: &str, value: rmpv::Value) -> Result<(), Error> {
		self.rpc.call::<WinSetVar>((win, name.to_owned(), value)).map_err(Error::Rpc)
	}

	/// The value of string option `name`, e.g. `guifont`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error, e.g. for no such option.
	pub fn get_string_option(&self, name: &str) -> Result<String, Error> {
		self.rpc
			.call::<GetStringOption>((name.to_owned(), NoOpts {}))
			.map_err(Error::Rpc)
	}

	/// Sets string option `name`, e.g. `guifont`, to `value`
	///
	/// # Errors
	///
	/// Fails if the connection to Neovim closes before it answers, or Neovim raises an error, e.g. for a wrong value.
	pub fn set_string_option(&self, name: &str, value: String) -> Result<(), Error> {
		self.rpc
			.call::<SetStringOption>((name.to_owned(), value, NoOpts {}))
			.map_err(Error::Rpc)
	}

	/// Sets string option `name` to `value`, like [`NvimHandle::set_string_option`], without waiting for it. Neovim
	/// reports a wrong value as an error of its own.
	///
	/// # Errors
	///
	/// Fails once the connection to Neovim is closed.
	pub fn set_string_option_later(&self, name: &str, value: String) -> Result<(), Error> {
		self.rpc
			.notify::<SetStringOption>((name.to_owned(), value, NoOpts {}))
			.map_err(Error::Rpc)
	}
}
