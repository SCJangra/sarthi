//! Checks of values set from Lua, whose errors name what's wrong.

/// The items of list `name`, each with its name as Lua numbers it, e.g. `overrides[1]`.
pub(crate) fn numbered<'a, T>(name: &'a str, items: &'a [T]) -> impl Iterator<Item = (String, &'a T)> {
	items
		.iter()
		.enumerate()
		.map(move |(index, item)| (format!("{name}[{}]", index + 1), item))
}

/// An error with `message`, unless `valid`.
pub(crate) fn check(valid: bool, message: &str) -> Result<(), String> {
	if valid { Ok(()) } else { Err(message.to_owned()) }
}
