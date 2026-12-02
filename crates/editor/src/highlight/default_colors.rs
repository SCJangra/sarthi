//! Neovim's default colors.

/// Neovim's default colors (`default_colors_set`), as `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultColors {
	/// Text color.
	pub foreground: u32,
	/// Background color.
	pub background: u32,
	/// Color of underlines and undercurls.
	pub special: u32,
}

impl DefaultColors {
	/// Default colors until Neovim sends its own, matching what Neovim uses when none are set.
	pub(crate) const INITIAL: Self = Self { foreground: 0xFFFFFF, background: 0x000000, special: 0xFF0000 };
}
