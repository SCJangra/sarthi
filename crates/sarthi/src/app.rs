//! The app: the window, Neovim, and everything between them, driven by winit's events and Neovim's messages.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::event_loop::EventLoopProxy;
use winit::keyboard::{Key, NamedKey};
use winit::platform::wayland::WindowAttributesExtWayland;
use winit::platform::x11::WindowAttributesExtX11;
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::{CursorIcon, Window, WindowAttributes, WindowId};

use editor::preedit::{Preedit, cursor_rect};
use editor::{Editor, Pointer, Redraw};
use renderer::{Frame, Rect, Renderer, RendererConfig, RendererError};
use rpc::neovim::{Notification, RedrawNotification};
use rpc::sarthi::{
	CmdheightChangedArgs, FloatsChangedArgs, Font, FontFamily, FontSize, Settings, WinScrolledArgs, WindowOptions,
	WindowVariable,
};
use text::{CellSize, FontId, Fonts, TextSize};

use crate::api::MainTask;
use crate::blur::Blur;
use crate::clipboard::Clipboard;
use crate::error::Error;
use crate::input::Input;
use crate::session::Session;
use crate::utils::guifont;
use crate::utils::settings;
use crate::windows::{GridSize, WindowConfig};

/// Sarthi's app ID (Wayland) and window class (X11), and the name of its desktop file.
const APP_ID: &str = "sarthi";

pub struct App {
	pub config: WindowConfig,
	pub window: Option<WindowState>,
	pub editor: Editor,
	pub fonts: Fonts,

	/// The main font, from `guifont`.
	pub font: Font,

	/// The last applied `guifont` value.
	pub guifont: String,

	/// The `linespace` value last applied, in logical pixels.
	pub linespace: i64,

	pub session: Session,

	/// The fonts external windows asked for (`sarthi.font`), by window, so they're sized again with the main one.
	pub window_fonts: HashMap<rpc::neovim::Window, Font>,

	/// Key presses, mouse events and input method text, turned into Neovim's input.
	pub input: Input,

	/// How the pointer looks over the window, as last set.
	pub pointer: Pointer,

	/// What the user set with `require("sarthi").setup()`, or the defaults.
	pub settings: Settings,

	/// The mistake last reported in each window's `w:sarthi`, so each is reported once.
	pub window_mistakes: HashMap<rpc::neovim::Window, String>,

	pub error: Option<Error>,
}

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
	fn log_display(&self) {
		let backend = match self.window.display_handle().map(|display| display.as_raw()) {
			Ok(RawDisplayHandle::Wayland(_)) => "Wayland",
			Ok(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) => "X11",
			_ => "another display",
		};
		let adapter = self.renderer.adapter();
		tracing::info!(
			"{backend}, drawn by {} through {:?} ({}); see-through: {}; blur: {}",
			adapter.name,
			adapter.backend,
			adapter.driver_info,
			if self.renderer.is_see_through() { "yes" } else { "no" },
			self.blur.method().unwrap_or("none"),
		);
	}

	/// Tells the input method where the cursor is, its `area` in pixels, so its candidates go by it; where it isn't drawn, they
	/// stay where they were.
	fn place_ime(&mut self, area: Option<Rect<u32>>) {
		if let Some(area @ Rect { x, y, width, height }) = area
			&& self.ime_area != Some(area)
		{
			self.window
				.set_ime_cursor_area(PhysicalPosition::new(x, y), PhysicalSize::new(width, height));
			self.ime_area = Some(area);
		}
	}

	/// What `settings` ask for that this display can't show.
	fn unsupported(&self, settings: &Settings) -> Vec<&'static str> {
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

#[derive(Debug)]
pub enum AppEvent {
	/// A notification from Neovim.
	Nvim(Notification),

	/// Work for the main thread, from a request answered on the API's thread pool.
	Main(MainTask),

	/// The connection to Neovim closed, e.g. after `:q`.
	NvimExited,
}

