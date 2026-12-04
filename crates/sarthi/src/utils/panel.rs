//! How a panel's config (`rpc::sarthi::PanelConfig`) becomes the panel the editor lays out and draws.

use renderer::Edges;
use rpc::neovim::Window;
use rpc::sarthi::{PaddingSize, PanelAlign, PanelConfig, PanelContainer, PanelDirection, PanelNode, PanelSlot};
use ui::{Align, Container, Direction, FrameStyle, Node, Panel};

/// The panel `config` gives, framed by `style`, its windows as its leaves.
pub fn panel(config: &PanelConfig, style: FrameStyle) -> Panel<Window> {
	let children = config.children.as_deref().unwrap_or_default().iter().map(node).collect();
	Panel::new(direction(config.direction), config.gap, align(config.align), children, style)
}

/// The layout's node for `node`.
fn node(node: &PanelNode) -> Node<Window> {
	match node {
		PanelNode::Slot(PanelSlot { win }) => Node::Leaf(*win),
		PanelNode::Row(container) => Node::Container(nested(Direction::Row, container)),
		PanelNode::Column(container) => Node::Container(nested(Direction::Column, container)),
	}
}

/// The layout's container for a row or column nested in a panel, along `direction`.
fn nested(direction: Direction, container: &PanelContainer) -> Container<Window> {
	Container {
		direction,
		gap: container.gap,
		padding: Edges::from(container.padding.map_or([0.0; 4], PaddingSize::sides)),
		align: align(container.align),
		children: container.children.iter().map(node).collect(),
	}
}

fn direction(direction: PanelDirection) -> Direction {
	match direction {
		PanelDirection::Column => Direction::Column,
		PanelDirection::Row => Direction::Row,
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
	use rpc::sarthi::{PaddingSize, PanelAlign, PanelConfig, PanelContainer, PanelDirection, PanelNode, PanelSlot};
	use ui::{Align, Direction, FrameStyle, Node, Panel};

	fn slot(win: i64) -> PanelNode {
		PanelNode::Slot(PanelSlot { win: Window(win) })
	}

	#[test]
	fn the_tree_becomes_the_layouts() {
		let row = PanelContainer {
			gap: 2.0,
			align: PanelAlign::Center,
			padding: Some(PaddingSize::All(3.0)),
			children: vec![slot(1001), slot(1002)],
		};
		let config = PanelConfig {
			direction: PanelDirection::Row,
			gap: 4.0,
			align: PanelAlign::End,
			children: Some(vec![slot(1000), PanelNode::Column(row)]),
			..PanelConfig::default()
		};
		let style = FrameStyle { background: 0x252526, ..FrameStyle::default() };

		let panel = super::panel(&config, style);

		let nested = ui::Container {
			direction: Direction::Column,
			gap: 2.0,
			padding: Edges::all(3.0),
			align: Align::Center,
			children: vec![Node::Leaf(Window(1001)), Node::Leaf(Window(1002))],
		};
		let children = vec![Node::Leaf(Window(1000)), Node::Container(nested)];
		assert_eq!(panel, Panel::new(Direction::Row, 4.0, Align::End, children, style));
	}

	#[test]
	fn without_children_its_empty() {
		let panel = super::panel(&PanelConfig::default(), FrameStyle::default());

		assert!(panel.leaves().is_empty());
	}
}
