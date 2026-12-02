//! Rectangles drawn on the GPU: cell backgrounds, decorations, the cursor, and layers' padding, outlines and shadows.

use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use text::{CellSize, LineMetrics};

use crate::utils::color::rgba;
use crate::{BarOrientation, CursorShape, Decoration, Edges, Layer, Outline, Rect, RenderCell, Shadow, Underline};

mod frame;
mod pipeline;

pub(crate) use frame::FrameQuads;
pub(crate) use pipeline::QuadPipeline;

/// A rectangle in physical pixels, with optional rounded corners and border.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Quad {
	/// Left, top, width, height.
	pub rect: [f32; 4],

	/// RGBA as the surface expects it: linear for sRGB surfaces (see [`rgba`]), not premultiplied.
	pub color: [f32; 4],
	pub border_color: [f32; 4],

	pub corner_radius: f32,
	pub border_width: f32,

	/// Draws a patterned line instead of a rectangle: kind ([`Quad::WAVE`], [`Quad::DOTS`] or [`Quad::DASHES`]; 0 for none), period and
	/// line thickness in pixels, unused; or a shadow instead ([`Quad::SHADOW`]), with its blur radius in pixels.
	pub pattern: [f32; 4],

	/// For a shadow: where it isn't drawn, under what casts it, as rectangles of the frame's holes (see
	/// [`QuadPipeline::prepare`]): the first, and how many.
	pub holes: [u32; 2],

	/// A rounded rectangle what's drawn is cut to, like a window with rounded corners: left, top, width, height in pixels;
	/// unused without a radius.
	pub clip: [f32; 4],

	/// The clip's corner radius, and unused; 0 for no clip.
	pub clip_radius: [f32; 2],
}

impl Quad {
	pub const WAVE: f32 = 1.0;
	pub const DOTS: f32 = 2.0;
	pub const DASHES: f32 = 3.0;
	pub const SHADOW: f32 = 4.0;

	/// A plain rectangle without rounded corners or border.
	pub fn fill(rect: [f32; 4], color: [f32; 4]) -> Self {
		Self {
			rect,
			color,
			border_color: [0.0; 4],
			corner_radius: 0.0,
			border_width: 0.0,
			pattern: [0.0; 4],
			holes: [0; 2],
			clip: [0.0; 4],
			clip_radius: [0.0; 2],
		}
	}

	/// `shadow` under a rectangle `rect` (left, top, width, height), for a surface of the given kind: the quad reaches as
	/// far as the shadow does. Its holes (see [`Quad::holes`]) have corners rounded by `hole_radius`.
	pub fn shadow(rect: [f32; 4], shadow: Shadow, hole_radius: f32, srgb_surface: bool) -> Self {
		// Three standard deviations of the blur, past which the shadow is gone.
		let reach = 1.5 * shadow.blur.max(0.0);
		let [left, top, width, height] = rect;
		let [x, y] = shadow.offset;
		let rect = [left + x - reach, top + y - reach, width + 2.0 * reach, height + 2.0 * reach];

		let [r, g, b, _] = rgba(shadow.color, srgb_surface);
		let color = [r, g, b, shadow.opacity.clamp(0.0, 1.0)];

		Self { pattern: [Self::SHADOW, shadow.blur.max(0.0), hole_radius.max(0.0), 0.0], ..Self::fill(rect, color) }
	}

	/// A line of `kind` across `rect`, `thickness` pixels thick, repeating every `period` pixels.
	fn patterned(rect: [f32; 4], color: [f32; 4], kind: f32, period: f32, thickness: f32) -> Self {
		Self { pattern: [kind, period, thickness, 0.0], ..Self::fill(rect, color) }
	}
}

