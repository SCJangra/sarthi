//! What the event loop gets besides winit's own events.

use rpc::neovim::Notification;

use crate::api::MainTask;

#[derive(Debug)]
pub enum AppEvent {
	/// A notification from Neovim.
	Nvim(Notification),

	/// Work for the main thread, from a request answered on the API's thread pool.
	Main(MainTask),

	/// The connection to Neovim closed, e.g. after `:q`.
	NvimExited,
}
