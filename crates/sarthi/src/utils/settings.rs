//! How sarthi's settings (`rpc::sarthi::Settings`, set with `require("sarthi").setup()`) apply to the renderer.

use editor::{FloatStyle, OutlineStyle};
use renderer::{Edges, Motion, Shadow};
use rpc::sarthi::{
	Filetypes, FloatWindow, PanelConfig, ScrollAnimationSettings, ScrolledWindow, Settings, ShadowSettings,
	WindowOptions, WindowSettings, WindowVariable,
};
use text::UnderlineSize;

/// How the renderer moves scrolled text.
pub fn scroll_motion(settings: &Settings) -> Option<Motion> {
	editor::motion(settings.window.scroll_animation.curve)
}

/// What a window's `w:sarthi` gives it, if it's one sarthi can decode with values that make sense; otherwise what's
/// wrong with it.
pub fn window_options(settings: &Settings, variable: &WindowVariable) -> Result<WindowOptions, String> {
	let WindowVariable::Options(options) = variable else {
		return Err(String::from("has a key sarthi doesn't know, or a value of the wrong type"));
	};
	if *options != WindowOptions::default() {
		settings.window.with(options).validate()?;
	}
	Ok(options.clone())
}

/// How `window`'s text moves when it scrolls, with `options` from its `w:sarthi`: slides as its scroll settings say,
/// or jumps to its new place for `None`. It slides if its `w:sarthi`, or else the settings, enable it, and its filetype
/// isn't excluded.
pub fn window_scroll(
	settings: &Settings,
	window: &ScrolledWindow,
	options: &WindowOptions,
) -> Option<ScrollAnimationSettings> {
	let scroll = settings.window.scroll_animation.with(&options.scroll_animation);
	let enabled = scroll.enabled && !scroll.exclude_filetypes.matches(&window.filetype);
	enabled.then_some(scroll)
}

/// How floating or external window `window` looks besides its cells, with `options` from its `w:sarthi`, in logical
/// pixels (see [`style`]).
pub fn float_style(settings: &Settings, window: &FloatWindow, options: &WindowOptions) -> FloatStyle {
	window_style(&settings.window.with(options), window)
}

/// How external window `window`, in a panel's slot, looks besides its cells: [`float_style`], with only what `options`
/// from its `w:sarthi` give it. The panel draws the frame, so the settings' padding, outline, corners and shadow would
/// be drawn twice.
pub fn slotted_style(settings: &Settings, window: &FloatWindow, options: &WindowOptions) -> FloatStyle {
	let mut own = settings.window.with(&WindowOptions { managed: Some(false), ..options.clone() });
	own.shadow = ShadowSettings { enabled: false, ..ShadowSettings::default() }.with(&options.shadow);
	window_style(&own, window)
}

/// How floating or external window `window` looks besides its cells, with `settings` for it.
fn window_style(settings: &WindowSettings, window: &FloatWindow) -> FloatStyle {
	let mut style = style(settings, &window.filetype, window.winblend);

	// In the color Neovim has for its highlight group, which sarthi may not know.
	if let Some(outline) = &mut style.outline {
		outline.color = window.outline_color;
	}

	// Its background around its cells, whatever they're highlighted with.
	let blend = window.winblend.min(100) as u8;
	FloatStyle { parent: window.parent, background: window.background, blend, ..style }
}

/// How a panel giving `config` looks around its content, in logical pixels. It has its own padding, outline, corners
/// and shadow, and the settings' for those it doesn't give, like a window opened with `require('sarthi').api`. Its
/// colors are its outline's highlight group's, which [`FloatStyle::frame`] resolves.
pub fn panel_style(settings: &Settings, config: &PanelConfig) -> FloatStyle {
	let options = WindowOptions {
		managed: Some(true),
		shadow: config.shadow.clone().unwrap_or_default(),
		outline: config.outline.clone().unwrap_or_default(),
		rounded_corners: config.rounded_corners.clone().unwrap_or_default(),
		padding: config.padding.clone().unwrap_or_default(),
		..WindowOptions::default()
	};
	let blend = config.blend.clamp(0, 100) as u8;
	FloatStyle { blend, ..style(&settings.window.with(&options), "", 0) }
}

