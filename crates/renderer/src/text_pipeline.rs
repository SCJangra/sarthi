//! Text, shaped a row at a time in the layers' fonts and only again when a row changes, and drawn from a glyph atlas.

mod atlas;
mod glyph_instance;

use std::collections::HashMap;
use std::ops::Range;

use atlas::{Atlas, Full};
use glyph_instance::GlyphInstance;
use rustc_hash::FxHashMap;
use text::{Cell, CellSize, FontId, Fonts, Glyph, LineMetrics, Rasterizer, Shaper};

use crate::quad::Quad;
use crate::renderer::{Piece, PieceKind};
use crate::stencil::Stencil;
use crate::utils::color::rgba;
use crate::{Layer, RenderCell};

/// Draws the text of cell layers.
pub(crate) struct TextPipeline {
	shaper: Shaper,
	rasterizer: Rasterizer,
	atlas: Atlas,

	pipeline: wgpu::RenderPipeline,
	bind_group_layout: wgpu::BindGroupLayout,
	bind_group: wgpu::BindGroup,
	sampler: wgpu::Sampler,

	/// The surface's and the atlas's sizes, for the shader.
	sizes: wgpu::Buffer,

	/// The atlas generation `bind_group` was made with.
	bound: u32,

	/// Instance buffer, grown when a frame needs more room.
	instances: wgpu::Buffer,

	/// The instances of each piece, by its index in the frame.
	ranges: Vec<Range<u32>>,

	/// Whether colors are converted for an sRGB surface.
	srgb: bool,

	/// Shaped rows of each piece, by layer id and which part of the layer it is.
	layers: HashMap<(u64, PieceKind), Shaped>,
}

/// The rows of a piece, and the fonts they were shaped with, as the set and its generation, so they're shaped again
/// when the piece's fonts or their size change.
#[derive(Default)]
struct Shaped {
	fonts: (FontId, u32),
	rows: Vec<Row>,
}

/// One row of a cell layer: its cells as last drawn, their glyphs, and where underlines break around the text's ink,
/// as sorted x ranges in pixels from the row's left.
#[derive(Default)]
struct Row {
	cells: Vec<RenderCell>,
	glyphs: Vec<Glyph>,
	ink: Vec<Range<f32>>,
}

impl TextPipeline {
	pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
		let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/glyph.wgsl"));
		let srgb = format.is_srgb();
		let atlas = Atlas::new(device, srgb);

