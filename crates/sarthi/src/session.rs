//! The connection to Neovim: starting it, attaching sarthi's UI to it, and sending it what the user does.

mod start_error;

pub use start_error::StartError;

use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal, Read};
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use editor::Editor;
use flume::Receiver;
use rpc::client::{Error as RpcError, Message, Nvim};
use rpc::neovim::{
	ClientInfo, ClientVersion, InputMouseParams, Notification, UiAttachParams, UiOptions, UiTryResizeParams,
};
use rpc::sarthi::{MODULES, STARTUP, WinClosedArgs};
use winit::event_loop::EventLoopProxy;

use crate::api;
use crate::app::AppEvent;
use crate::error::Error;
use crate::windows::GridSize;

/// Neovim, as sarthi's UI is attached to it, or why it didn't start, which the window shows instead.
pub struct Session {
	nvim: Result<Nvim, StartError>,

	/// Grid size last sent to Neovim, so resizes that don't change it aren't sent again.
	ui_size: GridSize,
}

impl Session {
	/// The oldest Neovim sarthi works with, as major and minor version.
	pub const MINIMUM: (u64, u64) = (0, 12);

	/// How long the login shell gets to print its environment.
	const SHELL_TIMEOUT: Duration = Duration::from_secs(2);

	/// Runs Neovim, `nvim`, with `args` from the command line, like files to edit. Its notifications are sent to the main
	/// thread through `proxy`, and its requests are answered on a thread pool.
	pub fn start(nvim: &OsStr, args: &[OsString], proxy: EventLoopProxy<AppEvent>) -> Result<Self, Error> {
		let env = Self::login_environment();
		// Requests from Neovim are rare, so a few threads are enough, even for requests nested in others.
		let pool = rayon::ThreadPoolBuilder::new()
			.num_threads(4)
			.thread_name(|index| format!("sarthi-api-{index}"))
			.build()?;

		let nvim = Self::launch(nvim, args, env.as_deref()).map(|(nvim, messages)| {
			let api = api::Api::new(nvim.handle(), proxy.clone());
			thread::spawn(move || Self::forward(&messages, &proxy, &api, &pool));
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
				error.show(editor, size.width, size.height);
				return Ok(());
			},
		};

		// Names sarthi's channel, so plugins can tell it's sarthi.
		nvim.set_client_info(Self::client_info())?;

		// All before attaching, so before the user's config, which Neovim sources once a UI attached. A config can then
		// check for sarthi (`if vim.g.sarthi then … end`) and use `require("sarthi")`.
		nvim.set_var("sarthi", true)?;
		let channel = nvim.channel()?;
		if let Err(error) = nvim.exec_lua::<()>(STARTUP, (channel, MODULES)) {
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
			Err(error) => error.show(editor, size.width, size.height),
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
	/// Starts Neovim, `nvim`, with `args`, in `env` or else sarthi's, if it's at least [`Session::MINIMUM`].
	fn launch(
		nvim: &OsStr,
		args: &[OsString],
		env: Option<&[(OsString, OsString)]>,
	) -> Result<(Nvim, Receiver<Message>), StartError> {
		let (client, messages) = Nvim::start(nvim, args, env).map_err(|error| match error {
			RpcError::SpawnNvim(error) if error.kind() == io::ErrorKind::NotFound => {
				StartError::NotFound { nvim: nvim.to_owned() }
			},
			RpcError::SpawnNvim(error) => StartError::Failed { nvim: nvim.to_owned(), error: error.to_string() },
			error => StartError::Failed { nvim: nvim.to_owned(), error: error.to_string() },
		})?;
		// `vim.version()` is from 0.9, so older ones fail here.
		let version =
			client.exec_lua::<(u64, u64, u64)>("local v = vim.version() return { v.major, v.minor, v.patch }", ());
		match version {
			Ok((major, minor, _)) if (major, minor) >= Self::MINIMUM => Ok((client, messages)),
			Ok((major, minor, patch)) => {
				Err(StartError::TooOld { nvim: nvim.to_owned(), version: Some(format!("{major}.{minor}.{patch}")) })
			},
			Err(_) => Err(StartError::TooOld { nvim: nvim.to_owned(), version: None }),
		}
	}

	/// The login shell's environment, when sarthi wasn't started from a terminal. A desktop launcher's often lacks what
	/// the user's profile adds to `PATH`, where Neovim and the tools it runs are. It is `None` from a terminal, or if the
	/// shell fails or takes too long.
	fn login_environment() -> Option<Vec<(OsString, OsString)>> {
		if io::stdin().is_terminal() {
			return None;
		}

		let shell = std::env::var_os("SHELL")?;
		let mut child = Command::new(&shell)
			.args(["-l", "-c", "env -0"])
			.stdin(Stdio::null())
			.stdout(Stdio::piped())
			.stderr(Stdio::null())
			.spawn()
			.ok()?;

		let mut stdout = child.stdout.take()?;
		let (sender, receiver) = mpsc::channel();
		thread::spawn(move || {
			let mut output = Vec::new();
			let _ = stdout.read_to_end(&mut output);
			let _ = sender.send(output);
		});

		let output = receiver.recv_timeout(Self::SHELL_TIMEOUT);
		if output.is_err() {
			tracing::warn!("{} took too long to give its environment; Neovim gets sarthi's", shell.display());
			let _ = child.kill();
		}

		let _ = child.wait();
		let env = Self::environment(&output.ok()?);
		env.iter().any(|(name, _)| name == "PATH").then_some(env)
	}

	/// The variables in `env -0`'s output. What a profile printed before them, like a greeting, ends with a newline,
	/// which no variable's name has, so it's left out.
	fn environment(output: &[u8]) -> Vec<(OsString, OsString)> {
		output
			.split(|byte| *byte == 0)
			.filter_map(|entry| {
				let at = entry.iter().position(|byte| *byte == b'=')?;
				let (name, value) = (&entry[..at], &entry[at + 1..]);
				let name = name.rsplit(|byte| *byte == b'\n').next().unwrap_or(name);
				let valid = !name.is_empty() && !name.iter().any(|byte| byte.is_ascii_whitespace());
				valid.then(|| (OsStr::from_bytes(name).to_owned(), OsStr::from_bytes(value).to_owned()))
			})
			.collect()
	}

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
		api: &api::Api,
		pool: &rayon::ThreadPool,
	) {
		for message in messages.iter() {
			match message {
				Message::Notification(Notification::WinClosed(WinClosedArgs { win })) => api.forget(win),
				// The panels' colors are asked of Neovim, which a pool thread waits for.
				Message::Notification(Notification::ColorschemeChanged(_)) => {
					let api = api.clone();
					pool.spawn(move || api.refresh_panels());
				},
				Message::Notification(notification) => _ = main.send_event(AppEvent::Nvim(notification)),
				Message::Request(request) => {
					let api = api.clone();
					pool.spawn(move || api.handle(request));
				},
			}
		}

		// The message stream only ends once the connection to Neovim is closed.
		_ = main.send_event(AppEvent::NvimExited);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn not_found() {
		let missing = OsString::from("/nonexistent/nvim");
		let error = Session::launch(&missing, &[], None).err().unwrap();

		assert_eq!(error, StartError::NotFound { nvim: missing });
		assert!(
			error
				.to_string()
				.starts_with("Sarthi couldn't find Neovim: `/nonexistent/nvim` wasn't found.")
		);
	}

	#[test]
	fn the_neovim_here_is_new_enough() {
		let args = ["--clean", "-i", "NONE", "-n"].map(OsString::from);
		let (nvim, _messages) = Session::launch(&OsString::from("nvim"), &args, None).unwrap();
		drop(nvim);
	}

	#[test]
	fn environment_from_env_0() {
		let output = b"Welcome!\nPATH=/a:/b\0HOME=/home/me\0EMPTY=\0LINES=one\ntwo\0";
		let env = Session::environment(output);
		let env: Vec<(&str, &str)> = env
			.iter()
			.map(|(name, value)| (name.to_str().unwrap(), value.to_str().unwrap()))
			.collect();

		// The greeting before the first variable isn't part of it.
		assert_eq!(env, [("PATH", "/a:/b"), ("HOME", "/home/me"), ("EMPTY", ""), ("LINES", "one\ntwo")]);
	}
}
