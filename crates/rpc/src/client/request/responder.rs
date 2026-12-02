//! Answers a request from Neovim.

use flume::WeakSender;
use serde::Serialize;

use crate::OutgoingRpcMessage;

/// Answers a request. Neovim waits until it's answered, so a responder dropped without answering answers with an
/// error.
#[derive(Debug)]
pub struct Responder {
	pub(super) id: u32,

	/// Sends the response through the client's writer, while the client still runs.
	pub(super) replies: WeakSender<Vec<u8>>,
	pub(super) answered: bool,
}

impl Responder {
	pub(crate) fn new(id: u32, replies: WeakSender<Vec<u8>>) -> Self {
		Self { id, replies, answered: false }
	}

	/// Answers with `result`, or with an error carrying the message.
	pub fn respond<T: Serialize>(mut self, result: Result<T, String>) {
		self.answered = true;
		let id = self.id;
		let response = result.and_then(|result| {
			rmp_serde::to_vec_named(&OutgoingRpcMessage::Response { id, result })
				.map_err(|err| format!("Couldn't encode the response: {err}"))
		});
		self.send(response.unwrap_or_else(|message| Responder::error_response(id, message)));
	}

	pub(super) fn send(&self, response: Vec<u8>) {
		if let Some(replies) = self.replies.upgrade() {
			let _ = replies.send(response);
		}
	}
}

impl Drop for Responder {
	fn drop(&mut self) {
		if !self.answered {
			tracing::warn!("Request {} from Neovim not answered", self.id);
			self.send(Responder::error_response(self.id, String::from("not handled")));
		}
	}
}

impl Responder {
	pub(super) fn error_response(id: u32, message: String) -> Vec<u8> {
		rmp_serde::to_vec_named(&OutgoingRpcMessage::<()>::ErrorResponse { id, message })
			.expect("an id and a string always encode")
	}
}
