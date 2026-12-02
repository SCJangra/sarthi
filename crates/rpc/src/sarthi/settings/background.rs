//! The editor's background in the OS window.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

/// The editor's background in the OS window: how see-through it is, and whether the desktop behind it is blurred.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct BackgroundSettings {
	/// How opaque the editor's background is, from 0 to 1. Text, highlighted backgrounds and floating windows stay
	/// opaque. Needs a compositor that shows windows' transparency; on X11, a compositing window manager, and even then
	/// some GPU drivers can't. Sarthi warns when it can't show it.
	#[default(1.0)]
	pub opacity: f32,

	/// Whether the desktop behind a see-through background is blurred. The compositor does it, where it can (e.g. KDE
	/// Plasma, macOS); elsewhere the background is only see-through. Never on X11, where Sarthi warns about it.
	pub blur: bool,
}
