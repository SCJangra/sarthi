//! How floating and external windows look besides their cells: their shadows, outlines, rounded corners and padding.

mod style;

pub use style::{FloatStyle, OutlineStyle};

use std::collections::HashMap;

use renderer::{Edges, Outline, Rect, Shadow};
use rpc::neovim::Window;
use smart_default::SmartDefault;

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
		let shadow = self.style_of(win).shadow?;
		let scale = self.scale;
		Some(Shadow { blur: shadow.blur * scale, offset: shadow.offset.map(|offset| offset * scale), ..shadow })
	}

	/// The outline of external window `win`, if it has one, in physical pixels. It's drawn in its own color, or else
	/// in the text color of its highlight group in `highlights`.
	pub fn outline_of(&self, win: Window, highlights: &HighlightState) -> Option<Outline> {
		let outline = self.style_of(win).outline.as_ref()?;
		let group = || highlights.resolve(highlights.group(&outline.highlight)).foreground;
		let color = outline.color.unwrap_or_else(group);
		Some(Outline { width: outline.width * self.scale, color })
	}

	/// The radius of external window `win`'s corners, in physical pixels, or 0 for square ones.
	pub fn corners_of(&self, win: Window) -> f32 {
		self.style_of(win).corners.map_or(0.0, |radius| radius * self.scale)
	}

	/// External window `win`'s padding, in whole physical pixels.
	pub fn padding_of(&self, win: Window) -> Edges<u32> {
		let padding = self.style_of(win).padding.unwrap_or_default();
		padding.map(|size| (size * self.scale).round().max(0.0) as u32)
	}

	/// How wide external window `win`'s frame is on each side, in pixels, which is its padding and outline.
	pub fn frame_of(&self, win: Window) -> Edges<u32> {
		let outline = self.outline_width(win);
		self.padding_of(win).map(|padding| padding + outline)
	}

	/// What casts external window `win`'s shadow, from its cells at `rect` in pixels. It is its outer edge, which is its
	/// outline's around its padding.
	pub fn shadow_area(&self, win: Window, rect: Rect<u32>) -> Rect<u32> {
		rect.outset(self.frame_of(win))
	}

	/// The radius of the corners of what casts external window `win`'s shadow (see [`Decorations::shadow_area`]). Its
	/// outline goes around its rounded corners, so they're rounder by its width.
	pub fn shadow_radius(&self, win: Window) -> f32 {
		let radius = self.corners_of(win);
		if radius > 0.0 { radius + self.outline_width(win) as f32 } else { 0.0 }
	}

	/// The width of external window `win`'s outline in whole physical pixels, or 0 without one.
	fn outline_width(&self, win: Window) -> u32 {
		let width = self
			.style_of(win)
			.outline
			.as_ref()
			.map_or(0.0, |outline| outline.width * self.scale);
		width.round().max(0.0) as u32
	}
}
