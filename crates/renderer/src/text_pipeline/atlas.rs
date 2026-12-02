//! The texture glyph images are packed into, so each is uploaded once and drawn from there.

use etagere::{BucketedAtlasAllocator, size2};
use rustc_hash::FxHashMap;
use text::{GlyphImage, GlyphKey};

/// The glyph images uploaded so far, packed into one texture.
pub(crate) struct Atlas {
	texture: wgpu::Texture,
	view: wgpu::TextureView,
	format: wgpu::TextureFormat,
	allocator: BucketedAtlasAllocator,

	/// Where each glyph's image is, or `None` for a glyph that draws nothing.
	entries: FxHashMap<GlyphKey, Option<Entry>>,

	/// Changes whenever the texture is replaced, so what was made with the old one is made again.
	pub generation: u32,
}

/// Where a glyph's image is in the atlas, and how it's placed against the glyph's origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
	pub x: u32,
	pub y: u32,
	pub width: u32,
	pub height: u32,

	/// Pixels from the glyph's origin to the image's left edge, and up to its top edge.
	pub left: i32,
	pub top: i32,

	/// Whether the image is in color, or a mask drawn in the text's color.
	pub color: bool,
}

/// The atlas has no room left for an image until it's cleared.
#[derive(Debug)]
pub(crate) struct Full;

impl Atlas {
	/// Side of a new atlas, in pixels, which holds a few thousand glyphs of a usual size.
	const SIZE: u32 = 1024;

	/// An empty atlas. Its texture is sRGB when `srgb`, so color glyphs, which are in sRGB, blend like the rest.
	pub fn new(device: &wgpu::Device, srgb: bool) -> Self {
		let format = if srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
		let (texture, view) = Self::texture(device, format, Self::SIZE);
		Self {
			texture,
			view,
			format,
			allocator: BucketedAtlasAllocator::new(size2(Self::SIZE as i32, Self::SIZE as i32)),
			entries: FxHashMap::default(),
			generation: 0,
		}
	}

	pub fn view(&self) -> &wgpu::TextureView {
		&self.view
	}

	/// Side of the atlas, in pixels.
	pub fn size(&self) -> u32 {
		self.texture.width()
	}

	/// Where glyph `key`'s image is, if it was inserted. `Some(None)` is a glyph that draws nothing.
	pub fn get(&self, key: &GlyphKey) -> Option<Option<Entry>> {
		self.entries.get(key).copied()
	}

	/// Uploads glyph `key`'s `image`, or remembers that it draws nothing if there's none, and returns where it is.
	///
	/// # Errors
	///
	/// Fails if there's no room left for the image.
	pub fn insert(
		&mut self,
		queue: &wgpu::Queue,
		key: &GlyphKey,
		image: Option<&GlyphImage>,
	) -> Result<Option<Entry>, Full> {
		let Some(image) = image else {
			self.entries.insert(*key, None);
			return Ok(None);
		};
		// A pixel of space around each image, so sampling never reaches a neighbour.
		let size = size2(image.width as i32 + 1, image.height as i32 + 1);
		let allocation = self.allocator.allocate(size).ok_or(Full)?;
		let (x, y) = (allocation.rectangle.min.x as u32, allocation.rectangle.min.y as u32);
		self.upload(queue, x, y, image);

		let entry = Entry {
			x,
			y,
			width: image.width,
			height: image.height,
			left: image.left,
			top: image.top,
			color: image.color,
		};
		self.entries.insert(*key, Some(entry));
		Ok(Some(entry))
	}

	/// Forgets every image, so the next frame uploads only what it draws. A full atlas doubles in size first, up to what
	/// `device` allows.
	pub fn clear(&mut self, device: &wgpu::Device) {
		let size = (self.size() * 2).min(device.limits().max_texture_dimension_2d);
		if size > self.size() {
			(self.texture, self.view) = Self::texture(device, self.format, size);
			self.generation = self.generation.wrapping_add(1);
		}
		self.allocator = BucketedAtlasAllocator::new(size2(size as i32, size as i32));
		self.entries.clear();
	}
}

impl Atlas {
	fn texture(device: &wgpu::Device, format: wgpu::TextureFormat, size: u32) -> (wgpu::Texture, wgpu::TextureView) {
		let texture = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("sarthi-glyph-atlas"),
			size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
		(texture, view)
	}

	/// Writes `image` at `x`, `y`. A mask goes in the alpha channel, which sRGB leaves linear.
	fn upload(&self, queue: &wgpu::Queue, x: u32, y: u32, image: &GlyphImage) {
		let rgba: Vec<u8>;
		let data = if image.color {
			&image.data
		} else {
			rgba = image.data.iter().flat_map(|&alpha| [255, 255, 255, alpha]).collect();
			&rgba
		};
		queue.write_texture(
			wgpu::TexelCopyTextureInfo {
				texture: &self.texture,
				mip_level: 0,
				origin: wgpu::Origin3d { x, y, z: 0 },
				aspect: wgpu::TextureAspect::All,
			},
			data,
			wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.width * 4), rows_per_image: None },
			wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
		);
	}
}
