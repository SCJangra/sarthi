//! The shape of a msgpack value, which says how long it is.

use std::io;

use rmp::Marker;

/// How a msgpack value continues after its marker byte.
pub(super) enum Shape {
	/// `n` more bytes of data.
	Data(usize),

	/// `n` nested values.
	Items(u64),

	/// A big-endian length of `len_size` bytes, followed by `len + extra` bytes of data.
	SizedData { len_size: usize, extra: usize },

	/// A big-endian length of `len_size` bytes, followed by `len * per_len` nested values.
	SizedItems { len_size: usize, per_len: u64 },
}

impl Shape {
	/// Returns the length of the msgpack value at the start of `bytes`, or `None` if `bytes` ends
	/// before the value does.
	pub(super) fn frame_len(bytes: &[u8]) -> io::Result<Option<usize>> {
		let mut pos = 0;

		// Values still to skip. Arrays and maps add their elements to it.
		let mut remaining: u64 = 1;

		while remaining > 0 {
			remaining -= 1;

			let Some(&marker) = bytes.get(pos) else { return Ok(None) };
			pos += 1;

			let shape = match Marker::from_u8(marker) {
				Marker::FixPos(_) | Marker::FixNeg(_) | Marker::Null | Marker::True | Marker::False => Shape::Data(0),
				Marker::U8 | Marker::I8 => Shape::Data(1),
				Marker::U16 | Marker::I16 => Shape::Data(2),
				Marker::U32 | Marker::I32 | Marker::F32 => Shape::Data(4),
				Marker::U64 | Marker::I64 | Marker::F64 => Shape::Data(8),
				Marker::FixStr(len) => Shape::Data(usize::from(len)),
				Marker::Str8 | Marker::Bin8 => Shape::SizedData { len_size: 1, extra: 0 },
				Marker::Str16 | Marker::Bin16 => Shape::SizedData { len_size: 2, extra: 0 },
				Marker::Str32 | Marker::Bin32 => Shape::SizedData { len_size: 4, extra: 0 },
				Marker::FixArray(len) => Shape::Items(u64::from(len)),
				Marker::Array16 => Shape::SizedItems { len_size: 2, per_len: 1 },
				Marker::Array32 => Shape::SizedItems { len_size: 4, per_len: 1 },
				Marker::FixMap(len) => Shape::Items(2 * u64::from(len)),
				Marker::Map16 => Shape::SizedItems { len_size: 2, per_len: 2 },
				Marker::Map32 => Shape::SizedItems { len_size: 4, per_len: 2 },
				// Extension values carry a one byte type before their data.
				Marker::FixExt1 => Shape::Data(1 + 1),
				Marker::FixExt2 => Shape::Data(1 + 2),
				Marker::FixExt4 => Shape::Data(1 + 4),
				Marker::FixExt8 => Shape::Data(1 + 8),
				Marker::FixExt16 => Shape::Data(1 + 16),
				Marker::Ext8 => Shape::SizedData { len_size: 1, extra: 1 },
				Marker::Ext16 => Shape::SizedData { len_size: 2, extra: 1 },
				Marker::Ext32 => Shape::SizedData { len_size: 4, extra: 1 },
				Marker::Reserved => {
					return Err(io::Error::new(io::ErrorKind::InvalidData, "reserved msgpack marker 0xc1"));
				},
			};

			match shape {
				Shape::Data(len) => pos += len,
				Shape::Items(len) => remaining += len,
				Shape::SizedData { len_size, extra } => {
					let Some(len) = Self::read_len(bytes, pos, len_size) else { return Ok(None) };
					pos += len_size + len + extra;
				},
				Shape::SizedItems { len_size, per_len } => {
					let Some(len) = Self::read_len(bytes, pos, len_size) else { return Ok(None) };
					pos += len_size;
					remaining += len as u64 * per_len;
				},
			}
		}

		Ok((pos <= bytes.len()).then_some(pos))
	}

	/// Reads the big-endian length field of `size` bytes at `pos`.
	pub(super) fn read_len(bytes: &[u8], pos: usize, size: usize) -> Option<usize> {
		let len = bytes.get(pos..pos + size)?;
		Some(len.iter().fold(0, |len, &byte| (len << 8) | usize::from(byte)))
	}
}