impl App {
	/// Runs Neovim, `nvim`, with `args` from the command line, e.g. files to edit.
	pub fn new(
		config: WindowConfig,
		nvim: &OsStr,
		args: &[OsString],
		proxy: EventLoopProxy<AppEvent>,
	) -> Result<Self, Error> {
		let session = Session::start(nvim, args, proxy)?;

		// Fonts the user names, and characters the chosen fonts lack, are found among the system's.
		let mut fonts = Fonts::new();
		fonts.load_system_fonts();

		Ok(Self {
			font: Font {
				family: FontFamily::Named(Vec::new()),
				size: FontSize::Points(TextSize::points(config.font_size)),
			},
			input: Input::new(Settings::default().touchpad.scroll_speed),
			pointer: Pointer::Arrow,
			settings: Settings::default(),
			window_mistakes: HashMap::new(),
			config,
			window: None,
			editor: Editor::default(),
			fonts,
			guifont: String::new(),
			linespace: 0,
			session,
			window_fonts: HashMap::new(),
			error: None,
		})
	}

	fn window_attributes(config: &WindowConfig) -> WindowAttributes {
		let attributes = Window::default_attributes()
			.with_title(config.title.clone())
			.with_inner_size(LogicalSize::new(f64::from(config.width), f64::from(config.height)))
			.with_resizable(config.resizable)
			// So `background.opacity` can make the background see-through: decided here, before the user's config runs.
			.with_transparent(true);
		// Its app ID on Wayland and its class on X11, which desktops match to `sarthi.desktop` and its icon.
		let attributes = WindowAttributesExtWayland::with_name(attributes, APP_ID, "");
		WindowAttributesExtX11::with_name(attributes, APP_ID, APP_ID)
	}

	fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result<Arc<Window>, Error> {
		let window = Arc::new(event_loop.create_window(Self::window_attributes(&self.config))?);
		let renderer = Self::create_renderer(&window, self.editor.background(), &self.settings)?;
		let clipboard = Clipboard::connect(&window)
			.inspect_err(|error| tracing::warn!("Couldn't connect to the clipboard: {error}"))
			.ok();
		let mut blur = Blur::new(window.clone());
		blur.set(self.settings.background.blur);
		window.set_ime_allowed(self.settings.ime.enabled);
		let state = WindowState { clipboard, blur, window: window.clone(), renderer, ime_area: None };
		state.log_display();
		self.window = Some(state);
		self.tell_unsupported();
		self.update_float_styles();
		self.update_text_size();
		Ok(window)
	}

	fn create_renderer(window: &Arc<Window>, background: u32, settings: &Settings) -> Result<Renderer, Error> {
		let size = window.inner_size();
		let config = RendererConfig {
			background,
			scroll: settings::scroll_motion(settings),
			opacity: settings.background.opacity,
			..RendererConfig::default()
		};
		Ok(smol::block_on(Renderer::with_config(window.clone(), size.width, size.height, config))?)
	}

	/// Size of text in `window`, in physical pixels.
	fn text_size(&self, window: &Window) -> TextSize {
		self.text_size_of(window, self.main_font().1)
	}

	/// Size of text of `points` in `window`, in physical pixels, with the line space and underlines of the main font's
	/// text.
	fn text_size_of(&self, window: &Window, points: f32) -> TextSize {
		let underlines = settings::underlines(&self.settings);
		TextSize::scaled(points, self.linespace, underlines, window.scale_factor())
	}

	/// Size of a grid cell, in physical pixels: of the main fonts, as last sized (see [`App::update_text_size`]).
	fn cell_size(&self) -> CellSize {
		self.fonts.cell_size(FontId::MAIN)
	}

	/// Number of grid cells that fit in `window`.
	fn grid_size(&self, window: &Window) -> GridSize {
		GridSize::fit(window.inner_size(), self.cell_size())
	}