impl Quad {
	/// Adds a quad for each run of cells in `layer` with the same background. Default backgrounds are drawn too, so a
	/// layer covers whatever is below it.
	pub fn cell_backgrounds(quads: &mut Vec<Quad>, layer: &Layer, srgb_surface: bool) {
		let (width, height) = (layer.cell.width as f32, layer.cell.height as f32);
		let (left, top) = (layer.x as f32, layer.y as f32);

		for (row, cells) in (0..).zip(layer.rows()) {
			for (col, len, color, blend) in Self::background_runs(cells) {
				let rect = [left + col as f32 * width, top + row as f32 * height, len as f32 * width, height];
				let [r, g, b, _] = rgba(color, srgb_surface);
				// What's under it shows through by `blend`, like in Neovim's own compositor, where the cell is blank.
				let opacity = 1.0 - f32::from(blend.min(100)) / 100.0;
				if opacity > 0.0 {
					quads.push(Quad::fill(rect, [r, g, b, opacity]));
				}
			}
		}
	}

	/// Adds quads for the underlines, strikethroughs and overlines in `layer`: one per line and run of neighbouring cells
	/// with the same decoration and text color. Underlines break around the text's ink where `ink` (by row) says it
	/// crosses them, given as x ranges in pixels from the row's left.
	pub fn cell_decorations<'a>(
		quads: &mut Vec<Quad>,
		layer: &Layer,
		lines: LineMetrics,
		srgb_surface: bool,
		ink: impl Fn(usize) -> &'a [Range<f32>],
	) {
		let cell = layer.cell;
		let rows = layer.rows();
		for (row, cells) in (0..).zip(rows) {
			// In surface pixels, like the quads.
			let (left, top) = (layer.x as f32, (layer.y + row * cell.height) as f32);
			let gaps: Vec<Range<f32>> = ink(row as usize).iter().map(|gap| gap.start + left..gap.end + left).collect();

			let mut col = 0;
			for run in cells.chunk_by(|a, b| (a.decoration, a.style.foreground) == (b.decoration, b.style.foreground)) {
				let rect = [left + (col * cell.width) as f32, top, (run.len() as u32 * cell.width) as f32];
				Self::decoration_quads(quads, &run[0], rect, cell, lines, &gaps, srgb_surface);
				col += run.len() as u32;
			}
		}
	}

	/// Where `underline` goes in a cell: its top and bottom, in pixels from the cell's top.
	pub fn underline_band(underline: Underline, cell: CellSize, lines: LineMetrics) -> (f32, f32) {
		let (cell_height, thickness, y) = (cell.height as f32, lines.thickness, lines.underline_top);
		match underline {
			Underline::Single | Underline::Dotted | Underline::Dashed => (y, y + thickness),
			// Two lines with a gap as thick as a line, moved up if they would leave the cell.
			Underline::Double => {
				let y = y.min(cell_height - 3.0 * thickness).max(0.0);
				(y, y + 3.0 * thickness)
			},
			// A wave around the underline, as high as the line metrics say.
			Underline::Curly => {
				let height = lines.wave_height.min(cell_height);
				let y = (y + (thickness - height) / 2.0).clamp(0.0, cell_height - height);
				(y, y + height)
			},
		}
	}

	/// Quads for the decoration of `cell`, drawn across a run of cells at `left`, `top`, `width` pixels wide. The
	/// underline breaks at `gaps`, x ranges in surface pixels.
	pub fn decoration_quads(
		quads: &mut Vec<Quad>,
		cell: &RenderCell,
		[left, top, width]: [f32; 3],
		size: CellSize,
		lines: LineMetrics,
		gaps: &[Range<f32>],
		srgb_surface: bool,
	) {
		let Decoration { underline, strikethrough, overline, underline_color } = cell.decoration;
		let (cell_width, thickness) = (size.width as f32, lines.thickness);
		let line = |y: f32, height: f32| [left, top + y, width, height];

		if let Some(underline) = underline {
			let color = rgba(underline_color, srgb_surface);
			let (y, bottom) = Self::underline_band(underline, size, lines);
			let start = quads.len();
			match underline {
				Underline::Single => quads.push(Quad::fill(line(y, thickness), color)),
				Underline::Double => {
					quads.push(Quad::fill(line(y, thickness), color));
					quads.push(Quad::fill(line(y + 2.0 * thickness, thickness), color));
				},
				// One period per cell.
				Underline::Curly => {
					quads.push(Quad::patterned(line(y, bottom - y), color, Self::WAVE, cell_width, thickness))
				},
				Underline::Dotted => {
					quads.push(Quad::patterned(line(y, thickness), color, Self::DOTS, 2.0 * thickness, thickness));
				},
				Underline::Dashed => {
					quads.push(Quad::patterned(line(y, thickness), color, Self::DASHES, 6.0 * thickness, thickness));
				},
			}
			Self::cut(quads, start, gaps);
		}

		let text_color = rgba(cell.style.foreground, srgb_surface);
		if strikethrough {
			quads.push(Quad::fill(line(lines.strikeout_top, lines.strikeout_thickness), text_color));
		}
		if overline {
			quads.push(Quad::fill(line(0.0, thickness), text_color));
		}
	}

	/// Cuts the quads from `start` on around `gaps`, sorted x ranges in surface pixels. Patterns follow the surface x, so
	/// a wave or dashes continue across a gap.
	pub fn cut(quads: &mut Vec<Quad>, start: usize, gaps: &[Range<f32>]) {
		if gaps.is_empty() {
			return;
		}
		let pieces: Vec<Quad> = quads
			.drain(start..)
			.flat_map(|quad| {
				let [left, top, width, height] = quad.rect;
				let right = left + width;
				let mut x = left;
				let mut pieces = Vec::new();
				for gap in gaps.iter().filter(|gap| gap.end > left && gap.start < right) {
					if gap.start > x {
						pieces.push(Quad { rect: [x, top, gap.start - x, height], ..quad });
					}
					x = x.max(gap.end);
				}
				if x < right {
					pieces.push(Quad { rect: [x, top, right - x, height], ..quad });
				}
				pieces
			})
			.collect();
		quads.extend(pieces);
	}

	/// Adds a quad for the cursor of `layer`, if it's a bar or an outline, `thickness` pixels thick for an outline. A block
	/// cursor is drawn as the cells under it (see `cursor_layer` in the renderer).
	pub fn cursor_quad(quads: &mut Vec<Quad>, layer: &Layer, thickness: f32, srgb_surface: bool) {
		let Some(cursor) = layer.cursor else { return };
		let cell = layer.cell;
		let (left, top) = (layer.x + cursor.col * cell.width, layer.y + cursor.row * cell.height);
		let (orientation, percentage) = match cursor.shape {
			CursorShape::Block => return,
			CursorShape::Bar { orientation, percentage } => (orientation, percentage),
			CursorShape::Outline => {
				let rect = [left, top, cursor.width * cell.width, cell.height].map(|value| value as f32);
				let color = rgba(cursor.color, srgb_surface);
				let border_width = thickness.round().max(1.0);
				quads.push(Quad { border_color: color, border_width, ..Quad::fill(rect, [0.0; 4]) });
				return;
			},
		};

		let thickness = |size: u32| (size * percentage).div_ceil(100).clamp(1, size);
		let rect = match orientation {
			BarOrientation::Vertical => [left, top, thickness(cell.width), cell.height],
			BarOrientation::Horizontal => {
				let height = thickness(cell.height);
				[left, top + cell.height - height, cursor.width * cell.width, height]
			},
		};
		quads.push(Quad::fill(rect.map(|value| value as f32), rgba(cursor.color, srgb_surface)));
	}

	/// The quads of `layer`'s padding: its background around its cells, the window's own (`padding_background`). Only the
	/// bands around the cells, one a side: under a see-through window, the color would show twice. They're cut to the
	/// layer's rounded corners.
	pub fn padding_quads(quads: &mut Vec<Quad>, layer: &Layer, srgb_surface: bool) {
		let (background, blend) = layer.padding_background;
		let [r, g, b, _] = rgba(background, srgb_surface);
		let color = [r, g, b, 1.0 - f32::from(blend.min(100)) / 100.0];

		let (outer, cells) = (layer.outer_rect(), layer.rect().to_f32());
		let padding = layer.padding.map(|padding| padding as f32);
		let bands = [
			Rect { height: padding.top, ..outer },
			Rect { y: cells.bottom(), height: padding.bottom, ..outer },
			Rect::new(outer.x, cells.y, padding.left, cells.height),
			Rect::new(cells.right(), cells.y, padding.right, cells.height),
		];

		for band in bands.into_iter().filter(|band| band.width > 0.0 && band.height > 0.0) {
			let clip = (layer.corner_radius > 0.0).then_some((outer.into(), [layer.corner_radius, 0.0]));
			let (clip, clip_radius) = clip.unwrap_or(([0.0; 4], [0.0; 2]));
			quads.push(Quad { clip, clip_radius, ..Quad::fill(band.into(), color) });
		}
	}

	/// A quad for `outline` around `rect` with corners rounded by `radius`: a border just outside it, taking none of its
	/// pixels.
	pub fn outline_quad(rect: Rect<f32>, outline: Outline, radius: f32, srgb_surface: bool) -> Quad {
		let width = outline.width.max(0.0);
		let rect = rect.outset(Edges::all(width));
		// Around rounded corners, rounded by as much more as it's wide, so it keeps its width.
		let corner_radius = if radius > 0.0 { radius + width } else { 0.0 };
		let border_color = rgba(outline.color, srgb_surface);
		Quad { border_color, border_width: width, corner_radius, ..Quad::fill(rect.into(), [0.0; 4]) }
	}

	/// The area of `rects` as rectangles that don't overlap: by bands between the rectangles' top and bottom edges, each
	/// band in runs of covered columns.
	pub fn disjoint(rects: &[Rect<u32>]) -> Vec<Rect<u32>> {
		let edges = |edges_of: fn(&Rect<u32>) -> [u32; 2]| {
			let mut edges: Vec<u32> = rects.iter().flat_map(edges_of).collect();
			edges.sort_unstable();
			edges.dedup();
			edges
		};
		let (xs, ys) = (edges(|rect| [rect.x, rect.right()]), edges(|rect| [rect.y, rect.bottom()]));
		let covers = |rect: &Rect<u32>, x: u32, y: u32| {
			(rect.x..rect.right()).contains(&x) && (rect.y..rect.bottom()).contains(&y)
		};

		let mut pieces = Vec::new();
		for band in ys.windows(2) {
			let (top, bottom) = (band[0], band[1]);
			let mut run: Option<u32> = None;
			for column in xs.windows(2) {
				let covered = rects.iter().any(|rect| covers(rect, column[0], top));
				match (covered, run) {
					(true, None) => run = Some(column[0]),
					(false, Some(left)) => {
						pieces.push(Rect::new(left, top, column[0] - left, bottom - top));
						run = None;
					},
					_ => (),
				}
			}
			if let (Some(left), Some(&right)) = (run, xs.last()) {
				pieces.push(Rect::new(left, top, right - left, bottom - top));
			}
		}
		pieces
	}

	/// Runs of neighbouring cells with the same background and blend, as (first column, length, color, blend).
	pub fn background_runs(cells: &[RenderCell]) -> impl Iterator<Item = (u32, u32, u32, u8)> {
		let same = |a: &RenderCell, b: &RenderCell| (a.background, a.blend) == (b.background, b.blend);
		cells.chunk_by(same).scan(0, |col, run| {
			let start = *col;
			*col += run.len() as u32;
			Some((start, run.len() as u32, run[0].background, run[0].blend))
		})
	}
}

