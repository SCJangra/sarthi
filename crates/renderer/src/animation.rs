//! How animated values move: along an easing curve over a fixed time, or like a spring.

mod approach;
pub(crate) mod cursor;
mod easing;
pub(crate) mod scroll;

use std::time::Duration;

pub(crate) use approach::Approach;
pub use easing::Easing;

/// How an animated value moves to its target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
	/// Along `easing`, taking `duration`. A new target restarts the curve from where the value is.
	Ease {
		/// How the value speeds up and slows down.
		easing: Easing,

		/// How long the value takes to reach its target.
		duration: Duration,
	},

	/// Like a weight on a spring (of mass 1), pulled by `stiffness` and slowed by `damping`. With less damping than
	/// `2 * stiffness.sqrt()`, it overshoots and bounces; with more, it creeps in. A new target keeps the value's
	/// speed, so motion stays smooth when targets change quickly, e.g. while scrolling continuously.
	Spring {
		/// How hard the spring pulls the value to its target.
		stiffness: f32,

		/// How much the spring slows the value down.
		damping: f32,
	},
}

impl Motion {
	/// The same motion taking `factor` times as long: an easing's duration is scaled, a spring is made stiffer or looser
	/// (its settling time scales with 1 / √stiffness) and its damping kept in proportion, so it keeps its bounce.
	pub(crate) fn scaled(self, factor: f32) -> Self {
		match self {
			Motion::Ease { easing, duration } => Motion::Ease { easing, duration: duration.mul_f32(factor.max(0.0)) },
			Motion::Spring { stiffness, damping } => {
				let factor = factor.max(f32::EPSILON);
				Motion::Spring { stiffness: stiffness / (factor * factor), damping: damping / factor }
			},
		}
	}
}
