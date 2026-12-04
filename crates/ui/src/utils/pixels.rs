/// `logical` pixels at `scale` physical pixels per logical one, rounded to whole physical pixels, and 0 if negative.
/// Each length is rounded once, so equal lengths stay equal.
pub fn whole_pixels(logical: f32, scale: f32) -> u32 {
	(logical * scale).round().max(0.0) as u32
}
