//! The Neovim child process.

use std::time::{Duration, Instant};
use std::{process, thread};

/// The Neovim child process. When dropped, waits for it to exit, killing it if it doesn't exit within
/// [`NvimProcess::EXIT_TIMEOUT`].
pub(super) struct NvimProcess(pub(super) process::Child);

impl Drop for NvimProcess {
	fn drop(&mut self) {
		let deadline = Instant::now() + Self::EXIT_TIMEOUT;

		while Instant::now() < deadline {
			match self.0.try_wait() {
				Ok(Some(_)) | Err(_) => return,
				Ok(None) => thread::sleep(Duration::from_millis(10)),
			}
		}

		tracing::warn!("Neovim didn't exit within {:?}, killing it", Self::EXIT_TIMEOUT);
		let _ = self.0.kill();
		let _ = self.0.wait();
	}
}

impl NvimProcess {
	/// How long to wait for Neovim to exit on its own before killing it. Generous, since killing it
	/// while it writes ShaDa leaves a temporary file behind.
	pub(super) const EXIT_TIMEOUT: Duration = Duration::from_secs(3);
}
