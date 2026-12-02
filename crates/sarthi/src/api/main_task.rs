//! Work for the main thread, from a request answered on the API's thread pool.

use std::fmt;

use crate::app::App;

/// Work only the main thread can do, which owns the window, the editor, the fonts and the settings.
pub struct MainTask(pub(super) Box<dyn FnOnce(&mut App) + Send>);

impl MainTask {
	/// Does the work, on the main thread.
	pub fn run(self, app: &mut App) {
		(self.0)(app);
	}
}

impl fmt::Debug for MainTask {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str("MainTask")
	}
}
