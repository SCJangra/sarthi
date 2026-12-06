mod align;
mod direction;
mod node;

pub use align::Align;
pub use direction::Direction;
pub use node::Node;

use renderer::Edges;

use crate::utils::pixels::whole_pixels;

/// Children laid out one after another along an axis.
///
/// Its children are `gap` apart, `padding` inside its edges, and placed across the axis by `align`, in logical pixels.
/// It's as big as its shown children with their gaps and its padding.
#[derive(Debug, Clone, PartialEq)]
pub struct Container<K> {
	/// The axis its children follow.
	pub direction: Direction,
	/// The space between each shown child and the next.
	pub gap: f32,
	/// The space inside its edges.
	pub padding: Edges<f32>,
	/// Where its children go across its axis.
	pub align: Align,
	/// What's in it, in order along its axis.
	pub children: Vec<Node<K>>,
}

// By hand, since deriving it would need `K: Default`, yet an empty container has no key.
impl<K> Default for Container<K> {
	fn default() -> Self {
		Self {
			direction: Direction::default(),
			gap: 0.0,
			padding: Edges::all(0.0),
			align: Align::default(),
			children: Vec::new(),
		}
	}
}

impl<K> Container<K> {
	/// Its size, width and height in physical pixels at `scale`, with each leaf's from `size_of`.
	pub fn measure(&self, size_of: &impl Fn(&K) -> Option<[u32; 2]>, scale: f32) -> [u32; 2] {
		let sizes: Vec<[u32; 2]> = self.shown(size_of, scale).map(|(_, size)| size).collect();
		let gaps = whole_pixels(self.gap, scale) * (sizes.len().saturating_sub(1) as u32);
		let along = sizes.iter().map(|[along, _]| along).sum::<u32>() + gaps;
		let across = sizes.iter().map(|&[_, across]| across).max().unwrap_or(0);

		let [width, height] = self.direction.join([along, across]);
		let padding = self.padding.map(|side| whole_pixels(side, scale));
		[width + padding.left + padding.right, height + padding.top + padding.bottom]
	}

	/// Adds each shown leaf in it to `placed`, with its top-left corner, for this container's at `origin`.
	pub fn place<'a>(
		&'a self,
		origin: [u32; 2],
		size_of: &impl Fn(&K) -> Option<[u32; 2]>,
		scale: f32,
		placed: &mut Vec<(&'a K, [u32; 2])>,
	) {
		let padding = self.padding.map(|side| whole_pixels(side, scale));
		let [width, height] = self.measure(size_of, scale);
		let content = [width - padding.left - padding.right, height - padding.top - padding.bottom];
		let [_, space_across] = self.direction.split(content);
		let gap = whole_pixels(self.gap, scale);

		let mut along = 0;
		for (child, size) in self.shown(size_of, scale) {
			let [size_along, size_across] = size;
			let [x, y] = self.direction.join([along, self.align.offset(space_across, size_across)]);
			child.place([origin[0] + padding.left + x, origin[1] + padding.top + y], size_of, scale, placed);
			along += size_along + gap;
		}
	}

	/// Its shown children, each with its size along its axis and across it.
	fn shown<'a>(
		&'a self,
		size_of: &impl Fn(&K) -> Option<[u32; 2]>,
		scale: f32,
	) -> impl Iterator<Item = (&'a Node<K>, [u32; 2])> {
		self.children
			.iter()
			.filter_map(move |child| Some((child, self.direction.split(child.measure(size_of, scale)?))))
	}
}

#[cfg(test)]
mod tests {
	use renderer::Edges;

	use super::{Align, Container, Direction, Node};