/// How floating and external windows look until sarthi learns about them: as one with no `w:sarthi`.
pub fn default_float_style(settings: &Settings) -> FloatStyle {
	style(&settings.window.with(&WindowOptions::default()), "", 0)
}

/// How a floating or external window showing `filetype`, `winblend` transparent, looks besides its cells, with
/// `settings` for it (see [`WindowSettings::with`]). Each part shows if it's enabled and `filetype` isn't excluded; none
/// around a fully transparent window.
fn style(settings: &WindowSettings, filetype: &str, winblend: u32) -> FloatStyle {
	let shows = |enabled: bool, excluded: &Filetypes| winblend < 100 && enabled && !excluded.matches(filetype);

	let shadow = &settings.shadow;
	let shadow = shows(shadow.enabled, &shadow.exclude_filetypes).then_some(Shadow {
		blur: shadow.blur,
		offset: shadow.offset,
		color: 0x000000,
		opacity: shadow.opacity,
	});

	let outline = &settings.outline;
	let outline = shows(outline.enabled, &outline.exclude_filetypes).then(|| OutlineStyle {
		width: outline.width,
		highlight: outline.highlight.clone(),
		color: None,
	});

	let corners = &settings.rounded_corners;
	let corners = shows(corners.enabled, &corners.exclude_filetypes).then_some(corners.radius);

	let padding = &settings.padding;
	let padding = shows(padding.enabled, &padding.exclude_filetypes).then_some(Edges::from(padding.size.sides()));

	FloatStyle { shadow, outline, corners, padding, ..FloatStyle::default() }
}

/// How the renderer draws underlines, in logical pixels.
pub fn underlines(settings: &Settings) -> UnderlineSize {
	let underline = &settings.underline;
	UnderlineSize {
		offset: underline.offset,
		thickness: underline.thickness,
		wave_height: underline.wave_height,
		ink_gaps: underline.ink_gaps,
	}
}

#[cfg(test)]
mod tests {
	use rpc::neovim::Window;
	use rpc::sarthi::{
		Animation, Filetypes, FloatWindow, OutlineOptions, PaddingOptions, PaddingSides, PaddingSize, PanelConfig,
		RoundedCornerOptions, ScrollAnimationOptions, ScrolledWindow, Settings, ShadowOptions, WindowOptions,
		WindowVariable,
	};
	use serde::de::IgnoredAny;

	fn float(filetype: &str) -> FloatWindow {
		FloatWindow {
			win: Window(1000),
			filetype: filetype.into(),
			sarthi: WindowVariable::default(),
			winblend: 0,
			outline_color: None,
			background: None,
			parent: None,
		}
	}

	fn shadow(options: ShadowOptions) -> WindowOptions {
		WindowOptions { shadow: options, ..Default::default() }
	}

