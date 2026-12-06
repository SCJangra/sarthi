//! The panels the API keeps, each with its config as it was given and the windows in its slots.

use std::collections::HashMap;

use editor::Place;
use rmpv::Value;
use rpc::neovim::Window;
use rpc::sarthi::PanelId;

use super::LuaTable;

/// The open panels, each with its config as given, merged over its calls, and the windows in its slots.
#[derive(Debug, Default)]
pub(super) struct Panels {
	/// The id last given out. Ids aren't given again while Sarthi runs.
	last: u64,
	/// Each panel's config, as given and merged.
	given: HashMap<PanelId, LuaTable>,
	/// The windows in each panel's slots, in order.
	windows: HashMap<PanelId, Vec<Window>>,
	/// Where each panel goes, resolved when its `place` was given.
	places: HashMap<PanelId, Place>,
}

impl Panels {
	/// The sections of a config whose values merge key by key.
	const SECTIONS: [&str; 5] = ["place", "padding", "outline", "rounded_corners", "shadow"];

	/// The id the next panel kept gets.
	pub fn next_id(&self) -> PanelId {
		PanelId(self.last + 1)
	}

	/// Keeps panel `id`, shown with config `given`, `windows` in its slots and placed at `place`, in place of what it
	/// had. An id from [`Panels::next_id`] is given out.
	pub fn keep(&mut self, id: PanelId, given: LuaTable, windows: Vec<Window>, place: Place) {
		self.last = self.last.max(id.0);
		self.given.insert(id, given);
		self.windows.insert(id, windows);
		self.places.insert(id, place);
	}

	/// Where panel `id` goes, as resolved when its `place` was given, if it's open.
	pub fn place(&self, id: PanelId) -> Option<Place> {
		self.places.get(&id).copied()
	}

	/// Panel `id`'s config, as given and merged, if it's open.
	pub fn given(&self, id: PanelId) -> Option<&LuaTable> {
		self.given.get(&id)
	}

	/// The windows in panel `id`'s slots, none if it isn't open.
	pub fn windows(&self, id: PanelId) -> &[Window] {
		self.windows.get(&id).map_or(&[], Vec::as_slice)
	}

	/// The open panels.
	pub fn ids(&self) -> Vec<PanelId> {
		self.given.keys().copied().collect()
	}

	/// The panel `win` is in a slot of, if any.
	pub fn panel_of(&self, win: Window) -> Option<PanelId> {
		self.windows
			.iter()
			.find(|(_, windows)| windows.contains(&win))
			.map(|(id, _)| *id)
	}

	/// Forgets panel `id`, which closed.
	pub fn remove(&mut self, id: PanelId) {
		self.given.remove(&id);
		self.windows.remove(&id);
		self.places.remove(&id);
	}

	/// The panel `win` is in a slot of, if any, with that panel's config without the slot.
	pub fn without(&self, win: Window) -> Option<(PanelId, LuaTable)> {
		let id = self.panel_of(win)?;
		let mut given = self.given.get(&id)?.clone();
		if let Some(child) = given.remove("child").and_then(|child| Self::without_slot(child, win)) {
			given.insert("child", child);
		}
		Some((id, given))
	}

	/// Forgets closed window `win`, whose slot goes from its panel's config. Gives the panel it was in, if any.
	pub fn forget(&mut self, win: Window) -> Option<PanelId> {
		let (id, given) = self.without(win)?;
		self.windows.entry(id).or_default().retain(|slotted| *slotted != win);
		self.given.insert(id, given);
		Some(id)
	}
}

impl Panels {
	/// `given` with `config` merged into it, like `nvim_win_set_config()`. Each key given replaces its value, the
	/// sections merge key by key, and `child` replaces the whole tree.
	pub fn merged(mut given: LuaTable, config: &LuaTable) -> LuaTable {
		for (key, value) in config.iter() {
			let section = Self::SECTIONS.contains(&key).then(|| given.table(key)).flatten();
			match (section, LuaTable::of(value.clone())) {
				(Some(mut section), Some(values)) => {
					for (key, value) in values.iter() {
						section.insert(key, value.clone());
					}
					given.insert(key, section.into_value());
				},
				_ => given.insert(key, value.clone()),
			}
		}
		given
	}

	/// `node`, one of a panel's nodes, without the slot of `win`, also in the containers in it; or nothing if it's that
	/// slot.
	fn without_slot(node: Value, win: Window) -> Option<Value> {
		let Some(mut table) = LuaTable::of(node.clone()) else { return Some(node) };
		let slot = table.get("type").and_then(Value::as_str) == Some("slot");
		if slot && table.get("win").and_then(Value::as_i64) == Some(win.0) {
			return None;
		}

		if let Some(Value::Array(children)) = table.get("children").cloned() {
			let kept = children
				.into_iter()
				.filter_map(|child| Self::without_slot(child, win))
				.collect();
			table.insert("children", Value::Array(kept));
		}
		Some(table.into_value())
	}
}

