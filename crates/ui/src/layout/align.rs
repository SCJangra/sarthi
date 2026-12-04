/// Where a container's children go across its axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
	/// At the start: the left of a column, the top of a row.
	#[default]
	Start,
	/// In the middle, rounded down to a whole pixel.
	Center,
	/// At the end: the right of a column, the bottom of a row.
	End,
}

impl Align {
	/// How far from the start of `space` a child `size` long goes.
	pub(crate) fn offset(self, space: u32, size: u32) -> u32 {
		let free = space.saturating_sub(size);
		match self {
			Align::Start => 0,
			Align::Center => free / 2,
			Align::End => free,
		}
	}
}
