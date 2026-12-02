//! The OS window and what draws into it.

use std::sync::Arc;

use renderer::{Rect, Renderer};
use rpc::sarthi::Settings;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::Window;

use crate::blur::Blur;
use crate::clipboard::Clipboard;

/// A window and its renderer, which holds what the window shows.
pub struct WindowState {
	/// The clipboard of the window's display, if it could connect. Dropped first: it needs the display.
	pub clipboard: Option<Clipboard>,

	/// The blur behind the window, which also needs the display.
	pub blur: Blur,

	pub window: Arc<Window>,
	pub renderer: Renderer,

	/// Where the input method was last told the cursor is, so it puts its candidates by it: left, top, width, height in
	/// pixels.
	pub ime_area: Option<Rect<u32>>,
}

impl WindowState {
	/// Logs what draws the window and which of its effects work, for bug reports.
	pub(super) fn log_display(&self) {
		let backend = match self.window.display_handle().map(|display| display.as_raw()) {
			Ok(RawDisplayHandle::Wayland(_)) => "Wayland",
			Ok(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) => "X11",
			_ => "another display",
		};
		tracing::info!(
			"{backend}, drawn by {}; see-through: {}; blur: {}",
			self.renderer.gpu(),
			if self.renderer.is_see_through() { "yes" } else { "no" },
			self.blur.method().unwrap_or("none"),
		);
	}

	/// Tells the input method where the cursor is, its `area` in pixels, so its candidates go by it; where it isn't drawn, they
	/// stay where they were.
	pub(super) fn place_ime(&mut self, area: Option<Rect<u32>>) {
		if let Some(area @ Rect { x, y, width, height }) = area
			&& self.ime_area != Some(area)
		{
			self.window
				.set_ime_cursor_area(PhysicalPosition::new(x, y), PhysicalSize::new(width, height));
			self.ime_area = Some(area);
		}
	}

	/// What `settings` ask for that this display can't show.
	pub(super) fn unsupported(&self, settings: &Settings) -> Vec<&'static str> {
		let mut messages = Vec::new();
		if settings.background.opacity < 1.0 && !self.renderer.is_see_through() {
			messages.push("sarthi: background.opacity: this display can't show see-through windows");
		}
		if settings.background.blur && self.blur.method().is_none() {
			messages.push("sarthi: background.blur: this display (X11) can't blur behind windows");
		}

		messages
	}
}
