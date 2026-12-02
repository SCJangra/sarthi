use renderer::Layer;

/// What to draw after Neovim finished redrawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Redraw {
	/// Neovim's default background, as `0xRRGGBB`, for the parts of a window no grid covers.
	pub background: u32,

	/// Drawn in order, so later ones cover earlier ones.
	pub layers: Vec<Layer>,
}
