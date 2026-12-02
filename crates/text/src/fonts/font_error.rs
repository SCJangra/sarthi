/// Why fonts couldn't be chosen.
#[derive(Debug, thiserror::Error)]
pub enum FontError {
	/// None of the named fonts is installed.
	#[error("no font found of: {0}")]
	NotFound(String),

	/// The font lacks metrics to size cells by.
	#[error("font {0} has no usable metrics")]
	NoMetrics(String),

	/// More families were named than a set takes.
	#[error("at most {max} fonts", max = super::FontSet::MAX_FAMILIES)]
	TooMany,

	/// More sets of fonts were chosen than [`crate::FontId`] can number.
	#[error("too many sets of fonts")]
	TooManySets,
}