		let sizes = device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("sarthi-glyph-sizes"),
			size: size_of::<[f32; 4]>() as u64,
			usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});
		// Glyphs are drawn at whole pixels, the size of their images, so the nearest texel is the right one.
		let sampler = device
			.create_sampler(&wgpu::SamplerDescriptor { label: Some("sarthi-glyph-sampler"), ..Default::default() });
		let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("sarthi-glyph-bind-group-layout"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::VERTEX,
					ty: wgpu::BindingType::Buffer {
						ty: wgpu::BufferBindingType::Uniform,
						has_dynamic_offset: false,
						min_binding_size: None,
					},
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture {
						sample_type: wgpu::TextureSampleType::Float { filterable: true },
						view_dimension: wgpu::TextureViewDimension::D2,
						multisampled: false,
					},
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 2,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
					count: None,
				},
			],
		});
		let bind_group = Self::bind_group(device, &bind_group_layout, &sizes, &atlas, &sampler);

		let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
			label: Some("sarthi-glyph-pipeline-layout"),
			bind_group_layouts: &[Some(&bind_group_layout)],
			..Default::default()
		});
		let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
			label: Some("sarthi-glyph-pipeline"),
			layout: Some(&layout),
			vertex: wgpu::VertexState {
				module: &shader,
				entry_point: Some("vs_main"),
				buffers: &[Some(wgpu::VertexBufferLayout {
					array_stride: size_of::<GlyphInstance>() as u64,
					step_mode: wgpu::VertexStepMode::Instance,
					attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32],
				})],
				compilation_options: wgpu::PipelineCompilationOptions::default(),
			},
			fragment: Some(wgpu::FragmentState {
				module: &shader,
				entry_point: Some("fs_main"),
				targets: &[Some(wgpu::ColorTargetState {
					format,
					blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
					write_mask: wgpu::ColorWrites::ALL,
				})],
				compilation_options: wgpu::PipelineCompilationOptions::default(),
			}),
			primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
			// Cut to the layer's rounded corners (see `crate::stencil`).
			depth_stencil: Some(Stencil::tested()),
			multisample: wgpu::MultisampleState::default(),
			cache: None,
			multiview_mask: None,
		});

		Self {
			shaper: Shaper::new(),
			rasterizer: Rasterizer::new(),
			atlas,
			pipeline,
			bind_group_layout,
			bind_group,
			sampler,
			sizes,
			bound: 0,
			instances: Self::instance_buffer(device, 0),
			ranges: Vec::new(),
			srgb,
			layers: HashMap::new(),
		}
	}

	/// Shapes the rows of `pieces` that changed since the last frame, each in its layer's fonts, and uploads their
	/// glyphs for a surface of `width` × `height` pixels.
	pub(crate) fn prepare(
		&mut self,
		device: &wgpu::Device,
		queue: &wgpu::Queue,
		width: u32,
		height: u32,
		fonts: &mut Fonts,
		pieces: &[Piece],
	) {
		// Forget pieces that are gone, e.g. closed floating windows.
		self.layers
			.retain(|key, _| pieces.iter().any(|piece| Self::key_of(piece) == *key));
		for piece in pieces {
			let shaped = self.layers.entry(Self::key_of(piece)).or_default();
			let font = piece.layer.font;
			if shaped.fonts != (font, fonts.generation(font)) {
				*shaped = Shaped { fonts: (font, fonts.generation(font)), rows: Vec::new() };
			}
			Self::update_rows(&mut shaped.rows, &piece.layer, fonts, &mut self.shaper, &mut self.rasterizer);
		}

		// A full atlas is cleared, and grown if it can, and the frame's glyphs uploaded again.
		let instances = match self.instances(queue, fonts, pieces) {
			Ok(instances) => instances,
			Err(Full) => {
				self.atlas.clear(device);
				self.instances(queue, fonts, pieces).unwrap_or_default()
			},
		};

		if self.bound != self.atlas.generation {
			self.bind_group =
				Self::bind_group(device, &self.bind_group_layout, &self.sizes, &self.atlas, &self.sampler);
			self.bound = self.atlas.generation;
		}
		let atlas = self.atlas.size() as f32;
		queue.write_buffer(&self.sizes, 0, bytemuck::cast_slice(&[width as f32, height as f32, atlas, atlas]));

		let size = size_of_val(instances.as_slice()) as u64;
		if size > self.instances.size() {
			self.instances = Self::instance_buffer(device, size.next_power_of_two());
		}
		queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
	}

	/// Where underlines in row `row` of `piece` break around the text's ink, as of the last prepare (see
	/// [`TextPipeline::ink`]).
	pub(crate) fn ink(&self, piece: &Piece, row: usize) -> &[Range<f32>] {
		let rows = self.layers.get(&Self::key_of(piece));
		rows.and_then(|shaped| shaped.rows.get(row)).map_or(&[], |row| &row.ink)
	}

	/// Draws the text of the piece at `index` in the frame last prepared.
	pub(crate) fn render(&self, pass: &mut wgpu::RenderPass<'_>, index: usize) {
		let Some(range) = self.ranges.get(index).filter(|range| !range.is_empty()) else { return };
		pass.set_pipeline(&self.pipeline);
		pass.set_bind_group(0, &self.bind_group, &[]);
		pass.set_vertex_buffer(0, self.instances.slice(..));
		pass.draw(0..4, range.clone());
	}

	/// The glyphs of `pieces` to draw, each piece's after the last's, uploading the images the atlas doesn't have yet.
	///
	/// # Errors
	///
	/// Fails if the atlas fills up.
	fn instances(
		&mut self,
		queue: &wgpu::Queue,
		fonts: &mut Fonts,
		pieces: &[Piece],
	) -> Result<Vec<GlyphInstance>, Full> {
		let mut instances = Vec::new();
		self.ranges.clear();

		for piece in pieces {
			let start = instances.len() as u32;
			let layer = &piece.layer;
			let (left, top) = (layer.x as f32, layer.y as f32 + piece.offset);
			for (y, row) in (0..).zip(&self.layers[&Self::key_of(piece)].rows) {
				let row_top = top + (y * layer.cell.height) as f32;
				for glyph in &row.glyphs {
					let entry = match self.atlas.get(&glyph.key) {
						Some(entry) => entry,
						None => self.atlas.insert(queue, &glyph.key, self.rasterizer.image(fonts, &glyph.key))?,
					};
					let Some(entry) = entry else { continue };
					let Some(cell) = row.cells.get(glyph.col as usize) else { continue };

					let x = (left + glyph.x).round() + entry.left as f32;
					let y = (row_top + glyph.y).round() - entry.top as f32;
					let (width, height) = (entry.width as f32, entry.height as f32);

					instances.push(GlyphInstance {
						rect: [x, y, width, height],
						uv: [entry.x as f32, entry.y as f32, width, height],
						color: rgba(cell.style.foreground, self.srgb),
						kind: if entry.color { 1.0 } else { 0.0 },
					});
				}
			}
			self.ranges.push(start..instances.len() as u32);
		}
		Ok(instances)
	}
}

