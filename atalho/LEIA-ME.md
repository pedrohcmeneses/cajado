# Atalho do Cajado

## Manutenção (Mac e Omarchy)

O código é um só. Depois de qualquer mudança, no Mac: `app/atualizar.sh`. Ele testa e compila no
Mac, copia o código para o Omarchy (`~/Projetos/Launcher-Herdr/app`), compila lá e liga
`~/.local/bin/cajado` nos dois. `--so-mac` ou `--so-omarchy` fazem só um lado.

- Mac: atalho no Karabiner (`atalho/instalar.sh`, Hyper+').
- Omarchy: atalho e janela flutuante em `omarchy/cajado.lua`, ligado em `~/.config/hypr/cajado.lua`
  e carregado por `pcall(require, "hypr.cajado")` no `hyprland.lua` (Hyper+', tecla 48).
- Lá não há hibernação (o `herdr-app-hibernar` é do Mac): o grupo fica vazio e as ações de
  hibernar somem sozinhas. Os atalhos aparecem como "ctrl K" em vez de "⌘K".

O Cajado abre e fecha pelo mesmo atalho: chamado com a janela aberta, ele fecha a aberta.

## Opções verificadas (04/12/2026)

- **Hyper+' (instalada)**: Caps Lock + aspa, ao lado do ;. Livre no mapa Hyper, na fileira
  do meio, e segue a regra do Lan Mouse (no Omarchy a tecla vai para lá). Com o RustDesk
  em primeiro plano no Mac, a regra também se cala e a tecla segue para o Omarchy, onde o
  Hyprland abre o Cajado de lá (sem isso, o Mac abria o Cajado dele). Instalar:
  `atalho/instalar.sh` (compila, põe `cajado` em `~/.local/bin`, faz backup do
  `karabiner.json` e cria a regra).
- **Hyper+; não serve**: o Vorssaint usa para abrir e fechar a ilha (atalho do próprio app,
  invisível para o Karabiner). `\` é do Dimble.
- **Outras teclas Hyper livres**: Enter, `[`, `]`, `` ` ``. Por exemplo,
  `atalho/instalar.sh --tecla return_or_enter`.
- **Hyper+H**: seria a letra natural para "Herdr", mas hoje abre o Ghostty. Só vale a pena
  se você não usar mais esse atalho.
- **Raycast**: `raycast-cajado.sh` é um Script Command; adicione esta pasta em Raycast →
  Extensions → Script Commands e dê a ele o atalho que quiser (⌥Espaço já é do Raycast).
- Já ocupados: todas as letras, os números, `,` `.` `/` `;` `\` `-` `=` e Espaço.

Para tirar o atalho: `atalho/instalar.sh --remover`. Depois de instalar, o mapa
`~/.claude/atalhos-map.html` (Hyper+K) pode ganhar a linha do Cajado e, se você quiser, o
Omarchy pode receber o equivalente em `mapa_hyper`.
