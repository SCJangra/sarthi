//! A corner of the cursor on its way.

use crate::animation::Approach;

#[derive(Debug, Clone, Copy)]
pub(super) struct Corner {
	/// Where the corner goes, in pixels from the window's top-left corner: x, y. In pixels, not cells, so the cursor can
	/// move between layers with cells of different sizes.
	pub(super) target: [f32; 2],

	/// How far it still is from there, in pixels, each moving towards 0.
	pub(super) offset: [Approach; 2],
}
