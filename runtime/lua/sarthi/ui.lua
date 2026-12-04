local rpc = require('sarthi.rpc')

local ui = {}

---Opens a panel, a box Sarthi draws, framed like an external window, that lays out external windows in a column or a
---row. Returns its id, counted from 1 and never reused. A mistake in `config` is an error, and nothing is opened.
---@param config table The panel's config (`PanelConfig`), with `place`, `direction`, `gap`, `align`, `children`, `highlight`, `blend`, `padding`, `outline`, `rounded_corners` and `shadow`.
---@return integer
function ui.panel_open(config)
  return (rpc.request('panel_open', config))
end

---Merges `config` into what panel `panel` was given, like `vim.api.nvim_win_set_config()`. Each key given replaces its
---value, the sections `place`, `padding`, `outline`, `rounded_corners` and `shadow` merge key by key, and `children`
---replaces the whole tree. A window taken out of its slot stays open where it was.
---@param panel integer The panel.
---@param config table What to merge into its config.
function ui.panel_set_config(panel, config)
  return (rpc.request('panel_set_config', panel, config))
end

---What panel `panel` was given, merged, without the defaults filled in.
---@param panel integer The panel.
---@return table
function ui.panel_get_config(panel)
  return (rpc.request('panel_get_config', panel))
end

---Closes panel `panel` and every window in its slots.
---@param panel integer The panel.
function ui.panel_close(panel)
  return (rpc.request('panel_close', panel))
end

-- So Sarthi gets the colors of the panels' highlight groups again.
vim.api.nvim_create_autocmd('ColorScheme', {
  group = vim.api.nvim_create_augroup('sarthi.ui', {}),
  callback = function()
    rpc.notify('colorscheme_changed')
  end,
})

return ui
