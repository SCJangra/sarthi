use rpc::neovim::Grid;

/// What's on top at a point among the external windows and panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExternalHit {
	/// An external window's grid.
	Window(Grid),
	/// A panel's frame, gaps or empty space, which takes the mouse itself so it reaches nothing under it.
	Panel,
}
