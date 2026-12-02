//! Neovim's UI state, from its redraw events, and the layers the renderer draws from it. Knows nothing about windows.

#![warn(missing_docs)]

pub mod cursor;
mod decoration;
mod editor;
pub mod grid;
pub mod highlight;
pub mod preedit;
mod screen;
#[cfg(test)]
mod test_events;
mod utils;

pub use crate::decoration::{FloatStyle, OutlineStyle};
pub use crate::editor::{Editor, Redraw};
pub use crate::screen::{Anchor, GridPosition, Place, Pointer, Relative};
pub use crate::utils::motion::motion;