impl TextPipeline {
	/// Identifies the shaped rows of `piece` across frames.
	fn key_of(piece: &Piece) -> (u64, PieceKind) {
		(piece.layer.id, piece.kind)
	}

	/// Shapes the rows of `layer` whose cells changed since `rows` were shaped, in the layer's fonts. A changed row
	/// takes over the glyphs of another changed row that had the same cells, so content that only moved, e.g. after
	/// scrolling, isn't shaped again.
	fn update_rows(
		rows: &mut Vec<Row>,
		layer: &Layer,
		fonts: &mut Fonts,
		shaper: &mut Shaper,
		rasterizer: &mut Rasterizer,
	) {
		let font = layer.font;
		let (cell, lines) = (fonts.cell_size(font), fonts.line_metrics(font));
		rows.resize_with(layer.height as usize, Row::default);
		let changed: Vec<usize> = (0..rows.len())
			.zip(layer.rows())
			.filter(|&(index, cells)| rows[index].cells != cells)
			.map(|(index, _)| index)
			.collect();

		// The changed rows by their old cells. Rows often repeat (blank lines, closing braces), so the same
		// cells can have several.
		let mut moved: FxHashMap<Vec<RenderCell>, Vec<Row>> = FxHashMap::default();
		for &index in &changed {
			let mut row = std::mem::take(&mut rows[index]);
			moved.entry(std::mem::take(&mut row.cells)).or_default().push(row);
		}

		for index in changed {
			let cells = layer.rows().nth(index).unwrap_or_default();
			let row = moved.get_mut(cells).and_then(Vec::pop).unwrap_or_else(|| {
				let row: Vec<Cell<'_>> = cells
					.iter()
					.map(|cell| Cell { text: &cell.text, bold: cell.style.bold, italic: cell.style.italic })
					.collect();
				let glyphs = shaper.shape(fonts, font, &row);
				let ink = Self::ink_of(cells, &glyphs, cell, lines, fonts, rasterizer);
				Row { cells: Vec::new(), glyphs, ink }
			});
			rows[index] = Row { cells: cells.to_vec(), ..row };
		}
	}

