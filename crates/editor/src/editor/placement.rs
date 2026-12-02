use rpc::neovim::{CellText, Window};

/// Where a grid is shown, from Neovim's multigrid events.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Placement {
	/// A window at a cell of grid 1 (`win_pos`).
	Tiled { row: u32, col: u32 },

	/// Floating window `win` at a cell of the screen, in Neovim's drawing order of floats (`win_float_pos`). Without
	/// `mouse`, clicks go to what's below it.
	Float { win: Window, row: u32, col: u32, zindex: u32, compindex: u32, mouse: bool },

	/// External window `win` (`win_external_pos`), which sarthi places itself: centered over the screen, over the floating
	/// windows. Neovim ignores their `zindex`; they stack in the `order` they were first shown in.
	External { win: Window, order: u64 },

	/// The message grid, across the screen from `row` down (`msg_set_pos`). When messages scrolled over the windows,
	/// a line of `separator` goes above them.
	Message { row: u32, compindex: u32, separator: Option<CellText> },

	/// Not shown, e.g. a window of another tab (`win_hide`).
	Hidden,
}
