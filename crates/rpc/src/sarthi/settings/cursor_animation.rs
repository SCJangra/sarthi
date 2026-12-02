//! How the cursor moves to a new place.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

use super::{Animation, Mode, Modes, Span};

/// How the cursor moves to a new place: its corners each on their way, the leading ones faster, so it stretches
/// towards where it goes and shrinks back as it arrives.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(default, deny_unknown_fields)]
pub struct CursorAnimationSettings {
	/// Whether the cursor moves to its new place, or jumps there.
	#[default(true)]
	pub enabled: bool,

	/// How it moves to its new place.
	#[default(Animation::Spring { stiffness: 700.0, damping: 53.0 })]
	pub curve: Animation,

	/// How much the trailing corners lag behind the leading ones: from 0, where the cursor moves as it is, to 1, where
	/// its leading edge is there at once.
	#[default(1.0)]
	pub trail: f32,

	/// Other values for some moves ([overrides](#sarthi.CursorOverride)): each one that applies to a move in place of
	/// `curve` and `trail`, later ones winning. By default, short moves along a row, like typing, are quick.
	#[default(vec![CursorOverride {
		rows: Span::exactly(0),
		columns: Span { min: None, max: Some(2) },
		curve: Some(Animation::EaseOut { duration: 40.0 }),
		..Default::default()
	}])]
	pub overrides: Vec<CursorOverride>,
}

/// Values of `cursor_animation` for the moves it applies to, e.g. `{ modes = 'i', curve = { type = 'none' } }`: all
/// its conditions must hold, and those it leaves out always do.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct CursorOverride {
	/// For moves across this many rows: a number, or `{ min = …, max = … }`, either left out for no bound.
	#[serde(skip_serializing_if = "Span::is_any")]
	pub rows: Span,

	/// For moves across this many columns, like `rows`.
	#[serde(skip_serializing_if = "Span::is_any")]
	pub columns: Span,

	/// For moves within these modes, as `vim.keymap.set()` names them: one, or a list, of `n`, `v` (Visual and
	/// Select), `o`, `i` (Insert and Replace), `c` and `t`. Not for moves into or out of them, e.g. `A` from normal
	/// mode, or `:`.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub modes: Option<Modes>,

	/// How the cursor moves to its new place.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub curve: Option<Animation>,

	/// How much the trailing corners lag behind the leading ones.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub trail: Option<f32>,
}

/// A move of the cursor, as overrides see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorMove {
	/// Rows from where it was, in cells of where it goes.
	pub rows: u32,

	/// Columns from where it was, in cells of where it goes.
	pub columns: u32,

	/// The mode it moves within; none for a move into another mode.
	pub mode: Option<Mode>,
}

/// How the cursor makes a move: the values of `cursor_animation` for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorStep {
	/// How it moves to its new place.
	pub curve: Animation,

	/// How much the trailing corners lag behind the leading ones.
	pub trail: f32,
}

impl CursorOverride {
	/// Whether it applies to `step`.
	pub fn applies_to(&self, step: &CursorMove) -> bool {
		self.rows.contains(step.rows)
			&& self.columns.contains(step.columns)
			&& self
				.modes
				.as_ref()
				.is_none_or(|modes| step.mode.is_some_and(|mode| modes.0.contains(&mode)))
	}
}

impl CursorAnimationSettings {
	/// How the cursor makes `step`: `curve` and `trail`, with each override that applies to it in order, later ones
	/// winning.
	pub fn for_move(&self, step: &CursorMove) -> CursorStep {
		self.overrides.iter().filter(|rule| rule.applies_to(step)).fold(
			CursorStep { curve: self.curve, trail: self.trail },
			|current, rule| CursorStep {
				curve: rule.curve.unwrap_or(current.curve),
				trail: rule.trail.unwrap_or(current.trail),
			},
		)
	}
}
