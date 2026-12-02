//! Neovim's UI state, from its redraw events, and the layers the renderer draws from it. Knows nothing about windows.

#![warn(missing_docs)]

pub mod compositor;
pub mod cursor;
mod decoration;
mod editor;
pub mod grid;
pub mod highlight;
mod motion;
pub mod preedit;
mod screen;
#[cfg(test)]
mod test_events;

pub use crate::decoration::{FloatStyle, OutlineStyle};
pub use crate::editor::{Editor, Redraw};
pub use crate::motion::motion;
pub use crate::screen::{Anchor, GridPosition, Place, Pointer, Relative};
