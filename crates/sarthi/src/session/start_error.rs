//! Why Neovim didn't start, and the screen that shows it. The window opens anyway and shows why in an external window
//! sarthi gives its content itself, with the same events Neovim would send, so it's drawn, placed and framed like
//! Neovim's.

use std::ffi::OsString;
use std::fmt;

use editor::Editor;
use rpc::neovim::{
	CellText, DefaultColorsSetEvent, Grid, GridCell, GridLineEvent, GridResizeEvent, HlAttrDefineEvent, HlAttrs, HlId,
	RedrawNotification, WinExternalPosEvent, Window,
};
use rpc::sarthi::{FloatWindow, Settings, WindowOptions, WindowVariable};

use super::Session;
use crate::utils::settings;

/// Why Neovim didn't start.
#[derive(Debug, PartialEq)]
pub enum StartError {
	NotFound {
		nvim: OsString,
	},
	/// Older than [`Session::MINIMUM`], with its version if it could tell.
	TooOld {
		nvim: OsString,
		version: Option<String>,
	},
	Failed {
		nvim: OsString,
		error: String,
	},
}

impl StartError {
	// Neovim's default dark colors (`:help default-colors`), what it looks like before a config loads.
	const NORMAL_FG: u32 = 0xE0E2EA;
	const NORMAL_BG: u32 = 0x14161B;
	const FLOAT_BG: u32 = 0x07080D;
	const ERROR_FG: u32 = 0xFFC0B9;
	const COMMENT_FG: u32 = 0x9B9EA4;

	/// The grid and window of the error, which no Neovim uses.
	const GRID: Grid = Grid(2);
	const WIN: Window = Window(1000);

	/// The highlights the message is drawn with.
	const ERROR: HlId = HlId(1);
	const NORMAL: HlId = HlId(2);
	const COMMENT: HlId = HlId(3);

	/// A heading, and what happened and what to do.
	pub fn text(&self) -> (String, String) {
		let (major, minor) = Session::MINIMUM;
		let hint = "or start Sarthi with --nvim /path/to/nvim.";
		match self {
			Self::NotFound { nvim } => (
				String::from("Sarthi couldn't find Neovim"),
				format!("`{}` wasn't found. Install Neovim {major}.{minor} or newer, {hint}", nvim.display()),
			),
			Self::TooOld { nvim, version } => (
				format!("Sarthi needs Neovim {major}.{minor} or newer"),
				format!(
					"`{}` is {}. Update Neovim, {hint}",
					nvim.display(),
					version.as_deref().unwrap_or("older than 0.9")
				),
			),
			Self::Failed { nvim, error } => {
				(String::from("Sarthi couldn't start Neovim"), format!("`{}`: {error}", nvim.display()))
			},
		}
	}

