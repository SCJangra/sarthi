//! How floating and external windows look besides their cells: their shadows, outlines, rounded corners and padding.

mod style;

pub use style::{FloatStyle, OutlineStyle};

use std::collections::HashMap;

use renderer::{Edges, Layer, Rect, Shadow};
use rpc::neovim::Window;
use smart_default::SmartDefault;
use ui::FrameStyle;

use crate::highlight::HighlightState;

/// The styles of floating and external windows, and the scale they're drawn at.
#[derive(Debug, SmartDefault)]
pub(crate) struct Decorations {
	/// Each window's own style, until it closes.
	styles: HashMap<Window, FloatStyle>,

	/// How a window looks until it has a style of its own.
	default: FloatStyle,

	/// Physical pixels in a logical one, which the styles are in.
	#[default(1.0)]
	scale: f32,
}

impl Decorations {
	/// Gives `win` a style of its own, and returns whether it changed.
	pub fn set(&mut self, win: Window, style: FloatStyle) -> bool {
		self.styles.insert(win, style.clone()) != Some(style)
	}

	/// Sets how windows look until they have a style of their own, and returns whether it changed.
	pub fn set_default(&mut self, style: FloatStyle) -> bool {
		let changed = self.default != style;
		self.default = style;
		changed
	}

	/// Sets the physical pixels in a logical one, and returns whether it changed.
	pub fn set_scale(&mut self, scale: f32) -> bool {
		let changed = self.scale != scale;
		self.scale = scale;
		changed
	}

	/// Physical pixels in a logical one.
	pub fn scale(&self) -> f32 {
		self.scale
	}

	/// Forgets closed window `win`'s style.
	pub fn remove(&mut self, win: Window) {
		self.styles.remove(&win);
	}

	/// The floating window `win` is attached to, if any (see [`FloatStyle::parent`]).
	pub fn parent(&self, win: Window) -> Option<Window> {
		self.styles.get(&win)?.parent
	}

	/// How `win` looks besides its cells, which is its own style, or the default one until it has one.
	pub fn style_of(&self, win: Window) -> &FloatStyle {
		self.styles.get(&win).unwrap_or(&self.default)
	}

	/// The shadow `win` casts, if any, in physical pixels.
	pub fn shadow_of(&self, win: Window) -> Option<Shadow> {
		self.sizes_of(win).shadow(self.scale)
	}

	/// Frames `layer`, external window `win`'s, as its style says, in physical pixels: its outline, in its own color
	/// or else the text color of its highlight group in `highlights`, its corners, its padding, and its background, its
	/// own or else Neovim's default one.
	pub fn decorate(&self, win: Window, highlights: &HighlightState, layer: &mut Layer) {
		let outline_color = |group: &str| highlights.resolve(highlights.group(group)).foreground;
		let frame = self.style_of(win).frame(outline_color, highlights.defaults().background);
		frame.decorate(layer, self.scale);
	}

	/// How wide external window `win`'s frame is on each side, in pixels, which is its padding and outline.
	pub fn frame_of(&self, win: Window) -> Edges<u32> {
		self.sizes_of(win).frame(self.scale)
	}

	/// What casts external window `win`'s shadow, from its cells at `rect` in pixels. It is its outer edge, which is its
	/// outline's around its padding.
	pub fn shadow_area(&self, win: Window, rect: Rect<u32>) -> Rect<u32> {
		self.sizes_of(win).shadow_area(rect, self.scale)
	}

	/// The radius of the corners of what casts external window `win`'s shadow (see [`Decorations::shadow_area`]).
	pub fn shadow_radius(&self, win: Window) -> f32 {
		self.sizes_of(win).shadow_radius(self.scale)
	}

	/// `win`'s look as a framed box, for its sizes only: its colors don't change any, so they're left black.
	fn sizes_of(&self, win: Window) -> FrameStyle {
		self.style_of(win).frame(|_| 0, 0)
	}
}
