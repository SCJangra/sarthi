//! Sarthi's own UI elements: their tree, their layout and their look, turned into the layers the renderer draws. Knows
//! nothing about Neovim.

#![warn(missing_docs)]

mod frame_style;
mod layout;
mod panel;
mod utils;

pub use frame_style::FrameStyle;
pub use layout::{Align, Container, Direction, Node};
pub use panel::Panel;
