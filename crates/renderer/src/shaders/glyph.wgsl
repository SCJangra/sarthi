// Glyphs, each a rectangle of the screen showing a rectangle of the glyph atlas. A mask glyph is drawn in its color,
// with the atlas's alpha as coverage, and a color glyph, like an emoji, in the atlas's own colors.

struct Sizes {
	// Surface width and height, then atlas width and height, in pixels.
	surface: vec2<f32>,
	atlas: vec2<f32>,
};

@group(0) @binding(0) var<uniform> sizes: Sizes;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct Instance {
	// Left, top, width and height on the surface, in pixels.
	@location(0) rect: vec4<f32>,
	// Left, top, width and height in the atlas, in pixels.
	@location(1) uv: vec4<f32>,
	@location(2) color: vec4<f32>,
	// 1 for a color glyph, 0 for a mask.
	@location(3) kind: f32,
};

struct VertexOutput {
	@builtin(position) position: vec4<f32>,
	@location(0) uv: vec2<f32>,
	@location(1) color: vec4<f32>,
	@location(2) kind: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
	let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
	let pixel = instance.rect.xy + corner * instance.rect.zw;
	var out: VertexOutput;
	out.position = vec4<f32>(pixel.x / sizes.surface.x * 2.0 - 1.0, 1.0 - pixel.y / sizes.surface.y * 2.0, 0.0, 1.0);
	out.uv = (instance.uv.xy + corner * instance.uv.zw) / sizes.atlas;
	out.color = instance.color;
	out.kind = instance.kind;
	return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
	let texel = textureSample(atlas, atlas_sampler, in.uv);
	if in.kind > 0.5 {
		return vec4<f32>(texel.rgb * texel.a, texel.a);
	}
	let alpha = texel.a * in.color.a;
	return vec4<f32>(in.color.rgb * alpha, alpha);
}
