#!/usr/bin/env bash
# O que acontece quando algo dá errado no meio, com um Herdr de mentira numa pasta temporária
# (nada do Herdr real nem da segunda máquina é tocado). Leva uns 15 s.
#
# Uso: tests/falhas.sh   (a partir de app/, depois de `cargo build --release`)
set -uo pipefail
cd "$(dirname "$0")/.."
APP="$PWD"
L="${CAJADO_BIN:-$APP/target/release/cajado}"
T="$(mktemp -d "${TMPDIR:-/tmp}/cajado-falhas.XXXXXX")"
trap 'rm -rf "$T"' EXIT
ok=0; falhou=0
confere() { # <descrição> <comando...>
  local d="$1"; shift
  if "$@"; then echo "   OK: $d"; ok=$((ok + 1)); else echo "   FALHOU: $d"; falhou=$((falhou + 1)); fi
}
nao() { ! "$@"; }
espera() { for _ in $(seq 1 40); do [ -s "$1" ] && return 0; sleep 0.2; done; return 1; }
programa() { # <pasta> <nome>, corpo na entrada
  mkdir -p "$1"; { echo '#!/usr/bin/env bash'; cat; } > "$1/$2"; chmod +x "$1/$2"
}

echo "== 1. fechar o Cajado enquanto a sessão acorda"
C="$T/casa"; B="$C/.local/bin"
mkdir -p "$C/.local/state/herdr-app-hibernacao"
echo '{"entradas":{"s1":{"session":"s1","title":"Teste","cwd":"/tmp","hibernated_at":1}}}' > "$C/.local/state/herdr-app-hibernacao/hibernadas.json"
programa "$B" herdr-app <<<'case "$1" in commands) echo "[]";; *) echo "{}";; esac'
programa "$B" herdr-app-hibernar <<<'[ "$1" = --acordar ] || { echo "[]"; exit 0; }; sleep 2; echo "{\"terminal\":\"t9\",\"pronto\":true}"'
programa "$B" hc <<EOS
[ "\$1" = send ] || { echo '{"terminals":[]}'; exit 0; }
[ -e "$T/recusa" ] && { echo "terminal sumiu" >&2; exit 1; }
printf '%s' "\$3" > "$T/enviado"
EOS
for n in osascript notify-send; do programa "$B" $n <<<"printf '%s\n' \"\$@\" > '$T/aviso'"; done
acorda() { env HOME="$C" CAJADO_LANG=pt CAJADO_CONFIG=/nonexistent "$L" --rodar s1 "Acordar e mandar" "$1"; }
TEXTO=$'linha um\n"aspas" e ação'

acorda "$TEXTO" > "$T/saida" 2>&1
confere "aberto até o fim: a mensagem chega inteira" [ "$(cat "$T/enviado" 2>/dev/null)" = "$TEXTO" ]
confere "e a janela fica sabendo" grep -q "acordada em t9" "$T/saida"
rm -f "$T/enviado"

fechado_no_meio() { acorda "$TEXTO" > /dev/null 2>&1 & sleep 1; pkill -TERM -P $! -f -- "--rodar s1" || kill -TERM $!; wait $! 2>/dev/null; }
fechado_no_meio
espera "$T/enviado"
confere "fechado no meio: a mensagem chega do mesmo jeito" [ "$(cat "$T/enviado" 2>/dev/null)" = "$TEXTO" ]
confere "sem erro, sem aviso" [ ! -e "$T/aviso" ]

touch "$T/recusa"
fechado_no_meio
espera "$T/aviso"
confere "fechado no meio e com erro: aparece um aviso do sistema" grep -q "terminal sumiu" "$T/aviso"

echo "== 2. atualizar.sh quando a segunda máquina falha"
R="$T/remota"; F="$T/bin"
mkdir -p "$R/Projetos/Launcher-Herdr/app/target/release" "$R/.config/hypr"
touch "$R/.config/hypr/hyprland.lua"
programa "$R/Projetos/Launcher-Herdr/app/target/release" cajado <<<'echo versão antiga'
mkdir -p "$R/Projetos/Launcher-Herdr/app/omarchy"; cp omarchy/cajado.desktop "$R/Projetos/Launcher-Herdr/app/omarchy/"
programa "$F" ssh <<EOS
while [ "\$1" = -o ]; do shift 2; done; shift
cd "$R" && HOME="$R" exec bash -c "\$*"
EOS
programa "$F" rsync <<<"[ ! -e '$T/sem-copia' ]"
programa "$F" cargo <<<"[ -e '$T/compila' ] || { cat '$T/erro' >&2; exit 101; }"
remota() { PATH="$F:$PATH" CAJADO_SSH_HOST=falsa ./atualizar.sh --so-remoto > "$T/saida" 2>&1; }

