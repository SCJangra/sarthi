//! A panel, as `require('sarthi').ui.panel_open` takes it. It's a box Sarthi draws, framed like an external window,
//! that lays out external windows in rows and columns.
//!
#![doc = include_str!("doc/panel.md")]

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use crate::utils::validation::{check, numbered};
use crate::{
	OutlineOptions, PaddingOptions, PaddingSize, RoundedCornerOptions, ShadowOptions, Window, WindowOptions,
	WindowPlace, WindowSettings,
};

/// A panel's handle, which Sarthi gives out from 1 up and never gives again while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(transparent)]
pub struct PanelId(pub u64);

/// What a panel is given, which is where it goes, how it lays out its children, and how it looks.
#[derive(Debug, SmartDefault, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(default, deny_unknown_fields)]
pub struct PanelConfig {
	/// Where its outer box goes, like an external window's `sarthi.place`; centered if left out.
	pub place: Option<WindowPlace>,

	/// The axis its children follow.
	pub direction: PanelDirection,

	/// Logical pixels between each shown child and the next.
	pub gap: f32,

	/// Where its children go across its axis.
	pub align: PanelAlign,

	/// What's in it, in order along its axis. `panel_open` needs it; it may be empty.
	pub children: Option<Vec<PanelNode>>,

	/// The highlight group whose background color is the panel's background.
	#[default(String::from("NormalFloat"))]
	pub highlight: String,

	/// How see-through its background is, from 0 to 100, like `winblend`.
	pub blend: i64,

	/// Its own padding values, like a window's `sarthi.padding`. The padding is both drawn and the space around its
	/// children.
	pub padding: Option<PaddingOptions>,

	/// Its own outline values, like a window's `sarthi.outline`.
	pub outline: Option<OutlineOptions>,

	/// Its own rounded corner values, like a window's `sarthi.rounded_corners`.
	pub rounded_corners: Option<RoundedCornerOptions>,

	/// Its own shadow values, like a window's `sarthi.shadow`.
	pub shadow: Option<ShadowOptions>,
}

/// An entry in a panel's tree, tagged by its `type`.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PanelNode {
	/// `{ type = 'slot', win = … }` holds an external window, laid out by the panel.
	Slot(PanelSlot),
	/// `{ type = 'row', … }` lays out its children left to right.
	Row(PanelContainer),
	/// `{ type = 'column', … }` lays out its children top to bottom.
	Column(PanelContainer),
}

/// A slot in a panel, which holds an external window.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(deny_unknown_fields)]
pub struct PanelSlot {
	/// The window. It must be named, since 0 isn't the current window here.
	#[serde(deserialize_with = "Window::from_number")]
	pub win: Window,
}

/// A row or column nested in a panel. It isn't drawn, and only lays out its children.
#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(deny_unknown_fields)]
pub struct PanelContainer {
	/// Logical pixels between each shown child and the next.
	#[serde(default)]
	pub gap: f32,

	/// Where its children go across its axis.
	#[serde(default)]
	pub align: PanelAlign,

	/// Logical pixels inside its edges, as a number for every side or a table of sides, those left out being 0.
	#[serde(default)]
	pub padding: Option<PaddingSize>,

	/// What's in it, in order along its axis.
	pub children: Vec<PanelNode>,
}

/// The axis a panel's children follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelDirection {
	/// Top to bottom.
	#[default]
	Column,
	/// Left to right.
	Row,
}

/// Where a container's children go across its axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelAlign {
	/// At the start, which is the left of a column and the top of a row.
	#[default]
	Start,
	/// In the middle.
	Center,
	/// At the end, which is the right of a column and the bottom of a row.
	End,
}

impl PanelConfig {
	/// How deep a panel's tree goes, the panel itself being the first level.
	pub const MAX_DEPTH: usize = 8;

	/// Whether the values make sense, beyond their types, as far as they can be told without Neovim. The error names the
	/// first that doesn't by its key, e.g. `children[2].gap`.
	///
	/// # Errors
	///
	/// Fails with what doesn't make sense, e.g. a negative gap or a window in two slots.
	pub fn validate(&self) -> Result<(), String> {
		check(self.gap >= 0.0, "gap must be 0 or more")?;
		check((0..=100).contains(&self.blend), "blend must be from 0 to 100")?;
		let options = WindowOptions {
			managed: Some(true),
			shadow: self.shadow.clone().unwrap_or_default(),
			outline: self.outline.clone().unwrap_or_default(),
			rounded_corners: self.rounded_corners.clone().unwrap_or_default(),
			padding: self.padding.clone().unwrap_or_default(),
			..WindowOptions::default()
		};
		WindowSettings::default().with(&options).validate()?;

		let children = self.children.as_deref().unwrap_or_default();
		PanelNode::validate_all("children", children, 2, &mut HashSet::new())
	}

