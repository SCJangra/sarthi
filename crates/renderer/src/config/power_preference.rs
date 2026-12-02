//! Which GPU a renderer asks for.

/// Which GPU to draw with, when there are several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerPreference {
	/// Whichever the system offers first.
	#[default]
	Any,

	/// One that saves power, usually the integrated one.
	LowPower,

	/// The fastest, usually the discrete one.
	HighPerformance,
}

impl PowerPreference {
	pub(crate) fn to_wgpu(self) -> wgpu::PowerPreference {
		match self {
			Self::Any => wgpu::PowerPreference::None,
			Self::LowPower => wgpu::PowerPreference::LowPower,
			Self::HighPerformance => wgpu::PowerPreference::HighPerformance,
		}
	}
}
