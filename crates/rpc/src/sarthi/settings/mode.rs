//! The modes an override applies in.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

/// A mode, by the short name `vim.keymap.set()` gives it. Neovim tells Visual and Select mode apart only by the
/// cursor's look, so `v` is both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub enum Mode {
	/// Normal mode.
	#[serde(rename = "n")]
	Normal,

	/// Visual and Select mode.
	#[serde(rename = "v")]
	Visual,

	/// Operator-pending mode, e.g. after `d`.
	#[serde(rename = "o")]
	OperatorPending,

	/// Insert and Replace mode.
	#[serde(rename = "i")]
	Insert,

	/// The command line, e.g. after `:` or `/`.
	#[serde(rename = "c")]
	Cmdline,

	/// Terminal mode.
	#[serde(rename = "t")]
	Terminal,
}

/// Modes, as `vim.keymap.set()` takes them: one, e.g. `'i'`, or a list, e.g. `{ 'i', 'c' }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Modes(pub Vec<Mode>);

impl<'de> Deserialize<'de> for Modes {
	/// A mode or a list of them, each a string decoded as a [`Mode`], so a mistake in it is named: msgpack decoders
	/// take an enum as a map or an index, not as its name.
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		use serde::de::{self, IntoDeserializer, value::SeqAccessDeserializer};

		fn mode<E: de::Error>(name: &str) -> Result<Mode, E> {
			Mode::deserialize(name.into_deserializer())
		}

		struct OneOrList;

		impl<'de> de::Visitor<'de> for OneOrList {
			type Value = Modes;

			fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
				formatter.write_str("a mode, or a list of modes")
			}

			fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
				mode(value).map(|mode| Modes(vec![mode]))
			}

			fn visit_seq<A: de::SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
				let names = Vec::<String>::deserialize(SeqAccessDeserializer::new(seq))?;
				names.iter().map(|name| mode(name)).collect::<Result<_, _>>().map(Modes)
			}
		}

		deserializer.deserialize_any(OneOrList)
	}
}

/// A mode or a list of them, as Lua gives them.
impl JsonSchema for Modes {
	/// Written where it's used: it's short.
	fn inline_schema() -> bool {
		true
	}

	fn schema_name() -> std::borrow::Cow<'static, str> {
		"Modes".into()
	}

	fn json_schema(generator: &mut SchemaGenerator) -> Schema {
		let mode = generator.subschema_for::<Mode>();
		json_schema!({ "anyOf": [mode, { "type": "array", "items": mode }] })
	}
}
