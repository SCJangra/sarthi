local rpc = require('sarthi.rpc')

local sarthi = {}

-- Neovim's window functions that take a window config, with a `sarthi` table in it.
sarthi.api = require('sarthi.api')

-- What only Sarthi has, with no Neovim equivalent.
sarthi.ui = require('sarthi.ui')

---Sets Sarthi's settings: those given, and the defaults of the rest, in place of what an earlier call gave. Applies at
---once, so it can be called again later, e.g. from a keymap. A mistake is an error at the call.
---@param settings? sarthi.Settings The settings (Settings); left out, all the defaults.
function sarthi.setup(settings)
  return (rpc.request('setup', settings))
end

---The settings in effect: those given to `setup()`, and the defaults of the rest, e.g. to place a window past another's
---padding when it has the user's. A copy: changing it changes nothing.
---@return sarthi.Settings
function sarthi.settings()
  return (rpc.request('get_settings'))
end

---Sets the font size, in points (4 to 96), by setting `:h` in `guifont`. Window fonts with a size of their own keep it.
---@param points number Size in points.
function sarthi.set_font_size(points)
  return (rpc.request('set_font_size', points))
end

---Get current font size set in `guifont`.
---@return number
function sarthi.get_font_size()
  return (rpc.request('get_font_size'))
end

---Makes the font `delta` points bigger, or smaller if negative, by setting `:h` in `guifont`, and each window font with
---a size of its own (`sarthi.font.size`) too. Sizes stay within 4 to 96 points.
---@param delta number Points to add, or to take away if negative.
function sarthi.change_font_size(delta)
  return (rpc.request('change_font_size', delta))
end

return sarthi