#[cfg(test)]
mod tests {
	use arrayvec::ArrayString;

	use super::{Quad, QuadPipeline};
	use crate::utils::color::rgba;
	use text::{CellSize, LineMetrics};

	use crate::{BarOrientation, Cursor, CursorShape, Decoration, Layer, RenderCell, TextStyle, Underline};

	fn cells(backgrounds: &[u32]) -> Vec<RenderCell> {
		let style = TextStyle { foreground: 0xFFFFFF, bold: false, italic: false };
		backgrounds
			.iter()
			.map(|&background| RenderCell {
				text: ArrayString::from("x").unwrap(),
				style,
				background,
				blend: 0,
				decoration: Decoration::default(),
			})
			.collect()
	}

	#[test]
	fn runs_merge_equal_backgrounds() {
		let row = cells(&[1, 1, 2, 2, 2, 1]);
		assert_eq!(Quad::background_runs(&row).collect::<Vec<_>>(), [(0, 2, 1, 0), (2, 3, 2, 0), (5, 1, 1, 0)]);
	}

	#[test]
	fn runs_split_where_the_blend_changes() {
		let mut row = cells(&[1, 1, 1]);
		row[2].blend = 40;
		assert_eq!(Quad::background_runs(&row).collect::<Vec<_>>(), [(0, 2, 1, 0), (2, 1, 1, 40)]);
	}

