//! Neovim's windows' settings, and a window's own values of them in its `w:sarthi`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
	OutlineOptions, OutlineSettings, PaddingOptions, PaddingSettings, RoundedCornerOptions, RoundedCornerSettings,
	ScrollAnimationOptions, ScrollAnimationSettings, ShadowOptions, ShadowSettings,
};
use crate::utils::validation::{check, numbered};
use crate::{Font, WindowPlace};

/// Neovim's windows: how their text scrolls and what's drawn around them. Each window can have its own values in its
/// `w:sarthi`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WindowSettings {
	/// How text that scrolled moves to its new place.
	pub scroll_animation: ScrollAnimationSettings,

	/// The shadow under floating and external windows.
	pub shadow: ShadowSettings,

	/// A line around external windows.
	pub outline: OutlineSettings,

	/// Rounded corners of external windows.
	pub rounded_corners: RoundedCornerSettings,

	/// Space around external windows' cells.
	pub padding: PaddingSettings,
}

/// What a window's `w:sarthi` sets for it.
///
#[doc = include_str!("../doc/window-options.md")]
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WindowOptions {
	/// Whether the settings' `outline`, `rounded_corners` and `padding` apply to the window, under its own values, as
	/// to one opened with `require('sarthi').api`, which sets it. Without it, the window has only what it gives of
	/// those; the settings' `scroll_animation` and `shadow` apply to every window.
	pub managed: Option<bool>,
	/// The window's own `scroll_animation`.
	pub scroll_animation: ScrollAnimationOptions,
	/// The window's own `shadow`.
	pub shadow: ShadowOptions,
	/// The window's own `outline`.
	pub outline: OutlineOptions,
	/// The window's own `rounded_corners`.
	pub rounded_corners: RoundedCornerOptions,
	/// The window's own `padding`.
	pub padding: PaddingOptions,
}

/// The `sarthi` table of a window's config, which the [window functions](#sarthi.api) take.
///
/// The window's own values of the settings' `window` sections, kept in its `w:sarthi`, and an external window's place
/// and fonts.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WindowConfig {
	/// Where an external window goes. External windows only.
	pub place: Option<WindowPlace>,

	/// The fonts an external window's text is drawn with. External windows only.
	pub font: Option<Font>,

	/// Its own [shadow](#sarthi-window.shadow) values.
	pub shadow: Option<ShadowOptions>,

	/// Its own [outline](#sarthi-window.outline) values. External windows only.
	pub outline: Option<OutlineOptions>,

	/// Its own [rounded corners](#sarthi-window.rounded_corners) values. External windows only.
	pub rounded_corners: Option<RoundedCornerOptions>,

	/// Its own [padding](#sarthi-window.padding) values. External windows only.
	pub padding: Option<PaddingOptions>,

	/// Its own [scroll animation](#sarthi-window.scroll_animation) values.
	pub scroll_animation: Option<ScrollAnimationOptions>,
}

impl WindowSettings {
	/// The settings a window has with `options` from its `w:sarthi`: its own values, and for those it doesn't give,
	/// these `scroll_animation` and `shadow`, and these `outline`, `rounded_corners` and `padding` if it's managed, or
	/// else those sections' defaults. The filetypes each excludes are these settings'.
	pub fn with(&self, options: &WindowOptions) -> Self {
		let managed = options.managed.unwrap_or(false);

		let outline = if managed {
			self.outline.clone()
		} else {
			OutlineSettings { exclude_filetypes: self.outline.exclude_filetypes.clone(), ..Default::default() }
		};
		let rounded_corners = if managed {
			self.rounded_corners.clone()
		} else {
			let exclude_filetypes = self.rounded_corners.exclude_filetypes.clone();
			RoundedCornerSettings { exclude_filetypes, ..Default::default() }
		};
		let padding = if managed {
			self.padding.clone()
		} else {
			PaddingSettings { exclude_filetypes: self.padding.exclude_filetypes.clone(), ..Default::default() }
		};

		Self {
			scroll_animation: self.scroll_animation.with(&options.scroll_animation),
			shadow: self.shadow.with(&options.shadow),
			outline: outline.with(&options.outline),
			rounded_corners: rounded_corners.with(&options.rounded_corners),
			padding: padding.with(&options.padding),
		}
	}

	/// Whether the values make sense, beyond their types; the error names the first that doesn't by its key in a
	/// window's `w:sarthi`, e.g. `shadow.opacity`
	///
	/// # Errors
	///
	/// Fails with what doesn't make sense, e.g. a negative size.
	pub fn validate(&self) -> Result<(), String> {
		self.scroll_animation.curve.validate("scroll_animation.curve")?;
		for (name, rule) in numbered("scroll_animation.overrides", &self.scroll_animation.overrides) {
			rule.lines.validate(&format!("{name}.lines"))?;
			let Some(curve) = rule.curve else {
				return Err(format!("{name} changes nothing: give it a curve"));
			};
			curve.validate(&format!("{name}.curve"))?;
		}

		check(self.shadow.blur >= 0.0, "shadow.blur can't be negative")?;
		check((0.0..=1.0).contains(&self.shadow.opacity), "shadow.opacity must be from 0 to 1")?;
		check(self.outline.width > 0.0, "outline.width must be more than 0")?;
		check(self.rounded_corners.radius >= 0.0, "rounded_corners.radius can't be negative")?;
		check(self.padding.size.sides().iter().all(|size| *size >= 0.0), "padding.size can't be negative")
	}
}
