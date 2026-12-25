#!/usr/bin/env bash
# Teste de ponta a ponta do launcher contra o Herdr-app real, num space de teste próprio.
# Nada das sessões existentes é tocado: o space é criado em segundo plano (focus false),
# todas as ações miram só nele, e no fim ele é fechado (e a hibernada de teste esquecida).
#
# Uso: tests/e2e.sh   (a partir de app/, depois de `cargo build --release`)
set -uo pipefail
# Os rótulos que o teste procura estão em português, em qualquer sistema.
export CAJADO_LANG=pt
cd "$(dirname "$0")/.."
L="${CAJADO_BIN:-$PWD/target/release/cajado}"
PASTA="$(cd .. && pwd)"
NOME="teste-launcher-$(date +%H%M%S)"
STATE="$HOME/.local/state/herdr-app-hibernacao/hibernadas.json"
TO=gtimeout; command -v $TO >/dev/null || TO=timeout
ok=0; falhou=0; SPACE=""; SESSION=""
passo() { printf '\n== %s\n' "$*"; }
certo() { echo "   OK: $*"; ok=$((ok + 1)); }
errado() { echo "   FALHOU: $*"; falhou=$((falhou + 1)); }

limpar() {
  passo "limpeza"
  if [ -n "$SPACE" ]; then
    herdr-app do space.close "{\"id\":\"$SPACE\",\"confirmed\":true}" >/dev/null && echo "   space $NOME fechado"
  fi
  if [ -n "$SESSION" ] && jq -e --arg s "$SESSION" '.entradas[$s]' "$STATE" >/dev/null 2>&1; then
    herdr-app-hibernar --esquecer "$SESSION" --motivo "teste do launcher" >/dev/null && echo "   hibernada de teste esquecida"
  fi
  printf '\n%d passos certos, %d falharam\n' "$ok" "$falhou"
}
trap limpar EXIT

terminais() { herdr-app ls | jq -r --arg s "$SPACE" '.spaces[] | select(.id==$s) | .tabs[].terminals[].terminal'; }
espera_tela() { # <terminal> <texto> <segundos>
  for _ in $(seq 1 "$3"); do
    "$L" --ler "$1" 2>/dev/null | grep -q -- "$2" && return 0
    sleep 1
  done
  echo "   tela de $1 (fim):"; "$L" --ler "$1" 2>&1 | tail -12 | sed 's/^/   | /'
  return 1
}
espera_fim() { $TO 120 hc wait "$1" >/dev/null 2>&1; sleep 1; }

passo "1. space de teste em segundo plano com Claude (haiku, sem pedir permissões)"
antes=$(herdr-app ls | jq -c '[.spaces[] | select(.active)] | map(.id)')
herdr-app do space.new "$(jq -nc --arg n "$NOME" --arg f "$PASTA" \
  '{name:$n, folder:$f, argv:["claude","--dangerously-skip-permissions","--model","haiku"], focus:false}')" >/dev/null
SPACE=$(herdr-app ls | jq -r --arg n "$NOME" '.spaces[] | select(.name==$n) | .id')
[ -n "$SPACE" ] && certo "space $NOME ($SPACE)" || { errado "space não apareceu"; exit 1; }
depois=$(herdr-app ls | jq -c '[.spaces[] | select(.active)] | map(.id)')
[ "$antes" = "$depois" ] && certo "a tela do Pedro não mudou" || errado "o space ativo mudou ($antes -> $depois)"
for _ in $(seq 1 20); do T=$(terminais | head -1); [ -n "$T" ] && break; sleep 1; done
[ -n "$T" ] && certo "terminal $T" || { errado "sem terminal"; exit 1; }

passo "2. prévia ao vivo (--ler = o que o Espaço mostra)"
espera_tela "$T" "bypass" 60 && certo "Claude pronto e prévia lida ($("$L" --ler "$T" | wc -l | tr -d ' ') linhas)" \
  || errado "a prévia não mostrou o Claude"
sleep 3

# As respostas esperadas são contas: o número não aparece no pedido e o modelo não tem como variar.
passo "3. mandar mensagem (ação “Mandar mensagem…” do item)"
"$L" --rodar "$T" "Mandar mensagem" "Quanto é 1234 mais 4321? Responda só o número, sem ponto." \
  && certo "enviada" || errado "envio recusado"
espera_tela "$T" "5555" 90 && certo "a resposta 5555 apareceu na prévia" || errado "sem resposta na prévia"
espera_fim "$T"

passo "4. interromper o turno"
"$L" --rodar "$T" "Mandar mensagem" "Escreva um texto de 600 palavras sobre faróis, sem cabeçalho." >/dev/null
for _ in $(seq 1 20); do
  [ "$(herdr-app ls | jq -r --arg t "$T" '.. | objects | select(.terminal?==$t) | .status' | head -1)" = working ] && break
  sleep 1
