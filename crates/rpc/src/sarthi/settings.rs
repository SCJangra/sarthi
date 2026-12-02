//! sarthi's settings, set from Lua with `require("sarthi").setup({ … })`, and a window's own values of them
//! ([`WindowOptions`]).
//!
#![doc = include_str!("doc/settings.md")]
//!
//! Each section is a plain struct: its doc comments, types and defaults (`#[default(…)]`) are what the help file
//! (`:help sarthi`) and the Lua types say about it, through its schema ([`JsonSchema`]).

mod animation;
mod background;
mod cursor_animation;
mod filetypes;
mod ime;
mod mode;
mod number_or_false;
mod outline;
mod padding;
mod rounded_corners;
mod scroll_animation;
mod shadow;
mod span;
mod touchpad;
mod underline;
mod window;

pub use animation::*;
pub use background::*;
pub use cursor_animation::*;
pub use filetypes::*;
pub use ime::*;
pub use mode::*;
use number_or_false::NumberOrFalse;
pub use outline::*;
pub use padding::*;
pub use rounded_corners::*;
use schemars::JsonSchema;
pub use scroll_animation::*;
use serde::{Deserialize, Serialize};
pub use shadow::*;
pub use span::*;
pub use touchpad::*;
pub use underline::*;
pub use window::*;

use crate::utils::validation::{check, numbered};

/// The settings `require('sarthi').setup()` takes, a section each, in the order the help file lists them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
	/// Neovim's windows: how their text scrolls and what's drawn around them. Each window can have its own values in
	/// its `w:sarthi`.
	pub window: WindowSettings,

	/// How the cursor moves to a new place.
	pub cursor_animation: CursorAnimationSettings,

	/// How underlines are drawn.
	pub underline: UnderlineSettings,

	/// Scrolling with a touchpad.
	pub touchpad: TouchpadSettings,

	/// Typing through an input method.
	pub ime: ImeSettings,

	/// The editor's background in the OS window.
	pub background: BackgroundSettings,
}

