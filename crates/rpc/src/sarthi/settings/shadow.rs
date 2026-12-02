//! The shadow under floating and external windows.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::Filetypes;

/// The shadow under floating and external windows, in logical pixels.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowSettings {
	/// Whether windows cast one.
	#[default(true)]
	pub enabled: bool,

	/// How far the edge fades out, like CSS's blur radius.
	#[default(8.0)]
	pub blur: f32,

	/// How far the shadow is moved from the window: right and down, or left and up if negative.
	#[default([0.0, 2.0])]
	pub offset: [f32; 2],

	/// From 0, invisible, to 1, black where fully shadowed.
	#[default(1.0)]
	pub opacity: f32,

	/// Windows showing these filetypes have no shadow, e.g. scrollbars, whatever their `w:sarthi` gives. Glob patterns,
	/// e.g. `cmp_*`.
	pub exclude_filetypes: Filetypes,
}

/// A window's own `shadow` values (see [`ShadowSettings`]).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ShadowOptions {
	/// Whether it casts one.
	pub enabled: Option<bool>,

	/// How far its shadow's edge fades out.
	pub blur: Option<f32>,

	/// How far its shadow is moved.
	pub offset: Option<[f32; 2]>,

	/// How dark its shadow is.
	pub opacity: Option<f32>,
}

impl ShadowSettings {
	/// These settings, with the values `options` gives in their place.
	pub fn with(&self, options: &ShadowOptions) -> Self {
		Self {
			enabled: options.enabled.unwrap_or(self.enabled),
			blur: options.blur.unwrap_or(self.blur),
			offset: options.offset.unwrap_or(self.offset),
			opacity: options.opacity.unwrap_or(self.opacity),
			..self.clone()
		}
	}
}
