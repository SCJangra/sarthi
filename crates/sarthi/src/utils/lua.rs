//! Lua's values, as Neovim sends them.

use rmpv::Value;

/// Whether Lua takes `value` as true, which is anything but `false` and nil.
pub fn truthy(value: &Value) -> bool {
	!matches!(value, Value::Boolean(false) | Value::Nil)
}

/// The Lua type of `value`, for messages.
pub fn lua_type(value: &Value) -> &'static str {
	match value {
		Value::Nil => "nil",
		Value::Boolean(_) => "boolean",
		Value::Integer(_) | Value::F32(_) | Value::F64(_) => "number",
		Value::String(_) | Value::Binary(_) => "string",
		Value::Array(_) | Value::Map(_) => "table",
		Value::Ext(..) => "userdata",
	}
}

/// `value` decoded as `T`, or serde's message for why it isn't one. It goes through msgpack, like the requests, since
/// unlike decoding from a value that reads enums from their names, like `relative = 'editor'`.
pub fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
	let mut bytes = Vec::new();
	rmpv::encode::write_value(&mut bytes, &value).map_err(|error| error.to_string())?;
	rmp_serde::from_slice(&bytes).map_err(|error| match error {
		rmp_serde::decode::Error::Syntax(message) => message,
		// Decoded again through a value, for serde's message, like "invalid type: string, expected f32", rather than
		// rmp_serde's about msgpack markers, like the reader does for requests.
		error => match rmpv::ext::from_value::<T>(value) {
			Err(rmpv::ext::Error::Syntax(message)) => message,
			Ok(_) => error.to_string(),
		},
	})
}