	/// The windows in its slots, in order.
	pub fn windows(&self) -> Vec<Window> {
		let mut windows = Vec::new();
		PanelNode::collect_windows(self.children.as_deref().unwrap_or_default(), &mut windows);
		windows
	}
}

impl PanelNode {
	/// Checks `nodes`, at `depth` in the tree under the key `path`, and that no window in them is in `windows` already,
	/// adding theirs.
	fn validate_all(
		path: &str,
		nodes: &[PanelNode],
		depth: usize,
		windows: &mut HashSet<Window>,
	) -> Result<(), String> {
		for (name, node) in numbered(path, nodes) {
			match node {
				PanelNode::Slot(PanelSlot { win }) => {
					check(win.0 != 0, &format!("{name}.win must name a window, not 0"))?;
					check(windows.insert(*win), &format!("window {} is in two slots, the second at {name}", win.0))?;
				},
				PanelNode::Row(container) | PanelNode::Column(container) => {
					let max = PanelConfig::MAX_DEPTH;
					check(depth <= max, &format!("{name} is too deep: panels nest at most {max} levels"))?;
					check(container.gap >= 0.0, &format!("{name}.gap must be 0 or more"))?;
					let padding = container.padding.map_or([0.0; 4], PaddingSize::sides);
					check(padding.iter().all(|side| *side >= 0.0), &format!("{name}.padding can't be negative"))?;
					Self::validate_all(&format!("{name}.children"), &container.children, depth + 1, windows)?;
				},
			}
		}
		Ok(())
	}

