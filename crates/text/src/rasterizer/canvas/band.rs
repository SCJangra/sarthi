//! Where a line of a box-drawing character runs across a cell.

use super::Canvas;
use super::weight::Weight;

/// Where the lines of two opposite arms (up and down, or left and right) lie across the cell.
pub(super) struct Band {
	/// The pixels all their lines cover, `start..end`.
	pub(super) start: u32,
	pub(super) end: u32,

	/// Whether either arm is double, and where the first and second line of a double arm start.
	pub(super) double: bool,
	pub(super) first: u32,
	pub(super) second: u32,
}

impl Band {
	/// The band of arms `a` and `b` across `size` pixels. Without either, it's where a light line would be.
	pub(super) fn new(canvas: &Canvas, size: u32, a: Weight, b: Weight) -> Self {
		let thickness = canvas.thickness(a).max(canvas.thickness(b)).max(canvas.light);
		let start = Canvas::centered(size, thickness);
		let first = Canvas::centered(size, 3 * canvas.light);

		Self {
			start,
			end: start + thickness,
			double: a == Weight::Double || b == Weight::Double,
			first,
			second: first + 2 * canvas.light,
		}
	}
}
