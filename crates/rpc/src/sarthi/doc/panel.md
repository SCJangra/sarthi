`require('sarthi').ui` holds what only Sarthi has, with no Neovim equivalent. Its panel functions take Neovim's naming:

- `panel_open(config)` opens a panel and returns its id, counted from 1 and never reused.
- `panel_set_config(panel, config)` merges `config` into what the panel was given, like `nvim_win_set_config()`. Each key
  given replaces its value, the sections `place`, `padding`, `outline`, `rounded_corners` and `shadow` merge key by key,
  and `child` replaces the whole tree.
- `panel_get_config(panel)` returns what the panel was given, without the defaults filled in.
- `panel_close(panel)` closes the panel and every window in its slots.

A failed call changes nothing.

A panel ([`PanelConfig`](#sarthi.PanelConfig)) is a box Sarthi draws, framed like an external window, that lays out
external windows in rows and columns. It holds one node, its `child`, and a row or column holds more. Each node is
tagged by its `type`:

- `{ type = 'slot', win = <window> }` holds an external window, placed by the panel instead of by its own `place`.
- `{ type = 'row' | 'column', gap?, align?, padding?, children }` lays out more nodes. It isn't drawn.

A panel is as big as what it holds. A window's size is its cells and its own frame, and Sarthi never resizes windows.
Its `padding`, `outline`, `rounded_corners` and `shadow` take a window's `sarthi` table's values, and default to the
settings' `window` sections, like a window opened with `require('sarthi').api`. The windows in its slots take none of
those settings, only their own values, since the panel draws the frame.

A rename box like VS Code's, a field over a hint, placed under the cursor. The field is entered after the panel opens.
Entered first, it would be the window the cursor is in, and the panel would be placed relative to its own slot.

```lua
local api, ui = require('sarthi').api, require('sarthi').ui
local field = api.nvim_open_win(field_buf, false, { external = true, width = 30, height = 1, sarthi = {
  padding = { enabled = true, size = { top = 3, bottom = 3, left = 4, right = 4 } },
  outline = { enabled = true, width = 1, highlight = 'SarthiInputFocus' },
  rounded_corners = { enabled = true, radius = 2 },
} })
local hint = api.nvim_open_win(hint_buf, false, { external = true, focusable = false, width = 39, height = 1, sarthi = {
  font = { size = 8.5 }, padding = { enabled = true, size = { left = 5 } },
} })
local panel = ui.panel_open({
  place = { relative = 'cursor', row = 1, col = 0, offset = { x = -8, y = 2 } },
  highlight = 'SarthiInputWidget',
  padding = { enabled = true, size = 4 },
  outline = { enabled = true, width = 1, highlight = 'SarthiInputEdge' },
  rounded_corners = { enabled = true, radius = 4 },
  shadow = { enabled = true, blur = 16, opacity = 0.9, offset = { 0, 4 } },
  child = { type = 'column', gap = 4, children = { { type = 'slot', win = field }, { type = 'slot', win = hint } } },
})
vim.api.nvim_set_current_win(field)
```
