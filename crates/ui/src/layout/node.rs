use crate::layout::Container;

/// An entry in a layout's tree, either a container of more entries or a leaf. A leaf is placed by its key and sized by
/// the caller, so the layout knows nothing more of it.
#[derive(Debug, Clone, PartialEq)]
pub enum Node<K> {
	/// Children laid out along an axis.
	Container(Container<K>),
	/// Something placed by the layout, e.g. a window in a panel.
	Leaf(K),
}

impl<K> Node<K> {
	/// Its size, width and height in physical pixels at `scale`, with each leaf's from `size_of`. It's `None` for a leaf
	/// that isn't shown, which `size_of` has no size for, so it takes no space; a container is always shown.
	pub fn measure(&self, size_of: &impl Fn(&K) -> Option<[u32; 2]>, scale: f32) -> Option<[u32; 2]> {
		match self {
			Node::Container(container) => Some(container.measure(size_of, scale)),
			Node::Leaf(key) => size_of(key),
		}
	}

	/// Adds each shown leaf in it to `placed`, with its top-left corner, for this node's at `origin`.
	pub fn place<'a>(
		&'a self,
		origin: [u32; 2],
		size_of: &impl Fn(&K) -> Option<[u32; 2]>,
		scale: f32,
		placed: &mut Vec<(&'a K, [u32; 2])>,
	) {
		match self {
			Node::Container(container) => container.place(origin, size_of, scale, placed),
			Node::Leaf(key) => {
				if size_of(key).is_some() {
					placed.push((key, origin));
				}
			},
		}
	}

	/// Adds the keys of the leaves in it to `leaves`, in order.
	pub fn collect_leaves<'a>(&'a self, leaves: &mut Vec<&'a K>) {
		match self {
			Node::Container(container) => container.children.iter().for_each(|child| child.collect_leaves(leaves)),
			Node::Leaf(key) => leaves.push(key),
		}
	}

	/// Whether a leaf in it is shown.
	pub fn shows_a_leaf(&self, size_of: &impl Fn(&K) -> Option<[u32; 2]>) -> bool {
		match self {
			Node::Container(container) => container.children.iter().any(|child| child.shows_a_leaf(size_of)),
			Node::Leaf(key) => size_of(key).is_some(),
		}
	}
}
