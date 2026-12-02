//! What happened when a frame was rendered.

/// What happened when rendering a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
	/// The frame was drawn and shown.
	Presented,

	/// Nothing could be drawn right now (e.g. the window is hidden); try again on a later redraw.
	Skipped,

	/// The surface was out of date and has been reconfigured; draw again.
	Reconfigured,
}