	#[test]
	fn runs_of_a_plain_row() {
		assert_eq!(Quad::background_runs(&cells(&[7; 4])).collect::<Vec<_>>(), [(0, 4, 7, 0)]);
		assert_eq!(Quad::background_runs(&[]).count(), 0);
	}

	#[test]
	fn double_width_halves_keep_their_backgrounds() {
		let mut row = cells(&[1, 2, 2, 1]);
		row[2].text = ArrayString::new();
		assert_eq!(Quad::background_runs(&row).collect::<Vec<_>>(), [(0, 1, 1, 0), (1, 2, 2, 0), (3, 1, 1, 0)]);
	}

	/// Rectangles of a bar cursor at (row 2, col 3) of a layer placed at (row 1, col 1) of 8×19 px cells.
	fn bar_rect(orientation: BarOrientation, width: u32, percentage: u32) -> [f32; 4] {
		let shape = CursorShape::Bar { orientation, percentage };
		let cursor = Cursor { row: 2, col: 3, width, shape, color: 0xFFFFFF, text_color: 0, motion: None };
		let layer = Layer {
			id: 1,
			x: 8,
			y: 19,
			cell: CellSize { width: 8, height: 19 },
			font: text::FontId::MAIN,
			width: 10,
			height: 5,
			cells: Vec::new(),
			cursor: Some(cursor),
			scroll: None,
			shadow: None,
			outline: None,
			padding: crate::Edges::default(),
			padding_background: (0, 0),
			corner_radius: 0.0,
		};

		let mut quads = Vec::new();
		Quad::cursor_quad(&mut quads, &layer, 1.0, false);
		quads[0].rect
	}

