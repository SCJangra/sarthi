use fontdb::{ID, Weight};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Face {
	pub id: ID,
	/// The weight to draw the face at.
	pub weight: Weight,
}
