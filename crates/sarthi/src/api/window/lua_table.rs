//! A Lua table, as Neovim sends it.

use rmpv::Value;

/// A Lua table, as msgpack carries it, its keys and values in order. Lua's tables arrive as maps, and empty ones as
/// empty arrays.
#[derive(Debug, Clone, Default)]
pub(super) struct LuaTable(Vec<(Value, Value)>);

impl LuaTable {
	/// `value` as a table, or `None` if it isn't one.
	pub fn of(value: Value) -> Option<Self> {
		match value {
			Value::Map(map) => Some(Self(map)),
			Value::Array(array) if array.is_empty() => Some(Self::default()),
			_ => None,
		}
	}

	/// A table that Neovim returned, or an empty one for nil, like a window without `w:sarthi`.
	pub fn or_empty(value: Value) -> Self {
		Self::of(value).unwrap_or_default()
	}

	pub fn get(&self, key: &str) -> Option<&Value> {
		self.0
			.iter()
			.find(|(name, _)| name.as_str() == Some(key))
			.map(|(_, value)| value)
	}

	/// The value of `key` unless it's left out or nil.
	pub fn field(&self, key: &str) -> Option<Value> {
		self.get(key).filter(|value| !value.is_nil()).cloned()
	}

	/// The table at `key`, if it's one.
	pub fn table(&self, key: &str) -> Option<Self> {
		Self::of(self.get(key)?.clone())
	}

	/// Sets `key` to `value`, in place of its value if it has one.
	pub fn insert(&mut self, key: &str, value: Value) {
		match self.0.iter_mut().find(|(name, _)| name.as_str() == Some(key)) {
			Some((_, old)) => *old = value,
			None => self.0.push((Value::from(key), value)),
		}
	}

	/// Takes `key` out of the table, and gives its value.
	pub fn remove(&mut self, key: &str) -> Option<Value> {
		let index = self.0.iter().position(|(name, _)| name.as_str() == Some(key))?;
		Some(self.0.remove(index).1)
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}

	/// The keys and values, with keys that aren't strings as empty ones.
	pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
		self.0.iter().map(|(key, value)| (key.as_str().unwrap_or_default(), value))
	}

	pub fn into_value(self) -> Value {
		Value::Map(self.0)
	}
}