	/// Decoration quads for a run of 3 cells with `decoration` at (row 1, col 2), with 8×19 px cells and the lines of
	/// JetBrains Mono at 14 px.
	fn decorations(decoration: Decoration) -> Vec<Quad> {
		let style = TextStyle { foreground: 0xFFFFFF, bold: false, italic: false };
		let blank = RenderCell {
			text: ArrayString::from(" ").unwrap(),
			style,
			background: 0,
			blend: 0,
			decoration: Decoration::default(),
		};

		let mut cells = vec![blank; 6];
		for cell in &mut cells[2..5] {
			cell.decoration = decoration;
		}

		let cell = CellSize { width: 8, height: 19 };
		let layer = Layer {
			id: 1,
			x: 0,
			y: 19,
			cell,
			font: text::FontId::MAIN,
			width: 6,
			height: 1,
			cells,
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: crate::Edges::default(),
			padding_background: (0, 0),
			corner_radius: 0.0,
		};

		let lines = LineMetrics {
			underline_top: 17.0,
			thickness: 1.0,
			wave_height: 4.0,
			ink_gaps: None,
			strikeout_top: 10.0,
			strikeout_thickness: 1.0,
		};

		let mut quads = Vec::new();
		Quad::cell_decorations(&mut quads, &layer, lines, false, |_| &[]);
		quads
	}

	const GREEN: u32 = 0x00FF00;

	fn underline(style: Underline) -> Decoration {
		Decoration { underline: Some(style), underline_color: GREEN, ..Decoration::default() }
	}

	#[test]
	fn padding_is_the_window_s_background() {
		// A window whose first cell is highlighted, like a search match or a menu's selected item.
		let style = TextStyle { foreground: 0xFFFFFF, bold: false, italic: false };
		let cell = |background| RenderCell {
			text: ArrayString::from(" ").unwrap(),
			style,
			background,
			blend: 0,
			decoration: Decoration::default(),
		};
		let layer = Layer {
			id: 1,
			x: 4,
			y: 4,
			cell: CellSize { width: 8, height: 19 },
			font: text::FontId::MAIN,
			width: 2,
			height: 1,
			cells: vec![cell(0xFF0000), cell(0x202020)],
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: crate::Edges::all(4),
			padding_background: (0x202020, 20),
			corner_radius: 0.0,
		};

		let mut quads = Vec::new();
		Quad::padding_quads(&mut quads, &layer, false);

		assert_eq!(quads.len(), 4);
		let [r, g, b, _] = rgba(0x202020, false);
		assert!(quads.iter().all(|quad| quad.color == [r, g, b, 0.8]), "{:?}", quads[0].color);
	}

