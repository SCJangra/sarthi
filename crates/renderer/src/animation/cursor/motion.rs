//! How the cursor makes a move to a new place.

use crate::animation::Motion;

/// How the cursor makes a move to a new place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorMotion {
	/// How its corners move there.
	pub motion: Motion,

	/// How much the trailing corners lag behind the leading ones: from 0, where the cursor moves as it is, to 1, where
	/// the leading corners are there at once.
	pub trail: f32,
}