	/// Sizes the main fonts' text for the window, and tells the editor the size of its cells, which places its layers:
	/// after the font size, line space, underlines or scale changed. The windows with fonts of their own are sized again
	/// too, since theirs follow the main ones.
	fn update_text_size(&mut self) {
		let Some(window) = self.window.as_ref().map(|state| state.window.clone()) else { return };
		let size = self.text_size(&window);
		self.fonts.set_size(FontId::MAIN, size);
		self.editor.set_cell_size(self.cell_size());

		// Closed windows are forgotten by the editor.
		let open: Vec<_> = self.editor.external_fonts().collect();
		self.window_fonts.retain(|win, _| open.contains(win));
		for (win, font) in self.window_fonts.clone() {
			match self.resolve_window_font(&window, &font) {
				Ok(resolved) => self.editor.set_external_font(win, Some(resolved)),
				Err(error) => tracing::warn!("Couldn't size the fonts of window {}: {error}", win.0),
			}
		}
	}

	/// Draws external window `win`'s text in `font` (`sarthi.font`), or the main font for `None`; or what's wrong with
	/// the font.
	pub(crate) fn set_window_font(&mut self, win: rpc::neovim::Window, font: Option<Font>) -> Result<(), String> {
		let Some(font) = font else {
			self.window_fonts.remove(&win);
			self.editor.set_external_font(win, None);
			self.refresh();
			return Ok(());
		};
		if let FontSize::Points(points) = font.size {
			guifont::checked(points)?;
		}
		let window = self.window.as_ref().map(|state| state.window.clone()).ok_or("no window yet")?;
		let resolved = self.resolve_window_font(&window, &font)?;
		self.window_fonts.insert(win, font);
		self.editor.set_external_font(win, Some(resolved));
		self.refresh();
		Ok(())
	}

	/// Makes the window fonts of their own size `delta` points bigger, or smaller if negative, each kept within the
	/// sizes the font size functions take. The others follow the main font.
	pub(crate) fn change_window_font_sizes(&mut self, delta: f32) {
		for font in self.window_fonts.values_mut() {
			if let FontSize::Points(points) = &mut font.size {
				*points = guifont::changed(*points, delta);
			}
		}
		self.update_text_size();
		self.refresh();
	}

	/// The main font's families, and its size in points.
	pub(crate) fn main_font(&self) -> (&[String], f32) {
		(self.font.family.or(&[]), self.font.size.or(TextSize::points(self.config.font_size)))
	}

	/// The fonts of `font` in `window`, and the size of their cells: the main font's families and size where it has none
	/// of its own.
	fn resolve_window_font(&mut self, window: &Window, font: &Font) -> Result<(FontId, CellSize), String> {
		let (families, points) = self.main_font();
		let (families, points) = (font.family.or(families).to_vec(), font.size.or(points));
		let id = self
			.fonts
			.add(&families, self.text_size_of(window, points))
			.map_err(|error| error.to_string())?;
		Ok((id, self.fonts.cell_size(id)))
	}

	/// Resizes Neovim's grid to the cells that fit in the window.
	fn resize_nvim_ui(&mut self) -> Result<(), Error> {
		let Some(window) = self.window.as_ref().map(|state| state.window.clone()) else { return Ok(()) };
		let size = self.grid_size(&window);
		self.session.resize(&mut self.editor, size)
	}

	fn handle_nvim_notification(&mut self, notification: Notification) {
		match notification {
			Notification::Redraw(events) => self.redraw_nvim(events),
			// Before the redraw that scrolls them.
			Notification::WinScrolled(WinScrolledArgs { windows }) => {
				for window in windows {
					let options = self.window_options(window.win, &window.sarthi);
					let animation = settings::window_scroll(&self.settings, &window, &options);
					self.editor.set_scroll_animation(window.win, animation);
				}
			},
			// Before Neovim draws them.
			Notification::FloatsChanged(FloatsChangedArgs { windows }) => {
				for window in windows {
					let options = self.window_options(window.win, &window.sarthi);
					let style = settings::float_style(&self.settings, &window, &options);
					self.editor.set_float_style(window.win, style);
				}
				// E.g. a float made transparent: Neovim drew it already, and won't again for this.
				self.refresh();
			},
			Notification::CmdheightChanged(CmdheightChangedArgs { rows }) => self.editor.set_command_rows(rows),
			// Handled on the forwarding thread, where the API keeps what it forgets.
			Notification::WinClosed(_) => (),
			Notification::Other { .. } => (),
		}
	}

