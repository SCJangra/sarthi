use rpc::neovim::Window;
use ui::Panel;

use crate::screen::Place;

/// A panel on the screen, with where it goes, what it lays out, and how it looks. Its leaves are windows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlacedPanel {
	/// Where its outer box goes, a cursor-relative place already made relative to the editor.
	pub place: Place,
	/// Its layout and look.
	pub panel: Panel<Window>,
}
