//! Filetypes as glob patterns, which a setting leaves out.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// Filetypes a setting excludes, as glob patterns, e.g. `{ 'help', 'cmp_*' }`: compiled as the settings are decoded, so
/// a pattern that isn't one is a mistake in them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filetypes(Vec<glob::Pattern>);

impl Filetypes {
	/// Compiles `patterns`, or says which one isn't a glob pattern
	///
	/// # Errors
	///
	/// Fails with the pattern that isn't a glob pattern.
	pub fn new<'a>(patterns: impl IntoIterator<Item = &'a str>) -> Result<Self, String> {
		patterns
			.into_iter()
			.map(|pattern| {
				glob::Pattern::new(pattern).map_err(|error| format!("`{pattern}` isn't a glob pattern: {error}"))
			})
			.collect::<Result<_, _>>()
			.map(Self)
	}

	/// Whether one of the patterns matches `filetype`.
	pub fn matches(&self, filetype: &str) -> bool {
		self.0.iter().any(|pattern| pattern.matches(filetype))
	}
}

impl<'de> Deserialize<'de> for Filetypes {
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		let patterns = Vec::<String>::deserialize(deserializer)?;
		Self::new(patterns.iter().map(String::as_str)).map_err(serde::de::Error::custom)
	}
}

impl Serialize for Filetypes {
	fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		serializer.collect_seq(self.0.iter().map(glob::Pattern::as_str))
	}
}

/// A list of glob patterns, as Lua gives them.
impl JsonSchema for Filetypes {
	/// Written where it's used: it's short.
	fn inline_schema() -> bool {
		true
	}

	fn schema_name() -> std::borrow::Cow<'static, str> {
		"Filetypes".into()
	}

	fn json_schema(_: &mut SchemaGenerator) -> Schema {
		json_schema!({ "type": "array", "items": { "type": "string" } })
	}
}
