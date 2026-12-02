//! A range of numbers that an override applies to.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use crate::utils::validation::check;

/// How many of something a rule applies to: exactly a number, or from `min` to `max`, either left out for no bound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
	/// The fewest it applies to.
	pub min: Option<u32>,

	/// The most it applies to.
	pub max: Option<u32>,
}

impl Span {
	/// Whether `min` is no more than `max`. The error names the span as `name`.
	pub(crate) fn validate(self, name: &str) -> Result<(), String> {
		let ordered = self.min.zip(self.max).is_none_or(|(min, max)| min <= max);
		check(ordered, &format!("{name}: min is more than max"))
	}

	/// Only `count`.
	pub fn exactly(count: u32) -> Self {
		Self { min: Some(count), max: Some(count) }
	}

	/// Whether it applies to `count`.
	pub fn contains(&self, count: u32) -> bool {
		self.min.is_none_or(|min| count >= min) && self.max.is_none_or(|max| count <= max)
	}

	/// Whether it applies to any count, having no bounds.
	pub fn is_any(&self) -> bool {
		*self == Self::default()
	}
}

impl<'de> Deserialize<'de> for Span {
	/// A number, or a table of `min` and `max`: decoded as fields, so a mistake in it is named.
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		use serde::de::{self, value::MapAccessDeserializer};

		#[derive(Default, Deserialize)]
		#[serde(default, deny_unknown_fields)]
		struct Bounds {
			min: Option<u32>,
			max: Option<u32>,
		}

		struct NumberOrBounds;

		impl<'de> de::Visitor<'de> for NumberOrBounds {
			type Value = Span;

			fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
				formatter.write_str("a number, or a table of min and max")
			}

			fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
				u32::try_from(value)
					.map(Span::exactly)
					.map_err(|_| E::invalid_value(de::Unexpected::Unsigned(value), &self))
			}

			fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
				u64::try_from(value)
					.map_err(|_| E::invalid_value(de::Unexpected::Signed(value), &self))
					.and_then(|value| self.visit_u64(value))
			}

			fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
				let Bounds { min, max } = Bounds::deserialize(MapAccessDeserializer::new(map))?;
				Ok(Span { min, max })
			}

			/// An empty Lua table arrives as an array: no bounds.
			fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
				match seq.next_element::<de::IgnoredAny>()? {
					None => Ok(Span::default()),
					Some(_) => Err(de::Error::invalid_type(de::Unexpected::Seq, &self)),
				}
			}
		}

		deserializer.deserialize_any(NumberOrBounds)
	}
}

impl Serialize for Span {
	/// As `setup()` takes it: a number for exactly one count, otherwise a table of the bounds it has.
	fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		use serde::ser::SerializeMap;

		if let (Some(min), Some(max)) = (self.min, self.max)
			&& min == max
		{
			return serializer.serialize_u32(min);
		}
		let bounds = [("min", self.min), ("max", self.max)];
		let mut map = serializer.serialize_map(None)?;
		for (key, bound) in bounds.iter().filter_map(|(key, bound)| Some((key, (*bound)?))) {
			map.serialize_entry(key, &bound)?;
		}
		map.end()
	}
}

/// A number, or a table of `min` and `max`, as Lua gives them.
impl JsonSchema for Span {
	/// Written where it's used: it's short.
	fn inline_schema() -> bool {
		true
	}

	fn schema_name() -> std::borrow::Cow<'static, str> {
		"Span".into()
	}

	fn json_schema(_: &mut SchemaGenerator) -> Schema {
		let count = json_schema!({ "type": "integer", "minimum": 0 });
		let bounds = json_schema!({ "type": "object", "properties": { "min": count, "max": count } });
		json_schema!({ "anyOf": [count, bounds], "x-lua-type": "integer|{ min: integer?, max: integer? }" })
	}
}
