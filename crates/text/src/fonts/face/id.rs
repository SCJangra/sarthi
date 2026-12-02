//! A face's id among the faces sarthi knows of.

use fontdb::ID;

/// Identifies a face among all the faces [`Fonts`](crate::Fonts) knows of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FaceId(pub(crate) ID);