	/// Shows the pointer's look for what's under it in `window`, if it changed.
	fn update_pointer(&mut self, window: &Window) {
		let Some(pointer) = self.input.pointer(&self.editor) else { return };
		if pointer != self.pointer {
			self.pointer = pointer;
			window.set_cursor(match pointer {
				Pointer::Arrow => CursorIcon::Default,
				Pointer::Text => CursorIcon::Text,
				Pointer::ResizeColumns => CursorIcon::ColResize,
				Pointer::ResizeRows => CursorIcon::RowResize,
			});
		}
	}

	/// Gives the editor how floating windows look until sarthi learns about them, and the scale of the window's display,
	/// which their styles are drawn at.
	fn update_float_styles(&mut self) {
		let scale = self.window.as_ref().map_or(1.0, |state| state.window.scale_factor()) as f32;
		self.editor.set_scale(scale);
		self.editor
			.set_default_float_style(settings::default_float_style(&self.settings));
	}

	/// What window `win`'s `w:sarthi` gives it. A mistake in it is shown in Neovim, once, and the window gets nothing of
	/// its own until it's fixed.
	fn window_options(&mut self, win: rpc::neovim::Window, variable: &WindowVariable) -> WindowOptions {
		match settings::window_options(&self.settings, variable) {
			Ok(options) => {
				self.window_mistakes.remove(&win);
				options
			},
			Err(mistake) => {
				if self.window_mistakes.get(&win) != Some(&mistake) {
					self.session
						.show_error(&format!("sarthi: w:sarthi of window {}: {mistake}", win.0));
					self.window_mistakes.insert(win, mistake);
				}
				WindowOptions::default()
			},
		}
	}

	/// Applies Neovim's redraws, and shows the result once Neovim finished one, so events that arrive before the window
	/// redraws can't show half-applied.
	fn redraw_nvim(&mut self, events: Vec<RedrawNotification>) {
		let Some(redraw) = self.editor.apply(events) else { return };
		let fonts_changed = self.editor.guifont() != self.guifont;
		if fonts_changed {
			self.apply_guifont();
		}
		// Either can change the cell size, so how many cells fit in the window, and where the layers go.
		let mut redraw = redraw;
		if fonts_changed || self.editor.linespace() != self.linespace {
			self.linespace = self.editor.linespace();
			self.update_text_size();
			if let Err(error) = self.resize_nvim_ui() {
				tracing::warn!("Couldn't resize Neovim's grid to the new cell size: {error}");
			}
			redraw = self.editor.refresh().unwrap_or(redraw);
		}

		self.show(redraw);
	}

	/// Shows what changed on sarthi's side, like a float's shadow, without waiting for Neovim's next redraw.
	pub(crate) fn refresh(&mut self) {
		if let Some(redraw) = self.editor.refresh() {
			self.show(redraw);
		}
	}

	fn show(&mut self, redraw: Redraw) {
		let Some(state) = &mut self.window else { return };
		state.renderer.set_clear_color(redraw.background);
		state.place_ime(cursor_rect(&redraw.layers));
		state.renderer.set_layers(redraw.layers);
		state.window.request_redraw();
	}

	/// Draws text with the fonts and size `guifont` asks for. Without a size, `guifont` gets the default one, and is drawn
	/// when Neovim reports it back. A value that can't be used is shown as an error in Neovim, and the font stays as it
	/// was.
	fn apply_guifont(&mut self) {
		self.guifont = self.editor.guifont().to_owned();
		let applied = guifont::parse(&self.guifont).and_then(|font| {
			if font.size == FontSize::Main {
				let value = guifont::with_size(&self.guifont, TextSize::points(self.config.font_size));
				return self.session.set_string_option_later("guifont", value);
			}
			self.fonts.choose(font.family.or(&[])).map_err(|error| error.to_string())?;
			self.font = font;
			Ok(())
		});

		if let Err(error) = applied {
			self.session.show_error(&format!("guifont: {error}"));
		}
	}

