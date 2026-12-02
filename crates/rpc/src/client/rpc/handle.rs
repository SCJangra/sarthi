//! A handle to send requests and notifications from any thread.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use flume::WeakSender;

use super::RpcClientInner;
use crate::{OutgoingRpcMessage, RpcError, RpcMethod, RpcRequest};

/// Calls and notifies through an [`super::RpcClient`], from any thread. Cheap to clone; it doesn't keep the connection open,
/// so holding one never keeps the server running once the client is dropped.
#[derive(Clone)]
pub struct RpcHandle {
	pub(super) inner: Arc<RpcClientInner>,
	pub(super) request: WeakSender<Vec<u8>>,
}

impl RpcHandle {
	/// Calls `M` and waits for the server's reply. Never call it from the reader thread, which delivers the reply.
	///
	/// # Errors
	///
	/// Fails if the call can't be encoded or sent, the connection closes before the server answers, the server raises
	/// an error, or the result doesn't decode as `M::Response`.
	pub fn call<M>(&self, params: M::Params) -> Result<M::Response, RpcError>
	where
		M: RpcMethod,
	{
		let id = self.inner.next_req_id.fetch_add(1, Ordering::SeqCst);
		let (sender, receiver) = flume::bounded(1);
		self.inner.pending().insert(id, sender);

		// If the connection already closed, nothing will answer or clear this call.
		if !self.inner.running.load(Ordering::SeqCst) {
			self.inner.pending().remove(&id);
			return Err(RpcError::RequestDropped);
		}

		let req = OutgoingRpcMessage::Request(RpcRequest { id, method: M::METHOD, params });
		if let Err(err) = rmp_serde::to_vec_named(&req)
			.map_err(RpcError::from)
			.and_then(|req| self.send(req))
		{
			self.inner.pending().remove(&id);
			return Err(err);
		}

		// The reader removes the call when its response arrives. The sender is dropped without a response when the
		// connection closes.
		let response = receiver.recv().map_err(|_| RpcError::RequestDropped)?;
		let response = response.result.map_err(RpcError::Response)?;

		let response: M::Response = rmpv::ext::from_value(response)?;
		Ok(response)
	}

	/// Calls `M` without waiting for a reply. The server processes it in order with other messages; Neovim reports
	/// errors from it with `nvim_error_event`.
	///
	/// # Errors
	///
	/// Fails if the notification can't be encoded, or the connection is closed.
	pub fn notify<M>(&self, params: M::Params) -> Result<(), RpcError>
	where
		M: RpcMethod,
	{
		let notification = OutgoingRpcMessage::Notification { method: M::METHOD, params };
		self.send(rmp_serde::to_vec_named(&notification)?)
	}

	/// Hands an encoded message to the writer thread, while the client is still there.
	pub(super) fn send(&self, message: Vec<u8>) -> Result<(), RpcError> {
		let request = self.request.upgrade().ok_or(RpcError::SendRequest)?;
		request.send(message).map_err(|_| RpcError::SendRequest)
	}
}
