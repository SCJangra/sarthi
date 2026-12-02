//! How a renderer shows its frames.

/// How frames are shown on the display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentMode {
	/// In step with the display, each frame waiting its turn, so nothing tears. Every surface supports it.
	Fifo,

	/// In step with the display, except a late frame is shown at once, which may tear.
	FifoRelaxed,

	/// At once, which may tear.
	Immediate,

	/// In step with the display, the newest frame replacing any still waiting, so nothing tears.
	Mailbox,
}

impl PresentMode {
	pub(crate) fn to_wgpu(self) -> wgpu::PresentMode {
		match self {
			Self::Fifo => wgpu::PresentMode::Fifo,
			Self::FifoRelaxed => wgpu::PresentMode::FifoRelaxed,
			Self::Immediate => wgpu::PresentMode::Immediate,
			Self::Mailbox => wgpu::PresentMode::Mailbox,
		}
	}
}
