//! Turns text into pictures of its characters. It finds the fonts, shapes a row of cells or a line of text into
//! positioned glyphs and rasterizes those glyphs, and knows nothing about Neovim or the GPU.

mod fonts;
mod rasterizer;
mod shaper;

pub use fonts::{CellSize, FontError, FontId, Fonts, LineMetrics, TextSize, UnderlineSize};
pub use rasterizer::{GlyphImage, Rasterizer};
pub use shaper::{Cell, Glyph, GlyphKey, Line, Shaper, Span};
