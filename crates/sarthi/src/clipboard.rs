//! The system clipboard and primary selection, for Neovim's `+` and `*` registers.

mod copies;

use copies::Copies;

use std::time::Instant;

use rpc::sarthi::{Copied, Paste, Register};
use winit::window::Window;

/// The system clipboard, for Neovim's `+` and `*` registers.
pub struct Clipboard {
	clipboard: window_clipboard::Clipboard,
	copies: Copies,
}

impl Clipboard {
	/// Connects to the clipboard of `window`'s display.
	pub fn connect(window: &Window) -> Result<Self, String> {
		// SAFETY: the display stays valid while `Clipboard` lives: the window state drops it before the window.
		let clipboard = unsafe { window_clipboard::Clipboard::connect(window) }.map_err(|err| err.to_string())?;
		Ok(Self { clipboard, copies: Copies::default() })
	}

	pub fn copy(&mut self, register: Register, copied: Copied) -> Result<(), String> {
		let text = copied.lines.join("\n");
		let written = match register {
			// Platforms without a primary selection use the clipboard for both.
			Register::Primary => self.clipboard.write_primary(text.clone()),
			Register::Clipboard => None,
		};

		written
			.unwrap_or_else(|| self.clipboard.write(text))
			.map_err(|err| err.to_string())?;

		self.copies.copied(register, copied, Instant::now());
		Ok(())
	}

	pub fn paste(&mut self, register: Register) -> Result<Paste, String> {
		let read = match register {
			Register::Primary => self.clipboard.read_primary(),
			Register::Clipboard => None,
		};
		let text = read.unwrap_or_else(|| self.clipboard.read()).map_err(|err| err.to_string());
		self.copies.paste(register, text, Instant::now())
	}
}
