# Cajado

**English** | [Português (Brasil)](README.pt-BR.md)

A Raycast-style launcher for Herdr-app: a window that opens with a hotkey, searches everything
that is open (spaces, tabs, agents and terminals, commands) and acts without making you switch
screens. Written in Rust (eframe/egui), runs on macOS and Linux (Wayland/X11).

> The interface is in English, with Brazilian Portuguese built in: it follows your system language
> and can be switched in the settings (see [Language](#language)).

![Cajado](docs/cajado.png)

## What it does

- **Single search** across spaces, tabs, agents, recent spaces and the `herdr-app` commands.
- **Live preview** (Space): what the terminal shows right now, or the last messages of a
  hibernated session. Markdown is detected and rendered (tables, lists, code); ⌘M (Ctrl+M on Linux) shows it raw.
- **Send a message** to an open session straight from the preview, or **interrupt** its turn.
- **New Claude** with a task: type the request and pick "Claude with the task". The tab starts
  unnamed and, a few seconds later, an AI gives it a short title based on the subject.
- **Hibernated sessions** (optional, see below): list, peek, wake, and wake while sending a
  message.
- **Search inside past conversations** (optional, needs [Orca](https://github.com/stablyai/orca)):
  from 3 letters on, sessions that mention the text show up below the Herdr results, with the
  matching passage. See [Conversation search](#conversation-search-orca).
- ⌘K (Ctrl+K on Linux) opens all actions for the item; Tab switches the filter. Calling Cajado while the window is
  open closes it.

![Preview of a hibernated session](docs/cajado-previa.png)

## Requirements

- `herdr-app` and `hc` on the `PATH` (Herdr-app installed and running).
- Stable Rust to build (`cargo build --release`).
- Optional: `claude` (Claude Code) for automatic titles and for opening sessions.
- Optional: `herdr-app-hibernar`, the script that hibernates and wakes Claude sessions. Without
  it, the "Sessões hibernadas" group stays empty and the hibernate actions do not appear.
- Optional: Orca, installed and open, for the conversation search. Without it the group does not
  appear and everything else works the same.

## Install

```sh
cargo build --release
ln -sf "$PWD/target/release/cajado" ~/.local/bin/cajado
```

Global hotkey:

- **macOS (Karabiner-Elements)**: `atalho/instalar.sh` creates Hyper+' (Caps Lock + quote) and
  backs up `karabiner.json` first. `--tecla <name>` picks another key, `--remover` removes it.
  Without Karabiner, `atalho/raycast-cajado.sh` is a Raycast Script Command.
- **Linux with Hyprland (Lua config, as in Omarchy)**: `omarchy/cajado.lua` provides the hotkey
  and the floating-window rule; wire it into `~/.config/hypr/` and load it with
  `pcall(require, "hypr.cajado")`. `omarchy/cajado.desktop` adds Cajado to the app list
  (replace `@HOME@` with your home folder). On another window manager, just bind a key to
  `cajado` and keep the window of class `cajado` floating.

Details and verified keys: [atalho/LEIA-ME.md](atalho/LEIA-ME.md) (in Portuguese).

## Conversation search (Orca)

![Conversation search](docs/cajado-conversas.png)

Orca keeps an index of the agent sessions on the computer (Claude, Codex, Hermes and others).
Cajado asks that index for what you typed and shows the title, folder, age and passage. The group
always comes last, so a result that arrives late never changes what Enter does. The
"Conversations" filter (Tab or ⌘7) shows only them.

What Enter does depends on the session:

| session | Enter |
|---|---|
| open in a Herdr terminal | goes to that terminal |
| hibernated | wakes it |
| closed | resumes it in a new Herdr tab, in its original folder |
| Orca chat | opens the chat in Orca; when Orca can no longer open it, continues a copy in Herdr |

Space shows the messages around the passage, and you can reply from there. Conversations from the
folders in `private_folders` show neither title nor passage in the list.

## Configuration

![Settings](docs/cajado-configuracoes.png)

The gear in the window corner (or ⌘, / ctrl ,) opens the settings: the hotkey key, how a new
Claude opens, the default space, the group order, the automatic title, the private folders and the
language. They are stored in
`~/.config/cajado/config.json` (or the path in `$CAJADO_CONFIG`), which can also be edited by
hand. Template in [`config.exemplo.json`](config.exemplo.json):

| key | default | what it does |
|---|---|---|
| `shortcut_key` | `"quote"` | Hyper+key: `quote`, `return_or_enter`, `open_bracket`, `close_bracket`, `grave_accent_and_tilde` |
| `claude_mode` | `"ask"` | how a new Claude opens: `yolo` (`--dangerously-skip-permissions`), `accept_edits`, `plan` or `ask` |
| `default_space` | `""` | space where a new Claude opens (name or folder); empty = the space on screen |
| `group_order` | agents, hibernated, spaces, tabs, recent, commands | order of the groups in the list |
| `auto_title` | `true` | title the new tab by subject when it starts with a task |
| `title_model` | `"haiku"` | Claude model that writes that title |
| `private_folders` | `[]` | folders whose conversations appear without title and passage; part of the folder name is enough |
| `language` | `"auto"` | interface language: `auto` (follows the system), `en` or `pt` (Brazilian Portuguese) |
| `ssh_host` | absent | second machine that `atualizar.sh` also updates over ssh |

`cajado --check` shows which file was read and where a new Claude will open. Changing the key in
the settings rewrites the Karabiner rule (macOS) or reloads Hyprland (Linux, which reads
`shortcut_key` in `omarchy/cajado.lua`).

## Language

The interface is available in English and Brazilian Portuguese. **Automatic** (the default) uses
Portuguese when the system is in Portuguese and English otherwise: on macOS it reads the first
preferred language (`defaults read -g AppleLanguages`); on Linux, `LC_ALL`, `LC_MESSAGES` or
`LANG` (the first one set). Pick **English** or **Português (Brasil)** in the settings (first
option, "Idioma / Language") or set `language` in `config.json`. `CAJADO_LANG=en|pt` overrides
both, for tests and screenshots. Texts live in `src/i18n_en.rs` (the key is the Portuguese text);
`cargo test` fails when a text has no translation.

## Maintenance on two machines

`./atualizar.sh` tests, builds and links the binary on this computer. With `ssh_host` set, it
also copies the code to that machine, builds there and wires the Hyprland hotkey.
`--so-local` and `--so-remoto` do only one side.

## Development

- `cargo test --release`: unit tests (markdown, titles, language choice and translation coverage).
- `cajado --demo --screenshot file.png`: screenshot with sample data, without touching the real
  Herdr (`--query`, `--filtro`, `--acoes`, `--previa` build other states).
- `cajado --conversas <text>`: runs the conversation search and prints the result, without a window.
- `tests/falhas.sh`: what happens when something fails halfway (window closed while a session wakes,
  failed update, Orca closed), against a fake Herdr and a fake Orca in a temporary folder.
- `tests/e2e.sh`: end-to-end test against the real Herdr-app. Creates a test space in the
  background, runs the real actions and closes everything at the end, without touching your spaces.

## License

MIT. See [LICENSE](LICENSE).
