/// Identifies a set of fonts in [`Fonts`](crate::Fonts), which a layer's text is drawn with at the set's size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct FontId(pub(crate) u16);

impl FontId {
	/// The fonts `guifont` chooses, which Neovim's grids are drawn with.
	pub const MAIN: Self = Self(0);
}
