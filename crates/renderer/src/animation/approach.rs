//! A value moving towards 0, eased or like a spring.

use std::time::Instant;

use crate::Motion;

/// A value moving towards 0.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Approach {
	motion: Motion,

	/// The value and its speed (units per second) when it started moving.
	from: f32,
	speed: f32,
	started: Instant,
}

impl Approach {
	/// Distance and speed below which a spring counts as at rest. A hundredth of a row is a fraction of a pixel.
	const REST_DISTANCE: f32 = 0.01;
	const REST_SPEED: f32 = 0.1;

	/// A value at rest at 0.
	pub(crate) fn new(motion: Motion, now: Instant) -> Self {
		Self { motion, from: 0.0, speed: 0.0, started: now }
	}

	/// The value at `now`; exactly 0 once it got there.
	pub(crate) fn value(&self, now: Instant) -> f32 {
		let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
		match self.motion {
			Motion::Ease { easing, duration } => {
				let time = elapsed / duration.as_secs_f32().max(f32::EPSILON);
				if time >= 1.0 { 0.0 } else { self.from * (1.0 - easing.progress(time)) }
			},
			Motion::Spring { .. } => {
				let (value, speed) = self.spring(elapsed);
				if value.abs() < Self::REST_DISTANCE && speed.abs() < Self::REST_SPEED { 0.0 } else { value }
			},
		}
	}

	/// Adds `amount` to the value at `now`, and moves on from there. A spring keeps its speed; an easing curve starts
	/// over.
	pub(crate) fn add(&mut self, amount: f32, now: Instant) {
		self.add_with(amount, self.motion, now);
	}

	/// Like [`Approach::add`], moving on with `motion` from then on.
	pub(crate) fn add_with(&mut self, amount: f32, motion: Motion, now: Instant) {
		let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
		let (value, speed) = match self.motion {
			Motion::Ease { .. } => (self.value(now), 0.0),
			Motion::Spring { .. } => self.spring(elapsed),
		};
		(self.from, self.speed, self.started) = (value + amount, speed, now);
		self.motion = motion;
	}

	/// The value and speed of a spring `elapsed` seconds after it started: the solution of x'' = -k·x - c·x'.
	fn spring(&self, elapsed: f32) -> (f32, f32) {
		let Motion::Spring { stiffness, damping } = self.motion else { return (0.0, 0.0) };
		let (x0, v0, t) = (self.from, self.speed, elapsed);
		let omega = stiffness.max(f32::EPSILON).sqrt();
		let zeta = damping / (2.0 * omega);

		if zeta < 1.0 {
			// Underdamped: an oscillation dying out.
			let omega_d = omega * (1.0 - zeta * zeta).sqrt();
			let (a, b) = (x0, (v0 + zeta * omega * x0) / omega_d);
			let (sin, cos) = (omega_d * t).sin_cos();
			let decay = (-zeta * omega * t).exp();
			let value = decay * (a * cos + b * sin);
			let speed = decay * ((b * omega_d - zeta * omega * a) * cos - (a * omega_d + zeta * omega * b) * sin);
			(value, speed)
		} else if zeta == 1.0 {
			// Critically damped: the fastest approach without overshooting.
			let b = v0 + omega * x0;
			let decay = (-omega * t).exp();
			(decay * (x0 + b * t), decay * (b - omega * (x0 + b * t)))
		} else {
			// Overdamped: two decaying terms.
			let root = omega * (zeta * zeta - 1.0).sqrt();
			let (r1, r2) = (-zeta * omega + root, -zeta * omega - root);
			let c1 = (v0 - r2 * x0) / (r1 - r2);
			let c2 = x0 - c1;
			let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
			(c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
		}
	}
}

#[cfg(test)]
mod tests {
	use std::time::{Duration, Instant};

	use super::Approach;
	use crate::{Easing, Motion};

	fn close(a: f32, b: f32) -> bool {
		(a - b).abs() < 1e-3
	}

	#[test]
	fn eased_value_reaches_0_after_its_duration() {
		let now = Instant::now();
		let motion = Motion::Ease { easing: Easing::Linear, duration: Duration::from_millis(100) };
		let mut value = Approach::new(motion, now);
		value.add(4.0, now);
		assert!(close(value.value(now), 4.0));
		assert!(close(value.value(now + Duration::from_millis(25)), 3.0));
		assert_eq!(value.value(now + Duration::from_millis(100)), 0.0);

		// Adding while moving starts over from where it is.
		value.add(2.0, now + Duration::from_millis(50));
		assert!(close(value.value(now + Duration::from_millis(50)), 4.0));
	}

	#[test]
	fn springs_settle_at_0() {
		let now = Instant::now();
		// Under-, critically and overdamped.
		for damping in [10.0, 40.0, 80.0] {
			let mut value = Approach::new(Motion::Spring { stiffness: 400.0, damping }, now);
			value.add(10.0, now);
			assert!(close(value.value(now), 10.0), "{damping}");
			assert!(value.value(now + Duration::from_millis(50)).abs() < 10.0, "{damping}");
			assert_eq!(value.value(now + Duration::from_secs(5)), 0.0, "{damping}");
		}
	}

	#[test]
	fn an_underdamped_spring_overshoots() {
		let now = Instant::now();
		let mut value = Approach::new(Motion::Spring { stiffness: 400.0, damping: 10.0 }, now);
		value.add(10.0, now);
		let lowest = (0..500)
			.map(|ms| value.value(now + Duration::from_millis(ms)))
			.fold(f32::MAX, f32::min);
		assert!(lowest < -1.0, "{lowest}");
	}

	#[test]
	fn a_spring_keeps_its_speed_when_added_to() {
		let now = Instant::now();
		let mut value = Approach::new(Motion::Spring { stiffness: 400.0, damping: 40.0 }, now);
		value.add(10.0, now);

		let later = now + Duration::from_millis(30);
		let (before, speed) = value.spring(0.03);
		value.add(5.0, later);

		assert!(close(value.value(later), before + 5.0));
		assert!(close(value.speed, speed));
		assert!(speed < 0.0);
	}
}