	#[test]
	fn decoration_rects() {
		// The run starts at (2 * 8, 1 * 19) = (16, 19) and is 24 px wide.
		let single = decorations(underline(Underline::Single));
		assert_eq!(single, [Quad::fill([16.0, 36.0, 24.0, 1.0], [0.0, 1.0, 0.0, 1.0])]);

		// Moved up so both lines fit in the 19 px cell: 16 + 3 > 19 would not.
		let double: Vec<_> = decorations(underline(Underline::Double)).iter().map(|quad| quad.rect).collect();
		assert_eq!(double, [[16.0, 35.0, 24.0, 1.0], [16.0, 37.0, 24.0, 1.0]]);

		// A wave 4 px high around the underline (15.5 to 19.5), moved up to stay in the cell, one period per cell.
		let curly = decorations(underline(Underline::Curly))[0];
		assert_eq!((curly.rect, curly.pattern), ([16.0, 34.0, 24.0, 4.0], [Quad::WAVE, 8.0, 1.0, 0.0]));

		assert_eq!(decorations(underline(Underline::Dotted))[0].pattern, [Quad::DOTS, 2.0, 1.0, 0.0]);
		assert_eq!(decorations(underline(Underline::Dashed))[0].pattern, [Quad::DASHES, 6.0, 1.0, 0.0]);
	}

	#[test]
	fn strikethrough_and_overline_use_the_text_color() {
		let quads = decorations(Decoration {
			strikethrough: true,
			overline: true,
			underline_color: GREEN,
			..Decoration::default()
		});
		let white = [1.0, 1.0, 1.0, 1.0];
		assert_eq!(quads, [Quad::fill([16.0, 29.0, 24.0, 1.0], white), Quad::fill([16.0, 19.0, 24.0, 1.0], white)]);
	}

	#[test]
	fn undecorated_cells_have_no_quads() {
		assert!(decorations(Decoration::default()).is_empty());
		// An underline color alone draws nothing.
		assert!(decorations(Decoration { underline_color: GREEN, ..Decoration::default() }).is_empty());
	}

	fn rects(rects: &[[u32; 4]]) -> Vec<crate::Rect<u32>> {
		rects.iter().map(|&rect| rect.into()).collect()
	}

	#[test]
	fn shadow_areas_are_cut_into_rectangles_that_dont_overlap() {
		// Side by side, like a picker's windows: one rectangle.
		assert_eq!(Quad::disjoint(&rects(&[[0, 0, 4, 2], [4, 0, 3, 2]])), rects(&[[0, 0, 7, 2]]));

		// A window inside its border: the border's rectangle, by bands.
		assert_eq!(
			Quad::disjoint(&rects(&[[0, 0, 10, 5], [1, 1, 8, 3]])),
			rects(&[[0, 0, 10, 1], [0, 1, 10, 3], [0, 4, 10, 1]])
		);

		// A menu with a shorter window beside it.
		assert_eq!(Quad::disjoint(&rects(&[[0, 0, 4, 4], [4, 0, 3, 2]])), rects(&[[0, 0, 7, 2], [0, 2, 4, 2]]));

		// Apart.
		assert_eq!(Quad::disjoint(&rects(&[[0, 0, 2, 1], [5, 0, 2, 1]])), rects(&[[0, 0, 2, 1], [5, 0, 2, 1]]));
		assert_eq!(Quad::disjoint(&[]), Vec::new());
	}

	#[test]
	fn bar_cursor_rects() {
		// The cell starts at (4 * 8, 3 * 19) = (32, 57).
		assert_eq!(bar_rect(BarOrientation::Vertical, 1, 25), [32.0, 57.0, 2.0, 19.0]);
		// 20% of 19 px is 3.8, rounded up; the bar sits on the bottom edge and spans both halves of a wide character.
		assert_eq!(bar_rect(BarOrientation::Horizontal, 2, 20), [32.0, 72.0, 16.0, 4.0]);
		// At least 1 px, at most the whole cell.
		assert_eq!(bar_rect(BarOrientation::Vertical, 1, 0), [32.0, 57.0, 1.0, 19.0]);
		assert_eq!(bar_rect(BarOrientation::Horizontal, 1, 150), [32.0, 57.0, 8.0, 19.0]);
	}