	/// Where the ink of underlined text crosses its underline, as sorted x ranges in pixels from the row's left, widened
	/// so the underline keeps clear of the text. Underlines break there, like CSS's `text-decoration-skip-ink`, so
	/// descenders like those of g and y aren't struck through. Empty unless the line metrics turn ink gaps on.
	fn ink_of(
		cells: &[RenderCell],
		glyphs: &[Glyph],
		cell: CellSize,
		lines: LineMetrics,
		fonts: &mut Fonts,
		rasterizer: &mut Rasterizer,
	) -> Vec<Range<f32>> {
		// Off unless asked for, and without underlines there's nothing to break.
		let Some(clearance) = lines.ink_gaps else { return Vec::new() };
		if cells.iter().all(|cell| cell.decoration.underline.is_none()) {
			return Vec::new();
		}
		// Ink fainter than this is anti-aliasing at the glyph's edge, which the clearance covers.
		const INK: u8 = 64;

		let mut gaps = Vec::new();
		for glyph in glyphs {
			let Some(underline) = cells.get(glyph.col as usize).and_then(|cell| cell.decoration.underline) else {
				continue;
			};
			let (band_top, band_bottom) = Quad::underline_band(underline, cell, lines);
			let Some(image) = rasterizer.image(fonts, &glyph.key) else { continue };
			let (width, height) = (image.width as usize, image.height as usize);
			let (left, top) = (glyph.x.round() as i32 + image.left, glyph.y.round() as i32 - image.top);
			let channels = if image.color { 4 } else { 1 };

			// The image's rows inside the underline's band.
			let first = (band_top.floor() as i32 - top).clamp(0, height as i32) as usize;
			let last = (band_bottom.ceil() as i32 - top).clamp(0, height as i32) as usize;
			let inked = |x: usize| {
				(first..last).any(|y| {
					let pixel = (y * width + x) * channels;
					image.data[pixel..pixel + channels].iter().any(|&value| value >= INK)
				})
			};

			// Each run of inked columns is a gap.
			let mut x = 0;
			while x < width {
				if !inked(x) {
					x += 1;
					continue;
				}
				let start = x;
				while x < width && inked(x) {
					x += 1;
				}
				gaps.push((left + start as i32) as f32 - clearance..(left + x as i32) as f32 + clearance);
			}
		}

		// Sorted, with overlapping gaps merged.
		gaps.sort_by(|a, b| a.start.total_cmp(&b.start));
		gaps.into_iter().fold(Vec::new(), |mut merged: Vec<Range<f32>>, gap| {
			match merged.last_mut() {
				Some(last) if gap.start <= last.end => last.end = last.end.max(gap.end),
				_ => merged.push(gap),
			}
			merged
		})
	}

	fn bind_group(
		device: &wgpu::Device,
		layout: &wgpu::BindGroupLayout,
		sizes: &wgpu::Buffer,
		atlas: &Atlas,
		sampler: &wgpu::Sampler,
	) -> wgpu::BindGroup {
		device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("sarthi-glyph-bind-group"),
			layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: sizes.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(atlas.view()) },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
			],
		})
	}

	fn instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
		device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("sarthi-glyph-instances"),
			size,
			usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		})
	}
}

#[cfg(test)]
mod tests {
	use arrayvec::ArrayString;
	use text::{TextSize, UnderlineSize};

	use super::*;
	use crate::{Decoration, TextStyle, Underline};

	const PLAIN: TextStyle = TextStyle { foreground: 0xFFFFFF, bold: false, italic: false };

	fn cells(text: &[&str]) -> Vec<RenderCell> {
		text.iter()
			.map(|text| RenderCell {
				text: ArrayString::from(text).unwrap(),
				style: PLAIN,
				background: 0,
				blend: 0,
				decoration: Decoration::default(),
			})
			.collect()
	}

	/// A layer one cell wide, with one row per string.
	fn column(rows: &[&str]) -> Layer {
		Layer {
			id: 1,
			x: 0,
			y: 0,
			cell: CellSize { width: 8, height: 19 },
			font: FontId::MAIN,
			width: 1,
			height: rows.len() as u32,
			cells: cells(rows),
			cursor: None,
			scroll: None,
			shadow: None,
			outline: None,
			padding: crate::Edges::default(),
			padding_background: (0, 0),
			corner_radius: 0.0,
		}
	}

	fn update(rows: &mut Vec<Row>, layer: &Layer, fonts: &mut Fonts) {
		TextPipeline::update_rows(rows, layer, fonts, &mut Shaper::new(), &mut Rasterizer::new());
	}

	#[test]
	fn moved_rows_keep_their_glyphs() {
		let mut fonts = Fonts::new();
		let mut rows = Vec::new();
		update(&mut rows, &column(&["a", "b", "c"]), &mut fonts);
		let shaped: Vec<_> = rows.iter().map(|row| row.glyphs.as_ptr()).collect();

		// Scrolled by one row, so "b" and "c" moved up and keep their glyphs, and "d" is new.
		update(&mut rows, &column(&["b", "c", "d"]), &mut fonts);
		let texts: Vec<_> = rows.iter().map(|row| row.cells[0].text.as_str()).collect();
		assert_eq!(texts, ["b", "c", "d"]);
		assert_eq!(rows[0].glyphs.as_ptr(), shaped[1]);
		assert_eq!(rows[1].glyphs.as_ptr(), shaped[2]);
		assert_eq!(rows[2].glyphs.len(), 1);
	}

