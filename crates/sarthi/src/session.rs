//! The connection to Neovim: starting it, attaching sarthi's UI to it, and sending it what the user does.

use std::ffi::{OsStr, OsString};
use std::thread;

use editor::Editor;
use flume::Receiver;
use rpc::client::{Message, Nvim};
use rpc::neovim::{
	ClientInfo, ClientVersion, InputMouseParams, Notification, UiAttachParams, UiOptions, UiTryResizeParams,
};
use rpc::sarthi::{FILES, MODULES, STARTUP, WinClosedArgs};
use winit::event_loop::EventLoopProxy;

use crate::api;
use crate::app::AppEvent;
use crate::error::{Error, StartError};
use crate::startup;
use crate::windows::GridSize;

/// Neovim, as sarthi's UI is attached to it, or why it didn't start, which the window shows instead.
pub struct Session {
	nvim: Result<Nvim, StartError>,

	/// Grid size last sent to Neovim, so resizes that don't change it aren't sent again.
	ui_size: GridSize,
}

impl Session {
	/// Runs Neovim, `nvim`, with `args` from the command line, like files to edit. Its notifications are sent to the main
	/// thread through `proxy`, and its requests are answered on a thread pool.
	pub fn start(nvim: &OsStr, args: &[OsString], proxy: EventLoopProxy<AppEvent>) -> Result<Self, Error> {
		let env = startup::login_environment();
		// Requests from Neovim are rare, so a few threads are enough, even for requests nested in others.
		let pool = rayon::ThreadPoolBuilder::new()
			.num_threads(4)
			.thread_name(|index| format!("sarthi-api-{index}"))
			.build()?;
		let nvim = startup::start(nvim, args, env.as_deref()).map(|(nvim, messages)| {
			let ctx = api::Ctx::new(nvim.handle(), proxy.clone());
			thread::spawn(move || Self::forward(&messages, &proxy, &ctx, &pool));
			nvim
		});
		if let Err(error) = &nvim {
			eprintln!("sarthi: {error}");
		}
		Ok(Self { nvim, ui_size: GridSize { width: 0, height: 0 } })
	}

	/// Whether Neovim started.
	pub fn is_running(&self) -> bool {
		self.nvim.is_ok()
	}

	/// Attaches sarthi's UI with a grid of `size`. Without Neovim, `editor` shows why it didn't start instead.
	pub fn attach(&mut self, editor: &mut Editor, size: GridSize) -> Result<(), Error> {
		self.ui_size = size;
		let nvim = match &self.nvim {
			Ok(nvim) => nvim,
			Err(error) => {
				startup::show(editor, error, size.width, size.height);
				return Ok(());
			},
		};

		// Names sarthi's channel, so plugins can tell it's sarthi.
		nvim.set_client_info(Self::client_info())?;

		// All before attaching, so before the user's config, which Neovim sources once a UI attached. A config can then
		// check for sarthi (`if vim.g.sarthi then … end`) and use `require("sarthi")`.
		nvim.set_var("sarthi", true)?;
		let channel = nvim.channel()?;
		if let Err(error) = nvim.exec_lua::<()>(STARTUP, (channel, MODULES, FILES)) {
			tracing::warn!("Couldn't set up sarthi's Lua: {error}");
		}
		// With multigrid, Neovim draws each window to its own grid, and sarthi places and stacks them.
		nvim.ui_attach(UiAttachParams { width: size.width, height: size.height, options: UiOptions::all() })?;
		Ok(())
	}

	/// Resizes Neovim's grid to `size`, if it changed. Without Neovim, `editor` shows why it didn't start on the new
	/// screen.
	pub fn resize(&mut self, editor: &mut Editor, size: GridSize) -> Result<(), Error> {
		if size == self.ui_size {
			return Ok(());
		}
		match &self.nvim {
			Ok(nvim) => nvim.ui_try_resize(UiTryResizeParams { width: size.width, height: size.height })?,
			Err(error) => startup::show(editor, error, size.width, size.height),
		}
		self.ui_size = size;
		Ok(())
	}