	/// Adds the windows in `nodes`' slots to `windows`, in order.
	fn collect_windows(nodes: &[PanelNode], windows: &mut Vec<Window>) {
		for node in nodes {
			match node {
				PanelNode::Slot(PanelSlot { win }) => windows.push(*win),
				PanelNode::Row(container) | PanelNode::Column(container) => {
					Self::collect_windows(&container.children, windows);
				},
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use rmpv::Value;

	use super::{PanelAlign, PanelConfig, PanelContainer, PanelDirection, PanelNode, PanelSlot};
	use crate::{PaddingSize, ShadowOptions, Window};

	fn table(fields: Vec<(&str, Value)>) -> Value {
		Value::Map(fields.into_iter().map(|(key, value)| (Value::from(key), value)).collect())
	}

	fn decode(fields: Vec<(&str, Value)>) -> Result<PanelConfig, String> {
		// From msgpack, like Neovim sends it.
		rmp_serde::from_slice(&rmp_serde::to_vec(&table(fields)).unwrap()).map_err(|error| error.to_string())
	}

	fn slot(win: i64) -> Value {
		table(vec![("type", Value::from("slot")), ("win", Value::from(win))])
	}

	fn row(fields: Vec<(&str, Value)>) -> Value {
		table([vec![("type", Value::from("row"))], fields].concat())
	}

	fn checked(fields: Vec<(&str, Value)>) -> Result<(), String> {
		decode(fields)?.validate()
	}

	#[test]
	fn defaults() {
		let config = decode(vec![("children", Value::Array(Vec::new()))]).unwrap();

		assert_eq!((config.direction, config.gap, config.align), (PanelDirection::Column, 0.0, PanelAlign::Start));
		assert_eq!((config.highlight.as_str(), config.blend), ("NormalFloat", 0));
		assert_eq!((config.place, config.padding, config.shadow), (None, None, None));
		assert_eq!(config.children, Some(Vec::new()));
		assert_eq!(decode(vec![]).unwrap().children, None);
	}

	#[test]
	fn every_key() {
		let config = decode(vec![
			("place", table(vec![("center", Value::from(true))])),
			("direction", Value::from("row")),
			("gap", Value::from(4)),
			("align", Value::from("center")),
			("children", Value::Array(vec![slot(1000)])),
			("highlight", Value::from("Pmenu")),
			("blend", Value::from(20)),
			("padding", table(vec![("size", Value::from(4))])),
			("outline", table(vec![("width", Value::from(1))])),
			("rounded_corners", table(vec![("radius", Value::from(4))])),
			("shadow", table(vec![("blur", Value::from(16.0))])),
		])
		.unwrap();

		assert_eq!((config.direction, config.gap, config.align), (PanelDirection::Row, 4.0, PanelAlign::Center));
		assert_eq!((config.highlight.as_str(), config.blend), ("Pmenu", 20));
		assert_eq!(config.place.and_then(|place| place.center), Some(true));
		assert_eq!(config.padding.and_then(|padding| padding.size), Some(PaddingSize::All(4.0)));
		assert_eq!(config.outline.and_then(|outline| outline.width), Some(1.0));
		assert_eq!(config.rounded_corners.and_then(|corners| corners.radius), Some(4.0));
		assert_eq!(config.shadow, Some(ShadowOptions { blur: Some(16.0), ..ShadowOptions::default() }));
	}

	#[test]
	fn nodes() {
		let nested = row(vec![
			("gap", Value::from(2)),
			("align", Value::from("end")),
			("padding", table(vec![("left", Value::from(5))])),
			("children", Value::Array(vec![slot(1001)])),
		]);
		let column = table(vec![("type", Value::from("column")), ("children", Value::Array(Vec::new()))]);
		let config = decode(vec![("children", Value::Array(vec![slot(1000), nested, column]))]).unwrap();

		let padding = decode(vec![("padding", table(vec![("size", table(vec![("left", Value::from(5))]))]))])
			.unwrap()
			.padding
			.and_then(|padding| padding.size);
		let Some(PaddingSize::Sides(left)) = padding else { panic!("{padding:?}") };
		let row = PanelContainer {
			gap: 2.0,
			align: PanelAlign::End,
			padding: Some(PaddingSize::Sides(left)),
			children: vec![PanelNode::Slot(PanelSlot { win: Window(1001) })],
		};
		let column = PanelContainer { gap: 0.0, align: PanelAlign::Start, padding: None, children: Vec::new() };
		let expected =
			vec![PanelNode::Slot(PanelSlot { win: Window(1000) }), PanelNode::Row(row), PanelNode::Column(column)];
		assert_eq!(config.children, Some(expected));
		assert_eq!(config.windows(), vec![Window(1000), Window(1001)]);
	}

	#[test]
	fn unknown_keys_and_types() {
		assert!(
			decode(vec![("gaps", Value::from(4))])
				.unwrap_err()
				.contains("unknown field `gaps`")
		);
		assert!(
			decode(vec![("direction", Value::from("diagonal"))])
				.unwrap_err()
				.contains("unknown variant `diagonal`")
		);

		let label = table(vec![("type", Value::from("label"))]);
		let error = decode(vec![("children", Value::Array(vec![label]))]).unwrap_err();
		assert!(error.contains("unknown variant `label`"), "{error}");

		let slot = table(vec![("type", Value::from("slot")), ("win", Value::from(1000)), ("gap", Value::from(1))]);
		let error = decode(vec![("children", Value::Array(vec![slot]))]).unwrap_err();
		assert!(error.contains("unknown field `gap`"), "{error}");

		let error = decode(vec![(
			"children",
			Value::Array(vec![row(vec![("children", Value::Array(Vec::new())), ("win", Value::from(1))])]),
		)])
		.unwrap_err();
		assert!(error.contains("unknown field `win`"), "{error}");
	}

	#[test]
	fn checks() {
		let children = |nodes| ("children", Value::Array(nodes));
		let nested_gap = row(vec![("gap", Value::from(-1)), children(Vec::new())]);
		assert_eq!(
			checked(vec![children(vec![slot(1000), nested_gap])]),
			Err(String::from("children[2].gap must be 0 or more"))
		);
		assert_eq!(checked(vec![("gap", Value::from(-1))]), Err(String::from("gap must be 0 or more")));
		assert_eq!(checked(vec![("blend", Value::from(101))]), Err(String::from("blend must be from 0 to 100")));

		let padding = row(vec![("padding", Value::from(-2)), children(Vec::new())]);
		assert_eq!(checked(vec![children(vec![padding])]), Err(String::from("children[1].padding can't be negative")));
		let padding = table(vec![("size", Value::from(-2))]);
		assert_eq!(checked(vec![("padding", padding)]), Err(String::from("padding.size can't be negative")));
		let shadow = table(vec![("opacity", Value::from(2))]);
		assert_eq!(checked(vec![("shadow", shadow)]), Err(String::from("shadow.opacity must be from 0 to 1")));

		assert_eq!(
			checked(vec![children(vec![slot(0)])]),
			Err(String::from("children[1].win must name a window, not 0"))
		);
		let twice = row(vec![children(vec![slot(1000)])]);
		assert_eq!(
			checked(vec![children(vec![slot(1000), twice])]),
			Err(String::from("window 1000 is in two slots, the second at children[2].children[1]"))
		);
	}

	#[test]
	fn trees_nest_8_levels_at_most() {
		let nested = |levels: usize| {
			let mut node = slot(1000);
			for _ in 0..levels {
				node = row(vec![("children", Value::Array(vec![node]))]);
			}
			vec![("children", Value::Array(vec![node]))]
		};

		assert_eq!(checked(nested(7)), Ok(()));
		let error = checked(nested(8)).unwrap_err();
		assert!(error.ends_with("is too deep: panels nest at most 8 levels"), "{error}");
	}
}
