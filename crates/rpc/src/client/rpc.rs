//! A msgpack-rpc client over any reader and writer, reading and writing on threads of its own.

mod handle;
mod inner;

pub use handle::RpcHandle;
use inner::RpcClientInner;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex};
use std::{io, thread};

use flume::{Receiver, Sender};

use crate::Message;

/// A general msgpack RPC client.
pub struct RpcClient {
	inner: Arc<RpcClientInner>,
	request: Sender<Vec<u8>>,

	/// Handle for the thread that reads messages from the server.
	#[allow(unused)]
	read_handle: thread::JoinHandle<()>,

	/// Handle for the thread that writes messages to the server.
	#[allow(unused)]
	write_handle: thread::JoinHandle<()>,
}

impl RpcClient {
	/// Starts reading messages from `reader` and writing them to `writer`, each on its own thread. Returns the client
	/// and what the server sends unasked (notifications and requests), which ends once the connection closes.
	pub fn start<R, W>(reader: R, writer: W) -> (Self, Receiver<Message>)
	where
		R: io::Read + Send + Sync + 'static,
		W: io::Write + Send + Sync + 'static,
	{
		let (sender, receiver) = flume::unbounded();
		let (send_message, messages) = flume::unbounded();

		let inner = Arc::new(RpcClientInner {
			next_req_id: AtomicU32::new(0),
			running: AtomicBool::new(false),
			pending: Mutex::new(HashMap::new()),
			replies: sender.downgrade(),
		});

		let (read_handle, write_handle) = inner.clone().start(reader, writer, receiver, send_message);

		(Self { inner, request: sender, read_handle, write_handle }, messages)
	}

	/// A handle that calls through this client from any thread, without keeping the connection open: once the client
	/// is dropped, its calls fail.
	pub fn handle(&self) -> RpcHandle {
		RpcHandle { inner: self.inner.clone(), request: self.request.downgrade() }
	}
}

#[cfg(test)]
mod tests {
	use std::io::{self, Read, Write};
	use std::sync::Arc;
	use std::time::Duration;

	use crate::{
		Eval, GridCursorGotoEvent, IncomingRequest, Input, Message, Notification, RedrawNotification, Register,
		Request, RpcClient, RpcError, UiAttach, UiAttachParams, UiOptions,
	};

