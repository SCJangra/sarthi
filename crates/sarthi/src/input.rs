//! Keyboard, mouse and input method input for Neovim. Keys are written in Neovim's key notation
//! (`:help key-notation`) for `nvim_input`, and mouse events are sent like the TUI sends them.

mod mouse;

use editor::{Editor, Pointer};
use mouse::Mouse;
use rpc::neovim::InputMouseParams;
use text::CellSize;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey};

/// Turns winit's key presses, mouse events and input method text into Neovim's input, with the modifier keys held.
#[derive(Debug)]
pub struct Input {
	mouse: Mouse,
	modifiers: ModifiersState,
}

impl Input {
	/// Input with no modifiers held, whose touchpad scrolls `touchpad_scroll` lines per row of finger movement.
	pub fn new(touchpad_scroll: f64) -> Self {
		Self { mouse: Mouse::new(touchpad_scroll), modifiers: ModifiersState::empty() }
	}

	pub fn set_modifiers(&mut self, modifiers: ModifiersState) {
		self.modifiers = modifiers;
	}

	pub fn set_touchpad_scroll(&mut self, touchpad_scroll: f64) {
		self.mouse.set_touchpad_scroll(touchpad_scroll);
	}

	/// The keys a key press types in Neovim, or `None` for a release or a key without notation.
	pub fn keys(&self, event: &KeyEvent) -> Option<String> {
		if event.state != ElementState::Pressed {
			return None;
		}
		Self::neovim_keys(&event.logical_key, event.text.as_deref(), event.location, self.modifiers)
	}

	/// The mouse event the pointer moving to `position` sends, if any.
	pub fn moved(&mut self, position: PhysicalPosition<f64>, editor: &Editor) -> Option<InputMouseParams> {
		self.mouse.moved(position, editor, self.modifiers)
	}

	/// Forgets where the pointer was, once it left the window.
	pub fn left(&mut self) {
		self.mouse.left();
	}

	/// The mouse event a button press or release sends, if any.
	pub fn button(&mut self, button: MouseButton, state: ElementState, editor: &Editor) -> Option<InputMouseParams> {
		self.mouse.button(button, state, editor, self.modifiers)
	}

	/// The mouse events a wheel or touchpad turn sends, with cells of `cell` size.
	pub fn wheel(&mut self, delta: MouseScrollDelta, editor: &Editor, cell: CellSize) -> Vec<InputMouseParams> {
		self.mouse.wheel(delta, editor, cell, self.modifiers)
	}

	/// The pointer to show where the mouse is, if it's over the window.
	pub fn pointer(&self, editor: &Editor) -> Option<Pointer> {
		self.mouse.pointer(editor)
	}
}

impl Input {
	/// Text an input method committed, for `nvim_input`: typed as it is, but for `<`, which would start a key's name.
	pub fn committed_text(text: &str) -> String {
		text.replace('<', "<lt>")
	}

	/// Translates a key press into Neovim's key notation (`:help key-notation`) for `nvim_input`, or `None` for keys
	/// without one, e.g. a modifier on its own, or a dead key, whose character arrives with the next key press.
	///
	/// `key` and `text` are winit's `logical_key` and `text`, which ignore Ctrl: Ctrl+a arrives as "a" with Ctrl held.
	pub fn neovim_keys(
		key: &Key,
		text: Option<&str>,
		location: KeyLocation,
		modifiers: ModifiersState,
	) -> Option<String> {
		if let Some(name) = Self::special_key(key, text, location) {
			return Some(Self::notation(name, true, modifiers));
		}

		let text = text.or(match key {
			Key::Character(character) => Some(character.as_str()),
			_ => None,
		})?;

		// Keys Neovim has names for are handled above; any other control character has no notation.
		if text.chars().any(char::is_control) {
			return None;
		}
		Some(Self::notation(text, false, modifiers))
	}

