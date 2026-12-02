//! Size of a grid cell.

/// Size of a grid cell, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellSize {
	/// Width, in physical pixels.
	pub width: u32,
	/// Height, in physical pixels. It is the font's line height plus the line space.
	pub height: u32,
}
