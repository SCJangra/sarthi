//! Neovim: its process and the API functions sarthi calls.

mod child;
mod handle;

use child::NvimProcess;
pub use handle::NvimHandle;

use std::ffi::{OsStr, OsString};
use std::ops::Deref;
use std::process;
use std::time::Duration;

use flume::Receiver;

use crate::{Error, Message, RpcClient};

/// How long to wait for Neovim to exit on its own before killing it. Generous, since killing it
/// while it writes ShaDa leaves a temporary file behind.
const EXIT_TIMEOUT: Duration = Duration::from_secs(3);

/// Neovim, running embedded, and the API functions sarthi calls.
pub struct Nvim {
	/// What calls it, here and on other threads.
	handle: NvimHandle,

	// Fields drop in order: dropping `rpc` closes Neovim's input, which makes it exit, and then
	// `process` waits for that.
	#[expect(dead_code, reason = "kept for its drop, which closes Neovim's input")]
	rpc: RpcClient,
	#[allow(dead_code, reason = "kept for its drop, which waits for Neovim to exit")]
	process: NvimProcess,
}

impl Nvim {
	/// Starts Neovim, `program`, embedded, with `args` too, e.g. files to edit, in environment `env`, or sarthi's for
	/// `None`. Returns it and what it sends unasked (notifications, and requests from sarthi's Lua), which ends once
	/// Neovim exits.
	///
	/// # Errors
	///
	/// Fails if Neovim can't be started.
	pub fn start(
		program: &OsStr,
		args: &[impl AsRef<OsStr>],
		env: Option<&[(OsString, OsString)]>,
	) -> Result<(Self, Receiver<Message>), Error> {
		let args = [OsStr::new("--embed")].into_iter().chain(args.iter().map(AsRef::as_ref));
		Self::spawn(program, args, env)
	}

	/// Starts Neovim, `program`, with `args`, which must include `--embed`.
	fn spawn<'a>(
		program: &OsStr,
		args: impl IntoIterator<Item = &'a OsStr>,
		env: Option<&[(OsString, OsString)]>,
	) -> Result<(Self, Receiver<Message>), Error> {
		let mut command = process::Command::new(program);
		// Only what's given, e.g. the login shell's.
		if let Some(env) = env {
			command.env_clear().envs(env.iter().map(|(name, value)| (name, value)));
		}
		let mut nvim = command
			.args(args)
			.stdin(process::Stdio::piped())
			.stdout(process::Stdio::piped())
			.spawn()
			.map_err(Error::SpawnNvim)?;

		let stdin = nvim.stdin.take().expect("stdin handle present");
		let stdout = nvim.stdout.take().expect("stdout handle present");

		let (rpc, messages) = RpcClient::start(stdout, stdin);

		Ok((Self { handle: NvimHandle { rpc: rpc.handle() }, rpc, process: NvimProcess(nvim) }, messages))
	}

	/// A handle that calls Neovim from any thread, cheap to clone. It doesn't keep Neovim running: once this is dropped,
	/// its calls fail.
	pub fn handle(&self) -> NvimHandle {
		self.handle.clone()
	}
}

/// Calls through the handle, here on the thread that owns Neovim.
impl Deref for Nvim {
	type Target = NvimHandle;

	fn deref(&self) -> &NvimHandle {
		&self.handle
	}
}

#[cfg(test)]
mod tests {
	use std::path::Path;
	use std::time::Instant;

	use std::ffi::OsStr;

	use super::{EXIT_TIMEOUT, Nvim};

	/// An embedded Neovim that doesn't touch the user's config, ShaDa or swap files, or `None` on a machine without
	/// `nvim`, where the test is skipped.
	fn start() -> Option<(Nvim, impl Sized)> {
		let started = Nvim::start(OsStr::new("nvim"), &["--clean", "-i", "NONE", "-n"], None);
		started.inspect_err(|error| eprintln!("skipped: no nvim ({error})")).ok()
	}

	#[test]
	fn drop_waits_for_neovim_to_exit() {
		let Some((nvim, _messages)) = start() else { return };
		let pid = nvim.process.0.id();

		let start = Instant::now();
		drop(nvim);

		// Exiting on its own (not killed after the timeout), and reaped: no zombie left in /proc.
		assert!(start.elapsed() < EXIT_TIMEOUT, "Neovim had to be killed");
		assert!(!Path::new(&format!("/proc/{pid}")).exists(), "Neovim process {pid} still exists");
	}

	#[test]
	fn show_error() {
		let Some((nvim, _messages)) = start() else { return };
		nvim.show_error("guifont: font not found: X").unwrap();
		// Neovim handles the notification first, then this call.
		let error: String = nvim.exec_lua("return vim.v.errmsg", ()).unwrap();
		assert_eq!(error, "guifont: font not found: X");

		// With an error shown, Neovim doesn't exit right away when its input closes; quitting spares the test the wait.
		nvim.exec_lua::<()>("vim.schedule(function() vim.cmd('qa!') end)", ()).unwrap();
	}

	#[test]
	fn channel_and_set_var() {
		let Some((nvim, _messages)) = start() else { return };
		// The channel Neovim says we're on is the one Lua sees for us.
		let channel = nvim.channel().unwrap();
		let listed: u64 = nvim
			.exec_lua(
				"for _, chan in ipairs(vim.api.nvim_list_chans()) do if chan.mode == 'rpc' then return chan.id end end",
				(),
			)
			.unwrap();
		assert_eq!(channel, listed);

		nvim.set_var("sarthi_test", (true, 3)).unwrap();
		let value: (bool, u32) = nvim.exec_lua("return vim.g.sarthi_test", ()).unwrap();
		assert_eq!(value, (true, 3));
	}

	#[test]
	fn asking_to_quit_asks_about_unsaved_changes() {
		use std::{thread, time::Duration};

		use crate::{UiAttachParams, UiOptions};

		// With a UI, as sarthi is: without one, Neovim answers its own question.
		let Some((mut nvim, _messages)) = start() else { return };
		let options = UiOptions { ext_linegrid: true, ..UiOptions::default() };
		nvim.ui_attach(UiAttachParams { width: 40, height: 10, options }).unwrap();
		nvim.exec_lua::<()>("vim.api.nvim_buf_set_lines(0, 0, -1, false, { 'unsaved' })", ())
			.unwrap();

		// It asks instead of quitting, and stays after "Cancel".
		nvim.ask_to_quit().unwrap();
		thread::sleep(Duration::from_millis(300));
		assert!(nvim.process.0.try_wait().unwrap().is_none(), "Neovim quit with unsaved changes");
		nvim.input("c").unwrap();
		thread::sleep(Duration::from_millis(100));
		assert!(nvim.process.0.try_wait().unwrap().is_none());

		// Nothing unsaved: it quits.
		nvim.exec_lua::<()>("vim.bo.modified = false", ()).unwrap();
		nvim.ask_to_quit().unwrap();
		let start = Instant::now();
		while nvim.process.0.try_wait().unwrap().is_none() {
			assert!(start.elapsed() < Duration::from_secs(2), "Neovim didn't quit");
			thread::sleep(Duration::from_millis(20));
		}
	}
}