	/// Leaves 1 to 4 sized as in `sizes`; the others aren't shown.
	fn size_of(sizes: &[[u32; 2]]) -> impl Fn(&u32) -> Option<[u32; 2]> + '_ {
		move |key| sizes.get(*key as usize - 1).copied()
	}

	fn container(direction: Direction, gap: f32, children: Vec<Node<u32>>) -> Container<u32> {
		Container { direction, gap, children, ..Container::default() }
	}

	fn placed(container: &Container<u32>, sizes: &[[u32; 2]], origin: [u32; 2], scale: f32) -> Vec<(u32, [u32; 2])> {
		let mut placed = Vec::new();
		container.place(origin, &size_of(sizes), scale, &mut placed);
		placed.into_iter().map(|(key, corner)| (*key, corner)).collect()
	}

	#[test]
	fn a_column_with_a_gap() {
		let column = container(Direction::Column, 4.0, vec![Node::Leaf(1), Node::Leaf(2)]);
		let sizes = [[280, 28], [278, 15]];

		assert_eq!(column.measure(&size_of(&sizes), 1.0), [280, 47]);
		assert_eq!(placed(&column, &sizes, [10, 20], 1.0), vec![(1, [10, 20]), (2, [10, 52])]);
	}

	#[test]
	fn a_row_with_a_gap() {
		let row = container(Direction::Row, 2.0, vec![Node::Leaf(1), Node::Leaf(2)]);
		let sizes = [[10, 20], [15, 5]];

		assert_eq!(row.measure(&size_of(&sizes), 1.0), [27, 20]);
		assert_eq!(placed(&row, &sizes, [0, 0], 1.0), vec![(1, [0, 0]), (2, [12, 0])]);
	}

	#[test]
	fn children_go_across_the_axis_by_align() {
		let row = |align| Container { align, ..container(Direction::Row, 0.0, vec![Node::Leaf(1), Node::Leaf(2)]) };
		let sizes = [[10, 20], [10, 15]];

		assert_eq!(placed(&row(Align::Start), &sizes, [0, 0], 1.0)[1], (2, [10, 0]));
		assert_eq!(placed(&row(Align::Center), &sizes, [0, 0], 1.0)[1], (2, [10, 2]));
		assert_eq!(placed(&row(Align::End), &sizes, [0, 0], 1.0)[1], (2, [10, 5]));

		let column =
			Container { align: Align::End, ..container(Direction::Column, 0.0, vec![Node::Leaf(1), Node::Leaf(2)]) };
		let sizes = [[280, 10], [200, 10]];
		assert_eq!(placed(&column, &sizes, [0, 0], 1.0), vec![(1, [0, 0]), (2, [80, 10])]);
	}

	#[test]
	fn containers_nest() {
		let row = container(Direction::Row, 1.0, vec![Node::Leaf(2), Node::Leaf(3)]);
		let column = Container {
			padding: Edges::all(1.0),
			..container(Direction::Column, 2.0, vec![Node::Leaf(1), Node::Container(row)])
		};
		let sizes = [[10, 10], [5, 5], [5, 5]];

		assert_eq!(column.measure(&size_of(&sizes), 1.0), [13, 19]);
		assert_eq!(placed(&column, &sizes, [0, 0], 1.0), vec![(1, [1, 1]), (2, [1, 13]), (3, [7, 13])]);
	}

	#[test]
	fn a_leaf_that_isnt_shown_takes_no_space_and_no_gap() {
		let column = container(Direction::Column, 4.0, vec![Node::Leaf(9), Node::Leaf(1), Node::Leaf(2)]);
		let sizes = [[10, 10], [10, 10]];

		assert_eq!(column.measure(&size_of(&sizes), 1.0), [10, 24]);
		assert_eq!(placed(&column, &sizes, [0, 0], 1.0), vec![(1, [0, 0]), (2, [0, 14])]);
		assert!(!Node::Leaf(9).shows_a_leaf(&size_of(&sizes)));
		assert!(Node::Container(column).shows_a_leaf(&size_of(&sizes)));
	}

	#[test]
	fn an_empty_container_is_its_padding() {
		let padding = Edges { top: 3.0, right: 4.0, bottom: 3.0, left: 4.0 };
		let empty = Container { padding, ..container(Direction::Row, 4.0, Vec::new()) };

		assert_eq!(empty.measure(&size_of(&[]), 1.0), [8, 6]);
		assert!(!Node::Container(empty).shows_a_leaf(&size_of(&[])));
	}

	#[test]
	fn lengths_are_rounded_to_whole_pixels_at_the_scale() {
		let column = Container {
			padding: Edges::all(3.5),
			..container(Direction::Column, 4.0, vec![Node::Leaf(1), Node::Leaf(2)])
		};
		let sizes = [[10, 10], [10, 10]];

		assert_eq!(column.measure(&size_of(&sizes), 2.0), [24, 42]);
		assert_eq!(placed(&column, &sizes, [0, 0], 2.0), vec![(1, [7, 7]), (2, [7, 25])]);
		assert_eq!(column.measure(&size_of(&sizes), 1.0), [18, 32]);
	}
}
