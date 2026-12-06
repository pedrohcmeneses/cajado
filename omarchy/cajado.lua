-- Cajado no Omarchy (04/12/2026): o launcher do Herdr-App, o mesmo do Mac.
-- Este arquivo mora com o código do Cajado (Launcher-Herdr/app/omarchy/cajado.lua) e chega a
-- ~/.config/hypr/cajado.lua por symlink (app/atualizar.sh). hyprland.lua carrega com
-- pcall(require, "hypr.cajado"): sem o arquivo, nada quebra. Para desligar: comentar a linha.

-- Hyper + ' (Caps + aspa), como no Mac. Por keycode (code:48 = tecla da aspa): no us-intl ela é
-- tecla morta e o keysym muda. Chamar de novo com a janela aberta fecha.
-- A tecla vem de "shortcut_key" em ~/.config/cajado/config.json (a engrenagem do Cajado muda e
-- recarrega o Hyprland). Códigos do xkb: aspa 48, Enter 36, [ 34, ] 35, ` 49.
local codigos = { quote = 48, return_or_enter = 36, open_bracket = 34, close_bracket = 35, grave_accent_and_tilde = 49 }
local tecla = "quote"
local f = io.open(os.getenv("HOME") .. "/.config/cajado/config.json", "r")
if f then
  local texto = f:read("*a")
  f:close()
  tecla = texto:match('"shortcut_key"%s*:%s*"([%w_]+)"') or tecla
end
o.bind("SUPER + CTRL + ALT + SHIFT + code:" .. (codigos[tecla] or 48), "Hyper: Cajado (launcher do Herdr-App)",
  os.getenv("HOME") .. "/.local/bin/cajado")

-- A janela flutua no centro, por cima de tudo e em qualquer workspace, sem borda. stay_focused
-- porque o follow_mouse tiraria o foco ao mover o mouse, e o Cajado fecha quando perde o foco.
o.window({ class = "^cajado$" }, {
  float = true,
  center = true,
  size = { 780, 520 },
  pin = true,
  stay_focused = true,
  border_size = 0,
})
