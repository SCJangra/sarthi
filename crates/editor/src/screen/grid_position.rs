//! A cell of a grid, as the mouse finds it.

use rpc::neovim::Grid;

/// A cell of a grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPosition {
	/// The grid.
	pub grid: Grid,
	/// Row of the cell, from the grid's top.
	pub row: u32,
	/// Column of the cell, from the grid's left.
	pub col: u32,
}
