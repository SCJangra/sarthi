//! Typing through an input method.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

/// Typing through an input method (IME), e.g. fcitx5 or IBus, for languages a keyboard can't type directly: the text
/// it composes shows underlined at the cursor until it's committed.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct ImeSettings {
	/// Whether text can be typed through an input method. Turned off, keys go to Neovim as typed: e.g. from an
	/// autocommand while in Normal mode, so the input method doesn't take its keys.
	#[default(true)]
	pub enabled: bool,
}