	const SIZE: u32 = 64;

	/// Draws `quads` on black into a `SIZE`×`SIZE` texture and returns its pixels row by row, or `None` without a GPU.
	fn draw(quads: &[Quad]) -> Option<Vec<[u8; 4]>> {
		smol::block_on(async {
			let gpu = crate::test_gpu::gpu()?;
			let (device, queue) = (&gpu.device, &gpu.queue);

			let format = wgpu::TextureFormat::Rgba8Unorm;
			let extent = wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 };
			let texture = device.create_texture(&wgpu::TextureDescriptor {
				label: None,
				size: extent,
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format,
				usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
				view_formats: &[],
			});

			let mut pipeline = QuadPipeline::new(device, format);
			pipeline.prepare(device, queue, SIZE, SIZE, quads, &[]);

			let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
			let stencil = crate::stencil::Stencil::new(device, SIZE, SIZE);
			let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
			{
				let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
					label: None,
					color_attachments: &[Some(wgpu::RenderPassColorAttachment {
						view: &view,
						resolve_target: None,
						depth_slice: None,
						ops: wgpu::Operations {
							load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
							store: wgpu::StoreOp::Store,
						},
					})],
					depth_stencil_attachment: Some(stencil.attachment()),
					occlusion_query_set: None,
					timestamp_writes: None,
					multiview_mask: None,
				});
				pipeline.render(&mut pass, 0..quads.len() as u32);
			}

