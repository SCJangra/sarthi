use rpc::neovim::Window;
use ui::Panel;

use crate::screen::Place;

/// A panel on the screen: where it goes, and what it lays out, its windows as leaves, and how it looks.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlacedPanel {
	/// Where its outer box goes, a cursor-relative place already made relative to the editor.
	pub place: Place,
	/// Its layout and look.
	pub panel: Panel<Window>,
}