	#[test]
	fn shadows() {
		let mut settings = Settings::default();
		let none = WindowOptions::default();
		// Every float casts the settings' shadow.
		let style = super::float_style(&settings, &float("lua"), &none);
		let cast = style.shadow.unwrap();
		assert_eq!((cast.blur, cast.offset, cast.opacity), (8.0, [0.0, 2.0], 1.0));
		assert_eq!(super::default_float_style(&settings).shadow, Some(cast));

		// The window's own values, each in place of the setting's.
		let own = shadow(ShadowOptions { opacity: Some(0.6), offset: Some([1.0, 2.0]), ..Default::default() });
		let cast = super::float_style(&settings, &float("lua"), &own).shadow.unwrap();
		assert_eq!((cast.blur, cast.offset, cast.opacity), (8.0, [1.0, 2.0], 0.6));

		// Excluded filetypes win, over the window's `enabled` too.
		settings.window.shadow.exclude_filetypes = Filetypes::new(["satellite", "cmp_*"]).unwrap();
		let on = shadow(ShadowOptions { enabled: Some(true), ..Default::default() });
		let off = shadow(ShadowOptions { enabled: Some(false), ..Default::default() });
		assert!(super::float_style(&settings, &float("satellite"), &none).shadow.is_none());
		assert!(super::float_style(&settings, &float("cmp_menu"), &on).shadow.is_none());
		assert!(super::float_style(&settings, &float("lua"), &off).shadow.is_none());
		// The window's `enabled` wins over the setting's.
		settings.window.shadow.enabled = false;
		assert!(super::float_style(&settings, &float("lua"), &none).shadow.is_none());
		assert!(super::float_style(&settings, &float("lua"), &on).shadow.is_some());
		// Fully transparent: no shadow, whatever the window says.
		let transparent = FloatWindow { winblend: 100, ..float("lua") };
		assert!(super::float_style(&settings, &transparent, &on).shadow.is_none());
	}

	#[test]
	fn outlines() {
		let mut settings = Settings::default();
		settings.window.outline.enabled = true;
		settings.window.outline.width = 2.0;
		settings.window.outline.exclude_filetypes = Filetypes::new(["satellite"]).unwrap();
		let outline = |options: OutlineOptions| WindowOptions { outline: options, ..Default::default() };
		let none = WindowOptions::default();
		let managed = WindowOptions { managed: Some(true), ..Default::default() };

		// Only a managed window has the settings' outline; others none, as before sarthi learns about them.
		assert_eq!(super::float_style(&settings, &float("lua"), &none).outline, None);
		assert_eq!(super::default_float_style(&settings).outline, None);
		let style = super::float_style(&settings, &float("lua"), &managed).outline.unwrap();
		assert_eq!((style.width, style.highlight.as_str()), (2.0, "FloatBorder"));
		// Or one a window turns on itself, with the defaults where it gives no values.
		let on = outline(OutlineOptions { enabled: Some(true), ..Default::default() });
		assert_eq!(super::float_style(&settings, &float("lua"), &on).outline.unwrap().width, 1.0);

		// Its own values over the settings'.
		let comment = WindowOptions {
			outline: OutlineOptions { highlight: Some(String::from("Comment")), ..Default::default() },
			..managed.clone()
		};
		let style = super::float_style(&settings, &float("lua"), &comment).outline.unwrap();
		assert_eq!((style.width, style.highlight.as_str()), (2.0, "Comment"));
		let off = WindowOptions { outline: OutlineOptions { enabled: Some(false), ..Default::default() }, ..managed };
		assert_eq!(super::float_style(&settings, &float("lua"), &off).outline, None);
		// Excluded filetypes win.
		assert_eq!(super::float_style(&settings, &float("satellite"), &on).outline, None);
		let transparent = FloatWindow { winblend: 100, ..float("lua") };
		assert_eq!(super::float_style(&settings, &transparent, &on).outline, None);

		// In the color Neovim has for the group, if it has one.
		let colored = FloatWindow { outline_color: Some(0xFF0000), ..float("lua") };
		assert_eq!(super::float_style(&settings, &colored, &on).outline.unwrap().color, Some(0xFF0000));
	}

