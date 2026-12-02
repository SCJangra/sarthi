//! What an RPC client's handles share.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::{io, thread};

use flume::{Receiver, Sender, WeakSender};

use crate::client::frame::FrameReader;
use crate::{IncomingRequest, IncomingRpcMessage, Message, Request, Responder, RpcError, RpcResponse};

pub(super) struct RpcClientInner {
	/// Id of next RPC request.
	pub(super) next_req_id: AtomicU32,

	/// Whether the RPC client is running or not.
	pub(super) running: AtomicBool,

	/// Calls waiting for their response, by request id. Only the calling thread and the reader touch it, briefly,
	/// so a plain mutex is enough.
	pub(super) pending: Mutex<HashMap<u32, Sender<RpcResponse<rmpv::Value>>>>,

	/// Sends replies to the server's requests through the writer thread. Weak, so that it doesn't
	/// keep the writer running once [`super::RpcClient`] is stopped.
	pub(super) replies: WeakSender<Vec<u8>>,
}

impl RpcClientInner {
	pub(super) fn start<R, W>(
		self: Arc<Self>,
		reader: R,
		writer: W,
		request: Receiver<Vec<u8>>,
		messages: Sender<Message>,
	) -> (thread::JoinHandle<()>, thread::JoinHandle<()>)
	where
		R: io::Read + Send + Sync + 'static,
		W: io::Write + Send + Sync + 'static,
	{
		self.running.store(true, Ordering::SeqCst);

		let self_clone = self.clone();
		let write_handle = thread::spawn(move || {
			let mut writer = io::BufWriter::new(writer);

			// Runs until every sender is gone (the client was stopped or dropped) or the server can't
			// be written to anymore. Exiting drops the writer, which closes the server's input.
			while self_clone.running.load(Ordering::SeqCst) {
				let Ok(request) = request.recv() else { break };

				match Self::send_request(request, &mut writer) {
					Ok(()) => (),
					// Neovim exited, e.g. after `:qa`, while something was still on its way to it.
					Err(RpcError::FlushRequest(err)) if err.kind() == io::ErrorKind::BrokenPipe => {
						tracing::debug!("Neovim's input closed: {err}");
						break;
					},
					Err(err) => {
						tracing::error!("Failed to send request: {err}");
						break;
					},
				}
			}
		});

		// Exiting drops `messages`, which ends the stream of messages.
		let read_handle = thread::spawn(move || {
			let mut frames = FrameReader::new(reader);

			while self.running.load(Ordering::SeqCst) {
				let frame = match frames.next_frame() {
					Ok(Some(frame)) => frame,
					// E.g. Neovim exited after `:qa`.
					Ok(None) => {
						tracing::debug!("RPC stream closed");
						break;
					},
					Err(err) => {
						tracing::error!("RPC stream closed: {err}");
						break;
					},
				};

				// Each message is framed before it is parsed, so one that doesn't match our types
				// is skipped without losing our place in the stream.
				let msg = match rmp_serde::from_slice::<IncomingRpcMessage<rmpv::Value>>(frame) {
					Ok(msg) => msg,
					Err(err) => {
						self.reject(frame, &err);
						continue;
					},
				};

				if let Err(err) = self.process_msg(msg, &messages) {
					tracing::error!("Failed to process message: {err}");
				}
			}

			self.disconnect();
		});

		(read_handle, write_handle)
	}

	/// Skips a message that `err` says doesn't match our types. If it's a request, e.g. with arguments of the wrong type,
	/// it's answered with the error, since Neovim waits for an answer.
	pub(super) fn reject(&self, frame: &[u8], err: &rmp_serde::decode::Error) {
		let Ok((0, id, method, params)) = rmp_serde::from_slice::<(u8, u32, rmpv::Value, rmpv::Value)>(frame) else {
			tracing::error!("Skipping RPC message that failed to deserialize: {err}");
			return;
		};

		// Decoded again, through a value, for serde's message, e.g. "invalid type: string, expected u32", rather than
		// rmp_serde's about msgpack markers. Only mismatched requests take this way.
		let message = match rmpv::ext::from_value::<Request>(rmpv::Value::Array(vec![method, params])) {
			Err(rmpv::ext::Error::Syntax(message)) => message,
			Ok(_) => err.to_string(),
		};

		tracing::warn!("Request {id} from Neovim doesn't match: {message}");
		Responder::new(id, self.replies.clone()).respond::<()>(Err(message));
	}

	/// Marks the client as stopped once no more messages can arrive, and fails the calls waiting for a response.
	pub(super) fn disconnect(&self) {
		self.running.store(false, Ordering::SeqCst);
		self.pending().clear();
	}

	pub(super) fn pending(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Sender<RpcResponse<rmpv::Value>>>> {
		// The map stays consistent even if a thread panicked while holding the lock.
		self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
	}

	pub(super) fn send_request<W>(request: Vec<u8>, writer: &mut W) -> Result<(), RpcError>
	where
		W: io::Write,
	{
		writer.write_all(&request).map_err(RpcError::FlushRequest)?;
		writer.flush().map_err(RpcError::FlushRequest)?;

		Ok(())
	}

	pub(super) fn process_msg(
		&self,
		msg: IncomingRpcMessage<rmpv::Value>,
		messages: &Sender<Message>,
	) -> Result<(), RpcError> {
		match msg {
			// If nobody receives it, the request is dropped, which answers it with an error.
			IncomingRpcMessage::Request { id, request } => {
				let request = IncomingRequest { request, responder: Responder::new(id, self.replies.clone()) };
				messages
					.send(Message::Request(request))
					.map_err(|_| RpcError::SendNotification)?;
			},
			IncomingRpcMessage::Notification(notification) => {
				messages
					.send(Message::Notification(notification))
					.map_err(|_| RpcError::SendNotification)?;
			},
			IncomingRpcMessage::Response(response) => {
				let Some(req) = self.pending().remove(&response.id) else { return Ok(()) };
				req.send(response).map_err(|_| RpcError::SendResponse)?;
			},
		}
		Ok(())
	}
}