echo "error: não compila" > "$T/erro"
confere "compilação que falha não passa por sucesso" nao remota
confere "e mostra o erro" grep -q "não compila" "$T/saida"
echo "cargo: disco cheio" > "$T/erro"
confere "erro fora do padrão também falha" nao remota
confere "e também aparece" grep -q "disco cheio" "$T/saida"
touch "$T/compila" "$T/sem-copia"
confere "cópia que falha não passa por sucesso" nao remota
rm "$T/sem-copia"
confere "tudo certo: termina bem" remota
confere "sem dizer que os dois foram atualizados" nao grep -q "os dois" "$T/saida"

echo "== 3. busca em conversas com um Orca de mentira"
rm -f "$T/recusa"
mkdir -p "$C/projeto" "$C/Clinica/Maria da Silva"
cat > "$T/resposta" <<EOS
{"ok":true,"result":{"hits":[
 {"agent":"claude","sessionId":"livre","title":"Atalho","cwd":"$C/projeto","updatedAt":"2026-12-07T01:19:29.057Z","evidence":{"snippet":"o [[cajado]] abre","role":"user","timestamp":"2026-12-07T01:00:55.756Z"},"resumeCommand":"x","source":{"filePath":"$T/livre.jsonl"}},
 {"agent":"claude","sessionId":"s1","title":"Teste","cwd":"/tmp","updatedAt":"2026-12-07T01:19:29.057Z"},
 {"agent":"claude","sessionId":"clinica","title":"Consulta de Maria","cwd":"$C/Clinica/Maria da Silva","updatedAt":"2026-12-07T01:19:29.057Z","evidence":{"snippet":"[[Maria]] disse"}}
]}}
EOS
echo '{"type":"user","timestamp":"2026-12-07T01:00:55.756Z","message":{"content":"como o cajado abre?"}}' > "$T/livre.jsonl"
echo '{"private_folders":["Clínica"],"claude_mode":"ask"}' > "$T/config.json"
for n in orca orca-ide; do programa "$B" $n <<<"cat '$T/resposta'"; done
programa "$B" herdr-app <<EOS
case "\$1" in commands) echo "[]";; do) printf '%s' "\$3" > "$T/tab"; echo '{"tab":"tb1"}';; *) echo "{}";; esac
EOS
busca() { env HOME="$C" CAJADO_LANG=pt CAJADO_CONFIG="$T/config.json" "$L" "$@"; }
busca --conversas "cajado" > "$T/saida" 2>&1
confere "conversa fechada: Enter retoma" grep -q $'^livre\t.*\tRetomar no Herdr$' "$T/saida"
confere "hibernada: Enter acorda" grep -q $'^s1\thibernada.*\tAcordar' "$T/saida"
confere "pasta reservada: nada do paciente na linha" nao grep -q "Maria" "$T/saida"
busca --rodar livre "Ler a conversa" $'segunda\n"linha"' --busca cajado > /dev/null
confere "mensagem na prévia: retoma a sessão certa" [ "$(jq -c .argv "$T/tab" 2>/dev/null)" = '["claude","--resume","livre"]' ]
confere "e leva o texto inteiro" [ "$(jq -r .task "$T/tab" 2>/dev/null)" = $'segunda\n"linha"' ]
confere "a prévia lê a mensagem do trecho" grep -q "como o cajado abre" <(busca --ler livre --busca cajado)
echo '{"ok":false,"error":{"code":"runtime_unavailable","message":"Orca is not running"}}' > "$T/resposta"
confere "Orca fechado: falha" nao busca --conversas "cajado" 2> "$T/saida"
confere "e diz o que fazer" grep -q "O Orca está fechado" "$T/saida"

printf '\n%d certos, %d falharam\n' "$ok" "$falhou"
[ "$falhou" -eq 0 ]
