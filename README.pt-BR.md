# Cajado

**Português (Brasil)** | [English](README.md)

Launcher no estilo Raycast para o Herdr-app: uma janela que abre por
atalho, busca tudo o que está aberto (spaces, tabs, agentes e terminais, comandos) e age sem
você trocar de tela. Escrito em Rust (eframe/egui), roda no macOS e no Linux (Wayland/X11).

> A interface é em inglês (idioma oficial) e vem com português do Brasil: ela segue o idioma do
> sistema e pode ser trocada nas configurações (veja [Idioma](#idioma)).

![Cajado](docs/pt-BR/cajado.png)

## O que faz

- **Busca única** em spaces, tabs, agentes, spaces recentes e os comandos do `herdr-app`.
- **Prévia ao vivo** (Espaço): o que o terminal mostra agora, ou as últimas mensagens de uma
  sessão hibernada. Markdown é reconhecido e desenhado (tabelas, listas, código); ⌘M (Ctrl+M no Linux) mostra cru.
- **Mandar mensagem** para uma sessão aberta direto da prévia, ou **interromper** o turno.
- **Claude novo** com uma tarefa: digite o pedido e escolha "Claude com a tarefa". A tab nasce
  sem nome e, em alguns segundos, uma IA dá a ela um título curto pelo assunto.
- **Sessões hibernadas** (opcional, ver abaixo): listar, espiar, acordar e acordar já mandando
  uma mensagem.
- **Busca dentro das conversas antigas** (opcional, precisa do [Orca](https://github.com/stablyai/orca)):
  a partir de 3 letras, as sessões que citam o texto aparecem abaixo dos resultados do Herdr, com
  o trecho encontrado. Veja [Busca em conversas](#busca-em-conversas-orca).
- ⌘K (Ctrl+K no Linux) abre todas as ações do item; Tab troca o filtro. Chamar o Cajado com a janela aberta fecha.

![Prévia de uma sessão hibernada](docs/pt-BR/cajado-previa.png)

## Requisitos

- `herdr-app` e `hc` no `PATH` (o Herdr-app instalado e aberto).
- Rust estável para compilar (`cargo build --release`).
- Opcional: `claude` (Claude Code) para os títulos automáticos e para abrir sessões.
- Opcional: `herdr-app-hibernar`, o script que hiberna e acorda sessões do Claude. Sem ele, o
  grupo "Sessões hibernadas" fica vazio e as ações de hibernar não aparecem.
- Opcional: o Orca, instalado e aberto, para a busca em conversas. Sem ele o grupo não aparece e
  o resto funciona igual.

## Instalar

```sh
cargo build --release
ln -sf "$PWD/target/release/cajado" ~/.local/bin/cajado
```

Atalho global:

- **macOS (Karabiner-Elements)**: `atalho/instalar.sh` cria Hyper+' (Caps Lock + aspa) e faz
  backup do `karabiner.json` antes. `--tecla <nome>` escolhe outra tecla, `--remover` tira.
  Sem Karabiner, `atalho/raycast-cajado.sh` é um Script Command do Raycast.
- **Linux com Hyprland (config em Lua, como no Omarchy)**: `omarchy/cajado.lua` traz o atalho e
  a regra da janela flutuante; ligue em `~/.config/hypr/` e carregue com
  `pcall(require, "hypr.cajado")`. `omarchy/cajado.desktop` põe o Cajado na lista de apps
  (troque `@HOME@` pela sua pasta pessoal). Em outro gerenciador, basta ligar uma tecla a `cajado` e
  deixar a janela de classe `cajado` flutuando.

Detalhes e teclas já verificadas: [atalho/LEIA-ME.md](atalho/LEIA-ME.md).

## Busca em conversas (Orca)

![Busca em conversas](docs/pt-BR/cajado-conversas.png)

O Orca mantém um índice das sessões de agentes do computador (Claude, Codex, Hermes e outros). O
Cajado pergunta a esse índice o que você digitou e mostra título, pasta, idade e trecho. O grupo
fica sempre no fim, para um resultado que chega depois nunca mudar o que o Enter faz. O filtro
"Conversas" (Tab ou ⌘7) mostra só elas.

O que o Enter faz depende da sessão:

| sessão | Enter |
|---|---|
| aberta num terminal do Herdr | vai até esse terminal |
| hibernada | acorda |
| fechada | retoma numa tab nova do Herdr, na pasta de origem |
| chat do Orca | abre o chat no Orca; quando o Orca já não consegue, continua numa cópia no Herdr |

Espaço mostra as mensagens em volta do trecho, e dá para responder dali. Conversas das pastas em
`private_folders` aparecem na lista sem título e sem trecho.

## Configuração

![Configurações](docs/pt-BR/cajado-configuracoes.png)

A engrenagem no canto da janela (ou ⌘, / ctrl ,) abre as configurações: a tecla do atalho, como o
Claude novo abre, o space padrão, a ordem dos grupos, o título automático, as pastas reservadas e o
idioma. Elas ficam em
`~/.config/cajado/config.json` (ou no caminho de `$CAJADO_CONFIG`), que também pode ser editado à
mão. Modelo em [`config.exemplo.json`](config.exemplo.json):

| chave | padrão | o que faz |
|---|---|---|
| `shortcut_key` | `"quote"` | tecla do Hyper+tecla: `quote`, `return_or_enter`, `open_bracket`, `close_bracket`, `grave_accent_and_tilde` |
| `claude_mode` | `"ask"` | como o Claude novo abre: `yolo` (`--dangerously-skip-permissions`), `accept_edits`, `plan` ou `ask` |
| `default_space` | `""` | space onde um Claude novo abre (nome ou pasta); vazio = o space da tela |
| `group_order` | agentes, hibernadas, spaces, tabs, recentes, comandos | ordem dos grupos na lista |
| `auto_title` | `true` | dar título pelo assunto à tab nova com tarefa |
| `title_model` | `"haiku"` | modelo do Claude que escreve esse título |
| `private_folders` | `[]` | pastas cujas conversas aparecem sem título e sem trecho; basta parte do nome da pasta |
| `language` | `"auto"` | idioma da interface: `auto` (segue o sistema), `en` ou `pt` (português do Brasil) |
| `ssh_host` | ausente | segunda máquina que o `atualizar.sh` também atualiza por ssh |

`cajado --check` mostra qual arquivo foi lido e onde um Claude novo vai abrir. Trocar a tecla pela
engrenagem refaz a regra do Karabiner (macOS) ou recarrega o Hyprland (Linux, que lê
`shortcut_key` em `omarchy/cajado.lua`).

## Idioma

A interface existe em inglês e em português do Brasil. **Automático** (o padrão) usa português
quando o sistema está em português e inglês nos demais casos: no macOS lê o primeiro idioma
preferido (`defaults read -g AppleLanguages`); no Linux, `LC_ALL`, `LC_MESSAGES` ou `LANG` (a
primeira que estiver preenchida). Escolha **English** ou **Português (Brasil)** nas configurações
(primeira opção, "Idioma / Language") ou ponha `language` no `config.json`. `CAJADO_LANG=en|pt`
vale por cima dos dois, para testes e capturas. Os textos ficam em `src/i18n_en.rs` (a chave é o
texto em português); o `cargo test` falha se algum texto ficar sem tradução.

## Manutenção em duas máquinas

`./atualizar.sh` testa, compila e liga o binário neste computador. Com `ssh_host` definido, também
copia o código para essa máquina, compila lá e liga o atalho do Hyprland.
`--so-local` e `--so-remoto` fazem só um lado.

## Desenvolvimento

- `cargo test --release`: testes de unidade (markdown, títulos, escolha do idioma e cobertura das traduções).
- `cajado --demo --screenshot arquivo.png`: foto com dados de exemplo, sem tocar no Herdr real
  (`--query`, `--filtro`, `--acoes`, `--previa` montam outros estados).
- `cajado --conversas <texto>`: faz a busca em conversas e escreve o resultado, sem janela.
- `tests/falhas.sh`: o que acontece quando algo falha no meio (janela fechada enquanto a sessão
  acorda, atualização que não compila, Orca fechado), com um Herdr e um Orca de mentira numa pasta
  temporária.
- `tests/e2e.sh`: teste de ponta a ponta contra o Herdr-app real. Cria um space de teste em
  segundo plano, roda as ações de verdade e fecha tudo no fim, sem mexer nos seus spaces.

## Licença

MIT. Veja [LICENSE](LICENSE).
