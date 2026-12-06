//! How a panel's config (`rpc::sarthi::PanelConfig`) becomes the panel the editor lays out and draws.

use renderer::Edges;
use rpc::neovim::Window;
use rpc::sarthi::{PaddingSize, PanelAlign, PanelConfig, PanelContainer, PanelNode, PanelSlot};
use ui::{Align, Container, Direction, FrameStyle, Node, Panel};

/// The panel `config` gives, framed by `style`, its windows as its leaves. Without a child, which it loses when the
/// window in its only slot closes, it's empty.
pub fn panel(config: &PanelConfig, style: FrameStyle) -> Panel<Window> {
	let content = config
		.child
		.as_ref()
		.map_or_else(|| Node::Container(Container::default()), node);
	Panel::new(content, style)
}

/// The layout's node for `node`.
fn node(node: &PanelNode) -> Node<Window> {
	match node {
		PanelNode::Slot(PanelSlot { win }) => Node::Leaf(*win),
		PanelNode::Row(container) => Node::Container(container_along(Direction::Row, container)),
		PanelNode::Column(container) => Node::Container(container_along(Direction::Column, container)),
	}
}

/// The layout's container for a row or column, along `direction`.
fn container_along(direction: Direction, container: &PanelContainer) -> Container<Window> {
	Container {
		direction,
		gap: container.gap,
		padding: Edges::from(container.padding.map_or([0.0; 4], PaddingSize::sides)),
		align: align(container.align),
		children: container.children.iter().map(node).collect(),
	}
}

fn align(align: PanelAlign) -> Align {
	match align {
		PanelAlign::Start => Align::Start,
		PanelAlign::Center => Align::Center,
		PanelAlign::End => Align::End,
	}
}

#[cfg(test)]
mod tests {
	use renderer::Edges;
	use rpc::neovim::Window;
	use rpc::sarthi::{PaddingSize, PanelAlign, PanelConfig, PanelContainer, PanelNode, PanelSlot};
	use ui::{Align, Container, Direction, FrameStyle, Node, Panel};

	fn slot(win: i64) -> PanelNode {
		PanelNode::Slot(PanelSlot { win: Window(win) })
	}

	#[test]
	fn the_tree_becomes_the_layouts() {
		let column = PanelContainer {
			gap: 2.0,
			align: PanelAlign::Center,
			padding: Some(PaddingSize::All(3.0)),
			children: vec![slot(1001), slot(1002)],
		};
		let row = PanelContainer {
			gap: 4.0,
			align: PanelAlign::End,
			padding: None,
			children: vec![slot(1000), PanelNode::Column(column)],
		};
		let config = PanelConfig { child: Some(PanelNode::Row(row)), ..PanelConfig::default() };
		let style = FrameStyle { background: 0x252526, ..FrameStyle::default() };

		let panel = super::panel(&config, style);

		let column = Container {
			direction: Direction::Column,
			gap: 2.0,
			padding: Edges::all(3.0),
			align: Align::Center,
			children: vec![Node::Leaf(Window(1001)), Node::Leaf(Window(1002))],
		};
		let row = Container {
			direction: Direction::Row,
			gap: 4.0,
			align: Align::End,
			children: vec![Node::Leaf(Window(1000)), Node::Container(column)],
			..Container::default()
		};
		assert_eq!(panel, Panel::new(Node::Container(row), style));
	}

	#[test]
	fn a_slot_can_be_its_child() {
		let config = PanelConfig { child: Some(slot(1000)), ..PanelConfig::default() };

		let panel = super::panel(&config, FrameStyle::default());

		assert_eq!(panel, Panel::new(Node::Leaf(Window(1000)), FrameStyle::default()));
	}

	#[test]
	fn without_a_child_its_empty() {
		let panel = super::panel(&PanelConfig::default(), FrameStyle::default());

		assert!(panel.leaves().is_empty());
	}
}
