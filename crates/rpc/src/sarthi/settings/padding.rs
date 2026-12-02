//! Space around external windows' cells.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::Filetypes;

/// Space around external windows' cells, in their background, in logical pixels.
///
/// Not around floating windows, which Neovim places without room for it. For windows whose `w:sarthi` is `managed`,
/// e.g. opened with the [window functions](#sarthi.api); others have it only if their `w:sarthi` turns it on.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct PaddingSettings {
	/// Whether windows have it.
	pub enabled: bool,

	/// In logical pixels: the same on every side, or each side's as numbers, those left out 0, e.g.
	/// `{ top = 2, left = 8, right = 8 }`.
	#[default(PaddingSize::All(4.0))]
	pub size: PaddingSize,

	/// Windows showing these filetypes have no padding, whatever their `w:sarthi` gives. Glob patterns, e.g. `cmp_*`.
	pub exclude_filetypes: Filetypes,
}

/// A window's own `padding` values (see [`PaddingSettings`]).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PaddingOptions {
	/// Whether it has it.
	pub enabled: Option<bool>,

	/// How much it has.
	pub size: Option<PaddingSize>,
}

impl PaddingSettings {
	/// These settings, with the values `options` gives in their place.
	pub fn with(&self, options: &PaddingOptions) -> Self {
		Self {
			enabled: options.enabled.unwrap_or(self.enabled),
			size: options.size.unwrap_or(self.size),
			..self.clone()
		}
	}
}

/// The size of a window's padding: the same on every side, or each side's.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
#[schemars(inline)]
pub enum PaddingSize {
	/// The same on every side.
	All(f32),

	/// Each side's own.
	Sides(PaddingSides),
}

/// Each side's padding, in logical pixels; a side left out has none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PaddingSides {
	/// Above the cells.
	pub top: f32,

	/// Right of the cells.
	pub right: f32,

	/// Below the cells.
	pub bottom: f32,

	/// Left of the cells.
	pub left: f32,
}

impl PaddingSize {
	/// Top, right, bottom and left.
	pub fn sides(self) -> [f32; 4] {
		match self {
			Self::All(size) => [size; 4],
			Self::Sides(PaddingSides { top, right, bottom, left }) => [top, right, bottom, left],
		}
	}
}

impl<'de> Deserialize<'de> for PaddingSize {
	/// A number, or a table of sides: decoded as [`PaddingSides`], so a mistake in it is named.
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		use serde::de::{self, value::MapAccessDeserializer};

		struct Size;

		impl<'de> de::Visitor<'de> for Size {
			type Value = PaddingSize;

			fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
				formatter.write_str("a number, or a table of top, right, bottom and left")
			}

			fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
				Ok(PaddingSize::All(value as f32))
			}

			fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
				Ok(PaddingSize::All(value as f32))
			}

			fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
				Ok(PaddingSize::All(value as f32))
			}

			fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
				PaddingSides::deserialize(MapAccessDeserializer::new(map)).map(PaddingSize::Sides)
			}

			/// An empty Lua table arrives as an array: no padding on any side.
			fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
				match seq.next_element::<de::IgnoredAny>()? {
					None => Ok(PaddingSize::Sides(PaddingSides::default())),
					Some(_) => Err(de::Error::invalid_type(de::Unexpected::Seq, &self)),
				}
			}
		}

		deserializer.deserialize_any(Size)
	}
}
