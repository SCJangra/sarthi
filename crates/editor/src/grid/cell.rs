//! A cell of a grid.

use rpc::neovim::{CellText, HlId};

/// A cell of a grid: its text and highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridCell {
	/// A character, or a grapheme cluster; empty for the right half of a double-width character.
	pub text: CellText,
	/// Highlight from `hl_attr_define`; 0 is the default highlight.
	pub hl_id: HlId,
}

impl GridCell {
	/// An empty cell, shown as a space
	///
	/// # Panics
	///
	/// Never: a space fits in a cell.
	pub fn blank() -> Self {
		Self { text: CellText::from(" ").expect("a space fits in a cell"), hl_id: HlId::DEFAULT }
	}
}
