use crate::Grid;
use serde::{Deserialize, Deserializer};

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct GridCursorGotoEvent {
	pub grid: Grid,
	#[serde(deserialize_with = "GridCursorGotoEvent::clamped")]
	pub row: u32,
	#[serde(deserialize_with = "GridCursorGotoEvent::clamped")]
	pub col: u32,
}

impl GridCursorGotoEvent {
	/// A row or column, 0 for one before the grid's start. Neovim sends a column of -1 for a moment while an external
	/// window is resized, and failing on it would drop the whole redraw it's in.
	fn clamped<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
		let value = i64::deserialize(deserializer)?;
		Ok(value.clamp(0, i64::from(u32::MAX)) as u32)
	}
}

#[cfg(test)]
mod tests {
	use super::GridCursorGotoEvent;
	use crate::RedrawNotification;

	#[test]
	fn de_grid_cursor_goto() {
		let expected = RedrawNotification::GridCursorGoto(vec![
			GridCursorGotoEvent { grid: crate::Grid(1), row: 5, col: 9 },
			GridCursorGotoEvent { grid: crate::Grid(2), row: 7, col: 3 },
		]);

		let event = vec![
			0x93, 0xB0, 0x67, 0x72, 0x69, 0x64, 0x5F, 0x63, 0x75, 0x72, 0x73, 0x6F, 0x72, 0x5F, 0x67, 0x6F, 0x74, 0x6F,
			0x93, 0x01, 0x05, 0x09, 0x93, 0x02, 0x07, 0x03,
		];

		let deserialized: RedrawNotification = rmp_serde::from_slice(&event).unwrap();

		assert_eq!(deserialized, expected)
	}

	#[test]
	fn a_column_before_the_start_is_the_first() {
		// `grid_cursor_goto` with grid 11, row 0 and column -1, as Neovim sends it while an external window is resized.
		let event = vec![
			0x92, 0xB0, 0x67, 0x72, 0x69, 0x64, 0x5F, 0x63, 0x75, 0x72, 0x73, 0x6F, 0x72, 0x5F, 0x67, 0x6F, 0x74, 0x6F,
			0x93, 0x0B, 0x00, 0xFF,
		];

		let deserialized: RedrawNotification = rmp_serde::from_slice(&event).unwrap();

		let expected =
			RedrawNotification::GridCursorGoto(vec![GridCursorGotoEvent { grid: crate::Grid(11), row: 0, col: 0 }]);
		assert_eq!(deserialized, expected)
	}
}
