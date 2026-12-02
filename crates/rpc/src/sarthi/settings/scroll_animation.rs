//! How text that scrolled moves to its new place.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::{Animation, Filetypes, Span};

/// How text that scrolled moves to its new place.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct ScrollAnimationSettings {
	/// Whether text that scrolled slides to its new place, or jumps there.
	#[default(true)]
	pub enabled: bool,

	/// How it moves to its new place.
	pub curve: Animation,

	/// Other values for some scrolls ([overrides](#sarthi.ScrollOverride)): each one that applies to a scroll in place
	/// of `curve`, later ones winning, e.g. `{ { lines = { min = 40 }, curve = { type = 'none' } } }` for big jumps.
	pub overrides: Vec<ScrollOverride>,

	/// Windows showing these filetypes jump to their new place, e.g. menus whose selected line is highlighted text,
	/// whatever their `w:sarthi` gives. Glob patterns, e.g. `cmp_*`.
	pub exclude_filetypes: Filetypes,
}

/// A value of `scroll_animation` for the scrolls it applies to.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ScrollOverride {
	/// For scrolls of this many lines: a number, or `{ min = …, max = … }`, either left out for no bound.
	#[serde(skip_serializing_if = "Span::is_any")]
	pub lines: Span,

	/// How text that scrolled that far moves to its new place.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub curve: Option<Animation>,
}

/// A window's own `scroll_animation` values (see [`ScrollAnimationSettings`]).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ScrollAnimationOptions {
	/// Whether its text slides.
	pub enabled: Option<bool>,

	/// How its text slides.
	pub curve: Option<Animation>,

	/// Other values for some of its scrolls, in place of the settings' `overrides`: `{}` for none, e.g. to have only
	/// its own `curve`.
	pub overrides: Option<Vec<ScrollOverride>>,
}

impl ScrollAnimationSettings {
	/// These settings, with the values `options` gives in their place.
	pub fn with(&self, options: &ScrollAnimationOptions) -> Self {
		Self {
			enabled: options.enabled.unwrap_or(self.enabled),
			curve: options.curve.unwrap_or(self.curve),
			overrides: options.overrides.clone().unwrap_or_else(|| self.overrides.clone()),
			..self.clone()
		}
	}

	/// The curve of a scroll of `lines` lines: `curve`, or that of the last override that applies to it.
	pub fn curve_for(&self, lines: u32) -> Animation {
		self.overrides
			.iter()
			.filter(|rule| rule.lines.contains(lines))
			.fold(self.curve, |curve, rule| rule.curve.unwrap_or(curve))
	}
}