impl Settings {
	/// Whether the values make sense, beyond their types; the error names the first that doesn't
	///
	/// # Errors
	///
	/// Fails with what doesn't make sense, e.g. a negative size.
	pub fn validate(&self) -> Result<(), String> {
		self.window.validate().map_err(|error| format!("window.{error}"))?;

		let cursor = &self.cursor_animation;
		cursor.curve.validate("cursor_animation.curve")?;
		check((0.0..=1.0).contains(&cursor.trail), "cursor_animation.trail must be from 0 to 1")?;
		for (name, rule) in numbered("cursor_animation.overrides", &cursor.overrides) {
			rule.rows.validate(&format!("{name}.rows"))?;
			rule.columns.validate(&format!("{name}.columns"))?;
			if let Some(curve) = rule.curve {
				curve.validate(&format!("{name}.curve"))?;
			}
			let trail = rule.trail.is_none_or(|trail| (0.0..=1.0).contains(&trail));
			check(trail, &format!("{name}.trail must be from 0 to 1"))?;
			let changes = rule.curve.is_some() || rule.trail.is_some();
			check(changes, &format!("{name} changes nothing: give it a curve or a trail"))?;
		}

		let underline = &self.underline;
		check(underline.thickness.is_none_or(|thickness| thickness > 0.0), "underline.thickness must be more than 0")?;
		check(underline.wave_height > 0.0, "underline.wave_height must be more than 0")?;
		check(underline.ink_gaps.is_none_or(|clearance| clearance >= 0.0), "underline.ink_gaps can't be negative")?;
		check(self.touchpad.scroll_speed > 0.0, "touchpad.scroll_speed must be more than 0")?;
		check((0.0..=1.0).contains(&self.background.opacity), "background.opacity must be from 0 to 1")?;
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use rmpv::Value;

	use super::{
		Animation, Filetypes, Mode, Modes, RoundedCornerOptions, ScrollAnimationOptions, ScrollAnimationSettings,
		ScrollOverride, Settings, Span, WindowOptions,
	};

	/// A Lua table as Neovim sends it: a map, or an array when empty.
	fn table(pairs: Vec<(&str, Value)>) -> Value {
		if pairs.is_empty() {
			return Value::Array(Vec::new());
		}
		Value::Map(pairs.into_iter().map(|(key, value)| (Value::from(key), value)).collect())
	}

	fn parse(value: Value) -> Result<Settings, String> {
		let settings: Settings = rmpv::ext::from_value(value).map_err(|error| error.to_string())?;
		settings.validate()?;
		Ok(settings)
	}

	/// Settings with only `window`'s section `name` given, as `pairs`.
	fn window_section(name: &str, pairs: Vec<(&str, Value)>) -> Result<Settings, String> {
		parse(table(vec![("window", table(vec![(name, table(pairs))]))]))
	}

	#[test]
	fn nothing_given_keeps_the_defaults() {
		assert_eq!(parse(table(vec![])).unwrap(), Settings::default());
		assert_eq!(parse(table(vec![("window", table(vec![]))])).unwrap(), Settings::default());
		assert_eq!(window_section("scroll_animation", vec![]).unwrap(), Settings::default());
	}

	#[test]
	fn values_given_replace_their_defaults_only() {
		let underline = table(vec![("ink_gaps", Value::from(1.5)), ("thickness", Value::from(2))]);
		let settings = parse(table(vec![("underline", underline)])).unwrap();
		assert_eq!((settings.underline.ink_gaps, settings.underline.thickness), (Some(1.5), Some(2.0)));
		assert_eq!(settings.underline.wave_height, 2.0);
		assert_eq!(settings.touchpad.scroll_speed, 3.0);

		// `false` turns a number off.
		let underline = table(vec![("ink_gaps", Value::from(false))]);
		assert_eq!(parse(table(vec![("underline", underline)])).unwrap().underline.ink_gaps, None);
	}

	#[test]
	fn curves() {
		let curve = |pairs| window_section("scroll_animation", vec![("curve", table(pairs))]);
		let kind = |name: &str| ("type", Value::from(name));
		let scrolled = |settings: Settings| settings.window.scroll_animation.curve;

		assert_eq!(scrolled(curve(vec![kind("none")]).unwrap()), Animation::None);
		assert_eq!(
			scrolled(curve(vec![kind("spring"), ("damping", Value::from(40))]).unwrap()),
			Animation::Spring { stiffness: 400.0, damping: 40.0 },
		);
		assert_eq!(scrolled(curve(vec![kind("ease_out")]).unwrap()), Animation::EaseOut { duration: 150.0 });
		let points = Value::Array([0.25, 0.1, 0.25, 1.0].into_iter().map(Value::from).collect());
		let bezier = curve(vec![kind("cubic_bezier"), ("points", points), ("duration", Value::from(200))]).unwrap();
		assert_eq!(scrolled(bezier), Animation::CubicBezier { points: [0.25, 0.1, 0.25, 1.0], duration: 200.0 });
	}

	#[test]
	fn mistakes_are_named() {
		let error = parse(table(vec![("windw", table(vec![]))])).unwrap_err();
		assert!(error.contains("unknown field `windw`") && error.contains("`window`"), "{error}");
		let error = window_section("scrol_animation", vec![]).unwrap_err();
		assert!(error.contains("unknown field `scrol_animation`") && error.contains("`scroll_animation`"), "{error}");

		let curve = |pairs| window_section("scroll_animation", vec![("curve", table(pairs))]);
		let error = curve(vec![("type", Value::from("sprng"))]).unwrap_err();
		assert!(error.contains("unknown variant `sprng`") && error.contains("`spring`"), "{error}");
		// Another curve's value.
		let error = curve(vec![("type", Value::from("ease_out")), ("stiffness", Value::from(3))]).unwrap_err();
		assert!(error.contains("unknown field `stiffness`"), "{error}");

		let underline = |pairs| parse(table(vec![("underline", table(pairs))]));
		let error = underline(vec![("thickness", Value::from(true))]).unwrap_err();
		assert!(error.contains("a number or false"), "{error}");
		let error = underline(vec![("wave_height", Value::from(0))]).unwrap_err();
		assert_eq!(error, "underline.wave_height must be more than 0");
		let error = underline(vec![("offset", Value::from("down"))]).unwrap_err();
		assert!(error.contains("invalid type"), "{error}");
	}

	#[test]
	fn shadow() {
		let shadow = |pairs| window_section("shadow", pairs);
		let offset = Value::Array(vec![Value::from(2), Value::from(6)]);
		let settings = shadow(vec![("offset", offset), ("enabled", Value::from(false))])
			.unwrap()
			.window
			.shadow;
		assert_eq!((settings.offset, settings.enabled, settings.blur), ([2.0, 6.0], false, 8.0));

		let error = shadow(vec![("opacity", Value::from(1.5))]).unwrap_err();
		assert_eq!(error, "window.shadow.opacity must be from 0 to 1");
		let error = shadow(vec![("offset", Value::from(3))]).unwrap_err();
		assert!(error.contains("invalid type"), "{error}");
	}

	#[test]
	fn outline() {
		let outline = |pairs| window_section("outline", pairs);
		let settings = outline(vec![("enabled", Value::from(true)), ("highlight", Value::from("Comment"))])
			.unwrap()
			.window
			.outline;
		assert_eq!((settings.enabled, settings.width, settings.highlight.as_str()), (true, 1.0, "Comment"));
		assert!(!Settings::default().window.outline.enabled);

		let error = outline(vec![("width", Value::from(0))]).unwrap_err();
		assert_eq!(error, "window.outline.width must be more than 0");
	}

	#[test]
	fn rounded_corners() {
		let corners = |pairs| window_section("rounded_corners", pairs);
		let settings = corners(vec![("enabled", Value::from(true))]).unwrap().window.rounded_corners;
		assert_eq!((settings.enabled, settings.radius), (true, 8.0));
		assert!(!Settings::default().window.rounded_corners.enabled);
		let error = corners(vec![("radius", Value::from(-1))]).unwrap_err();
		assert_eq!(error, "window.rounded_corners.radius can't be negative");
	}

	#[test]
	fn padding() {
		let padding = |pairs| window_section("padding", pairs);
		let size = |pairs| padding(vec![("size", table(pairs))]).map(|settings| settings.window.padding.size);
		let settings = padding(vec![("enabled", Value::from(true)), ("size", Value::from(6))])
			.unwrap()
			.window
			.padding;
		assert_eq!((settings.enabled, settings.size.sides()), (true, [6.0; 4]));
		assert!(!Settings::default().window.padding.enabled);
		let error = padding(vec![("size", Value::from(-1))]).unwrap_err();
		assert_eq!(error, "window.padding.size can't be negative");

		// Each side its own, those left out none; an empty table, none at all.
		let sides = size(vec![("top", Value::from(2)), ("left", Value::from(8.5))]).unwrap();
		assert_eq!(sides.sides(), [2.0, 0.0, 0.0, 8.5]);
		assert_eq!(size(vec![]).unwrap().sides(), [0.0; 4]);
		let error = size(vec![("lfet", Value::from(1))]).unwrap_err();
		assert!(error.contains("unknown field `lfet`"), "{error}");
		let error = size(vec![("right", Value::from(-2))]).unwrap_err();
		assert_eq!(error, "window.padding.size can't be negative");
	}

	#[test]
	fn settings_go_to_lua_as_setup_takes_them() {
		// As `require("sarthi").settings()` gets them: every section and key, by name, which setup() takes back.
		let mut settings = Settings::default();
		let size = super::PaddingSize::Sides(super::PaddingSides { top: 2.0, ..Default::default() });
		settings.window.padding.size = size;
		settings.underline.ink_gaps = Some(1.5);
		settings.cursor_animation.overrides.push(super::CursorOverride {
			columns: super::Span { min: Some(3), max: None },
			modes: Some(super::Modes(vec![super::Mode::Insert, super::Mode::Cmdline])),
			trail: Some(0.5),
			..Default::default()
		});
		settings.window.scroll_animation.overrides =
			vec![super::ScrollOverride { lines: super::Span::exactly(1), curve: Some(Animation::None) }];

		let encoded = rmp_serde::to_vec_named(&settings).unwrap();
		assert_eq!(rmp_serde::from_slice::<Settings>(&encoded).unwrap(), settings);

		let encoded = rmp_serde::to_vec_named(&Settings::default()).unwrap();
		assert_eq!(rmp_serde::from_slice::<Settings>(&encoded).unwrap(), Settings::default());
	}

	#[test]
	fn window_options() {
		// `w:sarthi`: the sections of the settings' `window`, with the same keys, each replacing the setting's.
		let shadow = table(vec![("opacity", Value::from(0.6)), ("offset", Value::Array(vec![1.into(), 2.into()]))]);
		let scroll = table(vec![("enabled", Value::from(false))]);
		let options: WindowOptions =
			rmpv::ext::from_value(table(vec![("shadow", shadow), ("scroll_animation", scroll)])).unwrap();
		let window = Settings::default().window.with(&options);
		assert_eq!((window.shadow.opacity, window.shadow.offset, window.shadow.blur), (0.6, [1.0, 2.0], 8.0));
		assert!(window.shadow.enabled && !window.scroll_animation.enabled);
		assert_eq!(rmpv::ext::from_value::<WindowOptions>(table(vec![])).unwrap(), WindowOptions::default());

		// Only the sections about a window, without their filetypes: those are only the settings'.
		let filetypes = table(vec![("exclude_filetypes", Value::Array(vec![]))]);
		assert!(rmpv::ext::from_value::<WindowOptions>(table(vec![("shadow", filetypes)])).is_err());
		let cursor = table(vec![("cursor_animation", table(vec![]))]);
		assert!(rmpv::ext::from_value::<WindowOptions>(cursor).is_err());
		let opacity = table(vec![("shadow", table(vec![("opacity", Value::from(2))]))]);
		let options: WindowOptions = rmpv::ext::from_value(opacity).unwrap();
		let error = Settings::default().window.with(&options).validate().unwrap_err();
		assert_eq!(error, "shadow.opacity must be from 0 to 1");

		// Every value of a section, not only whether it's on.
		let outline = table(vec![("width", Value::from(3)), ("highlight", Value::from("Comment"))]);
		let options: WindowOptions = rmpv::ext::from_value(table(vec![("outline", outline)])).unwrap();
		let outline = Settings::default().window.with(&options).outline;
		assert_eq!((outline.enabled, outline.width, outline.highlight.as_str()), (false, 3.0, "Comment"));
	}

	#[test]
	fn managed_windows_have_the_settings_frames() {
		let mut settings = Settings::default();
		let window = &mut settings.window;
		window.shadow.opacity = 0.5;
		window.outline.enabled = true;
		window.outline.width = 2.0;
		window.rounded_corners.enabled = true;
		window.padding.enabled = true;
		window.padding.exclude_filetypes = Filetypes::new(["help"]).unwrap();
		let radius = RoundedCornerOptions { radius: Some(3.0), ..Default::default() };
		let radius = WindowOptions { rounded_corners: radius, ..Default::default() };

		// Not managed: the settings' shadow, but only the window's own outline, corners and padding over the defaults.
		let window = settings.window.with(&radius);
		assert_eq!(window.shadow.opacity, 0.5);
		assert_eq!((window.outline.enabled, window.outline.width), (false, 1.0));
		assert_eq!((window.rounded_corners.enabled, window.rounded_corners.radius), (false, 3.0));
		assert!(!window.padding.enabled);
		// The settings' filetypes, whichever.
		assert!(window.padding.exclude_filetypes.matches("help"));

		// Managed: the settings', under the window's own.
		let managed = WindowOptions { managed: Some(true), ..radius };
		let window = settings.window.with(&managed);
		assert_eq!((window.outline.enabled, window.outline.width), (true, 2.0));
		assert_eq!((window.rounded_corners.enabled, window.rounded_corners.radius), (true, 3.0));
		assert!(window.padding.enabled && window.padding.exclude_filetypes.matches("help"));

		let options: WindowOptions = rmpv::ext::from_value(table(vec![("managed", Value::from(true))])).unwrap();
		assert_eq!(options.managed, Some(true));
	}

	#[test]
	fn filetypes_are_glob_patterns() {
		let shadow = |filetypes: Vec<&str>| {
			let filetypes = Value::Array(filetypes.into_iter().map(Value::from).collect());
			window_section("shadow", vec![("exclude_filetypes", filetypes)])
		};
		let filetypes = shadow(vec!["help", "cmp_*", "dap-repl?"])
			.unwrap()
			.window
			.shadow
			.exclude_filetypes;
		assert!(filetypes.matches("help") && filetypes.matches("cmp_menu") && filetypes.matches("dap-repl2"));
		assert!(!filetypes.matches("helpx") && !filetypes.matches("lua") && !filetypes.matches("cmp"));
		assert!(!Filetypes::default().matches(""));
		assert_eq!(shadow(vec![]).unwrap().window.shadow.exclude_filetypes, Filetypes::default());

		let error = shadow(vec!["[help"]).unwrap_err();
		assert!(error.contains("`[help` isn't a glob pattern"), "{error}");

		// Back to Lua as given.
		let encoded = rmp_serde::to_vec_named(&shadow(vec!["cmp_*"]).unwrap()).unwrap();
		assert_eq!(
			rmp_serde::from_slice::<Settings>(&encoded)
				.unwrap()
				.window
				.shadow
				.exclude_filetypes,
			Filetypes::new(["cmp_*"]).unwrap()
		);
	}

	#[test]
	fn background() {
		let background = |pairs| parse(table(vec![("background", table(pairs))]));
		let settings = background(vec![("opacity", Value::from(0.85)), ("blur", Value::from(true))])
			.unwrap()
			.background;
		assert_eq!((settings.opacity, settings.blur), (0.85, true));
		assert_eq!(Settings::default().background.opacity, 1.0);

		let error = background(vec![("opacity", Value::from(1.5))]).unwrap_err();
		assert_eq!(error, "background.opacity must be from 0 to 1");
	}

	#[test]
	fn cursor_animation() {
		let cursor = |pairs| parse(table(vec![("cursor_animation", table(pairs))]));
		let settings = cursor(vec![("trail", Value::from(0.2)), ("enabled", Value::from(false))])
			.unwrap()
			.cursor_animation;
		assert_eq!((settings.trail, settings.enabled), (0.2, false));
		assert!(Settings::default().cursor_animation.enabled);

		let error = cursor(vec![("trail", Value::from(2))]).unwrap_err();
		assert_eq!(error, "cursor_animation.trail must be from 0 to 1");
	}

	/// Settings with only `cursor_animation.overrides` given, as `rules`.
	fn cursor_overrides(rules: Vec<Value>) -> Result<Settings, String> {
		parse(table(vec![("cursor_animation", table(vec![("overrides", Value::Array(rules))]))]))
	}

	#[test]
	fn cursor_overrides_decode() {
		let none = || ("curve", table(vec![("type", Value::from("none"))]));
		let rule = |pairs| cursor_overrides(vec![table(pairs)]).map(|settings| settings.cursor_animation.overrides);

		// A count is a number, or a table of `min` and `max`, either left out; an empty table is any count.
		let bounds = table(vec![("min", Value::from(3))]);
		let rules = rule(vec![("rows", Value::from(1)), ("columns", bounds), none()]).unwrap();
		assert_eq!((rules[0].rows, rules[0].columns), (Span::exactly(1), Span { min: Some(3), max: None }));
		assert_eq!(rules[0].curve, Some(Animation::None));
		assert!(rule(vec![("rows", table(vec![])), none()]).unwrap()[0].rows.is_any());

		// Modes as `vim.keymap.set()` takes them: one, or a list.
		let modes = |value| rule(vec![("modes", value), none()]).map(|rules| rules[0].modes.clone());
		assert_eq!(modes(Value::from("i")).unwrap(), Some(Modes(vec![Mode::Insert])));
		let list = Value::Array(vec![Value::from("i"), Value::from("c")]);
		assert_eq!(modes(list).unwrap(), Some(Modes(vec![Mode::Insert, Mode::Cmdline])));
		let error = modes(Value::from("x")).unwrap_err();
		assert!(error.contains("unknown variant `x`") && error.contains("`i`"), "{error}");
		let error = modes(Value::Array(vec![Value::from("!")])).unwrap_err();
		assert!(error.contains("unknown variant `!`"), "{error}");

		// Mistakes, named by the rule's place in the list as Lua numbers it.
		let error = rule(vec![("rows", table(vec![("min", Value::from(3)), ("max", Value::from(1))])), none()]);
		assert_eq!(error.unwrap_err(), "cursor_animation.overrides[1].rows: min is more than max");
		let error = rule(vec![("rows", Value::from(-1)), none()]).unwrap_err();
		assert!(error.contains("a number, or a table of min and max"), "{error}");
		let error = rule(vec![("rows", table(vec![("mni", Value::from(1))])), none()]).unwrap_err();
		assert!(error.contains("unknown field `mni`"), "{error}");
		let error = rule(vec![("rows", Value::from(1))]).unwrap_err();
		assert_eq!(error, "cursor_animation.overrides[1] changes nothing: give it a curve or a trail");
		let linear = table(vec![("type", Value::from("linear")), ("duration", Value::from(-1))]);
		let error = rule(vec![("curve", linear)]).unwrap_err();
		assert_eq!(error, "cursor_animation.overrides[1].curve.duration must be more than 0");
		// Over no time, it's `none`.
		let instant = table(vec![("type", Value::from("ease_out")), ("duration", Value::from(0))]);
		let error = rule(vec![("curve", instant)]).unwrap_err();
		assert_eq!(error, "cursor_animation.overrides[1].curve.duration must be more than 0");
		let error = cursor_overrides(vec![table(vec![none()]), table(vec![("trail", Value::from(2))])]).unwrap_err();
		assert_eq!(error, "cursor_animation.overrides[2].trail must be from 0 to 1");
	}

	#[test]
	fn the_values_of_a_move_are_those_of_the_overrides_that_apply() {
		let (spring, quick) =
			(Animation::Spring { stiffness: 700.0, damping: 53.0 }, Animation::EaseOut { duration: 40.0 });
		let mut cursor = Settings::default().cursor_animation;
		let step = |cursor: &super::CursorAnimationSettings, rows, columns, mode| {
			let step = cursor.for_move(&super::CursorMove { rows, columns, mode });
			(step.curve, step.trail)
		};

		// By default, short moves along a row are quick.
		assert_eq!(step(&cursor, 0, 2, None), (quick, 1.0));
		assert_eq!(step(&cursor, 0, 3, None), (spring, 1.0));
		assert_eq!(step(&cursor, 1, 0, None), (spring, 1.0));

		// Later ones win for what they give; what they leave out stays.
		cursor.overrides.push(super::CursorOverride {
			modes: Some(Modes(vec![Mode::Insert])),
			curve: Some(Animation::None),
			trail: Some(0.0),
			..Default::default()
		});
		cursor.overrides.push(super::CursorOverride {
			columns: Span::exactly(1),
			trail: Some(0.5),
			..Default::default()
		});
		assert_eq!(step(&cursor, 0, 1, Some(Mode::Insert)), (Animation::None, 0.5));
		assert_eq!(step(&cursor, 0, 2, Some(Mode::Insert)), (Animation::None, 0.0));
		assert_eq!(step(&cursor, 0, 1, Some(Mode::Normal)), (quick, 0.5));
		// A move into another mode is no mode's.
		assert_eq!(step(&cursor, 0, 5, None), (spring, 1.0));
	}

	#[test]
	fn scroll_overrides() {
		let overrides = |rules| window_section("scroll_animation", vec![("overrides", Value::Array(rules))]);
		let far = table(vec![
			("lines", table(vec![("min", Value::from(40))])),
			("curve", table(vec![("type", Value::from("none"))])),
		]);
		let scroll = overrides(vec![far]).unwrap().window.scroll_animation;
		assert_eq!((scroll.curve_for(39), scroll.curve_for(40)), (Animation::default(), Animation::None));

		let error = overrides(vec![table(vec![("lines", Value::from(1))])]).unwrap_err();
		assert_eq!(error, "window.scroll_animation.overrides[1] changes nothing: give it a curve");
	}

	#[test]
	fn window_scroll_overrides() {
		// A window keeps the settings' overrides, with its own curve too, unless it gives its own.
		let far = ScrollOverride { lines: Span { min: Some(40), max: None }, curve: Some(Animation::None) };
		let settings = ScrollAnimationSettings { overrides: vec![far.clone()], ..Default::default() };
		let spring = Animation::Spring { stiffness: 300.0, damping: 30.0 };
		let overrides = |curve, overrides| {
			settings
				.with(&ScrollAnimationOptions { curve, overrides, ..Default::default() })
				.overrides
		};

		assert_eq!(overrides(None, None), vec![far.clone()]);
		assert_eq!(overrides(Some(spring), None), vec![far.clone()]);
		assert_eq!(overrides(None, Some(vec![])), vec![]);
		assert_eq!(overrides(Some(spring), Some(vec![far.clone()])), vec![far]);
	}
}