	/// The clipboard of the window's display.
	pub(crate) fn clipboard(&mut self) -> Result<&mut Clipboard, String> {
		let clipboard = self.window.as_mut().and_then(|state| state.clipboard.as_mut());
		clipboard.ok_or_else(|| String::from("no clipboard"))
	}

	/// Warns in Neovim about the settings this display can't show, which would otherwise seem to do nothing.
	fn tell_unsupported(&mut self) {
		let Some(state) = &self.window else { return };
		for message in state.unsupported(&self.settings) {
			self.session.show_warning(message);
		}
	}

	/// Uses `settings` from now on, if their values make sense. Text drawn with other underlines is laid out again.
	pub(crate) fn apply_settings(&mut self, settings: Settings) -> Result<(), String> {
		settings.validate()?;
		self.input.set_touchpad_scroll(settings.touchpad.scroll_speed);
		self.editor.set_cursor_animation(settings.cursor_animation.clone());
		self.editor.set_see_through(settings.background.opacity < 1.0);
		if let Some(state) = &mut self.window {
			state.renderer.set_scroll_motion(settings::scroll_motion(&settings));
			state.renderer.set_opacity(settings.background.opacity);
			state.window.set_ime_allowed(settings.ime.enabled);
			// The compositor blurs the desktop behind the window, where it can.
			state.blur.set(settings.background.blur);
			state.window.request_redraw();
		}
		self.settings = settings;
		self.tell_unsupported();
		self.update_float_styles();
		// The underlines' sizes are the text's.
		self.update_text_size();
		self.refresh();
		Ok(())
	}

	fn resize_renderer(&mut self) {
		if let Some(state) = &mut self.window {
			let size = state.window.inner_size();
			state.renderer.resize(size.width, size.height);
		}
	}

	fn redraw(&mut self) -> Result<(), Error> {
		let background = self.editor.background();
		let Some(state) = &mut self.window else { return Ok(()) };

		// Lets winit pace redraws to the display on Wayland (frame callbacks), so frames aren't drawn faster than
		// they can be shown: with FIFO presentation, the extra frames queued up and made resizing lag.
		let window = &state.window;
		let frame = state.renderer.render(&mut self.fonts, || window.pre_present_notify());

		match frame {
			// Text that slides after scrolling moves on in the next frame.
			Ok(Frame::Presented) if state.renderer.is_animating() => state.window.request_redraw(),
			Ok(Frame::Presented | Frame::Skipped) => (),
			Ok(Frame::Reconfigured) => state.window.request_redraw(),
			Err(RendererError::SurfaceLost) => {
				let layers = state.renderer.layers().to_vec();
				state.renderer = Self::create_renderer(&state.window, background, &self.settings)?;
				state.renderer.set_layers(layers);
				state.window.request_redraw();
			},
			Err(err) => tracing::error!("Redraw renderer error: {err:?}"),
		}

		Ok(())
	}

	/// Shows the text the input method is composing at the cursor, and types what it commits.
	fn input_method(&mut self, ime: Ime) {
		match ime {
			Ime::Preedit(text, caret) => {
				// X11 gives a caret, Wayland a range it highlights, whose end is where typing goes on.
				let caret = caret.map(|(_, end)| end);
				self.editor.set_preedit(Some(Preedit { text, caret }));
			},
			Ime::Commit(text) => {
				self.editor.set_preedit(None);
				self.session.input(&Input::committed_text(&text));
			},
			Ime::Enabled => {
				self.editor.set_preedit(None);
				// On Wayland, the input method only learns the area once enabled, e.g. each time the window gets the
				// focus, and the cursor may not have moved since.
				if let Some(state) = &mut self.window {
					state.ime_area = None;
					state.place_ime(cursor_rect(state.renderer.layers()));
				}
			},
			Ime::Disabled => self.editor.set_preedit(None),
		}
		self.refresh();
	}