	/// Writes `key` with its modifiers. Shift is only written for special keys and for Ctrl with a letter: otherwise the
	/// shifted character says it already (`A`, `$`), and Neovim reads e.g. `<M-S-a>` as `<M-A>`.
	fn notation(key: &str, special: bool, modifiers: ModifiersState) -> String {
		let letter = key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic();
		// Neovim always uses uppercase for shifted letters, which winit doesn't always report.
		let key = if modifiers.shift_key() && letter { key.to_ascii_uppercase() } else { key.to_owned() };

		let mut prefix = String::new();
		if modifiers.shift_key() && (special || (modifiers.control_key() && letter)) {
			prefix.push_str("S-");
		}
		if modifiers.control_key() {
			prefix.push_str("C-");
		}
		if modifiers.alt_key() {
			prefix.push_str("M-");
		}
		if modifiers.super_key() {
			prefix.push_str("D-");
		}

		match (prefix.is_empty() && !special, key.as_str()) {
			// A literal "<" would start a key name.
			(true, _) => key.replace('<', "<lt>"),
			(false, "<") => format!("<{prefix}lt>"),
			(false, _) => format!("<{prefix}{key}>"),
		}
	}

	/// Neovim's name for keys that aren't typed as text.
	fn special_key(key: &Key, text: Option<&str>, location: KeyLocation) -> Option<&'static str> {
		if location == KeyLocation::Numpad
			&& let Some(name) = Self::keypad_key(key)
		{
			return Some(name);
		}

		let Key::Named(key) = key else { return None };
		let name = match key {
			NamedKey::Enter => "CR",
			NamedKey::Escape => "Esc",
			NamedKey::Backspace => "BS",
			NamedKey::Delete => "Del",
			NamedKey::Tab => "Tab",
			// Space can finish a dead key, producing its character instead.
			NamedKey::Space if matches!(text, None | Some(" ")) => "Space",
			NamedKey::ArrowUp => "Up",
			NamedKey::ArrowDown => "Down",
			NamedKey::ArrowLeft => "Left",
			NamedKey::ArrowRight => "Right",
			NamedKey::Home => "Home",
			NamedKey::End => "End",
			NamedKey::PageUp => "PageUp",
			NamedKey::PageDown => "PageDown",
			NamedKey::Insert => "Insert",
			NamedKey::Help => "Help",
			NamedKey::Undo => "Undo",
			NamedKey::Find => "Find",
			NamedKey::Select => "Select",
			_ => return Self::function_key(key),
		};
		Some(name)
	}

	/// Keypad keys: digits and operators with NumLock on, navigation keys with it off.
	fn keypad_key(key: &Key) -> Option<&'static str> {
		let name = match key {
			Key::Character(character) => match character.as_str() {
				"0" => "k0",
				"1" => "k1",
				"2" => "k2",
				"3" => "k3",
				"4" => "k4",
				"5" => "k5",
				"6" => "k6",
				"7" => "k7",
				"8" => "k8",
				"9" => "k9",
				"+" => "kPlus",
				"-" => "kMinus",
				"*" => "kMultiply",
				"/" => "kDivide",
				"." => "kPoint",
				"," => "kComma",
				"=" => "kEqual",
				_ => return None,
			},
			Key::Named(key) => match key {
				NamedKey::Enter => "kEnter",
				NamedKey::Home => "kHome",
				NamedKey::End => "kEnd",
				NamedKey::PageUp => "kPageUp",
				NamedKey::PageDown => "kPageDown",
				NamedKey::ArrowUp => "kUp",
				NamedKey::ArrowDown => "kDown",
				NamedKey::ArrowLeft => "kLeft",
				NamedKey::ArrowRight => "kRight",
				NamedKey::Insert => "kInsert",
				NamedKey::Delete => "kDel",
				// The middle key (5) with NumLock off.
				NamedKey::Clear => "kOrigin",
				_ => return None,
			},
			_ => return None,
		};
		Some(name)
	}

	/// F1 to F35, all that winit reports.
	fn function_key(key: &NamedKey) -> Option<&'static str> {
		match key {
			NamedKey::F1 => Some("F1"),
			NamedKey::F2 => Some("F2"),
			NamedKey::F3 => Some("F3"),
			NamedKey::F4 => Some("F4"),
			NamedKey::F5 => Some("F5"),
			NamedKey::F6 => Some("F6"),
			NamedKey::F7 => Some("F7"),
			NamedKey::F8 => Some("F8"),
			NamedKey::F9 => Some("F9"),
			NamedKey::F10 => Some("F10"),
			NamedKey::F11 => Some("F11"),
			NamedKey::F12 => Some("F12"),
			NamedKey::F13 => Some("F13"),
			NamedKey::F14 => Some("F14"),
			NamedKey::F15 => Some("F15"),
			NamedKey::F16 => Some("F16"),
			NamedKey::F17 => Some("F17"),
			NamedKey::F18 => Some("F18"),
			NamedKey::F19 => Some("F19"),
			NamedKey::F20 => Some("F20"),
			NamedKey::F21 => Some("F21"),
			NamedKey::F22 => Some("F22"),
			NamedKey::F23 => Some("F23"),
			NamedKey::F24 => Some("F24"),
			NamedKey::F25 => Some("F25"),
			NamedKey::F26 => Some("F26"),
			NamedKey::F27 => Some("F27"),
			NamedKey::F28 => Some("F28"),
			NamedKey::F29 => Some("F29"),
			NamedKey::F30 => Some("F30"),
			NamedKey::F31 => Some("F31"),
			NamedKey::F32 => Some("F32"),
			NamedKey::F33 => Some("F33"),
			NamedKey::F34 => Some("F34"),
			NamedKey::F35 => Some("F35"),
			_ => None,
		}
	}
}