	/// Types `keys`, in Neovim's key notation. Errors mean the connection closed, after which the app exits anyway.
	pub fn input(&self, keys: &str) {
		if let Ok(nvim) = &self.nvim
			&& let Err(error) = nvim.input(keys)
		{
			tracing::warn!("Couldn't send {keys} to Neovim: {error}");
		}
	}

	/// Sends mouse events. Errors mean the connection closed, after which the app exits anyway.
	pub fn input_mouse(&self, events: impl IntoIterator<Item = InputMouseParams>) {
		let Ok(nvim) = &self.nvim else { return };
		for event in events {
			if let Err(error) = nvim.input_mouse(event) {
				tracing::warn!("Couldn't send a mouse event to Neovim: {error}");
			}
		}
	}

	/// Tells Neovim whether the window has the focus.
	pub fn set_focus(&self, focused: bool) {
		if let Ok(nvim) = &self.nvim
			&& let Err(error) = nvim.ui_set_focus(focused)
		{
			tracing::warn!("Couldn't tell Neovim about focus: {error}");
		}
	}

	/// Asks Neovim to quit, which asks about unsaved changes first. It is false if it couldn't be asked, so the window
	/// should close at once.
	pub fn ask_to_quit(&self) -> bool {
		let Ok(nvim) = &self.nvim else { return false };
		let asked = nvim.ask_to_quit();
		if let Err(error) = &asked {
			tracing::warn!("Couldn't ask Neovim to quit: {error}");
		}
		asked.is_ok()
	}

	/// Shows `message` as an error in Neovim.
	pub fn show_error(&self, message: &str) {
		if let Ok(nvim) = &self.nvim
			&& let Err(error) = nvim.show_error(message)
		{
			tracing::warn!("Couldn't show an error in Neovim ({message}): {error}");
		}
	}

	/// Shows `message` as a warning in Neovim.
	pub fn show_warning(&self, message: &str) {
		if let Ok(nvim) = &self.nvim
			&& let Err(error) = nvim.show_warning(message)
		{
			tracing::warn!("Couldn't show a warning in Neovim ({message}): {error}");
		}
	}

	/// Sets string option `name` to `value`, without waiting for it.
	pub fn set_string_option_later(&self, name: &str, value: String) -> Result<(), String> {
		let nvim = self.nvim.as_ref().map_err(ToString::to_string)?;
		nvim.set_string_option_later(name, value).map_err(|error| error.to_string())
	}
}

impl Session {
	/// How sarthi introduces itself to Neovim (`:help nvim_set_client_info()`).
	fn client_info() -> ClientInfo {
		let number = |part: &str| part.parse().unwrap_or(0);
		let version = ClientVersion {
			major: number(env!("CARGO_PKG_VERSION_MAJOR")),
			minor: number(env!("CARGO_PKG_VERSION_MINOR")),
			patch: number(env!("CARGO_PKG_VERSION_PATCH")),
		};
		ClientInfo { name: String::from("sarthi"), version, kind: "ui" }
	}

	/// Passes what Neovim sends on until the connection closes, notifications to the main thread and requests to the
	/// API's `pool`.
	fn forward(
		messages: &Receiver<Message>,
		main: &EventLoopProxy<AppEvent>,
		ctx: &api::Ctx,
		pool: &rayon::ThreadPool,
	) {
		for message in messages.iter() {
			match message {
				Message::Notification(Notification::WinClosed(WinClosedArgs { win })) => ctx.forget(win),
				Message::Notification(notification) => _ = main.send_event(AppEvent::Nvim(notification)),
				Message::Request(request) => {
					let ctx = ctx.clone();
					pool.spawn(move || api::handle(&ctx, request));
				},
			}
		}

		// The message stream only ends once the connection to Neovim is closed.
		_ = main.send_event(AppEvent::NvimExited);
	}
}
