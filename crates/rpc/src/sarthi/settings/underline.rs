//! How underlines are drawn.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::NumberOrFalse;

/// How underlines are drawn, as adjustments to the font's own, in logical pixels.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct UnderlineSettings {
	/// Moves underlines down from the font's position, or up if negative.
	pub offset: f32,

	/// Thickness of every line (underlines, overlines, strikethroughs), or `false` for the font's.
	#[serde(with = "NumberOrFalse")]
	#[schemars(with = "NumberOrFalse")]
	pub thickness: Option<f32>,

	/// Height of an undercurl's wave, in line thicknesses.
	#[default(2.0)]
	pub wave_height: f32,

	/// Space kept between underlines and the text's ink where it crosses them, or `false` to draw through it.
	#[serde(with = "NumberOrFalse")]
	#[schemars(with = "NumberOrFalse")]
	pub ink_gaps: Option<f32>,
}
