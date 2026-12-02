//! What a window was given that isn't in its `w:sarthi`.

use rmpv::Value;

/// `sarthi.place` and `sarthi.font` as a window was last given them, as Lua gave them.
#[derive(Debug, Clone, Default)]
pub(super) struct Given {
	pub place: Option<Value>,
	pub font: Option<Value>,
}
