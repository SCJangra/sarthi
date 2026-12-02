//! An animation's curve.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use smart_default::SmartDefault;

/// An animation's curve, e.g. `{ type = "spring", stiffness = 400, damping = 32 }`. Durations are in milliseconds; a
/// value left out has its default.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, JsonSchema, SmartDefault)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Animation {
	/// No animation: it's in its new place at once.
	None,

	/// Like a weight on a spring: pulled by `stiffness`, slowed by `damping`. With less damping than 2 × √stiffness it
	/// overshoots and bounces back.
	#[default]
	Spring {
		/// How hard the spring pulls.
		#[serde(default = "Animation::default_stiffness")]
		#[default(Animation::default_stiffness())]
		stiffness: f32,

		/// How much the spring slows it down.
		#[serde(default = "Animation::default_damping")]
		#[default(Animation::default_damping())]
		damping: f32,
	},

	/// At an even speed over `duration`.
	Linear {
		/// How long it takes, in milliseconds.
		#[serde(default = "Animation::default_duration")]
		duration: f32,
	},

	/// Fast at first, then slowing down, over `duration`.
	EaseOut {
		/// How long it takes, in milliseconds.
		#[serde(default = "Animation::default_duration")]
		duration: f32,
	},

	/// Speeding up, then slowing down, over `duration`.
	EaseInOut {
		/// How long it takes, in milliseconds.
		#[serde(default = "Animation::default_duration")]
		duration: f32,
	},

	/// Like CSS's `cubic-bezier()` over `duration`.
	CubicBezier {
		/// The curve's control points: x1, y1, x2, y2, with the x values from 0 to 1, e.g. `{ 0.25, 0.1, 0.25, 1 }`.
		points: [f32; 4],

		/// How long it takes, in milliseconds.
		#[serde(default = "Animation::default_duration")]
		duration: f32,
	},
}

impl Animation {
	/// Whether the values make sense. The error names the first that doesn't, as part of `name`.
	pub(crate) fn validate(self, name: &str) -> Result<(), String> {
		let check = |valid: bool, problem: &str| if valid { Ok(()) } else { Err(format!("{name}.{problem}")) };
		match self {
			Self::None => Ok(()),
			Self::Spring { stiffness, damping } => {
				check(stiffness > 0.0, "stiffness must be more than 0")?;
				check(damping >= 0.0, "damping can't be negative")
			},
			Self::Linear { duration } | Self::EaseOut { duration } | Self::EaseInOut { duration } => {
				check(duration > 0.0, "duration must be more than 0")
			},
			Self::CubicBezier { points: [x1, _, x2, _], duration } => {
				let within = |x: f32| (0.0..=1.0).contains(&x);
				check(within(x1) && within(x2), "points: x1 and x2 must be from 0 to 1")?;
				check(duration > 0.0, "duration must be more than 0")
			},
		}
	}
}

impl Animation {
	fn default_stiffness() -> f32 {
		400.0
	}

	fn default_damping() -> f32 {
		32.0
	}

	fn default_duration() -> f32 {
		150.0
	}
}
