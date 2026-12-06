use renderer::{Edges, Layer, Rect};
use text::{CellSize, FontId};

use crate::{FrameStyle, Node};

/// A box Sarthi draws, framed like an external window, that lays out leaves, e.g. windows, in rows and columns.
///
/// Its style's padding is both drawn and the space around its content. Lengths are in logical pixels until measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Panel<K> {
	/// What's in it, inside its frame, so without padding of its own.
	content: Node<K>,
	/// How it looks around its content.
	style: FrameStyle,
}

impl<K> Panel<K> {
	/// A panel framed by `style` around `content`.
	pub fn new(content: Node<K>, style: FrameStyle) -> Self {
		Self { content, style }
	}

	/// How it looks around its content.
	pub fn style(&self) -> &FrameStyle {
		&self.style
	}

	/// The keys of its leaves, in order, shown or not.
	pub fn leaves(&self) -> Vec<&K> {
		let mut leaves = Vec::new();
		self.content.collect_leaves(&mut leaves);
		leaves
	}

	/// Whether it's shown, which it is while one of its leaves is.
	pub fn is_shown(&self, size_of: &impl Fn(&K) -> Option<[u32; 2]>) -> bool {
		self.content.shows_a_leaf(size_of)
	}

	/// The size of its outer box, frame included, in physical pixels at `scale`, with each leaf's from `size_of`.
	pub fn size(&self, size_of: &impl Fn(&K) -> Option<[u32; 2]>, scale: f32) -> [u32; 2] {
		let outer = self.content_box([0, 0], size_of, scale).outset(self.style.frame(scale));
		[outer.width, outer.height]
	}

	/// Each shown leaf with its top-left corner, for the panel's outer box at `corner`.
	pub fn place(
		&self,
		corner: [u32; 2],
		size_of: &impl Fn(&K) -> Option<[u32; 2]>,
		scale: f32,
	) -> Vec<(&K, [u32; 2])> {
		let content = self.content_box(corner, size_of, scale);
		let mut placed = Vec::new();
		self.content.place([content.x, content.y], size_of, scale, &mut placed);
		placed
	}

	/// Its box inside its frame, for its outer box at `corner`. What casts its shadow is around it (see
	/// [`FrameStyle::shadow_area`]).
	pub fn content_box(&self, corner: [u32; 2], size_of: &impl Fn(&K) -> Option<[u32; 2]>, scale: f32) -> Rect<u32> {
		let [width, height] = self.content.measure(size_of, scale).unwrap_or_default();
		let frame = self.style.frame(scale);
		Rect::new(corner[0] + frame.left, corner[1] + frame.top, width, height)
	}

	/// The layer `id` that draws its frame, for its outer box at `corner`. It has no cells, and its padding covers its
	/// whole content box too, so its background is under all of it. Its shadow is left to the caller, like a window's.
	pub fn layer(&self, id: u64, corner: [u32; 2], size_of: &impl Fn(&K) -> Option<[u32; 2]>, scale: f32) -> Layer {
		let content = self.content_box(corner, size_of, scale);
		let mut layer = Layer {
			id,
			x: content.x,
			y: content.y,
			font: FontId::default(),
			cell: CellSize { width: 1, height: 1 },
			width: 0,
			height: 0,
			cells: Vec::new(),
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: Edges::all(0),
			padding_background: (0, 0),
			corner_radius: 0.0,
		};
		self.style.decorate(&mut layer, scale);
		layer.padding.right += content.width;
		layer.padding.bottom += content.height;
		layer
	}
}

#[cfg(test)]
mod tests {
	use renderer::{Edges, Outline, Rect};

	use super::Panel;
	use crate::{Container, Direction, FrameStyle, Node};

	/// The rename widget's panel, with the field as leaf 1 and the hint as leaf 2.
	fn rename_widget() -> Panel<u32> {
		let style = FrameStyle {
			outline: Some(Outline { width: 1.0, color: 0x454545 }),
			corners: Some(4.0),
			padding: Some(Edges::all(4.0)),
			background: 0x252526,
			..FrameStyle::default()
		};

		let column = Container {
			direction: Direction::Column,
			gap: 4.0,
			children: vec![Node::Leaf(1), Node::Leaf(2)],
			..Container::default()
		};
		Panel::new(Node::Container(column), style)
	}

	/// The field, 30×1 cells of 9×20 with padding 3 and 4 and a 1 pixel outline, and the hint, 39×1 cells of 7×15 with
	/// padding 5 on the left, as outer boxes.
	fn size_of(key: &u32) -> Option<[u32; 2]> {
		match key {
			1 => Some([270 + 2 * (4 + 1), 20 + 2 * (3 + 1)]),
			2 => Some([273 + 5, 15]),
			_ => None,
		}
	}

	#[test]
	fn the_rename_widgets_boxes() {
		let panel = rename_widget();
		let corner = [64, 482];

		assert_eq!(panel.size(&size_of, 1.0), [354 - 64, 539 - 482]);
		assert_eq!(panel.content_box(corner, &size_of, 1.0), Rect::new(69, 487, 349 - 69, 534 - 487));
		assert_eq!(panel.place(corner, &size_of, 1.0), vec![(&1, [69, 487]), (&2, [69, 519])]);
	}

	#[test]
	fn its_layer_is_its_frame_over_its_content_box() {
		let layer = rename_widget().layer(7, [64, 482], &size_of, 1.0);

		assert_eq!((layer.id, layer.x, layer.y, layer.width, layer.height), (7, 69, 487, 0, 0));
		assert_eq!(layer.padding, Edges { top: 4, right: 4 + 280, bottom: 4 + 47, left: 4 });
		assert_eq!(layer.outline, Some(Outline { width: 1.0, color: 0x454545 }));
		assert_eq!((layer.corner_radius, layer.padding_background), (4.0, (0x252526, 0)));
		assert!(layer.cells.is_empty() && layer.shadow.is_none());
	}

	#[test]
	fn its_shown_while_a_leaf_is() {
		let panel = rename_widget();
		let none = |_: &u32| None;

		assert_eq!(panel.leaves(), vec![&1, &2]);
		assert!(panel.is_shown(&size_of));
		assert!(!panel.is_shown(&none));
		assert_eq!(panel.size(&none, 1.0), [10, 10]);
	}

	#[test]
	fn a_window_alone_fills_it() {
		let panel = Panel::new(Node::Leaf(2), FrameStyle { padding: Some(Edges::all(4.0)), ..FrameStyle::default() });

		assert_eq!(panel.size(&size_of, 1.0), [278 + 8, 15 + 8]);
		assert_eq!(panel.place([10, 20], &size_of, 1.0), vec![(&2, [14, 24])]);
		assert_eq!(panel.size(&|_: &u32| None, 1.0), [8, 8]);
	}
}
