//! Rounded corners of external windows.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::Filetypes;

/// Rounded corners of external windows, in logical pixels.
///
/// Not of floating windows, whose text would be cut by them. The outline follows them. For windows whose `w:sarthi` is
/// `managed`, e.g. opened with the [window functions](#sarthi.api); others have them only if their `w:sarthi` turns
/// them on.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct RoundedCornerSettings {
	/// Whether windows have them. Off by default: a window's text in its corner cells isn't cut to them.
	pub enabled: bool,

	/// How round they are: the radius of their arcs, in logical pixels.
	#[default(8.0)]
	pub radius: f32,

	/// Windows showing these filetypes keep square corners, whatever their `w:sarthi` gives. Glob patterns, e.g.
	/// `cmp_*`.
	pub exclude_filetypes: Filetypes,
}

/// A window's own `rounded_corners` values (see [`RoundedCornerSettings`]).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RoundedCornerOptions {
	/// Whether it has them.
	pub enabled: Option<bool>,

	/// How round they are.
	pub radius: Option<f32>,
}

impl RoundedCornerSettings {
	/// These settings, with the values `options` gives in their place.
	pub fn with(&self, options: &RoundedCornerOptions) -> Self {
		Self {
			enabled: options.enabled.unwrap_or(self.enabled),
			radius: options.radius.unwrap_or(self.radius),
			..self.clone()
		}
	}
}