	/// Records `error` and exits. Only the first error is kept, so a later failure can't hide the
	/// original cause.
	fn exit_with_error(&mut self, event_loop: &ActiveEventLoop, error: Error) {
		self.error.get_or_insert(error);
		event_loop.exit();
	}
}

impl ApplicationHandler<AppEvent> for App {
	fn resumed(&mut self, event_loop: &ActiveEventLoop) {
		if self.window.is_some() {
			return;
		}

		let window = match self.create_window(event_loop) {
			Ok(window) => window,
			Err(error) => {
				self.exit_with_error(event_loop, error);
				return;
			},
		};

		let size = self.grid_size(&window);
		if let Err(error) = self.session.attach(&mut self.editor, size) {
			self.exit_with_error(event_loop, error);
			return;
		}

		window.request_redraw();
	}

	fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
		if event_loop.exiting() {
			return;
		}

		let Some(window) = self.window.as_ref().map(|state| state.window.clone()) else { return };
		if window.id() != window_id {
			return;
		}

		match event {
			// Neovim quits, asking about unsaved changes first, and sarthi exits when it does (`AppEvent::NvimExited`).
			// Without Neovim, it closes at once.
			WindowEvent::CloseRequested => {
				if !self.session.ask_to_quit() {
					self.window = None;
					event_loop.exit();
				}
			},
			WindowEvent::Resized(_) => {
				self.resize_renderer();
				if let Err(error) = self.resize_nvim_ui() {
					self.exit_with_error(event_loop, error);
				}
			},
			WindowEvent::ScaleFactorChanged { .. } => {
				self.resize_renderer();
				self.update_float_styles();
				self.update_text_size();
				self.refresh();
				if let Err(error) = self.resize_nvim_ui() {
					self.exit_with_error(event_loop, error);
					return;
				}
				// The text size changed, even if the grid size didn't.
				window.request_redraw();
			},
			WindowEvent::ModifiersChanged(modifiers) => self.input.set_modifiers(modifiers.state()),
			WindowEvent::CursorMoved { position, .. } => {
				self.session.input_mouse(self.input.moved(position, &self.editor));
				self.update_pointer(&window);
			},
			WindowEvent::CursorLeft { .. } => self.input.left(),
			WindowEvent::MouseInput { state, button, .. } => {
				self.session.input_mouse(self.input.button(button, state, &self.editor));
				// A drag may end over something else.
				self.update_pointer(&window);
			},
			WindowEvent::MouseWheel { delta, .. } => {
				self.session
					.input_mouse(self.input.wheel(delta, &self.editor, self.cell_size()));
			},
			// Synthetic presses are keys already held when the window gained focus.
			// Without Neovim, Enter, Esc and q close the window.
			WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if !self.session.is_running() => {
				let closes = matches!(
					event.logical_key.as_ref(),
					Key::Named(NamedKey::Enter | NamedKey::Escape) | Key::Character("q")
				);
				if event.state == ElementState::Pressed && closes {
					event_loop.exit();
				}
			},
			// While an input method composes text, keys like Backspace and Enter edit it, and aren't Neovim's. X11 holds
			// them back itself; Wayland leaves it to the compositor and the input method.
			WindowEvent::KeyboardInput { is_synthetic: false, .. } if self.editor.is_composing() => (),
			WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
				if let Some(keys) = self.input.keys(&event) {
					self.session.input(&keys);
				}
			},
			WindowEvent::Ime(ime) => self.input_method(ime),
			WindowEvent::Focused(focused) => {
				// The cursor shows whether keys go here.
				self.editor.set_focused(focused);
				self.refresh();
				self.session.set_focus(focused);
			},
			WindowEvent::RedrawRequested => {
				if let Err(error) = self.redraw() {
					self.exit_with_error(event_loop, error);
				}
			},
			_ => (),
		}
	}

	fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
		match event {
			AppEvent::Nvim(notification) => self.handle_nvim_notification(notification),
			AppEvent::Main(task) => task.run(self),
			AppEvent::NvimExited => event_loop.exit(),
		}
	}
}