	/// Shows the error in `editor` on a `width` × `height` cell screen, centered, in an external window framed like
	/// Neovim's floats.
	pub fn show(&self, editor: &mut Editor, width: u32, height: u32) {
		let (heading, body) = self.text();
		let text_width = width.saturating_sub(8).clamp(20, 64) as usize;
		let mut lines = vec![(heading, Self::ERROR), (String::new(), Self::NORMAL)];
		lines.extend(Self::wrap(&body, text_width).into_iter().map(|line| (line, Self::NORMAL)));
		lines.extend([(String::new(), Self::NORMAL), (String::from("Press Enter, Esc or q to close"), Self::COMMENT)]);
		let grid_width = lines.iter().map(|(line, _)| line.chars().count()).max().unwrap_or(0) as u32;

		let attrs = |foreground, bold| HlAttrs {
			foreground: Some(foreground),
			background: Some(Self::FLOAT_BG),
			bold,
			..HlAttrs::default()
		};
		let define = |id, rgb_attr| HlAttrDefineEvent { id, rgb_attr, cterm_attr: HlAttrs::default(), info: vec![] };
		let rows = lines.iter().enumerate().map(|(row, (line, hl_id))| {
			let mut cells: Vec<GridCell> = line
				.chars()
				.map(|c| GridCell { text: Self::cell(&c.to_string()), hl_id: Some(*hl_id), repeat: None })
				.collect();
			// The rest of the row in its background too.
			let rest = grid_width.saturating_sub(cells.len() as u32);
			if rest > 0 {
				cells.push(GridCell { text: Self::cell(" "), hl_id: Some(*hl_id), repeat: Some(rest) });
			}
			GridLineEvent { grid: Self::GRID, row: row as u32, col_start: 0, cells, wrap: false }
		});
		let mut events = vec![
			RedrawNotification::DefaultColorsSet(vec![DefaultColorsSetEvent {
				rgb_fg: Self::NORMAL_FG,
				rgb_bg: Self::NORMAL_BG,
				rgb_sp: Self::ERROR_FG,
				cterm_fg: 0,
				cterm_bg: 0,
			}]),
			RedrawNotification::HlAttrDefine(vec![
				define(Self::ERROR, attrs(Self::ERROR_FG, true)),
				define(Self::NORMAL, attrs(Self::NORMAL_FG, false)),
				define(Self::COMMENT, attrs(Self::COMMENT_FG, false)),
			]),
			RedrawNotification::GridResize(vec![
				GridResizeEvent { grid: Grid::GLOBAL, width, height },
				GridResizeEvent { grid: Self::GRID, width: grid_width, height: lines.len() as u32 },
			]),
		];
		events.extend(rows.map(|row| RedrawNotification::GridLine(vec![row])));
		events.extend([
			RedrawNotification::WinExternalPos(vec![WinExternalPosEvent { grid: Self::GRID, win: Self::WIN }]),
			// No cursor, as Neovim hides it while busy.
			RedrawNotification::BusyStart,
			RedrawNotification::Flush,
		]);
		editor.apply(events);

		// Like any window opened with `require('sarthi').api`, with the default settings, so nothing of its own.
		let window = FloatWindow {
			win: Self::WIN,
			filetype: String::new(),
			sarthi: WindowVariable::default(),
			winblend: 0,
			outline_color: None,
			background: Some(Self::FLOAT_BG),
			parent: None,
		};
		let managed = WindowOptions { managed: Some(true), ..WindowOptions::default() };
		editor.set_float_style(Self::WIN, settings::float_style(&Settings::default(), &window, &managed));
	}
}

impl StartError {
	fn cell(text: &str) -> CellText {
		CellText::from(text).unwrap_or_default()
	}

	/// `text` in lines of at most `width` characters, broken between words.
	fn wrap(text: &str, width: usize) -> Vec<String> {
		let mut lines = Vec::new();
		let mut line = String::new();

		for word in text.split_whitespace() {
			if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
				lines.push(std::mem::take(&mut line));
			}
			if !line.is_empty() {
				line.push(' ');
			}
			line.push_str(word);
		}

		if !line.is_empty() {
			lines.push(line);
		}
		lines
	}
}

impl fmt::Display for StartError {
	fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
		let (heading, body) = self.text();
		write!(formatter, "{heading}: {body}")
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn too_old() {
		let error = StartError::TooOld { nvim: "nvim".into(), version: Some(String::from("0.10.2")) };
		assert_eq!(
			error.to_string(),
			"Sarthi needs Neovim 0.12 or newer: `nvim` is 0.10.2. Update Neovim, or start Sarthi with --nvim /path/to/nvim."
		);
	}

	#[test]
	fn wrapping() {
		assert_eq!(StartError::wrap("one two three four", 9), ["one two", "three", "four"]);
		assert_eq!(StartError::wrap("", 9), Vec::<String>::new());
	}

	#[test]
	fn shown_in_an_external_window() {
		let mut editor = Editor::default();
		let error = StartError::NotFound { nvim: "nvim".into() };
		error.show(&mut editor, 80, 24);
		let redraw = editor.refresh().expect("drawn");

		// The screen, and the error's window over it.
		assert_eq!(redraw.layers.len(), 2);
		let screen = &redraw.layers[0];
		assert!(screen.cursor.is_none());
		assert_eq!(redraw.background, 0x14161B);
	}
}
