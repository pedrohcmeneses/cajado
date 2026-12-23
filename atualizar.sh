#!/usr/bin/env bash
# Atualiza o Cajado com um comando só:
#   1. Este computador: testa, compila e liga ~/.local/bin/cajado ao binário novo.
#   2. Opcional, uma segunda máquina Linux com Hyprland (no meu caso, o Omarchy): copia o código
#      por ssh (sem target/), compila lá, liga ~/.local/bin/cajado e ~/.config/hypr/cajado.lua
#      (atalho e janela flutuante), instala omarchy/cajado.desktop (lista e busca de apps) e confere. Ela vem de "ssh_host" em
#      ~/.config/cajado/config.json (ou da variável CAJADO_SSH_HOST); sem isso, fica só o passo 1.
# O código é um só; o que muda por sistema fica em `cfg!(target_os)` no Rust e em
# omarchy/cajado.lua (Hyprland) e atalho/instalar.sh (Karabiner, Mac).
#
# Uso: ./atualizar.sh [--so-local | --so-remoto]   (--so-mac e --so-omarchy também valem)
set -uo pipefail
APP="$(cd "$(dirname "$0")" && pwd)"
CFG="${CAJADO_CONFIG:-${XDG_CONFIG_HOME:-$HOME/.config}/cajado/config.json}"
HOST="${CAJADO_SSH_HOST:-${CAJADO_OMARCHY:-}}"
if [ -z "$HOST" ] && [ -f "$CFG" ] && command -v jq >/dev/null; then
  HOST="$(jq -r '.ssh_host // empty' "$CFG" 2>/dev/null)"
fi
DEST="Projetos/Launcher-Herdr/app"
MAC=1; OMARCHY="$HOST"
case "${1:-}" in
  --so-mac|--so-local) OMARCHY="" ;;
  --so-omarchy|--so-remoto) MAC="" ;;
esac
falhou=0

if [ -n "$MAC" ]; then
  echo "== Este computador"
  if (cd "$APP" && cargo test --release -q >/dev/null 2>&1 && cargo build --release -q 2>/dev/null); then
    mkdir -p "$HOME/.local/bin"
    ln -sf "$APP/target/release/cajado" "$HOME/.local/bin/cajado"
    echo "   compilado e ligado em ~/.local/bin/cajado"
    "$HOME/.local/bin/cajado" --check 2>&1 | sed -n '1,2p' | sed 's/^/   /'
  else
    echo "   FALHOU: rode 'cargo test --release' em $APP para ver o erro"; falhou=1
  fi
fi

if [ -n "$OMARCHY" ]; then
  echo "== Segunda máquina ($HOST)"
  if ! ssh -o ConnectTimeout=6 -o BatchMode=yes "$HOST" true 2>/dev/null; then
    echo "   FALHOU: $HOST não respondeu por ssh (máquina desligada ou fora da rede?)"; falhou=1
  else
    if ! { ssh "$HOST" "mkdir -p ~/$DEST" && rsync -a --delete --exclude target --exclude shots --exclude '*.png' "$APP/" "$HOST:$DEST/"; }; then
      echo "   FALHOU: o código não foi copiado"; exit 1
    fi
    ssh "$HOST" "bash -s" <<EOF
set -e
cd ~/$DEST
# O binário antigo continua lá quando a compilação falha: quem diz se deu certo é o cargo.
if ! saida=\$(cargo build --release -q 2>&1 </dev/null); then
  echo "\$saida" | grep -E '^error' -A5 || echo "\$saida" | tail -5
  echo '   FALHOU: não compilou; segue valendo o binário antigo'; exit 1
fi
mkdir -p ~/.local/bin ~/.config/hypr
ln -sf ~/$DEST/target/release/cajado ~/.local/bin/cajado
ln -sf ~/$DEST/omarchy/cajado.lua ~/.config/hypr/cajado.lua
# Entrada na lista e na busca de apps (o launcher só mostra o que tem .desktop).
mkdir -p ~/.local/share/applications
sed "s|@HOME@|\$HOME|" ~/$DEST/omarchy/cajado.desktop > ~/.local/share/applications/cajado.desktop
command -v update-desktop-database >/dev/null && update-desktop-database ~/.local/share/applications 2>/dev/null || true
grep -q 'hypr.cajado' ~/.config/hypr/hyprland.lua || echo '   ATENÇÃO: falta pcall(require, "hypr.cajado") no fim do hyprland.lua'
echo '   compilado e ligado (binário, atalho do Hyprland e entrada na lista de apps)'
~/.local/bin/cajado --check 2>&1 | sed -n '1,2p' | sed 's/^/   /'
EOF
    [ $? -eq 0 ] || falhou=1
  fi
fi

[ "$falhou" -eq 0 ] && echo "pronto$([ -n "$MAC" ] && [ -n "$OMARCHY" ] && echo ": os dois estão na mesma versão")" || { echo "terminou com falhas"; exit 1; }
