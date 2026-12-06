-- Cajado no Omarchy (04/12/2026): o launcher do Herdr-App, o mesmo do Mac.
-- Este arquivo mora com o código do Cajado (Launcher-Herdr/app/omarchy/cajado.lua) e chega a
-- ~/.config/hypr/cajado.lua por symlink (app/atualizar.sh). hyprland.lua carrega com
-- pcall(require, "hypr.cajado"): sem o arquivo, nada quebra. Para desligar: comentar a linha.

-- Hyper + ' (Caps + aspa), como no Mac. Por keycode (code:48 = tecla da aspa): no us-intl ela é
-- tecla morta e o keysym muda. Chamar de novo com a janela aberta fecha.
o.bind("SUPER + CTRL + ALT + SHIFT + code:48", "Hyper: Cajado (launcher do Herdr-App)",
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