	#[test]
	fn repeated_rows_each_keep_their_glyphs() {
		let mut fonts = Fonts::new();
		let mut rows = Vec::new();
		update(&mut rows, &column(&["a", "}", "}"]), &mut fonts);
		let mut braces = vec![rows[1].glyphs.as_ptr(), rows[2].glyphs.as_ptr()];

		update(&mut rows, &column(&["}", "}", "b"]), &mut fonts);
		let mut moved = vec![rows[0].glyphs.as_ptr(), rows[1].glyphs.as_ptr()];
		braces.sort();
		moved.sort();
		assert_eq!(moved, braces);
	}

	/// A one-row layer of `text`, one character per cell, underlined in style `underline`.
	fn underlined(text: &str, underline: Underline) -> Layer {
		let decoration = Decoration { underline: Some(underline), ..Decoration::default() };
		let cells: Vec<RenderCell> = text
			.chars()
			.map(|c| RenderCell { decoration, ..cells(&[&c.to_string()])[0] })
			.collect();
		Layer { width: cells.len() as u32, height: 1, cells, ..column(&["x"]) }
	}

	#[test]
	fn underlines_break_around_descenders() {
		let mut fonts = Fonts::new();
		// Ink gaps are off unless turned on.
		let underlines = UnderlineSize { ink_gaps: Some(1.0), ..UnderlineSize::default() };
		fonts.set_size(FontId::MAIN, TextSize { underlines, ..TextSize::new(14.0) });
		let cell = fonts.cell_size(FontId::MAIN);
		let width = cell.width as f32;

		// "g" and "y" reach below the baseline, "a" and "e" don't. Each case gives the gaps' cells.
		let gaps = |fonts: &mut Fonts, text: &str, underline, lines| {
			let layer = underlined(text, underline);
			let row: Vec<Cell<'_>> = layer
				.cells
				.iter()
				.map(|cell| Cell { text: &cell.text, bold: false, italic: false })
				.collect();
			let glyphs = Shaper::new().shape(fonts, FontId::MAIN, &row);
			let ink = TextPipeline::ink_of(&layer.cells, &glyphs, cell, lines, fonts, &mut Rasterizer::new());
			ink.iter()
				.map(|gap| ((gap.start / width) as u32, ((gap.end - 1.0) / width) as u32))
				.collect::<Vec<_>>()
		};

		// An underline across the descenders, like some fonts place it, breaks at g and y only.
		let lines = LineMetrics {
			underline_top: fonts.line_metrics(FontId::MAIN).underline_top - 2.0,
			..fonts.line_metrics(FontId::MAIN)
		};
		assert_eq!(gaps(&mut fonts, "agey", Underline::Single, lines), [(1, 1), (3, 3)]);
		assert_eq!(gaps(&mut fonts, "ae", Underline::Single, lines), []);

		// The bundled font's own underline stays just below its descenders at 14 px, but an undercurl's taller wave
		// crosses them.
		let lines = fonts.line_metrics(FontId::MAIN);
		assert_eq!(gaps(&mut fonts, "agey", Underline::Single, lines), []);
		assert_eq!(gaps(&mut fonts, "agey", Underline::Curly, lines), [(1, 1), (3, 3)]);

		// Shaped rows keep their gaps, and without underlines nothing is looked at.
		let mut rows = Vec::new();
		update(&mut rows, &underlined("agey", Underline::Curly), &mut fonts);
		assert_eq!(rows[0].ink.len(), 2);
		update(&mut rows, &column(&["g"]), &mut fonts);
		assert_eq!(rows[0].ink, []);

		// Off by default.
		fonts.set_size(FontId::MAIN, TextSize::new(14.0));
		update(&mut rows, &underlined("agey", Underline::Curly), &mut fonts);
		assert_eq!(rows[0].ink, []);
	}
}