done
if "$L" --rodar "$T" "Interromper o turno"; then
  # Interrompido antes de responder, o Claude devolve o pedido à caixa; depois, mostra "Interrupted".
  parou=""
  for _ in $(seq 1 15); do
    [ "$(herdr-app ls | jq -r --arg t "$T" '.. | objects | select(.terminal?==$t) | .status' | head -1)" != working ] && { parou=1; break; }
    sleep 1
  done
  [ -n "$parou" ] && certo "turno interrompido (o terminal parou de trabalhar)" || errado "o terminal continuou trabalhando"
else
  errado "ação de interromper falhou (ou o item não estava trabalhando)"
fi
espera_fim "$T"; sleep 2

passo "5. ação de space: nova tab com Claude, sem trocar de tela"
"$L" --rodar "$NOME" "Nova tab com Claude (sem pedir" --sem-foco >/dev/null \
  && sleep 3 && [ "$(terminais | wc -l | tr -d ' ')" -ge 2 ] && certo "segunda tab criada no space de teste" \
  || errado "a nova tab não apareceu"

passo "5b. tab nova com tarefa: a IA dá o título pelo assunto (não o texto do pedido)"
"$L" --rodar "$NOME" "Nova tab com Claude e tarefa" "olha o log do nginx e vê por que o site dá 502; por enquanto responda só OK" --sem-foco >/dev/null
titulo=""
for _ in $(seq 1 30); do
  titulo=$(herdr-app ls | jq -r --arg s "$SPACE" '.spaces[] | select(.id==$s) | .tabs[].name' | grep -v '^[0-9]*$' | head -1)
  [ -n "$titulo" ] && break; sleep 1
done
[ -n "$titulo" ] && ! echo "$titulo" | grep -q "olha o log" && certo "tab renomeada para “$titulo”" || errado "a tab não ganhou título (veja cajado-titulo.log no cache)"

passo "6. hibernar (ação “Hibernar” do item)"
"$L" --rodar "$T" "Hibernar" && certo "hibernado" || errado "hibernar recusou"
SESSION=$(jq -r --arg s "$SPACE" '[.entradas[] | select(.space==$s)] | sort_by(.hibernated_at) | last | .session // empty' "$STATE")
[ -n "$SESSION" ] && certo "entrada no estado: $SESSION" || { errado "sem entrada no estado"; exit 1; }
"$L" --ler "$SESSION" | grep -q "5555" && certo "prévia da hibernada traz a conversa" || errado "prévia da hibernada sem a conversa"

passo "7. acordar e mandar mensagem (ação do item hibernado)"
saida=$("$L" --rodar "$SESSION" "Acordar e mandar" "Quanto é 2100 mais 345? Responda só o número, sem ponto.")
echo "   $saida"
T2=$(echo "$saida" | grep -o 'em t[0-9a-z]*' | cut -c4-)
[ -n "$T2" ] && certo "acordou em $T2" || errado "não acordou"
[ -n "$T2" ] && { espera_tela "$T2" "2445" 90 && certo "a resposta 2445 apareceu" || errado "sem resposta depois de acordar"; }
jq -e --arg s "$SESSION" '.entradas[$s]' "$STATE" >/dev/null 2>&1 && errado "a sessão continua no estado" || certo "saiu do estado de hibernadas"

passo "8. fechar o Cajado enquanto a sessão acorda: a mensagem chega do mesmo jeito"
[ -n "$T2" ] && { espera_fim "$T2"; sleep 2; "$L" --rodar "$T2" "Hibernar" >/dev/null || errado "hibernar de novo recusou"; }
SESSION=$(jq -r --arg s "$SPACE" '[.entradas[] | select(.space==$s)] | sort_by(.hibernated_at) | last | .session // empty' "$STATE")
"$L" --rodar "$SESSION" "Acordar e mandar" "Quanto é 3100 mais 578? Responda só o número, sem ponto." >/dev/null 2>&1 &
janela=$!
for _ in $(seq 1 50); do pgrep -f -- "--acordar-e-mandar $SESSION" >/dev/null && break; sleep 0.2; done
kill -TERM "$janela" 2>/dev/null && certo "fechado no meio" || errado "terminou antes de ser fechado"
chegou=""
for _ in $(seq 1 90); do
  for t in $(terminais); do "$L" --ler "$t" 2>/dev/null | grep -q 3678 && { chegou=$t; break 2; }; done
  sleep 1
done
[ -n "$chegou" ] && certo "a resposta 3678 apareceu em $chegou" || errado "a mensagem não chegou"
[ "$falhou" -eq 0 ]
