#!/usr/bin/env bash
# Instala o atalho do Cajado. Opções verificadas em 04/12/2026 (ver LEIA-ME.md):
#   Hyper+' (Caps Lock + aspa) é a usada: livre. Hyper+; NÃO: o Vorssaint registra ela sozinho
#   (notchShortcut ...:41), fora do Karabiner.
#
# Uso:  atalho/instalar.sh            compila, põe `cajado` em ~/.local/bin e cria Hyper+'
#       atalho/instalar.sh --tecla open_bracket  outra tecla (return_or_enter,
#                                             close_bracket, grave_accent_and_tilde)
#       atalho/instalar.sh --remover  tira a regra (o binário fica)
set -euo pipefail
APP="$(cd "$(dirname "$0")/.." && pwd)"
KJ="${CAJADO_KARABINER:-$HOME/.config/karabiner/karabiner.json}"  # override só para teste
TECLA="quote"
REMOVER=""
while [ $# -gt 0 ]; do
  case "$1" in
    --tecla) TECLA="$2"; shift ;;
    --remover) REMOVER=1 ;;
  esac
  shift
done
DESC_PREFIXO="Hyper+ → Cajado"

cp -p "$KJ" "$KJ.bak-cajado-$(date +%Y%m%d-%H%M%S)"

if [ -n "$REMOVER" ]; then
  /usr/bin/python3 - "$KJ" <<'PY'
import json, sys
p = sys.argv[1]; d = json.load(open(p))
for prof in d["profiles"]:
    rules = prof.get("complex_modifications", {}).get("rules", [])
    prof.setdefault("complex_modifications", {})["rules"] = [r for r in rules if "→ Cajado" not in r.get("description", "")]
json.dump(d, open(p, "w"), indent=4, ensure_ascii=False)
print("regra do Cajado removida")
PY
  exit 0
fi

if [ -z "${CAJADO_SO_REGRA:-}" ]; then
  echo "compilando…"
  (cd "$APP" && cargo build --release -q)
  mkdir -p "$HOME/.local/bin"
  ln -sf "$APP/target/release/cajado" "$HOME/.local/bin/cajado"
  echo "cajado em ~/.local/bin/cajado"
fi

/usr/bin/python3 - "$KJ" "$TECLA" "$HOME/.local/bin/cajado" <<'PY'
import json, sys
p, tecla, binario = sys.argv[1:]
nomes = {"semicolon": ";", "quote": "'", "return_or_enter": "Enter", "open_bracket": "[",
         "close_bracket": "]", "backslash": "\\", "grave_accent_and_tilde": "`"}
d = json.load(open(p))
prof = next(x for x in d["profiles"] if x.get("selected"))
rules = prof.setdefault("complex_modifications", {}).setdefault("rules", [])
hyper = ["control", "option", "command", "shift"]
for r in rules:
    for m in r.get("manipulators", []):
        f = m.get("from", {})
        if f.get("key_code") == tecla and sorted(f.get("modifiers", {}).get("mandatory", [])) == sorted(hyper) and "→ Cajado" not in r.get("description", ""):
            sys.exit(f"Hyper+{nomes.get(tecla, tecla)} já é usado por: {r['description']}. Escolha outra com --tecla.")
rules[:] = [r for r in rules if "→ Cajado" not in r.get("description", "")]
rules.insert(0, {
    "description": f"Hyper+{nomes.get(tecla, tecla)} → Cajado (launcher do Herdr-APP: abre e fecha)",
    "manipulators": [{
        "type": "basic",
        "from": {"key_code": tecla, "modifiers": {"mandatory": hyper}},
        "to": [{"shell_command": binario}],
        # Controlando outro computador (variável lan_mouse_remoto do Lan Mouse, ou RustDesk em
        # primeiro plano), a tecla segue para lá em vez de abrir o Cajado do Mac. Sem Lan Mouse
        # nem RustDesk, as duas condições são sempre verdadeiras e não mudam nada.
        "conditions": [
            {"type": "variable_unless", "name": "lan_mouse_remoto", "value": 1},
            {"type": "frontmost_application_unless", "bundle_identifiers": ["^com\\.carriez\\.rustdesk$"]},
        ],
    }],
})
json.dump(d, open(p, "w"), indent=4, ensure_ascii=False)
print(f"atalho Hyper+{nomes.get(tecla, tecla)} criado (o Karabiner recarrega sozinho)")
PY

[ -n "${CAJADO_KARABINER:-}" ] && exit 0
GUARD="$HOME/Projetos/Mac-limpeza/scripts/lan-mouse/karabiner-hyper-guard.py"
[ -f "$GUARD" ] && /usr/bin/python3 "$GUARD" --check || true