	#[test]
	fn corners() {
		let mut settings = Settings::default();
		settings.window.rounded_corners.enabled = true;
		settings.window.rounded_corners.radius = 6.0;
		settings.window.rounded_corners.exclude_filetypes = Filetypes::new(["satellite"]).unwrap();
		let corners = |managed, options: RoundedCornerOptions| WindowOptions {
			managed,
			rounded_corners: options,
			..Default::default()
		};
		let none = WindowOptions::default();

		// Square, unless managed or the window turns them on, at the settings' radius or the default.
		assert_eq!(super::float_style(&settings, &float("lua"), &none).corners, None);
		assert_eq!(
			super::float_style(&settings, &float("lua"), &corners(Some(true), Default::default())).corners,
			Some(6.0)
		);
		let on = RoundedCornerOptions { enabled: Some(true), ..Default::default() };
		assert_eq!(super::float_style(&settings, &float("lua"), &corners(None, on.clone())).corners, Some(8.0));

		let radius = corners(Some(true), RoundedCornerOptions { radius: Some(4.0), ..Default::default() });
		assert_eq!(super::float_style(&settings, &float("lua"), &radius).corners, Some(4.0));
		assert_eq!(super::float_style(&settings, &float("satellite"), &corners(None, on)).corners, None);
		let off = corners(Some(true), RoundedCornerOptions { enabled: Some(false), ..Default::default() });
		assert_eq!(super::float_style(&settings, &float("lua"), &off).corners, None);
	}

	#[test]
	fn padding() {
		let mut settings = Settings::default();
		settings.window.padding.enabled = true;
		settings.window.padding.size = PaddingSize::All(6.0);
		settings.window.padding.exclude_filetypes = Filetypes::new(["satellite"]).unwrap();
		let padding =
			|managed, options: PaddingOptions| WindowOptions { managed, padding: options, ..Default::default() };
		let none = WindowOptions::default();

		// None, unless managed or the window turns it on, at the settings' size or the default.
		assert_eq!(super::float_style(&settings, &float("lua"), &none).padding, None);
		let managed = padding(Some(true), Default::default());
		assert_eq!(super::float_style(&settings, &float("lua"), &managed).padding, Some(renderer::Edges::all(6.0)));
		let on = PaddingOptions { enabled: Some(true), ..Default::default() };
		assert_eq!(
			super::float_style(&settings, &float("lua"), &padding(None, on.clone())).padding,
			Some(renderer::Edges::all(4.0))
		);

		// Each side its own.
		let sides = PaddingSize::Sides(PaddingSides { top: 1.0, left: 3.0, ..Default::default() });
		let own = padding(Some(true), PaddingOptions { size: Some(sides), ..Default::default() });
		assert_eq!(
			super::float_style(&settings, &float("lua"), &own).padding,
			Some(renderer::Edges::from([1.0, 0.0, 0.0, 3.0]))
		);
		assert_eq!(super::float_style(&settings, &float("satellite"), &padding(None, on)).padding, None);
		let off = padding(Some(true), PaddingOptions { enabled: Some(false), ..Default::default() });
		assert_eq!(super::float_style(&settings, &float("lua"), &off).padding, None);
	}

	#[test]
	fn the_background_is_the_window_s() {
		let none = WindowOptions::default();
		let style = super::float_style(&Settings::default(), &float("lua"), &none);
		assert_eq!((style.background, style.blend), (None, 0));
		let window = FloatWindow { background: Some(0x202020), winblend: 30, ..float("lua") };
		let style = super::float_style(&Settings::default(), &window, &none);
		assert_eq!((style.background, style.blend), (Some(0x202020), 30));
	}

	#[test]
	fn mistakes_in_window_options() {
		let settings = Settings::default();
		let opacity = shadow(ShadowOptions { opacity: Some(2.0), ..Default::default() });
		let mistake = super::window_options(&settings, &WindowVariable::Options(opacity)).unwrap_err();
		assert_eq!(mistake, "shadow.opacity must be from 0 to 1");
		assert!(super::window_options(&settings, &WindowVariable::Invalid(IgnoredAny)).is_err());
		assert_eq!(super::window_options(&settings, &WindowVariable::default()), Ok(WindowOptions::default()));
	}

