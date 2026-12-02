use renderer::{Edges, Shadow};
use rpc::neovim::Window;

/// How a floating or external window looks besides its cells, in logical pixels.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FloatStyle {
	/// The shadow it casts, if any, from its outer edge: its outline's, or a float's cells. Floats at one level share
	/// theirs (see `Editor::float_shadows`).
	pub shadow: Option<Shadow>,

	/// The line just outside its cells, if it has one. External windows only, like `corners` and `padding`: Neovim
	/// places floats in its cells, without room for them.
	pub outline: Option<OutlineStyle>,

	/// The radius of its rounded corners, if they are: its padding's, which goes around its cells.
	pub corners: Option<f32>,

	/// The space around its cells, in its background, if it has any; its outline goes around it.
	pub padding: Option<Edges<f32>>,

	/// Its background, as `0xRRGGBB`, its padding's whatever its cells are highlighted with: Neovim's default one if
	/// `None`.
	pub background: Option<u32>,

	/// How see-through its background is, from 0 to 100, like `winblend`.
	pub blend: u8,

	/// The floating window it's attached to, like a scrollbar to its menu: it shares that window's shadow.
	pub parent: Option<Window>,
}

/// A line around a floating or external window, in logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct OutlineStyle {
	/// Thickness.
	pub width: f32,

	/// The highlight group whose text color the line has.
	pub highlight: String,

	/// That color, as `0xRRGGBB`, if known: the editor only knows Neovim's UI groups' own.
	pub color: Option<u32>,
}