#[cfg(test)]
mod tests {
	use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey};

	use super::Input;

	const NONE: ModifiersState = ModifiersState::empty();
	const SHIFT: ModifiersState = ModifiersState::SHIFT;
	const CTRL: ModifiersState = ModifiersState::CONTROL;
	const ALT: ModifiersState = ModifiersState::ALT;
	const SUPER: ModifiersState = ModifiersState::SUPER;

	/// A key that types `text`, like winit reports it.
	fn text(text: &str, modifiers: ModifiersState) -> Option<String> {
		Input::neovim_keys(&Key::Character(text.into()), Some(text), KeyLocation::Standard, modifiers)
	}

	fn named(key: NamedKey, text: Option<&str>, modifiers: ModifiersState) -> Option<String> {
		Input::neovim_keys(&Key::Named(key), text, KeyLocation::Standard, modifiers)
	}

	fn keypad(key: Key, text: Option<&str>, modifiers: ModifiersState) -> Option<String> {
		Input::neovim_keys(&key, text, KeyLocation::Numpad, modifiers)
	}

	#[test]
	fn plain_text() {
		assert_eq!(text("a", NONE).as_deref(), Some("a"));
		assert_eq!(text("é", NONE).as_deref(), Some("é"));
		assert_eq!(text("漢", NONE).as_deref(), Some("漢"));
	}

	#[test]
	fn shifted_text_is_just_the_character() {
		assert_eq!(text("A", SHIFT).as_deref(), Some("A"));
		assert_eq!(text("$", SHIFT).as_deref(), Some("$"));
		// winit may report a shifted letter in lowercase.
		assert_eq!(text("a", SHIFT).as_deref(), Some("A"));
	}

	#[test]
	fn less_than_is_escaped() {
		assert_eq!(text("<", SHIFT).as_deref(), Some("<lt>"));
		assert_eq!(text("<", CTRL).as_deref(), Some("<C-lt>"));
	}

	#[test]
	fn modifiers_with_text() {
		assert_eq!(text("a", CTRL).as_deref(), Some("<C-a>"));
		assert_eq!(text("A", CTRL | SHIFT).as_deref(), Some("<S-C-A>"));
		assert_eq!(text("a", CTRL | SHIFT).as_deref(), Some("<S-C-A>"));
		assert_eq!(text("a", ALT).as_deref(), Some("<M-a>"));
		assert_eq!(text("A", ALT | SHIFT).as_deref(), Some("<M-A>"));
		assert_eq!(text("$", ALT | SHIFT).as_deref(), Some("<M-$>"));
		assert_eq!(text("1", CTRL).as_deref(), Some("<C-1>"));
		assert_eq!(text("s", SUPER).as_deref(), Some("<D-s>"));
		assert_eq!(text("x", CTRL | ALT | SUPER).as_deref(), Some("<C-M-D-x>"));
	}

	#[test]
	fn special_keys() {
		assert_eq!(named(NamedKey::Enter, Some("\r"), NONE).as_deref(), Some("<CR>"));
		assert_eq!(named(NamedKey::Escape, Some("\u{1b}"), NONE).as_deref(), Some("<Esc>"));
		assert_eq!(named(NamedKey::Backspace, Some("\u{8}"), NONE).as_deref(), Some("<BS>"));
		assert_eq!(named(NamedKey::Delete, Some("\u{7f}"), NONE).as_deref(), Some("<Del>"));
		assert_eq!(named(NamedKey::Tab, Some("\t"), NONE).as_deref(), Some("<Tab>"));
		assert_eq!(named(NamedKey::ArrowLeft, None, NONE).as_deref(), Some("<Left>"));
		assert_eq!(named(NamedKey::PageDown, None, NONE).as_deref(), Some("<PageDown>"));
		assert_eq!(named(NamedKey::F1, None, NONE).as_deref(), Some("<F1>"));
		assert_eq!(named(NamedKey::F35, None, NONE).as_deref(), Some("<F35>"));
	}

	#[test]
	fn special_keys_always_include_shift() {
		assert_eq!(named(NamedKey::Tab, Some("\t"), SHIFT).as_deref(), Some("<S-Tab>"));
		assert_eq!(named(NamedKey::F1, None, SHIFT).as_deref(), Some("<S-F1>"));
		assert_eq!(named(NamedKey::ArrowUp, None, CTRL | SHIFT).as_deref(), Some("<S-C-Up>"));
		assert_eq!(named(NamedKey::Enter, Some("\r"), ALT).as_deref(), Some("<M-CR>"));
	}

	#[test]
	fn space() {
		assert_eq!(named(NamedKey::Space, Some(" "), NONE).as_deref(), Some("<Space>"));
		assert_eq!(named(NamedKey::Space, Some(" "), CTRL).as_deref(), Some("<C-Space>"));
		assert_eq!(named(NamedKey::Space, Some(" "), SHIFT).as_deref(), Some("<S-Space>"));
		// Space after a dead key types the dead key's character.
		assert_eq!(named(NamedKey::Space, Some("´"), NONE).as_deref(), Some("´"));
	}

	#[test]
	fn keypad_with_numlock() {
		assert_eq!(keypad(Key::Character("7".into()), Some("7"), NONE).as_deref(), Some("<k7>"));
		assert_eq!(keypad(Key::Character("+".into()), Some("+"), NONE).as_deref(), Some("<kPlus>"));
		assert_eq!(keypad(Key::Character(".".into()), Some("."), NONE).as_deref(), Some("<kPoint>"));
		assert_eq!(keypad(Key::Named(NamedKey::Enter), Some("\r"), NONE).as_deref(), Some("<kEnter>"));
		assert_eq!(keypad(Key::Character("1".into()), Some("1"), CTRL).as_deref(), Some("<C-k1>"));
	}

	#[test]
	fn keypad_without_numlock() {
		assert_eq!(keypad(Key::Named(NamedKey::Home), None, NONE).as_deref(), Some("<kHome>"));
		assert_eq!(keypad(Key::Named(NamedKey::ArrowUp), None, NONE).as_deref(), Some("<kUp>"));
		assert_eq!(keypad(Key::Named(NamedKey::Clear), None, NONE).as_deref(), Some("<kOrigin>"));
		assert_eq!(keypad(Key::Named(NamedKey::Delete), None, NONE).as_deref(), Some("<kDel>"));
	}

	#[test]
	fn keys_without_notation() {
		assert_eq!(named(NamedKey::Shift, None, SHIFT), None);
		assert_eq!(named(NamedKey::Control, None, CTRL), None);
		assert_eq!(Input::neovim_keys(&Key::Dead(Some('´')), None, KeyLocation::Standard, NONE), None);
		assert_eq!(named(NamedKey::CapsLock, None, NONE), None);
		assert_eq!(text("\u{1}", NONE), None);
	}

	#[test]
	fn committed_text_is_typed_as_it_is() {
		assert_eq!(Input::committed_text("日本語"), "日本語");
		assert_eq!(Input::committed_text("<C-a>"), "<lt>C-a>");
	}
}
