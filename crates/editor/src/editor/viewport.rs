use renderer::Edges;
use rpc::neovim::Window;

/// How a window's text scrolls, from `win_viewport` and `win_viewport_margins`.
#[derive(Debug, Default)]
pub(crate) struct Viewport {
	/// The window, from `win_viewport`.
	pub win: Option<Window>,

	/// Lines in the window's buffer. When it changes, the window likely shows another buffer, which Neovim also
	/// reports as a scroll.
	pub line_count: u32,

	/// Rows and columns at the window's edges that don't scroll, like the winbar or a border.
	pub margins: Edges<u32>,

	/// Rows the text moved up since the last `flush`, or down if negative.
	pub scrolled: i64,
}
