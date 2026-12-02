//! A line around external windows.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::Filetypes;

/// A line around external windows, just outside them, in logical pixels.
///
/// Not around floating windows, which Neovim places without room for it. For windows whose `w:sarthi` is `managed`,
/// e.g. opened with the [window functions](#sarthi.api); others have one only if their `w:sarthi` turns it on.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct OutlineSettings {
	/// Whether windows have one. Off by default: a window with a border of its own (`nvim_open_win()`'s `border`) would
	/// have two.
	pub enabled: bool,

	/// How thick the line is.
	#[default(1.0)]
	pub width: f32,

	/// The highlight group whose text color the line has.
	#[default(String::from("FloatBorder"))]
	pub highlight: String,

	/// Windows showing these filetypes have no outline, whatever their `w:sarthi` gives. Glob patterns, e.g. `cmp_*`.
	pub exclude_filetypes: Filetypes,
}

/// A window's own `outline` values (see [`OutlineSettings`]).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OutlineOptions {
	/// Whether it has one.
	pub enabled: Option<bool>,

	/// How thick its line is.
	pub width: Option<f32>,

	/// The highlight group of its line.
	pub highlight: Option<String>,
}

impl OutlineSettings {
	/// These settings, with the values `options` gives in their place.
	pub fn with(&self, options: &OutlineOptions) -> Self {
		Self {
			enabled: options.enabled.unwrap_or(self.enabled),
			width: options.width.unwrap_or(self.width),
			highlight: options.highlight.clone().unwrap_or_else(|| self.highlight.clone()),
			..self.clone()
		}
	}
}