			let buffer = device.create_buffer(&wgpu::BufferDescriptor {
				label: None,
				size: u64::from(SIZE * SIZE * 4),
				usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
				mapped_at_creation: false,
			});
			let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIZE * 4), rows_per_image: None };
			encoder.copy_texture_to_buffer(
				texture.as_image_copy(),
				wgpu::TexelCopyBufferInfo { buffer: &buffer, layout },
				extent,
			);
			queue.submit(Some(encoder.finish()));

			buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
			device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
			let pixels = buffer.get_mapped_range(..).unwrap().as_chunks::<4>().0.to_vec();
			Some(pixels)
		})
	}

	fn pixel(pixels: &[[u8; 4]], x: u32, y: u32) -> [u8; 4] {
		pixels[(y * SIZE + x) as usize]
	}

	const BLACK: [u8; 4] = [0, 0, 0, 255];
	const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

	#[test]
	fn gpu_square_edges_are_sharp() {
		let Some(pixels) = draw(&[Quad::fill([8.0, 8.0, 16.0, 16.0], RED)]) else {
			eprintln!("skipped: no GPU adapter");
			return;
		};
		// Covers pixels 8..24 exactly, without partly covered pixels at the edges.
		for (x, y) in [(8, 8), (23, 8), (8, 23), (23, 23), (16, 16)] {
			assert_eq!(pixel(&pixels, x, y), [255, 0, 0, 255], "inside at ({x}, {y})");
		}
		for (x, y) in [(7, 8), (24, 8), (8, 7), (8, 24), (40, 40)] {
			assert_eq!(pixel(&pixels, x, y), BLACK, "outside at ({x}, {y})");
		}
	}

	#[test]
	fn gpu_adjacent_quads_leave_no_seam() {
		let quads = [Quad::fill([0.0, 0.0, 10.0, 4.0], RED), Quad::fill([10.0, 0.0, 10.0, 4.0], RED)];
		let Some(pixels) = draw(&quads) else {
			eprintln!("skipped: no GPU adapter");
			return;
		};
		assert!((0..20).all(|x| pixel(&pixels, x, 2) == [255, 0, 0, 255]));
	}

	#[test]
	fn gpu_rounded_corners_are_anti_aliased() {
		let quad = Quad { corner_radius: 12.0, ..Quad::fill([32.0, 0.0, 32.0, 32.0], [0.0, 1.0, 0.0, 1.0]) };
		let Some(pixels) = draw(&[quad]) else {
			eprintln!("skipped: no GPU adapter");
			return;
		};

		assert_eq!(pixel(&pixels, 48, 16), [0, 255, 0, 255], "center");
		assert_eq!(pixel(&pixels, 32, 0), BLACK, "outside the rounded corner");

		// Pixel (35, 3) has its center about 12.02 px from the corner circle's center, so about half covered.
		let [r, g, b, _] = pixel(&pixels, 35, 3);
		assert!((r, b) == (0, 0) && (100..156).contains(&g), "edge pixel: {g}");
	}

	#[test]
	fn gpu_dots_and_dashes() {
		let dots = Quad::patterned([0.0, 0.0, 12.0, 1.0], RED, Quad::DOTS, 2.0, 1.0);
		let dashes = Quad::patterned([0.0, 2.0, 12.0, 1.0], RED, Quad::DASHES, 6.0, 1.0);
		let Some(pixels) = draw(&[dots, dashes]) else {
			eprintln!("skipped: no GPU adapter");
			return;
		};

		let row = |y| (0..12).map(|x| pixel(&pixels, x, y)[0] > 128).collect::<Vec<_>>();
		let (on, off) = (true, false);
		assert_eq!(row(0), [on, off, on, off, on, off, on, off, on, off, on, off]);
		assert_eq!(row(2), [on, on, on, off, off, off, on, on, on, off, off, off]);
	}

	#[test]
	fn gpu_wave_swings_around_its_center() {
		// 8 px high, one period over 16 px: up in the first half, down in the second.
		let Some(pixels) = draw(&[Quad::patterned([0.0, 0.0, 16.0, 8.0], RED, Quad::WAVE, 16.0, 1.0)]) else {
			eprintln!("skipped: no GPU adapter");
			return;
		};

		let drawn_rows = |x| (0..8).filter(|&y| pixel(&pixels, x, y)[0] > 64).collect::<Vec<_>>();
		// Through the middle at the start, lowest on screen at a quarter period, highest at three quarters.
		assert!(drawn_rows(0).iter().all(|&y| (3..=5).contains(&y)), "x = 0: {:?}", drawn_rows(0));
		assert!(drawn_rows(4).iter().all(|&y| y >= 6), "x = 4: {:?}", drawn_rows(4));
		assert!(drawn_rows(12).iter().all(|&y| y <= 1), "x = 12: {:?}", drawn_rows(12));
		assert!((0..16).all(|x| !drawn_rows(x).is_empty()), "the wave has no gaps");
	}

	#[test]
	fn gpu_border() {
		let quad = Quad {
			border_color: [1.0, 1.0, 1.0, 1.0],
			border_width: 4.0,
			..Quad::fill([0.0, 32.0, 32.0, 32.0], [0.0, 0.0, 1.0, 1.0])
		};

		let Some(pixels) = draw(&[quad]) else {
			eprintln!("skipped: no GPU adapter");
			return;
		};

		assert_eq!(pixel(&pixels, 1, 33), [255, 255, 255, 255], "border");
		assert_eq!(pixel(&pixels, 3, 48), [255, 255, 255, 255], "border, inner edge");
		assert_eq!(pixel(&pixels, 4, 48), [0, 0, 255, 255], "fill, next to the border");
		assert_eq!(pixel(&pixels, 16, 48), [0, 0, 255, 255], "fill");
	}

	#[test]
	fn cut_around_gaps() {
		let line = Quad::fill([0.0, 10.0, 80.0, 1.0], [1.0; 4]);
		let mut quads = vec![line, line];
		// Only quads from index 1 on are cut; gaps may reach past the quad.
		Quad::cut(&mut quads, 1, &[-5.0..2.0, 10.0..20.0, 50.0..60.0, 79.0..90.0]);
		let pieces: Vec<_> = quads[1..].iter().map(|quad| (quad.rect[0], quad.rect[2])).collect();
		assert_eq!(pieces, [(2.0, 8.0), (20.0, 30.0), (60.0, 19.0)]);
		assert_eq!(quads[0], line);
	}
}
