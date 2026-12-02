//! A number, or `false` for none, since Lua can't keep `nil` in a table.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserializer, Visitor};
use serde::ser::Serializer;

/// A number or `false`, decoded and encoded as an `Option<f32>` with `#[serde(with = "NumberOrFalse")]`.
pub(super) struct NumberOrFalse;

impl JsonSchema for NumberOrFalse {
	/// Written where it's used: it's short.
	fn inline_schema() -> bool {
		true
	}

	fn schema_name() -> std::borrow::Cow<'static, str> {
		"NumberOrFalse".into()
	}

	fn json_schema(_: &mut SchemaGenerator) -> Schema {
		json_schema!({ "anyOf": [{ "type": "number" }, { "const": false }] })
	}
}

impl NumberOrFalse {
	/// Decodes a number, or `false` for none.
	pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f32>, D::Error> {
		struct Expected;

		impl Visitor<'_> for Expected {
			type Value = Option<f32>;

			fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
				formatter.write_str("a number or false")
			}

			fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
				if value { Err(E::invalid_value(de::Unexpected::Bool(true), &self)) } else { Ok(None) }
			}

			fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
				Ok(Some(value as f32))
			}

			fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
				Ok(Some(value as f32))
			}

			fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
				Ok(Some(value as f32))
			}
		}

		deserializer.deserialize_any(Expected)
	}

	/// Encodes a number, or `false` for none.
	pub fn serialize<S: Serializer>(value: &Option<f32>, serializer: S) -> Result<S::Ok, S::Error> {
		match value {
			Some(number) => serializer.serialize_f32(*number),
			None => serializer.serialize_bool(false),
		}
	}
}
