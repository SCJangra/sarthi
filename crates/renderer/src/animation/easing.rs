//! The shape of an eased motion: how far along the way a value is at each point in time.

/// The shape of a [`Motion::Ease`](crate::Motion::Ease), which says how far along the way the value is at each point
/// in time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Easing {
	/// At constant speed.
	Linear,

	/// Fast at first, slowing down at the end (cubic).
	EaseOut,

	/// Speeding up, then slowing down (cubic).
	EaseInOut,

	/// A cubic Bézier curve from (0, 0) to (1, 1) with control points (x1, y1) and (x2, y2), like CSS's
	/// `cubic-bezier()`: x is time, y the progress. A y outside 0–1 overshoots.
	CubicBezier(f32, f32, f32, f32),
}

impl Easing {
	/// Progress at `time`, both from 0 to 1.
	pub(crate) fn progress(self, time: f32) -> f32 {
		match self {
			Easing::Linear => time,
			Easing::EaseOut => 1.0 - (1.0 - time).powi(3),
			Easing::EaseInOut if time < 0.5 => 4.0 * time.powi(3),
			Easing::EaseInOut => 1.0 - (2.0 - 2.0 * time).powi(3) / 2.0,
			Easing::CubicBezier(x1, y1, x2, y2) => {
				let t = Self::bezier_parameter(time, x1, x2);
				Self::bezier(t, y1, y2)
			},
		}
	}
}

impl Easing {
	fn bezier(t: f32, p1: f32, p2: f32) -> f32 {
		let u = 1.0 - t;
		3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
	}

	/// The parameter at which a Bézier curve with x control points `x1` and `x2` reaches `x`. x grows along the curve
	/// for control points within 0–1, as CSS requires, so bisection finds it.
	fn bezier_parameter(x: f32, x1: f32, x2: f32) -> f32 {
		let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
		let (mut low, mut high) = (0.0, 1.0);

		// 20 halvings: within a millionth, far below a pixel.
		for _ in 0..20 {
			let middle = (low + high) / 2.0;
			if Self::bezier(middle, x1, x2) < x {
				low = middle;
			} else {
				high = middle;
			}
		}

		(low + high) / 2.0
	}
}

#[cfg(test)]
mod tests {
	use super::Easing;

	fn close(a: f32, b: f32) -> bool {
		(a - b).abs() < 1e-3
	}

	#[test]
	fn easings_run_from_0_to_1() {
		let easings = [Easing::Linear, Easing::EaseOut, Easing::EaseInOut, Easing::CubicBezier(0.25, 0.1, 0.25, 1.0)];
		for easing in easings {
			assert!(close(easing.progress(0.0), 0.0), "{easing:?}");
			assert!(close(easing.progress(1.0), 1.0), "{easing:?}");
		}

		assert!(close(Easing::Linear.progress(0.25), 0.25));
		assert!(close(Easing::EaseOut.progress(0.5), 0.875));
		assert!(close(Easing::EaseInOut.progress(0.5), 0.5));
	}

	#[test]
	fn cubic_bezier_matches_known_curves() {
		// Control points on the diagonal make a straight line.
		assert!(close(Easing::CubicBezier(0.25, 0.25, 0.75, 0.75).progress(0.3), 0.3));

		// CSS's ease-in-out, (0.42, 0, 0.58, 1), is symmetric around the middle.
		let css = Easing::CubicBezier(0.42, 0.0, 0.58, 1.0);
		assert!(close(css.progress(0.5), 0.5));
		assert!(close(css.progress(0.2) + css.progress(0.8), 1.0));

		// A y beyond 1 overshoots.
		assert!(Easing::CubicBezier(0.3, 1.6, 0.6, 1.0).progress(0.6) > 1.0);
	}
}
