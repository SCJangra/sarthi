/// The axis a container's children follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Direction {
	/// Top to bottom.
	#[default]
	Column,
	/// Left to right.
	Row,
}

impl Direction {
	/// `size`, as width and height, along this axis and across it.
	pub(crate) fn split(self, [width, height]: [u32; 2]) -> [u32; 2] {
		match self {
			Direction::Column => [height, width],
			Direction::Row => [width, height],
		}
	}

	/// Lengths along this axis and across it, as width and height.
	pub(crate) fn join(self, [along, across]: [u32; 2]) -> [u32; 2] {
		match self {
			Direction::Column => [across, along],
			Direction::Row => [along, across],
		}
	}
}