#[cfg(test)]
mod tests {
	use editor::Place;
	use rmpv::Value;
	use rpc::neovim::Window;
	use rpc::sarthi::PanelId;

	use super::{LuaTable, Panels};

	fn table(fields: Vec<(&str, Value)>) -> LuaTable {
		let map = fields.into_iter().map(|(key, value)| (Value::from(key), value)).collect();
		LuaTable::of(Value::Map(map)).expect("it's a map")
	}

	fn column(nodes: Vec<Value>) -> Value {
		table(vec![("type", Value::from("column")), ("children", Value::Array(nodes))]).into_value()
	}

	fn slot(win: i64) -> Value {
		table(vec![("type", Value::from("slot")), ("win", Value::from(win))]).into_value()
	}

	#[test]
	fn configs_merge_like_window_configs() {
		let outline = table(vec![("enabled", Value::from(true)), ("width", Value::from(1))]).into_value();
		let given = table(vec![
			("highlight", Value::from("Pmenu")),
			("outline", outline),
			("child", column(vec![slot(1000), slot(1001)])),
		]);
		let config = table(vec![
			("blend", Value::from(20)),
			("outline", table(vec![("width", Value::from(2))]).into_value()),
			("child", slot(1001)),
		]);

		let merged = Panels::merged(given, &config);

		// Kept, added, a section merged key by key, and the child replaced.
		assert_eq!(merged.get("highlight"), Some(&Value::from("Pmenu")));
		assert_eq!(merged.get("blend"), Some(&Value::from(20)));
		let outline = merged.table("outline").expect("it's a table");
		assert_eq!((outline.get("enabled"), outline.get("width")), (Some(&Value::from(true)), Some(&Value::from(2))));
		assert_eq!(merged.get("child"), Some(&slot(1001)));
	}

	#[test]
	fn ids_go_up_and_arent_given_again() {
		let mut panels = Panels::default();
		assert_eq!(panels.next_id(), PanelId(1));

		panels.keep(PanelId(1), LuaTable::default(), vec![Window(1000)], Place::Center);
		panels.keep(PanelId(2), LuaTable::default(), Vec::new(), Place::Center);
		panels.remove(PanelId(1));

		assert_eq!(panels.next_id(), PanelId(3));
		assert_eq!(panels.ids(), vec![PanelId(2)]);
		assert!(panels.given(PanelId(1)).is_none());
	}

	#[test]
	fn a_closed_window_leaves_its_panel() {
		let mut panels = Panels::default();
		let row = table(vec![("type", Value::from("row")), ("children", Value::Array(vec![slot(1001), slot(1002)]))]);
		let given = table(vec![("child", column(vec![slot(1000), row.into_value()]))]);
		panels.keep(PanelId(1), given, vec![Window(1000), Window(1001), Window(1002)], Place::Center);

		assert_eq!(panels.forget(Window(1001)), Some(PanelId(1)));
		assert_eq!(panels.forget(Window(2000)), None);

		let row = table(vec![("type", Value::from("row")), ("children", Value::Array(vec![slot(1002)]))]);
		let child = panels.given(PanelId(1)).and_then(|given| given.get("child").cloned());
		assert_eq!(child, Some(column(vec![slot(1000), row.into_value()])));
		assert_eq!(panels.windows(PanelId(1)), [Window(1000), Window(1002)]);
		assert_eq!(panels.panel_of(Window(1002)), Some(PanelId(1)));
	}

	#[test]
	fn a_closed_window_in_the_only_slot_leaves_it_empty() {
		let mut panels = Panels::default();
		panels.keep(PanelId(1), table(vec![("child", slot(1000))]), vec![Window(1000)], Place::Center);

		assert_eq!(panels.forget(Window(1000)), Some(PanelId(1)));

		assert!(panels.given(PanelId(1)).is_some_and(|given| given.get("child").is_none()));
		assert!(panels.windows(PanelId(1)).is_empty());
	}

	#[test]
	fn a_window_can_be_taken_out_without_changing_the_panel() {
		let mut panels = Panels::default();
		let given = table(vec![("child", column(vec![slot(1000), slot(1001)]))]);
		panels.keep(PanelId(1), given, vec![Window(1000), Window(1001)], Place::Center);

		let (id, given) = panels.without(Window(1001)).expect("it's in panel 1");

		assert_eq!((id, given.get("child")), (PanelId(1), Some(&column(vec![slot(1000)]))));
		assert_eq!(panels.windows(PanelId(1)), [Window(1000), Window(1001)]);
		assert!(panels.without(Window(2000)).is_none());
	}
}
