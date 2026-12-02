//! A face of a font, and its bytes once they're loaded.

mod id;
mod loaded;

pub use id::FaceId;
pub(crate) use loaded::LoadedFace;

/// A face, and the weight to draw it at. For a variable face this is the weight asked for, kept within its weight axis,
/// and for any other face it is the face's own weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Face {
	pub id: FaceId,
	pub weight: u16,
}