	#[test]
	fn which_windows_slide() {
		let mut settings = Settings::default();
		settings.window.scroll_animation.exclude_filetypes = Filetypes::new(["cmp_*"]).unwrap();
		let window = |filetype: &str| ScrolledWindow {
			win: Window(1000),
			filetype: filetype.into(),
			sarthi: WindowVariable::default(),
		};
		let scroll =
			|options: ScrollAnimationOptions| WindowOptions { scroll_animation: options, ..Default::default() };
		let (none, on, off) = (
			WindowOptions::default(),
			scroll(ScrollAnimationOptions { enabled: Some(true), ..Default::default() }),
			scroll(ScrollAnimationOptions { enabled: Some(false), ..Default::default() }),
		);
		let slides =
			|settings: &Settings, filetype, options| super::window_scroll(settings, &window(filetype), options);

		assert!(slides(&settings, "lua", &none).is_some());
		assert!(slides(&settings, "cmp_menu", &none).is_none());
		// Excluded filetypes win, over the window's `enabled` too.
		assert!(slides(&settings, "cmp_menu", &on).is_none());
		assert!(slides(&settings, "lua", &off).is_none());
		// Nothing is excluded by default, and nothing slides with sliding off, unless the window says so.
		assert!(slides(&Settings::default(), "cmp_menu", &none).is_some());
		settings.window.scroll_animation.enabled = false;
		assert!(slides(&settings, "lua", &none).is_none());
		assert!(slides(&settings, "lua", &on).is_some());

		// Its own animation.
		let linear = scroll(ScrollAnimationOptions { curve: Some(Animation::None), ..Default::default() });
		let animation = slides(&Settings::default(), "lua", &linear);
		assert_eq!(animation.map(|animation| animation.curve), Some(Animation::None));
	}

	#[test]
	fn slotted_windows_have_only_their_own_frame() {
		let mut settings = Settings::default();
		settings.window.outline.enabled = true;
		settings.window.padding.enabled = true;
		settings.window.rounded_corners.enabled = true;
		let managed = WindowOptions { managed: Some(true), ..Default::default() };

		// Without a panel, the settings' frame and shadow; in a slot, none of it.
		let style = super::float_style(&settings, &float("lua"), &managed);
		assert!(
			style.outline.is_some() && style.padding.is_some() && style.corners.is_some() && style.shadow.is_some()
		);
		let style = super::slotted_style(&settings, &float("lua"), &managed);
		assert_eq!((style.outline, style.padding, style.corners, style.shadow), (None, None, None, None));

		// What the window gives itself, it keeps.
		let own = WindowOptions {
			managed: Some(true),
			outline: OutlineOptions { enabled: Some(true), width: Some(2.0), ..Default::default() },
			shadow: ShadowOptions { enabled: Some(true), ..Default::default() },
			..Default::default()
		};
		let style = super::slotted_style(&settings, &float("lua"), &own);
		assert_eq!(style.outline.map(|outline| outline.width), Some(2.0));
		assert!(style.shadow.is_some() && style.padding.is_none());
	}

	#[test]
	fn panels_take_the_window_settings_under_their_own() {
		let mut settings = Settings::default();
		settings.window.outline.enabled = true;

		// The settings' outline and shadow, as for a window opened with `require('sarthi').api`.
		let style = super::panel_style(&settings, &PanelConfig::default());
		assert_eq!(
			style.outline.map(|outline| (outline.width, outline.highlight)),
			Some((1.0, String::from("FloatBorder")))
		);
		assert!(style.shadow.is_some() && style.padding.is_none());

		// Its own values over them, key by key, and its blend.
		let config = PanelConfig {
			outline: Some(OutlineOptions { width: Some(2.0), ..Default::default() }),
			padding: Some(PaddingOptions { enabled: Some(true), size: Some(PaddingSize::All(4.0)) }),
			shadow: Some(ShadowOptions { enabled: Some(false), ..Default::default() }),
			blend: 20,
			..PanelConfig::default()
		};
		let style = super::panel_style(&settings, &config);
		assert_eq!(style.outline.map(|outline| outline.width), Some(2.0));
		assert_eq!((style.padding, style.shadow, style.blend), (Some(renderer::Edges::all(4.0)), None, 20));
	}
}
