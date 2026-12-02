//! Neovim's UI state, from its redraw events, and the layers the renderer draws from it. Knows nothing about windows.

#![warn(missing_docs)]

pub mod compositor;
pub mod cursor;
mod decoration;
mod editor;
pub mod external;
pub mod grid;
pub mod highlight;
mod layers;
mod motion;
mod pointer;
pub mod preedit;
mod redraw;
mod shadows;
#[cfg(test)]
mod tests;

pub use crate::decoration::{FloatStyle, OutlineStyle};
pub use crate::editor::{Editor, Redraw};
pub use crate::external::{Anchor, Place, Relative};
pub use crate::motion::motion;
pub use crate::pointer::{GridPosition, Pointer};
