//! The error of an atlas that has no room left.

/// The atlas has no room left for an image until it's cleared.
#[derive(Debug)]
pub(crate) struct Full;
