//! How the mouse pointer looks.

/// How the mouse pointer looks, by what's under it (see [`crate::Editor::pointer_at`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointer {
	/// The default pointer.
	Arrow,

	/// Over text.
	Text,

	/// Over a separator between windows side by side, which drags left and right.
	ResizeColumns,

	/// Over a status line, which drags up and down.
	ResizeRows,
}