	/// Runs `call` on another thread, so a call that never returns fails the test instead of hanging it.
	fn within_5s<T: Send + 'static>(call: impl FnOnce() -> T + Send + 'static) -> Option<T> {
		let (done, result) = flume::bounded(1);
		std::thread::spawn(move || done.send(call()));
		result.recv_timeout(Duration::from_secs(5)).ok()
	}

	/// Starts an embedded Neovim that doesn't touch the user's config, ShaDa or swap files, or returns `None` on a
	/// machine without `nvim`, where the test is skipped.
	fn spawn_nvim() -> Option<std::process::Child> {
		std::process::Command::new("nvim")
			.args(["--embed", "--clean", "-i", "NONE", "-n"])
			.stdin(std::process::Stdio::piped())
			.stdout(std::process::Stdio::piped())
			.spawn()
			.inspect_err(|error| eprintln!("skipped: no nvim ({error})"))
			.ok()
	}

	#[test]
	fn call() {
		let Some(mut nvim) = spawn_nvim() else { return };

		let stdin = nvim.stdin.take().unwrap();
		let stdout = nvim.stdout.take().unwrap();

		let (client, _messages) = RpcClient::start(stdout, stdin);

		let response = client.handle().call::<Eval>(["1 + 1".into()]).unwrap();

		assert_eq!(response, rmpv::Value::from(2));

		nvim.kill().unwrap();
		nvim.wait().unwrap();
	}

	#[test]
	fn notify() {
		let Some(mut nvim) = spawn_nvim() else { return };

		let stdin = nvim.stdin.take().unwrap();
		let stdout = nvim.stdout.take().unwrap();
		let (client, _messages) = RpcClient::start(stdout, stdin);

		// With --embed, Neovim finishes starting up, and only then handles typed keys, once a UI attaches.
		let attach = UiAttachParams { width: 20, height: 5, options: UiOptions::all() };
		client.handle().call::<UiAttach>(attach).unwrap();

		client.handle().notify::<Input>(["ihello<lt>x<Esc>".into()]).unwrap();

		// nvim_input only queues the keys, and Neovim types them when its event loop gets to it.
		let typed = rmpv::Value::from("hello<x");
		let deadline = std::time::Instant::now() + Duration::from_secs(5);
		let mut line = rmpv::Value::Nil;
		while line != typed && std::time::Instant::now() < deadline {
			line = client.handle().call::<Eval>(["getline(1)".into()]).unwrap();
		}

		assert_eq!(line, typed);

		nvim.kill().unwrap();
		nvim.wait().unwrap();
	}

	#[test]
	fn answer_unhandled_request_with_an_error() {
		let Some(mut nvim) = spawn_nvim() else { return };

		let stdin = nvim.stdin.take().unwrap();
		let stdout = nvim.stdout.take().unwrap();

		let client = Arc::new(RpcClient::start(stdout, stdin).0);

		// While evaluating this, Neovim sends us a request on our channel (1) and blocks until we reply. Nobody
		// receives it here, so it's dropped, which answers it with an error.
		let caller = client.handle();
		let response = within_5s(move || caller.call::<Eval>(["rpcrequest(1, 'unknown')".into()]))
			.expect("Neovim is blocked on our reply");

		let err = response.unwrap_err();
		assert!(err.to_string().contains("not handled"), "unexpected error: {err}");

		nvim.kill().unwrap();
		nvim.wait().unwrap();
	}

	#[test]
	fn answer_request() {
		let Some(mut nvim) = spawn_nvim() else { return };

		let stdin = nvim.stdin.take().unwrap();
		let stdout = nvim.stdout.take().unwrap();
		let (client, messages) = RpcClient::start(stdout, stdin);

		// Neovim blocks in rpcrequest() until we answer, and our answer is what it evaluates to.
		let caller = client.handle();
		let call = std::thread::spawn(move || caller.call::<Eval>(["rpcrequest(1, 'get_clipboard', '*')".into()]));

		let message = messages.recv_timeout(Duration::from_secs(5));
		let Ok(Message::Request(IncomingRequest { request: Request::GetClipboard(args), responder })) = message else {
			panic!("expected a get_clipboard request: {message:?}")
		};
		assert_eq!(args.register, Register::Primary);
		responder.respond(Ok("pasted"));

		assert_eq!(call.join().unwrap().unwrap(), rmpv::Value::from("pasted"));

		nvim.kill().unwrap();
		nvim.wait().unwrap();
	}

	#[test]
	fn answer_mismatched_arguments_with_the_error() {
		let Some(mut nvim) = spawn_nvim() else { return };

		let stdin = nvim.stdin.take().unwrap();
		let stdout = nvim.stdout.take().unwrap();
		let (client, messages) = RpcClient::start(stdout, stdin);

		// The register is a number: the request can't be decoded, so the client answers it, and the app never sees it.
		let caller = client.handle();
		let response = within_5s(move || caller.call::<Eval>(["rpcrequest(1, 'get_clipboard', 3)".into()]))
			.expect("Neovim is blocked on our reply");

		let err = response.unwrap_err();
		let err = err.to_string();
		assert!(err.contains("invalid type: integer `3`, expected a string"), "unexpected error: {err}");
		assert!(messages.try_recv().is_err());

		nvim.kill().unwrap();
		nvim.wait().unwrap();
	}

	#[test]
	fn call_nvim_ui_attach() {
		let Some(mut nvim) = spawn_nvim() else { return };

		let stdin = nvim.stdin.take().unwrap();
		let stdout = nvim.stdout.take().unwrap();

		let (client, _messages) = RpcClient::start(stdout, stdin);

		let params = UiAttachParams { width: 10, height: 10, options: UiOptions::all() };
		let response = client.handle().call::<UiAttach>(params).unwrap();

		assert_eq!(response, rmpv::Value::Nil);

		nvim.kill().unwrap();
		nvim.wait().unwrap();
	}

	/// Writer that answers the first request by writing `reply` into the client's input pipe.
	struct Responder {
		pipe: io::PipeWriter,
		reply: Option<Vec<u8>>,
	}

	impl Write for Responder {
		fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
			if let Some(reply) = self.reply.take() {
				self.pipe.write_all(&reply)?;
			}
			Ok(buf.len())
		}

		fn flush(&mut self) -> io::Result<()> {
			Ok(())
		}
	}

	/// A message that doesn't match our types is skipped on its own: the messages after it are still
	/// delivered and nothing else is reported in its place.
	#[test]
	fn deliver_messages_after_one_that_fails_to_deserialize() {
		// [2, "redraw", [["grid_line", ["x", 0, 0, [["a"]], false]]]]: the grid id must be an integer.
		let bad_notification = [
			&[0x93, 0x02, 0xA6][..],
			b"redraw",
			&[0x91, 0x92, 0xA9],
			b"grid_line",
			&[0x95, 0xA1, b'x', 0x00, 0x00, 0x91, 0x91, 0xA1, b'a', 0xC2],
		]
		.concat();

		// [2, "redraw", [["grid_cursor_goto", [1, 2, 3]]]].
		let notification =
			[&[0x93, 0x02, 0xA6][..], b"redraw", &[0x91, 0x92, 0xB0], b"grid_cursor_goto", &[0x93, 0x01, 0x02, 0x03]]
				.concat();

		// [1, 0, nil, 2]: response to the first request.
		let response = [0x94, 0x01, 0x00, 0xC0, 0x02];

		let (reader, pipe) = io::pipe().unwrap();
		let reply = [&bad_notification[..], &notification, &response].concat();
		let (client, messages) = RpcClient::start(reader, Responder { pipe, reply: Some(reply) });

		let caller = client.handle();
		let response =
			within_5s(move || caller.call::<Eval>(["1 + 1".into()])).expect("response after bad message was lost");

		assert_eq!(response.unwrap(), rmpv::Value::from(2));

		let expected = Notification::Redraw(vec![RedrawNotification::GridCursorGoto(vec![GridCursorGotoEvent {
			grid: crate::Grid(1),
			row: 2,
			col: 3,
		}])]);
		let Ok(Message::Notification(notification)) = messages.try_recv() else { panic!("expected a notification") };
		assert_eq!(notification, expected);
		assert!(messages.try_recv().is_err());
	}

	#[test]
	fn writer_exits_when_client_is_dropped() {
		// Keep the client's input open, so only the writer side can end.
		let (reader, _input) = io::pipe().unwrap();
		let (mut output, writer) = io::pipe().unwrap();

		drop(RpcClient::start(reader, writer));

		// The writer thread drops its end of the pipe when it exits, which ends this read.
		let (done, finished) = flume::bounded(1);
		std::thread::spawn(move || {
			let _ = output.read_to_end(&mut Vec::new());
			let _ = done.send(());
		});

		assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok(), "writer thread is still running");
	}

	/// Writer that closes the client's input pipe as soon as the first request is written.
	struct CloseOnWrite(Option<io::PipeWriter>);

	impl Write for CloseOnWrite {
		fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
			self.0.take();
			Ok(buf.len())
		}

		fn flush(&mut self) -> io::Result<()> {
			Ok(())
		}
	}

	#[test]
	fn fail_pending_call_when_connection_closes() {
		let (reader, pipe) = io::pipe().unwrap();
		let (client, messages) = RpcClient::start(reader, CloseOnWrite(Some(pipe)));

		let response = within_5s(move || client.handle().call::<Eval>(["1 + 1".into()]))
			.expect("pending call hung after disconnect");

		assert!(matches!(response, Err(RpcError::RequestDropped)), "unexpected response: {response:?}");
		assert!(matches!(messages.recv_timeout(Duration::from_secs(5)), Err(flume::RecvTimeoutError::Disconnected)));
	}
}
