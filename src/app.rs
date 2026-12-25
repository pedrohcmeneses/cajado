//! A janela do launcher: busca no topo, lista agrupada, ações no ⌘K, formulário para comandos
//! com argumentos e rodapé com o que o Enter faz.

use crate::exec;
use crate::i18n;
use crate::tr;
use crate::items::{self, Accent, Action, ActionDef, Badge, FormField, Item, Kind, Preview, Scope, Tone};
use crate::model::{self, Snapshot};
use crate::orca;
use crate::search;
use eframe::egui::{
    self, text::LayoutJob, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Key, Modifiers, Pos2, Rect, Sense,
    Stroke, TextFormat, Vec2,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Paleta Rosé Pine Moon
pub const BASE: Color32 = Color32::from_rgb(0x23, 0x21, 0x36);
pub const SURFACE: Color32 = Color32::from_rgb(0x2a, 0x27, 0x3f);
pub const OVERLAY: Color32 = Color32::from_rgb(0x39, 0x35, 0x52);
pub const MUTED: Color32 = Color32::from_rgb(0x6e, 0x6a, 0x86);
pub const SUBTLE: Color32 = Color32::from_rgb(0x90, 0x8c, 0xaa);
pub const TEXT: Color32 = Color32::from_rgb(0xe0, 0xde, 0xf4);
pub const LOVE: Color32 = Color32::from_rgb(0xeb, 0x6f, 0x92);
pub const GOLD: Color32 = Color32::from_rgb(0xf6, 0xc1, 0x77);
pub const ROSE: Color32 = Color32::from_rgb(0xea, 0x9a, 0x97);
pub const PINE: Color32 = Color32::from_rgb(0x3e, 0x8f, 0xb0);
pub const FOAM: Color32 = Color32::from_rgb(0x9c, 0xcf, 0xd8);
pub const IRIS: Color32 = Color32::from_rgb(0xc4, 0xa7, 0xe7);
pub const HL_LOW: Color32 = Color32::from_rgb(0x2a, 0x28, 0x3e);
pub const HL_MED: Color32 = Color32::from_rgb(0x44, 0x41, 0x5a);
pub const HL_HIGH: Color32 = Color32::from_rgb(0x56, 0x52, 0x6e);

const HEADER_H: f32 = 30.0;
const ROW_H: f32 = 48.0;
const SEARCH_H: f32 = 62.0;
const SCOPES_H: f32 = 40.0;
const FOOTER_H: f32 = 42.0;

enum Msg {
    Data(Snapshot),
    Cards(HashMap<String, bool>),
    Done { def: ActionDef, result: Result<String, String> },
    Preview { key: String, result: Result<String, String> },
    Conversations { query: String, result: Result<Vec<orca::Hit>, String> },
}

enum Mode {
    List,
    Actions { sel: usize, filter: String },
    Form { def: ActionDef, cmd: String, about: String, fields: Vec<FormField>, focus: usize, first: bool },
    Preview(PreviewState),
    Settings(SettingsState),
}

/// Tela de configurações: um rascunho editado, salvo só com ⌘S (ou o botão).
struct SettingsState {
    draft: crate::config::Config,
    original: crate::config::Config,
    /// Pastas reservadas como texto, separadas por vírgula.
    private: String,
    msg: Option<(String, bool)>,
}

impl SettingsState {
    fn new() -> Self {
        let c = crate::config::get();
        let mut draft = c.clone();
        draft.group_order = ordered_groups(&c);
        SettingsState { draft, private: c.private_folders.join(", "), original: c, msg: None }
    }
}

/// Os grupos na ordem atual, completos.
fn ordered_groups(c: &crate::config::Config) -> Vec<String> {
    let mut g: Vec<&str> = crate::config::GROUPS.to_vec();
    g.sort_by_key(|x| c.group_pos(x));
    g.into_iter().map(String::from).collect()
}

fn split_folders(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|f| !f.is_empty()).map(String::from).collect()
}

fn group_label(g: &str) -> &'static str {
    match g {
        "agents" => i18n::t("Agentes e terminais"),
        "hibernated" => i18n::t("Sessões hibernadas"),
        "spaces" => i18n::t("Spaces"),
        "tabs" => i18n::t("Tabs"),
        "recent" => i18n::t("Spaces recentes"),
        "commands" => i18n::t("Comandos"),
        _ => "?",
    }
}

struct PreviewState {
    item: Item,
    key: String,
    text: String,
    error: Option<String>,
    loading: bool,
    fetched: Option<Instant>,
    compose: String,
    /// ⌘M: mostra o markdown como texto cru.
    raw: bool,
}

impl PreviewState {
    fn new(item: Item) -> Self {
        let key = LauncherApp::item_key(&item);
        let text = match &item.preview {
            Preview::Text(t) if !t.is_empty() => t.clone(),
            Preview::Text(_) => preview_from_item(&item),
            _ => String::new(),
        };
        Self { item, key, text, error: None, loading: false, fetched: None, compose: String::new(), raw: false }
    }
    fn is_session(&self) -> bool {
        match &self.item.preview {
            Preview::Terminal { .. } | Preview::Hibernated { .. } => true,
            Preview::Conversation(c) => c.reply != items::Reply::No,
            Preview::Text(_) => false,
        }
    }
    /// O texto é markdown? (a tela ao vivo de um terminal nunca é: já vem desenhada).
    fn is_markdown(&self) -> bool {
        !matches!(self.item.preview, Preview::Terminal { .. }) && crate::markdown::looks_markdown(&self.text)
    }
}

/// Prévia genérica: o que o item é e o que dá para fazer com ele.
fn preview_from_item(it: &Item) -> String {
    let mut out = format!("{}\n{}\n\n", it.title, it.subtitle);
    for (i, a) in it.actions.iter().enumerate() {
        out.push_str(&format!("{} {}\n   {}\n", if i == 0 { "enter" } else { "  ·  " }, a.label, a.help_text()));
    }
    out
}

enum Row {
    Header(&'static str, usize),
    Item(usize),
}

/// Estado inicial opcional (para conferir telas: `--query`, `--filtro`, `--acoes`).
#[derive(Default)]
pub struct Preset {
    pub query: Option<String>,
    pub scope: Option<Scope>,
    pub actions: bool,
    pub form: Option<String>,
    pub preview: bool,
    pub settings: bool,
}

pub struct Shot {
    pub path: PathBuf,
    pub frames: u32,
    pub requested: bool,
    pub done: Arc<AtomicBool>,
    pub error: Arc<Mutex<Option<String>>>,
}

pub struct LauncherApp {
    snap: Snapshot,
    items: Vec<Item>,
    loading: bool,
    demo: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,

    query: String,
    scope: Scope,
    selected: usize,
    scroll_to_sel: bool,
    mode: Mode,

    // cache da lista filtrada
    cache_key: Option<(String, Scope, usize)>,
    visible: Vec<Item>,
    rows: Vec<Row>,
    counts: HashMap<Kind, usize>,

    /// Busca no texto das conversas (só com o Orca instalado).
    conv: orca::Search,
    has_orca: bool,
    /// Conversas retomadas por esta janela: o Claude leva um instante para aparecer como aberto, e
    /// retomar de novo abriria duas tabs na mesma conversa.
    resumed: std::collections::HashSet<String>,

    confirm: Option<(String, String)>,
    busy: Option<(String, Instant)>,
    toast: Option<(String, bool, Instant)>,
    had_focus: bool,
    shot: Option<Shot>,
    /// Andou pela lista com as setas depois de digitar: o Espaço abre a prévia.
    navigating: bool,
    preview_on_start: bool,
    /// Atalho de comando (Ctrl/⌘ + tecla) cuja tecla ainda está apertada: a repetição automática
    /// dela não pode reaparecer como atalho nem como letra digitada (ver `swallow_repeats`).
    held_cmd: Option<Key>,
    /// Uma ação falhou e a janela ainda não teve foco depois disso: não fecha antes de você ver.
    unseen_error: bool,
}

impl LauncherApp {
    /// Tudo no estado inicial, ainda sem ler o Herdr.
    fn blank(demo: bool, shot: Option<Shot>) -> Self {
        let (tx, rx) = channel();
        Self {
            snap: Snapshot::default(),
            items: vec![],
            loading: true,
            demo,
            tx,
            rx,
            query: String::new(),
            scope: Scope::All,
            selected: 0,
            scroll_to_sel: false,
            mode: Mode::List,
            cache_key: None,
            visible: vec![],
            rows: vec![],
            counts: HashMap::new(),
            conv: orca::Search::default(),
            has_orca: demo || orca::installed(),
            resumed: Default::default(),
            confirm: None,
            busy: None,
            toast: None,
            had_focus: false,
            shot,
            navigating: false,
            held_cmd: None,
            unseen_error: false,
            preview_on_start: false,
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>, demo: bool, shot: Option<Shot>, preset: Preset) -> Self {
        setup_style(&cc.egui_ctx);
        let mut app = Self::blank(demo, shot);
        if demo {
            app.set_snapshot(model::load_demo());
            app.loading = false;
        } else {
            app.reload(&cc.egui_ctx);
        }
        if let Some(q) = preset.query {
            app.query = q;
        }
        if let Some(sc) = preset.scope {
            app.scope = sc;
        }
        if let Some(cmd) = preset.form {
            if let Some(c) = app.snap.commands.iter().find(|c| c.name == cmd).cloned() {
                let fields: Vec<FormField> = c.args.iter().map(|a| FormField { name: a.name.clone(), required: a.required, value: String::new() }).collect();
                let def = app.items.iter().find(|i| i.subtitle.starts_with(&c.name)).and_then(|i| i.actions.first().cloned());
                if let Some(def) = def {
                    app.mode = Mode::Form { def, cmd: c.name.clone(), about: c.about.clone(), focus: first_empty(&fields), fields, first: true };
                }
            }
        }
        app.preview_on_start = preset.preview;
        if preset.actions {
            app.mode = Mode::Actions { sel: 0, filter: String::new() };
        }
        if preset.settings {
            app.mode = Mode::Settings(SettingsState::new());
        }
        app
    }

    fn set_snapshot(&mut self, snap: Snapshot) {
        self.items = items::build(&snap);
        self.snap = snap;
        self.cache_key = None;
    }

    fn mark_resumed(&mut self) {
        for h in self.conv.hits_mut() {
            if h.place == orca::Place::Closed && self.resumed.contains(&h.session) {
                h.place = orca::Place::Elsewhere;
                self.cache_key = None;
            }
        }
    }

    /// Os filtros que o Tab percorre: o de conversas só existe com o Orca instalado.
    fn scopes(&self) -> Vec<Scope> {
        Scope::ALL.into_iter().filter(|s| *s != Scope::Conversations || self.has_orca).collect()
    }

    /// Acompanha a digitação e, quando ela para, pergunta ao Orca fora da janela.
    fn conversation_tick(&mut self, ctx: &egui::Context) {
        if !self.has_orca || !self.scope.admits(Kind::Conversation) {
            return;
        }
        let before = self.conv.query.clone();
        let ask = self.conv.tick(&self.query, Instant::now());
        if self.conv.query != before {
            self.cache_key = None;
        }
        if let Some(query) = ask {
            let demo = self.demo;
            let (tx, repaint) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = if demo { Ok(orca::demo(&query)) } else { orca::search(&query) };
                let _ = tx.send(Msg::Conversations { query, result });
                repaint.request_repaint();
            });
        } else if self.conv.busy() {
            ctx.request_repaint_after(orca::WAIT / 4);
        }
    }

    fn reload(&mut self, ctx: &egui::Context) {
        if self.demo {
            return;
        }
        self.loading = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let snap = model::load_live();
            let _ = tx.send(Msg::Data(snap));
            ctx.request_repaint();
            if let Some(cards) = model::card_existence() {
                let _ = tx.send(Msg::Cards(cards));
                ctx.request_repaint();
            }
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Data(snap) => {
                    self.set_snapshot(snap);
                    self.loading = false;
                }
                Msg::Cards(cards) => {
                    for h in &mut self.snap.hibernated {
                        h.card_exists = cards.get(&h.session).copied().or(Some(false));
                    }
                    let snap = std::mem::take(&mut self.snap);
                    self.set_snapshot(snap);
                }
                Msg::Conversations { query, result } => {
                    if self.conv.receive(&query, result) {
                        self.mark_resumed();
                        self.cache_key = None;
                    }
                }
                Msg::Preview { key, result } => {
                    if let Mode::Preview(p) = &mut self.mode {
                        if p.key == key {
                            p.loading = false;
                            p.fetched = Some(Instant::now());
                            match result {
                                Ok(t) => {
                                    p.text = t;
                                    p.error = None;
                                }
                                Err(e) => p.error = Some(e),
                            }
                        }
                    }
                }
                Msg::Done { def, result } => {
                    self.busy = None;
                    if result.is_ok() {
                        self.resumed.extend(self.conv.hits().iter().filter(|h| items::resumes(&def.action, h)).map(|h| h.session.clone()));
                        self.mark_resumed();
                        let sent = matches!(def.action, Action::Send { .. });
                        let woke = matches!(def.action, Action::WakeAndSend { .. });
                        if let Mode::Preview(p) = &mut self.mode {
                            if sent {
                                p.compose.clear();
                                p.fetched = None;
                            }
                        }
                        // O formulário esperou o resultado aberto (ver `stays_open`).
                        if woke || matches!(self.mode, Mode::Form { .. }) {
                            self.mode = Mode::List;
                        }
                    }
                    match result {
                        Ok(msg) => {
                            if def.raise {
                                match def.action {
                                    Action::OrcaChat(_) => exec::raise_orca(),
                                    _ => exec::raise_herdr(),
                                }
                            }
                            if def.close_after {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            } else {
                                let text = if msg.is_empty() || msg.starts_with('{') { tr!("Feito: {}", def.label) } else { msg };
                                self.toast = Some((text, true, Instant::now()));
                                self.reload(ctx);
                            }
                        }
                        Err(e) => {
                            self.toast = Some((e, false, Instant::now()));
                            self.unseen_error = true;
                        }
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------
    // Lista filtrada
    // ------------------------------------------------------------------------------------------

    fn refresh_visible(&mut self) {
        let key = (self.query.clone(), self.scope, self.items.len() + self.snap.hibernated.iter().filter(|h| h.card_exists.is_some()).count());
        if self.cache_key.as_ref() == Some(&key) {
            return;
        }
        self.cache_key = Some(key);
        let words = search::words(&self.query);
        let empty = words.is_empty();

        self.counts.clear();
        for it in &self.items {
            *self.counts.entry(it.kind).or_insert(0) += 1;
        }
        if let orca::State::Done(hits) = &self.conv.state {
            self.counts.insert(Kind::Conversation, hits.len());
        }

        let mut scored: Vec<(i32, Item)> = Vec::new();
        // Antes da primeira leitura não há linhas: senão o Enter rodaria "Claude com a tarefa …"
        // com o que era só uma busca.
        if self.scope == Scope::All && !self.items.is_empty() {
            for it in items::create_items(&self.query, &self.snap) {
                scored.push((1, it));
            }
        }
        // Letras salteadas só valem quando nada tem a palavra digitada.
        let score = |it: &Item, scattered: bool| search::score_with(&words, &it.title, &it.subtitle, &it.keywords, scattered);
        let scattered = !self.items.iter().any(|it| self.scope.admits(it.kind) && score(it, false) > 0);
        for it in &self.items {
            if !self.scope.admits(it.kind) {
                continue;
            }
            // Sem busca e sem filtro: só o que costuma importar (tabs e comandos ficam na busca).
            if empty && self.scope == Scope::All && matches!(it.kind, Kind::Tab | Kind::Command) {
                continue;
            }
            let sc = score(it, scattered);
            if sc > 0 {
                scored.push((sc + if empty { it.boost } else { it.boost / 10 }, it.clone()));
            }
        }

        // Agrupa por tipo; grupos ordenados pela melhor pontuação (ou pela ordem fixa sem busca).
        let mut groups: Vec<(Kind, Vec<(i32, Item)>)> = Vec::new();
        for (sc, it) in scored {
            if let Some(g) = groups.iter_mut().find(|g| g.0 == it.kind) {
                g.1.push((sc, it));
            } else {
                groups.push((it.kind, vec![(sc, it)]));
            }
        }
        for g in &mut groups {
            if g.0 == Kind::Hibernated {
                // sempre da mais recente para a mais antiga (a ordem em que já vêm), também na busca
            } else {
                g.1.sort_by(|a, b| b.0.cmp(&a.0));
            }
        }
        if empty || self.scope != Scope::All {
            groups.sort_by_key(|g| g.0.order());
        } else {
            groups.sort_by(|a, b| {
                let ca = a.0 == Kind::Create;
                let cb = b.0 == Kind::Create;
                cb.cmp(&ca).reverse().then(b.1[0].0.cmp(&a.1[0].0)).then(a.0.order().cmp(&b.0.order()))
            });
            // Hibernadas logo embaixo das ativas (agentes e terminais), quando as duas aparecem
            if let (Some(a), Some(h)) = (
                groups.iter().position(|g| g.0 == Kind::Agent),
                groups.iter().position(|g| g.0 == Kind::Hibernated),
            ) {
                let g = groups.remove(h);
                let a = if h < a { a - 1 } else { a };
                groups.insert(a + 1, g);
            }
            // "Criar" sempre por último quando há resultados de verdade
            if groups.len() > 1 {
                if let Some(pos) = groups.iter().position(|g| g.0 == Kind::Create) {
                    let g = groups.remove(pos);
                    groups.push(g);
                }
            }
        }

        // Conversas: depois de tudo, porque chegam depois (nada muda de lugar sob o Enter). Só com a
        // lista do Herdr lida: é ela que diz se a conversa está hibernada ou aberta.
        if self.scope.admits(Kind::Conversation) && !self.items.is_empty() {
            let already = |h: &orca::Hit| {
                groups.iter().flat_map(|g| &g.1).any(|(_, it)| match &it.preview {
                    Preview::Hibernated { session } => *session == h.session,
                    Preview::Terminal { id } => h.place == orca::Place::Terminal(id.clone()),
                    _ => false,
                })
            };
            let (cfg, now) = (crate::config::get(), orca::now());
            let found: Vec<(i32, Item)> =
                self.conv.hits().iter().filter(|h| !already(h)).map(|h| (0, items::conversation(h, &self.items, &self.snap, &cfg, now))).collect();
            if !found.is_empty() {
                groups.push((Kind::Conversation, found));
            }
        }

        self.visible.clear();
        self.rows.clear();
        for (kind, list) in groups {
            let cap = if self.scope != Scope::All {
                usize::MAX
            } else if empty {
                match kind {
                    Kind::Hibernated => 8,
                    Kind::Agent => 12,
                    _ => 30,
                }
            } else if kind == Kind::Conversation {
                8
            } else {
                40
            };
            let total = list.len();
            self.rows.push(Row::Header(kind.section(), total));
            for (_, it) in list.into_iter().take(cap) {
                self.rows.push(Row::Item(self.visible.len()));
                self.visible.push(it);
            }
        }
        if self.selected >= self.visible.len() {
            self.selected = self.visible.len().saturating_sub(1);
        }
    }

    // ------------------------------------------------------------------------------------------
    // Ações
    // ------------------------------------------------------------------------------------------

    /// Recebe o foco da janela a cada quadro; `true` = hora de fechar.
    fn on_focus(&mut self, focused: Option<bool>) -> bool {
        match focused {
            Some(true) => {
                self.had_focus = true;
                if std::mem::take(&mut self.unseen_error) {
                    if let Some(t) = &mut self.toast {
                        t.2 = Instant::now(); // o tempo de leitura conta a partir de agora
                    }
                }
            }
            Some(false) => return self.had_focus && self.busy.is_none() && !self.unseen_error,
            None => {}
        }
        false
    }

    /// A tela atual continua aberta enquanto a ação roda? Onde há texto digitado, sim: se der
    /// erro, o texto ainda está lá.
    fn stays_open(&self, action: &Action) -> bool {
        let writing = match &self.mode {
            Mode::Form { .. } => true,
            Mode::Preview(p) => !p.compose.trim().is_empty(),
            _ => false,
        };
        writing || matches!(action, Action::Send { .. } | Action::WakeAndSend { .. } | Action::Interrupt(_))
    }

    fn trigger(&mut self, ctx: &egui::Context, def: ActionDef, item_key: String) {
        if self.busy.is_some() {
            return;
        }
        if def.confirm {
            let k = (item_key.clone(), def.label.clone());
            if self.confirm.as_ref() != Some(&k) {
                self.confirm = Some(k);
                self.toast = Some((tr!("Pressione Enter de novo para confirmar: {}", def.label), false, Instant::now()));
                return;
            }
        }
        self.confirm = None;
        match &def.action {
            Action::Copy(text) => {
                ctx.copy_text(text.clone());
                self.toast = Some((i18n::t("Copiado").into(), true, Instant::now()));
                self.mode = Mode::List;
                return;
            }
            Action::Form { cmd, about, fields } => {
                self.mode = Mode::Form { def: def.clone(), cmd: cmd.clone(), about: about.clone(), fields: fields.clone(), focus: first_empty(fields), first: true };
                return;
            }
            Action::Reload => {
                self.reload(ctx);
                self.toast = Some((i18n::t("Lista recarregada").into(), true, Instant::now()));
                self.mode = Mode::List;
                return;
            }
            Action::Settings => {
                self.mode = Mode::Settings(SettingsState::new());
                return;
            }
            Action::Compose => {
                if let Some(it) = self.selected_item().cloned() {
                    self.mode = Mode::Preview(PreviewState::new(it));
                }
                return;
            }
            _ => {}
        }
        if !self.stays_open(&def.action) {
            self.mode = Mode::List;
        }
        if self.demo {
            self.toast = Some((tr!("Demonstração: “{}” não foi executado", def.label), true, Instant::now()));
            return;
        }
        self.busy = Some((def.busy.clone(), Instant::now()));
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = exec::run(&def.action);
            let _ = tx.send(Msg::Done { def, result });
            ctx.request_repaint();
        });
    }

    fn selected_item(&self) -> Option<&Item> {
        self.visible.get(self.selected)
    }

    fn item_key(it: &Item) -> String {
        // Conversas podem ter título e pasta iguais (as reservadas sempre têm): vale a sessão.
        let session = match &it.preview {
            Preview::Conversation(c) => c.session.as_str(),
            _ => "",
        };
        format!("{:?}|{}|{}|{session}", it.kind, it.title, it.subtitle)
    }

    // ------------------------------------------------------------------------------------------
    // Teclado
    // ------------------------------------------------------------------------------------------

    /// Segurar Ctrl+K (ou qualquer atalho de comando) faz o sistema repetir a tecla; no Linux a
    /// repetição chega sem o Ctrl e vira "kkkk" no campo, ou alterna o menu aberto/fechado.
    /// Enquanto a tecla do atalho estiver apertada, só o primeiro toque vale.
    fn swallow_repeats(&mut self, ctx: &egui::Context) {
        const SHORTCUT_KEYS: [Key; 14] = [
            Key::K, Key::Comma, Key::M, Key::Y, Key::R, Key::S, Key::Enter,
            Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7,
        ];
        let mut held = self.held_cmd;
        ctx.input_mut(|i| {
            for ev in &i.events {
                if let egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } = ev {
                    if modifiers.command && SHORTCUT_KEYS.contains(key) {
                        held = Some(*key);
                    }
                }
            }
            if let Some(k) = held {
                let letter = k.name();
                i.events.retain(|ev| match ev {
                    egui::Event::Key { key, repeat: true, .. } => *key != k,
                    egui::Event::Text(t) => !(letter.len() == 1 && t.eq_ignore_ascii_case(letter)),
                    _ => true,
                });
                if i.events.iter().any(|ev| matches!(ev, egui::Event::Key { key, pressed: false, .. } if *key == k)) {
                    held = None;
                }
            }
        });
        self.held_cmd = held;
    }

    fn keys(&mut self, ctx: &egui::Context) {
        self.swallow_repeats(ctx);
        // O Enter vale para o texto que está no campo, não para a lista do quadro anterior.
        self.conversation_tick(ctx);
        self.refresh_visible();
        let consume = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        match &mut self.mode {
            Mode::List => {
                // Espaço abre a prévia (com a busca vazia ou depois de andar com as setas);
                // Shift+Espaço e ⌘Y abrem sempre. No meio da digitação, o Espaço é só espaço.
                let plain_space = (self.query.is_empty() || self.navigating)
                    && ctx.input(|i| i.key_pressed(Key::Space) && !i.modifiers.any());
                let forced = consume(Modifiers::SHIFT, Key::Space) || consume(Modifiers::COMMAND, Key::Y);
                if (plain_space || forced) && self.selected_item().is_some() {
                    consume(Modifiers::NONE, Key::Space);
                    eat_space_text(ctx);
                    let it = self.selected_item().cloned().unwrap();
                    self.mode = Mode::Preview(PreviewState::new(it));
                    return;
                }
                let n = self.visible.len();
                let down = consume(Modifiers::NONE, Key::ArrowDown) || consume(Modifiers::CTRL, Key::N);
                let up = consume(Modifiers::NONE, Key::ArrowUp) || consume(Modifiers::CTRL, Key::P);
                if (down || up) && n > 0 {
                    self.navigating = true;
                }
                if down && n > 0 {
                    self.selected = (self.selected + 1) % n;
                    self.scroll_to_sel = true;
                    self.confirm = None;
                }
                if up && n > 0 {
                    self.selected = (self.selected + n - 1) % n;
                    self.scroll_to_sel = true;
                    self.confirm = None;
                }
                if consume(Modifiers::NONE, Key::PageDown) && n > 0 {
                    self.selected = (self.selected + 8).min(n - 1);
                    self.scroll_to_sel = true;
                }
                if consume(Modifiers::NONE, Key::PageUp) {
                    self.selected = self.selected.saturating_sub(8);
                    self.scroll_to_sel = true;
                }
                if consume(Modifiers::SHIFT, Key::Tab) {
                    self.cycle_scope(-1);
                } else if consume(Modifiers::NONE, Key::Tab) {
                    self.cycle_scope(1);
                }
                let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7];
                for (scope, k) in self.scopes().into_iter().zip(keys) {
                    if consume(Modifiers::COMMAND, k) {
                        self.scope = scope;
                        self.selected = 0;
                    }
                }
                if consume(Modifiers::COMMAND, Key::R) {
                    self.reload(ctx);
                    self.toast = Some((i18n::t("Lista recarregada").into(), true, Instant::now()));
                }
                if consume(Modifiers::COMMAND, Key::K) && self.selected_item().is_some() {
                    self.mode = Mode::Actions { sel: 0, filter: String::new() };
                    return;
                }
                if consume(Modifiers::COMMAND, Key::Comma) {
                    self.mode = Mode::Settings(SettingsState::new());
                    return;
                }
                let alt = consume(Modifiers::COMMAND, Key::Enter);
                let enter = consume(Modifiers::NONE, Key::Enter);
                if enter || alt {
                    if let Some(it) = self.selected_item().cloned() {
                        let idx = if alt && it.actions.len() > 1 { 1 } else { 0 };
                        if let Some(def) = it.actions.get(idx).cloned() {
                            self.trigger(ctx, def, Self::item_key(&it));
                        }
                    }
                }
                if consume(Modifiers::NONE, Key::Escape) {
                    if self.confirm.take().is_some() {
                        self.toast = None;
                    } else if !self.query.is_empty() {
                        self.query.clear();
                        self.selected = 0;
                    } else if self.scope != Scope::All {
                        self.scope = Scope::All;
                        self.selected = 0;
                    } else {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            Mode::Settings(_) => {
                if consume(Modifiers::NONE, Key::Escape) {
                    self.mode = Mode::List;
                    return;
                }
                if consume(Modifiers::COMMAND, Key::S) || consume(Modifiers::COMMAND, Key::Enter) {
                    self.save_settings();
                }
            }
            Mode::Preview(p) => {
                let empty = p.compose.trim().is_empty();
                if consume(Modifiers::NONE, Key::Escape) {
                    self.mode = Mode::List;
                    self.navigating = true;
                    return;
                }
                if empty && ctx.input(|i| i.key_pressed(Key::Space) && !i.modifiers.any()) {
                    consume(Modifiers::NONE, Key::Space);
                    eat_space_text(ctx);
                    self.mode = Mode::List;
                    self.navigating = true;
                    return;
                }
                if consume(Modifiers::COMMAND, Key::M) && p.is_markdown() {
                    p.raw = !p.raw;
                }
                if consume(Modifiers::COMMAND, Key::K) {
                    self.mode = Mode::Actions { sel: 0, filter: String::new() };
                    return;
                }
                // Com a caixa vazia, ↑↓ trocam de item e a prévia acompanha.
                let n = self.visible.len();
                let mv = if empty && consume(Modifiers::NONE, Key::ArrowDown) {
                    1
                } else if empty && consume(Modifiers::NONE, Key::ArrowUp) {
                    -1
                } else {
                    0
                };
                if mv != 0 && n > 0 {
                    self.selected = ((self.selected as i64 + mv).rem_euclid(n as i64)) as usize;
                    self.scroll_to_sel = true;
                    if let Some(it) = self.visible.get(self.selected).cloned() {
                        self.mode = Mode::Preview(PreviewState::new(it));
                    }
                    return;
                }
                let cmd_enter = consume(Modifiers::COMMAND, Key::Enter);
                let enter = consume(Modifiers::NONE, Key::Enter);
                let reply = items::reply(&p.item.preview, p.compose.trim_end()).filter(|_| enter && !empty);
                if let Some((action, label, busy)) = reply {
                    // Retomar abre uma tab: mostra e fecha. Mandar a quem já está aberto: continua aqui.
                    let opens = matches!(action, Action::Do { .. });
                    let mut def = ActionDef::plain(label, action);
                    def.close_after = opens;
                    def.raise = opens;
                    def.busy = busy;
                    let key = p.key.clone();
                    self.trigger(ctx, def, key);
                } else if (enter && empty) || cmd_enter {
                    let it = p.item.clone();
                    if let Some(def) = it.actions.first().cloned() {
                        if !matches!(def.action, Action::Compose) {
                            self.trigger(ctx, def, Self::item_key(&it));
                        }
                    }
                }
            }
            Mode::Actions { sel, filter } => {
                let it = self.visible.get(self.selected).cloned();
                let acts = filtered_actions(it.as_ref(), filter);
                let n = acts.len();
                if consume(Modifiers::NONE, Key::ArrowDown) && n > 0 {
                    *sel = (*sel + 1) % n;
                }
                if consume(Modifiers::NONE, Key::ArrowUp) && n > 0 {
                    *sel = (*sel + n - 1) % n;
                }
                if *sel >= n {
                    *sel = n.saturating_sub(1);
                }
                let s = *sel;
                if consume(Modifiers::NONE, Key::Escape) || consume(Modifiers::COMMAND, Key::K) {
                    self.mode = Mode::List;
                    self.confirm = None;
                    return;
                }
                if consume(Modifiers::NONE, Key::Enter) {
                    if let (Some(it), Some(def)) = (it, acts.get(s).cloned()) {
                        let key = Self::item_key(&it);
                        let keep_open = def.confirm;
                        self.trigger(ctx, def, key);
                        if keep_open && self.confirm.is_some() {
                            // continua no menu esperando o segundo Enter
                            if !matches!(self.mode, Mode::Actions { .. }) {
                                self.mode = Mode::Actions { sel: s, filter: String::new() };
                            }
                        }
                    }
                }
            }
            Mode::Form { def, cmd, fields, focus, .. } => {
                let n = fields.len();
                if consume(Modifiers::SHIFT, Key::Tab) && n > 0 {
                    *focus = (*focus + n - 1) % n;
                } else if consume(Modifiers::NONE, Key::Tab) && n > 0 {
                    *focus = (*focus + 1) % n;
                }
                if consume(Modifiers::NONE, Key::ArrowDown) && n > 0 {
                    *focus = (*focus + 1).min(n - 1);
                }
                if consume(Modifiers::NONE, Key::ArrowUp) {
                    *focus = focus.saturating_sub(1);
                }
                if consume(Modifiers::NONE, Key::Escape) {
                    self.mode = Mode::List;
                    return;
                }
                if consume(Modifiers::NONE, Key::Enter) || consume(Modifiers::COMMAND, Key::Enter) {
                    match exec::form_args(fields) {
                        Ok(args) => {
                            let mut run = def.clone();
                            run.action = Action::Do { cmd: cmd.clone(), args };
                            run.confirm = false;
                            self.trigger(ctx, run, String::new());
                        }
                        Err(e) => self.toast = Some((e, false, Instant::now())),
                    }
                }
            }
        }
    }

    fn cycle_scope(&mut self, dir: i32) {
        let scopes = self.scopes();
        let i = scopes.iter().position(|s| *s == self.scope).unwrap_or(0) as i32;
        self.scope = scopes[((i + dir).rem_euclid(scopes.len() as i32)) as usize];
        self.selected = 0;
        self.scroll_to_sel = true;
    }
}

fn first_empty(fields: &[FormField]) -> usize {
    fields.iter().position(|f| f.required && f.value.is_empty()).or_else(|| fields.iter().position(|f| f.value.is_empty())).unwrap_or(0)
}

/// Tira o " " que o Espaço digitaria (o Espaço já foi usado para abrir/fechar a prévia).
fn eat_space_text(ctx: &egui::Context) {
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t == " ")));
}

fn filtered_actions(it: Option<&Item>, filter: &str) -> Vec<ActionDef> {
    let Some(it) = it else { return vec![] };
    let w = search::words(filter);
    it.actions.iter().filter(|a| search::score(&w, &a.label, "", "") > 0).cloned().collect()
}

impl eframe::App for LauncherApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        self.screenshot_tick(&ctx);

        // Fecha ao perder o foco, como um launcher (só depois de ter tido foco).
        if self.shot.is_none() {
            let focused = ctx.input(|i| i.viewport().focused);
            if self.on_focus(focused) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        self.keys(&ctx);
        self.refresh_visible();
        if self.preview_on_start && !self.visible.is_empty() {
            self.preview_on_start = false;
            let it = self.visible[self.selected].clone();
            self.mode = Mode::Preview(PreviewState::new(it));
        }
        self.preview_tick(&ctx);

        let full = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect(full.shrink(0.5), CornerRadius::same(14), BASE, Stroke::new(1.0, HL_MED), egui::StrokeKind::Inside);

        let search_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), SEARCH_H));
        let scopes_rect = Rect::from_min_size(Pos2::new(full.min.x, search_rect.max.y), Vec2::new(full.width(), SCOPES_H));
        let footer_rect = Rect::from_min_max(Pos2::new(full.min.x, full.max.y - FOOTER_H), full.max);
        let body_rect = Rect::from_min_max(Pos2::new(full.min.x, scopes_rect.max.y), Pos2::new(full.max.x, footer_rect.min.y));

        self.draw_search(ui, search_rect);
        painter.hline(full.x_range().shrink(1.0), search_rect.max.y, Stroke::new(1.0, HL_MED));
        self.draw_scopes(ui, scopes_rect);

        match &self.mode {
            Mode::Form { .. } => self.draw_form(ui, body_rect),
            Mode::Settings(_) => self.draw_settings(ui, body_rect),
            Mode::Preview(_) => {
                let split = body_rect.min.x + (body_rect.width() * 0.38).round();
                let left = Rect::from_min_max(body_rect.min, Pos2::new(split, body_rect.max.y));
                let right = Rect::from_min_max(Pos2::new(split, body_rect.min.y), body_rect.max);
                self.draw_list(ui, left);
                ui.painter().vline(split, body_rect.y_range(), Stroke::new(1.0, HL_MED));
                self.draw_preview(ui, right);
            }
            _ => self.draw_list(ui, body_rect),
        }
        self.draw_footer(ui, footer_rect);
        if matches!(self.mode, Mode::Actions { .. }) {
            self.draw_actions(ui, body_rect);
        }

        if matches!(self.mode, Mode::Preview(_)) {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if self.busy.is_some() || self.loading || self.toast.as_ref().map(|t| t.2.elapsed() < Duration::from_secs(6)).unwrap_or(false) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

// ----------------------------------------------------------------------------------------------
// Desenho
// ----------------------------------------------------------------------------------------------

impl LauncherApp {
    fn draw_search(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter();
        // lupa
        let c = Pos2::new(rect.min.x + 30.0, rect.center().y - 1.0);
        p.circle_stroke(c, 7.5, Stroke::new(2.0, SUBTLE));
        p.line_segment([c + Vec2::new(5.5, 5.5), c + Vec2::new(10.5, 10.5)], Stroke::new(2.2, SUBTLE));

        let chip_w = 0.0;
        let edit_rect = Rect::from_min_max(Pos2::new(rect.min.x + 52.0, rect.min.y + 14.0), Pos2::new(rect.max.x - 20.0 - chip_w, rect.max.y - 14.0));
        if matches!(self.mode, Mode::Settings(_)) {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            child.label(egui::RichText::new(i18n::t("Configurações")).font(FontId::proportional(21.0)).color(TEXT));
            child.add_space(10.0);
            child.label(egui::RichText::new(crate::config::path().display().to_string().replace(&crate::model::home().display().to_string(), "~")).font(FontId::monospace(13.0)).color(MUTED));
            return;
        }
        let in_form = matches!(self.mode, Mode::Form { .. });
        let in_actions = matches!(self.mode, Mode::Actions { .. });
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
        if in_form {
            if let Mode::Form { cmd, .. } = &self.mode {
                let label = items::pt_label(cmd).unwrap_or_else(|| cmd.clone());
                child.label(egui::RichText::new(label).font(FontId::proportional(21.0)).color(TEXT));
                child.add_space(10.0);
                child.label(egui::RichText::new(cmd.as_str()).font(FontId::monospace(13.0)).color(MUTED));
            }
            return;
        }
        let hint = if self.loading { i18n::t("Lendo o Herdr…") } else if self.has_orca { i18n::t("Buscar sessões, conversas, agentes, spaces, tabs ou comandos…") } else { i18n::t("Buscar sessões hibernadas, agentes, spaces, tabs ou comandos…") };
        let id = Id::new("busca");
        let before = self.query.clone();
        let resp = child.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(id)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(20.0))
                .text_color(TEXT)
                .hint_text(egui::RichText::new(hint).color(MUTED).font(FontId::proportional(20.0)))
                .desired_width(edit_rect.width()),
        );
        let _ = in_actions;
        if matches!(self.mode, Mode::List) && !resp.has_focus() {
            resp.request_focus();
        }
        if self.query != before {
            self.navigating = false;
            self.selected = 0;
            self.scroll_to_sel = true;
            self.confirm = None;
        }
    }

    fn draw_scopes(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter().clone();
        if matches!(self.mode, Mode::Settings(_)) {
            p.text(Pos2::new(rect.min.x + 24.0, rect.center().y), Align2::LEFT_CENTER, i18n::t("Mude o que quiser e salve. Nada vale antes de salvar."), FontId::proportional(13.0), SUBTLE);
            return;
        }
        // engrenagem à direita: abre as configurações
        let gear = Rect::from_center_size(Pos2::new(rect.max.x - 28.0, rect.center().y), Vec2::splat(26.0));
        let gresp = ui.interact(gear, Id::new("engrenagem"), Sense::click()).on_hover_text(tr!("Configurações ({})", crate::model::key(",")));
        if gresp.hovered() {
            p.rect_filled(gear, CornerRadius::same(13), OVERLAY);
        }
        draw_gear(&p, gear.center(), if gresp.hovered() { TEXT } else { SUBTLE });
        if gresp.clicked() {
            self.mode = Mode::Settings(SettingsState::new());
            return;
        }
        let rect = Rect::from_min_max(rect.min, Pos2::new(gear.min.x - 4.0, rect.max.y));
        let mut x = rect.min.x + 16.0;
        let y = rect.center().y;
        for (i, sc) in self.scopes().iter().enumerate() {
            let count = match sc {
                Scope::All => None,
                Scope::Hibernated => self.counts.get(&Kind::Hibernated).copied(),
                Scope::Agents => self.counts.get(&Kind::Agent).copied(),
                Scope::Spaces => Some(self.counts.get(&Kind::Space).copied().unwrap_or(0) + self.counts.get(&Kind::Recent).copied().unwrap_or(0)),
                Scope::Tabs => self.counts.get(&Kind::Tab).copied(),
                Scope::Commands => self.counts.get(&Kind::Command).copied(),
                Scope::Conversations => self.counts.get(&Kind::Conversation).copied(),
            };
            let count = match sc {
                Scope::Conversations if self.conv.busy() => Some("…".to_string()),
                _ => count.map(|c| c.to_string()),
            };
            let active = *sc == self.scope;
            let font = FontId::proportional(13.0);
            let label_g = p.layout_no_wrap(sc.label().to_string(), font.clone(), if active { BASE } else { SUBTLE });
            let count_g = count.map(|c| p.layout_no_wrap(c, FontId::proportional(12.0), if active { BASE } else { MUTED }));
            let w = 20.0 + label_g.size().x + count_g.as_ref().map(|g| g.size().x + 7.0).unwrap_or(0.0);
            let r = Rect::from_center_size(Pos2::new(x + w / 2.0, y), Vec2::new(w, 26.0));
            let resp = ui.interact(r, Id::new(("escopo", i)), Sense::click());
            let fill = if active { IRIS } else if resp.hovered() { OVERLAY } else { SURFACE };
            p.rect_filled(r, CornerRadius::same(13), fill);
            p.galley(Pos2::new(r.min.x + 10.0, y - label_g.size().y / 2.0), label_g.clone(), TEXT);
            if let Some(g) = count_g {
                p.galley(Pos2::new(r.min.x + 17.0 + label_g.size().x, y - g.size().y / 2.0), g, TEXT);
            }
            if resp.clicked() {
                self.scope = *sc;
                self.selected = 0;
            }
            x += w + 8.0;
        }
        // dica à direita
        let g = p.layout_no_wrap(i18n::t("tab troca o filtro").into(), FontId::proportional(12.0), MUTED);
        if x + g.size().x + 20.0 < rect.max.x && matches!(self.mode, Mode::List) {
            p.galley(Pos2::new(rect.max.x - 16.0 - g.size().x, y - g.size().y / 2.0), g, MUTED);
        }
    }

    fn draw_list(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(8.0, 4.0))));
        if self.visible.is_empty() {
            let msg = if self.scope == Scope::Conversations && !self.loading {
                match &self.conv.state {
                    orca::State::Idle => i18n::t("Digite ao menos 3 letras para procurar no texto das conversas").to_string(),
                    orca::State::Waiting(_) | orca::State::Searching => i18n::t("Procurando nas conversas…").to_string(),
                    orca::State::Failed(e) => e.clone(),
                    orca::State::Done(_) => tr!("Nenhuma conversa com “{}”", self.query.trim()),
                }
            } else if self.loading {
                i18n::t("Lendo spaces, tabs, agentes e hibernadas…").to_string()
            } else if self.query.is_empty() {
                i18n::t("Nada aqui. O Herdr está aberto?").to_string()
            } else {
                tr!("Nada encontrado para “{}”", self.query)
            };
            child.painter().text(rect.center(), Align2::CENTER_CENTER, msg, FontId::proportional(15.0), MUTED);
            return;
        }
        let selected = self.selected;
        let scroll_to = std::mem::take(&mut self.scroll_to_sel);
        let mut clicked: Option<(usize, bool)> = None;
        let mut hovered_sel: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let w = ui.available_width();
            for row in &self.rows {
                match row {
                    Row::Header(title, total) => {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, HEADER_H), Sense::hover());
                        let p = ui.painter();
                        let g = p.layout_no_wrap(title.to_string(), FontId::proportional(12.0), SUBTLE);
                        let gy = r.max.y - 9.0 - g.size().y;
                        let gw = g.size().x;
                        p.galley(Pos2::new(r.min.x + 10.0, gy), g, SUBTLE);
                        p.text(Pos2::new(r.min.x + 18.0 + gw, r.max.y - 9.0), Align2::LEFT_BOTTOM, total.to_string(), FontId::proportional(11.5), MUTED);
                    }
                    Row::Item(i) => {
                        let it = &self.visible[*i];
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, ROW_H), Sense::click());
                        let is_sel = *i == selected;
                        if is_sel && scroll_to {
                            ui.scroll_to_rect(r.expand2(Vec2::new(0.0, HEADER_H)), None);
                        }
                        if resp.hovered() && ui.input(|i| i.pointer.delta().length_sq() > 0.0) {
                            hovered_sel = Some(*i);
                        }
                        if resp.clicked() {
                            clicked = Some((*i, false));
                        }
                        if resp.double_clicked() {
                            clicked = Some((*i, true));
                        }
                        draw_row(ui, r, it, is_sel);
                    }
                }
            }
            ui.add_space(6.0);
        });
        if let Some(h) = hovered_sel {
            if matches!(self.mode, Mode::List) {
                self.selected = h;
            }
        }
        if let Some((i, run)) = clicked {
            self.selected = i;
            self.mode = Mode::List;
            if run {
                if let Some(it) = self.visible.get(i).cloned() {
                    if let Some(def) = it.actions.first().cloned() {
                        let ctx = ui.ctx().clone();
                        self.trigger(&ctx, def, Self::item_key(&it));
                    }
                }
            }
        }
    }

    /// Busca o conteúdo da prévia (terminal: de novo a cada 1,5 s; hibernada: uma vez).
    fn preview_tick(&mut self, ctx: &egui::Context) {
        let demo = self.demo;
        let Mode::Preview(p) = &mut self.mode else { return };
        if p.loading {
            return;
        }
        let due = match (&p.item.preview, p.fetched) {
            (Preview::Text(_), _) => false,
            (_, None) => true,
            (Preview::Terminal { .. }, Some(t)) => t.elapsed() > Duration::from_millis(1500),
            (Preview::Hibernated { .. } | Preview::Conversation(_), Some(_)) => false,
        };
        if !due {
            return;
        }
        p.loading = true;
        let src = p.item.preview.clone();
        let key = p.key.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match &src {
                Preview::Terminal { id, .. } if demo => Ok(exec::clean_screen(&demo_screen(id))),
                Preview::Hibernated { .. } if demo => Ok(demo_transcript()),
                Preview::Conversation(_) if demo => Ok(demo_conversation()),
                Preview::Terminal { id, .. } => exec::read_terminal(id),
                Preview::Hibernated { session, .. } => exec::read_transcript(session),
                Preview::Conversation(c) => exec::read_conversation(c),
                Preview::Text(t) => Ok(t.clone()),
            };
            let _ = tx.send(Msg::Preview { key, result });
            ctx.request_repaint();
        });
    }

    fn draw_preview(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let busy = self.busy.is_some();
        let Mode::Preview(p) = &mut self.mode else { return };
        let inner = rect.shrink2(Vec2::new(14.0, 8.0));
        let painter = ui.painter().clone();

        // cabeçalho
        let head = Rect::from_min_size(inner.min, Vec2::new(inner.width(), 40.0));
        let (bg, fg, glyph) = badge_style(p.item.badge);
        let br = Rect::from_center_size(Pos2::new(head.min.x + 14.0, head.center().y), Vec2::splat(26.0));
        painter.rect_filled(br, CornerRadius::same(7), bg);
        draw_glyph(&painter, br, glyph, fg);
        let mut right = head.max.x;
        if matches!(p.item.preview, Preview::Terminal { .. }) {
            let g = painter.layout_no_wrap(i18n::t("ao vivo").into(), FontId::proportional(11.5), FOAM);
            let x = right - g.size().x;
            painter.galley(Pos2::new(x, head.center().y - g.size().y / 2.0), g, FOAM);
            let t = ui.input(|i| i.time);
            let a = (0.55 + 0.45 * (t * 3.0).sin()) as f32;
            painter.circle_filled(Pos2::new(x - 8.0, head.center().y), 3.5, FOAM.gamma_multiply(a));
            right = x - 18.0;
        }
        let format_chip = match &p.item.preview {
            Preview::Terminal { .. } => None,
            _ if p.text.is_empty() => None,
            _ if p.is_markdown() && !p.raw => Some((i18n::t("markdown"), IRIS)),
            _ if p.is_markdown() => Some((i18n::t("markdown cru"), MUTED)),
            _ => Some((i18n::t("texto simples"), MUTED)),
        };
        if let Some((label, col)) = format_chip {
            let g = painter.layout_no_wrap(label.into(), FontId::proportional(11.0), col);
            let pr = Rect::from_min_size(Pos2::new(right - g.size().x - 14.0, head.center().y - 10.0), Vec2::new(g.size().x + 14.0, 20.0));
            painter.rect_stroke(pr, CornerRadius::same(10), Stroke::new(1.0, col.gamma_multiply(0.5)), egui::StrokeKind::Inside);
            painter.galley(Pos2::new(pr.min.x + 7.0, head.center().y - g.size().y / 2.0), g, col);
            right = pr.min.x - 8.0;
        }
        if let Some((text, accent)) = &p.item.accessory {
            let col = accent_color(*accent);
            let g = painter.layout_no_wrap(text.clone(), FontId::proportional(11.5), col);
            let pr = Rect::from_min_size(Pos2::new(right - g.size().x - 14.0, head.center().y - 10.0), Vec2::new(g.size().x + 14.0, 20.0));
            painter.rect_filled(pr, CornerRadius::same(10), col.gamma_multiply(0.14));
            painter.galley(Pos2::new(pr.min.x + 7.0, head.center().y - g.size().y / 2.0), g, col);
            right = pr.min.x - 8.0;
        }
        let tg = elided(ui, &p.item.title, FontId::proportional(14.0), TEXT, (right - br.max.x - 10.0).max(40.0));
        painter.galley(Pos2::new(br.max.x + 10.0, head.center().y - tg.size().y / 2.0), tg, TEXT);

        // caixa de mensagem (só sessões)
        let compose_h = if p.is_session() { 64.0 } else { 0.0 };
        let content = Rect::from_min_max(Pos2::new(inner.min.x, head.max.y + 4.0), Pos2::new(inner.max.x, inner.max.y - compose_h));
        painter.rect_filled(content, CornerRadius::same(8), Color32::from_rgb(0x1d, 0x1b, 0x2d));

        let text_rect = content.shrink2(Vec2::new(10.0, 8.0));
        if p.text.is_empty() && p.error.is_none() {
            painter.text(text_rect.center(), Align2::CENTER_CENTER, i18n::t("Lendo…"), FontId::proportional(13.0), MUTED);
        } else {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect));
            // Conversa achada pelo texto começa no trecho; as outras, no fim (o mais recente).
            let stick = match &p.item.preview {
                Preview::Text(_) => false,
                Preview::Conversation(c) => c.at.is_none(),
                _ => true,
            };
            egui::ScrollArea::vertical()
                .id_salt(("previa", p.key.as_str()))
                .auto_shrink([false, false])
                .stick_to_bottom(stick)
                .show(&mut child, |ui| {
                    if let Some(e) = &p.error {
                        ui.label(egui::RichText::new(e).color(LOVE).size(12.5));
                    }
                    if p.is_markdown() && !p.raw {
                        crate::markdown::show(ui, &p.text);
                    } else {
                        let font = if matches!(p.item.preview, Preview::Text(_)) { FontId::proportional(13.0) } else { FontId::monospace(11.5) };
                        ui.add(egui::Label::new(egui::RichText::new(&p.text).font(font).color(SUBTLE)).wrap());
                    }
                });
        }

        if p.is_session() {
            let cr = Rect::from_min_max(Pos2::new(inner.min.x, inner.max.y - compose_h + 8.0), inner.max);
            let hint = match &p.item.preview {
                Preview::Hibernated { .. } => i18n::t("Escreva para acordar a sessão e mandar… (enter envia)"),
                Preview::Conversation(c) if matches!(c.reply, items::Reply::Wake(_)) => i18n::t("Escreva para acordar a sessão e mandar… (enter envia)"),
                Preview::Conversation(c) if matches!(c.reply, items::Reply::Resume(_)) => i18n::t("Escreva para retomar a conversa e mandar… (enter envia)"),
                Preview::Conversation(c) if matches!(c.reply, items::Reply::Copy(_)) => i18n::t("Escreva para continuar numa cópia no Herdr… (enter envia)"),
                _ => i18n::t("Mensagem para esta sessão… (enter envia, shift enter quebra linha)"),
            };
            let frame = egui::Frame::NONE
                .fill(SURFACE)
                .stroke(Stroke::new(1.0, if p.compose.is_empty() { HL_MED } else { IRIS }))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(10, 8));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
            let resp = child.add_enabled(
                !busy,
                egui::TextEdit::multiline(&mut p.compose)
                    .id(Id::new("mensagem"))
                    .frame(frame)
                    .font(FontId::proportional(14.0))
                    .text_color(TEXT)
                    .hint_text(egui::RichText::new(hint).color(MUTED))
                    .desired_rows(2)
                    .desired_width(cr.width()),
            );
            if !resp.has_focus() && !busy {
                resp.request_focus();
            }
        }
    }

    fn draw_actions(&mut self, ui: &mut egui::Ui, body: Rect) {
        let Some(it) = self.visible.get(self.selected).cloned() else {
            if !self.conv.busy() {
                self.mode = Mode::List;
            }
            return;
        };
        let (sel, filter) = match &mut self.mode {
            Mode::Actions { sel, filter } => (*sel, filter.clone()),
            _ => return,
        };
        let acts = filtered_actions(Some(&it), &filter);
        let w = 330.0;
        let row = 36.0;
        let help_h = 46.0;
        let h = (acts.len() as f32 * row + 86.0 + help_h).min(body.height() - 12.0);
        let rect = Rect::from_min_size(Pos2::new(body.max.x - w - 12.0, body.max.y - h - 8.0), Vec2::new(w, h));
        let ctx = ui.ctx().clone();
        let mut run: Option<ActionDef> = None;
        let mut new_filter = filter.clone();
        egui::Area::new(Id::new("acoes")).order(egui::Order::Foreground).fixed_pos(rect.min).show(&ctx, |ui| {
            let p = ui.painter();
            p.add(egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(140) }.as_shape(rect, CornerRadius::same(12)));
            p.rect(rect, CornerRadius::same(12), SURFACE, Stroke::new(1.0, HL_HIGH), egui::StrokeKind::Inside);
            // título
            let tg = elided(ui, &it.title, FontId::proportional(12.5), SUBTLE, w - 28.0);
            p.galley(Pos2::new(rect.min.x + 14.0, rect.min.y + 12.0), tg, SUBTLE);
            let mut y = rect.min.y + 36.0;
            let avail = (rect.height() - 36.0 - help_h - 44.0).max(row);
            let fit = ((avail / row).floor() as usize).max(1);
            let start = if sel + 1 > fit { sel + 1 - fit } else { 0 };
            for (i, a) in acts.iter().enumerate().skip(start).take(fit) {
                let r = Rect::from_min_size(Pos2::new(rect.min.x + 6.0, y), Vec2::new(w - 12.0, row - 2.0));
                let resp = ui.interact(r, Id::new(("acao", i)), Sense::click());
                let pending = self.confirm.as_ref().map(|(_, l)| l == &a.label).unwrap_or(false);
                if i == sel || resp.hovered() {
                    p.rect_filled(r, CornerRadius::same(8), if pending { LOVE.gamma_multiply(0.25) } else { OVERLAY });
                }
                let color = if a.tone == Tone::Danger { LOVE } else { TEXT };
                let label = if pending { tr!("{}  ·  Enter de novo confirma", a.label) } else { a.label.clone() };
                let g = elided(ui, &label, FontId::proportional(14.0), color, w - 80.0);
                p.galley(Pos2::new(r.min.x + 10.0, r.center().y - g.size().y / 2.0), g, color);
                let more_below = i + 1 == start + fit && start + fit < acts.len();
                if more_below {
                    p.text(Pos2::new(r.max.x - 10.0, r.max.y - 1.0), Align2::RIGHT_BOTTOM, tr!("+{} abaixo", acts.len() - start - fit), FontId::proportional(10.5), MUTED);
                }
                let hint = match i {
                    0 if filter.is_empty() => "enter",
                    1 if filter.is_empty() => if cfg!(target_os = "macos") { "⌘ enter" } else { "ctrl enter" },
                    _ => "",
                };
                if !hint.is_empty() {
                    p.text(Pos2::new(r.max.x - 10.0, r.center().y), Align2::RIGHT_CENTER, hint, FontId::proportional(13.0), MUTED);
                }
                if resp.clicked() {
                    run = Some(a.clone());
                }
                y += row;
            }
            // explicação da ação destacada
            if let Some(a) = acts.get(sel) {
                let hr = Rect::from_min_max(Pos2::new(rect.min.x + 14.0, rect.max.y - 40.0 - help_h), Pos2::new(rect.max.x - 14.0, rect.max.y - 44.0));
                p.hline(rect.x_range().shrink(1.0), hr.min.y - 2.0, Stroke::new(1.0, HL_MED));
                let mut job = LayoutJob::single_section(a.help_text(), TextFormat { font_id: FontId::proportional(12.0), color: SUBTLE, ..Default::default() });
                job.wrap.max_width = hr.width();
                job.wrap.max_rows = 2;
                job.wrap.overflow_character = Some('…');
                let g = p.layout_job(job);
                p.galley(Pos2::new(hr.min.x, hr.center().y - g.size().y / 2.0), g, SUBTLE);
            }
            // filtro das ações
            let fr = Rect::from_min_max(Pos2::new(rect.min.x + 1.0, rect.max.y - 40.0), Pos2::new(rect.max.x - 1.0, rect.max.y - 1.0));
            p.hline(fr.x_range(), fr.min.y, Stroke::new(1.0, HL_MED));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(fr.shrink2(Vec2::new(14.0, 9.0))));
            let resp = c.add(
                egui::TextEdit::singleline(&mut new_filter)
                    .id(Id::new("filtro-acoes"))
                    .frame(egui::Frame::NONE)
                    .font(FontId::proportional(14.0))
                    .text_color(TEXT)
                    .hint_text(egui::RichText::new(i18n::t("Buscar ações…")).color(MUTED))
                    .desired_width(fr.width() - 28.0),
            );
            if !resp.has_focus() {
                resp.request_focus();
            }
        });
        if let Mode::Actions { filter, sel } = &mut self.mode {
            if *filter != new_filter {
                *filter = new_filter;
                *sel = 0;
            }
        }
        if let Some(def) = run {
            self.trigger(&ctx, def, Self::item_key(&it));
        }
    }

    fn save_settings(&mut self) {
        let Mode::Settings(st) = &mut self.mode else { return };
        if st.draft == st.original {
            self.mode = Mode::List;
            self.toast = Some((i18n::t("Nada mudou").into(), true, Instant::now()));
            return;
        }
        if self.demo {
            st.msg = Some((i18n::t("Demonstração: nada foi salvo").into(), true));
            return;
        }
        let (draft, orig) = (st.draft.clone(), st.original.clone());
        if let Err(e) = crate::config::save(&draft) {
            st.msg = Some((e, false));
            return;
        }
        let mut msg = i18n::t("Configurações salvas").to_string();
        let mut ok = true;
        if draft.shortcut_key != orig.shortcut_key {
            match crate::config::apply_shortcut(&draft.shortcut_key) {
                Ok(m) => msg = format!("{msg}; {m}"),
                Err(e) => {
                    msg = tr!("{}, mas o atalho não mudou: {}", msg, e);
                    ok = false;
                }
            }
        }
        self.set_snapshot(self.snap.clone());
        self.mode = Mode::List;
        self.selected = 0;
        self.toast = Some((msg, ok, Instant::now()));
    }

    fn draw_settings(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let has_orca = self.has_orca;
        let Mode::Settings(st) = &mut self.mode else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(24.0, 12.0))));
        let (mut save, mut cancel) = (false, false);
        let head = |ui: &mut egui::Ui, t: &str| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(t).font(FontId::new(14.0, FontFamily::Name("bold".into()))).color(TEXT));
        };
        let note = |ui: &mut egui::Ui, t: &str| {
            ui.label(egui::RichText::new(t).font(FontId::proportional(12.5)).color(MUTED));
        };
        let chip = |ui: &mut egui::Ui, label: &str, on: bool| -> egui::Response {
            let font = FontId::proportional(13.5);
            let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), if on { BASE } else { TEXT });
            let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 22.0, 28.0), Sense::click());
            let fill = if on { IRIS } else if resp.hovered() { OVERLAY } else { SURFACE };
            ui.painter().rect_filled(r, CornerRadius::same(14), fill);
            ui.painter().galley(Pos2::new(r.min.x + 11.0, r.center().y - g.size().y / 2.0), g, TEXT);
            resp
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);

            head(ui, "Idioma / Language");
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                for (v, name) in i18n::CHOICES {
                    let text = if v == "auto" { i18n::t("Automático").to_string() } else { name.to_string() };
                    if chip(ui, &text, st.draft.language == v).clicked() {
                        st.draft.language = v.into();
                    }
                }
            });
            note(ui, i18n::t("Automático segue o idioma do sistema."));

            head(ui, i18n::t("Atalho para abrir e fechar"));
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                ui.label(egui::RichText::new("Hyper +").font(FontId::proportional(13.5)).color(SUBTLE));
                for (k, l) in crate::config::KEYS {
                    if chip(ui, l, st.draft.shortcut_key == k).clicked() {
                        st.draft.shortcut_key = k.into();
                    }
                }
            });
            note(ui, if cfg!(target_os = "macos") {
                i18n::t("Hyper é o Caps Lock (Karabiner). Ao salvar, a regra do Karabiner muda sozinha.")
            } else {
                i18n::t("Hyper é o Caps Lock (keyd). Ao salvar, o Hyprland recarrega com a tecla nova.")
            });

            head(ui, i18n::t("Como o Claude novo abre"));
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                for (m, tag, _) in crate::config::MODES {
                    if chip(ui, i18n::t(tag), st.draft.claude_mode == m).clicked() {
                        st.draft.claude_mode = m.into();
                    }
                }
            });
            note(ui, &tr!("Roda: {}   ·   a outra opção fica no menu de ações ({})", st.draft.claude_argv().join(" "), crate::model::key("K")));

            head(ui, i18n::t("Space onde o Claude novo abre"));
            ui.add(
                egui::TextEdit::singleline(&mut st.draft.default_space)
                    .hint_text(egui::RichText::new(i18n::t("vazio = o space que está na tela")).color(MUTED))
                    .font(FontId::proportional(14.0))
                    .desired_width(320.0),
            );
            note(ui, i18n::t("Nome ou pasta do space (basta uma palavra dele)."));

            head(ui, i18n::t("Ordem dos grupos na lista"));
            let n = st.draft.group_order.len();
            let mut swap: Option<(usize, usize)> = None;
            for i in 0..n {
                ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                    ui.label(egui::RichText::new(format!("{}.", i + 1)).font(FontId::proportional(13.5)).color(MUTED));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(200.0, 24.0), Sense::hover());
                    ui.painter().text(Pos2::new(r.min.x, r.center().y), Align2::LEFT_CENTER, group_label(&st.draft.group_order[i]), FontId::proportional(14.0), TEXT);
                    if ui.add_enabled(i > 0, egui::Button::new(i18n::t("subir")).small()).clicked() {
                        swap = Some((i, i - 1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new(i18n::t("descer")).small()).clicked() {
                        swap = Some((i, i + 1));
                    }
                });
            }
            if let Some((a, b)) = swap {
                st.draft.group_order.swap(a, b);
            }
            note(ui, i18n::t("“Criar” fica sempre no topo quando a busca está vazia."));

            head(ui, i18n::t("Título das tabs novas"));
            ui.checkbox(&mut st.draft.auto_title, egui::RichText::new(i18n::t("Uma IA dá à tab o nome do assunto do pedido")).font(FontId::proportional(14.0)).color(TEXT));
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                ui.label(egui::RichText::new(i18n::t("Modelo")).font(FontId::proportional(13.5)).color(SUBTLE));
                ui.add_enabled(st.draft.auto_title, egui::TextEdit::singleline(&mut st.draft.title_model).font(FontId::proportional(14.0)).desired_width(120.0));
            });

            if has_orca {
                head(ui, i18n::t("Pastas reservadas na busca em conversas"));
                let field = egui::TextEdit::singleline(&mut st.private)
                    .hint_text(egui::RichText::new(i18n::t("ex. Clientes, Contabilidade")).color(MUTED))
                    .font(FontId::proportional(14.0))
                    .desired_width(320.0);
                if ui.add(field).changed() {
                    st.draft.private_folders = split_folders(&st.private);
                }
                note(ui, i18n::t("Conversas dessas pastas aparecem sem título e sem trecho. Basta parte do nome da pasta."));
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                if chip(ui, &tr!("Salvar  {}", crate::model::key("S")), true).clicked() {
                    save = true;
                }
                if chip(ui, i18n::t("Cancelar  esc"), false).clicked() {
                    cancel = true;
                }
            });
            if let Some((m, ok)) = &st.msg {
                ui.label(egui::RichText::new(m).font(FontId::proportional(13.0)).color(if *ok { FOAM } else { LOVE }));
            }
        });
        if save {
            self.save_settings();
        } else if cancel {
            self.mode = Mode::List;
        }
    }

    fn draw_form(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let Mode::Form { about, fields, focus, first, .. } = &mut self.mode else { return };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(28.0, 16.0))));
        child.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
        if !about.is_empty() {
            child.add(egui::Label::new(egui::RichText::new(about.as_str()).color(SUBTLE).size(13.0)).wrap());
            child.add_space(10.0);
        }
        let focus_now = *focus;
        let want_focus = *first || true;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
            for (i, f) in fields.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&f.name).color(if i == focus_now { IRIS } else { TEXT }).size(13.5));
                    if f.required {
                        ui.label(egui::RichText::new(i18n::t("obrigatório")).color(LOVE).size(11.5));
                    }
                    if let Some(h) = field_hint(&f.name) {
                        ui.label(egui::RichText::new(h).color(MUTED).size(11.5));
                    }
                });
                let id = Id::new(("campo", i));
                let frame = egui::Frame::NONE
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0, if i == focus_now { IRIS } else { HL_MED }))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 7));
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut f.value)
                        .id(id)
                        .frame(frame)
                        .font(FontId::proportional(14.5))
                        .text_color(TEXT)
                        .desired_width(f32::INFINITY),
                );
                if resp.clicked() || resp.gained_focus() {
                    *focus = i;
                }
                if i == focus_now && want_focus && !resp.has_focus() {
                    resp.request_focus();
                }
                ui.add_space(8.0);
            }
        });
        *first = false;
    }

    fn draw_footer(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect.shrink(1.0), CornerRadius { nw: 0, ne: 0, sw: 13, se: 13 }, SURFACE);
        p.hline(rect.x_range().shrink(1.0), rect.min.y, Stroke::new(1.0, HL_MED));
        let y = rect.center().y;

        // esquerda: marca + estado
        let mark = Rect::from_center_size(Pos2::new(rect.min.x + 26.0, y), Vec2::splat(20.0));
        p.rect_filled(mark, CornerRadius::same(6), IRIS);
        p.text(mark.center(), Align2::CENTER_CENTER, "C", FontId::new(13.0, FontFamily::Name("bold".into())), BASE);

        let mut left_x = mark.max.x + 10.0;
        let (status, color) = if let Some((b, since)) = &self.busy {
            let sp = Rect::from_center_size(Pos2::new(left_x + 7.0, y), Vec2::splat(14.0));
            ui.put(sp, egui::Spinner::new().size(14.0).color(GOLD));
            left_x += 22.0;
            let secs = since.elapsed().as_secs();
            (if secs >= 2 { format!("{b} {secs}s") } else { b.clone() }, GOLD)
        } else if let Some((t, ok, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(if *ok { 4 } else { 10 }) || self.confirm.is_some() || self.unseen_error {
                (t.clone(), if *ok { FOAM } else { LOVE })
            } else {
                (self.idle_status(), MUTED)
            }
        } else {
            (self.idle_status(), MUTED)
        };

        // direita: dicas
        let mut hints: Vec<(String, String)> = Vec::new();
        match &self.mode {
            Mode::List => {
                if let Some(it) = self.selected_item() {
                    if let Some(a) = it.actions.first() {
                        hints.push((a.label.clone(), "enter".into()));
                    }
                    if it.actions.len() > 1 {
                        hints.push((i18n::t("Ações").into(), crate::model::key("K")));
                    }
                }
            }
            Mode::Actions { .. } => {
                hints.push((i18n::t("Rodar").into(), "enter".into()));
                hints.push((i18n::t("Voltar").into(), "esc".into()));
            }
            Mode::Preview(p) => {
                if p.is_session() && !p.compose.trim().is_empty() {
                    hints.push((i18n::t("Enviar").into(), "enter".into()));
                    hints.push((i18n::t("Nova linha").into(), "shift enter".into()));
                } else {
                    if let Some(a) = p.item.actions.first().filter(|a| !matches!(a.action, Action::Compose)) {
                        hints.push((a.label.clone(), "enter".into()));
                    }
                    hints.push((i18n::t("Fechar").into(), i18n::t("espaço").into()));
                }
                hints.push((i18n::t("Ações").into(), crate::model::key("K")));
            }
            Mode::Settings(_) => {
                hints.push((i18n::t("Salvar").into(), crate::model::key("S")));
                hints.push((i18n::t("Voltar sem salvar").into(), "esc".into()));
            }
            Mode::Form { .. } => {
                hints.push((i18n::t("Rodar").into(), "enter".into()));
                hints.push((i18n::t("Próximo campo").into(), "tab".into()));
                hints.push((i18n::t("Voltar").into(), "esc".into()));
            }
        }
        let mut x = rect.max.x - 14.0;
        for (label, key) in hints.iter().rev() {
            let kg = p.layout_no_wrap(key.clone(), FontId::proportional(12.0), SUBTLE);
            let kr = Rect::from_min_size(Pos2::new(x - kg.size().x - 12.0, y - 10.0), Vec2::new(kg.size().x + 12.0, 20.0));
            p.rect_filled(kr, CornerRadius::same(5), OVERLAY);
            p.galley(Pos2::new(kr.min.x + 6.0, y - kg.size().y / 2.0), kg, SUBTLE);
            let lg = p.layout_no_wrap(label.clone(), FontId::proportional(13.0), TEXT);
            let lx = kr.min.x - 8.0 - lg.size().x;
            p.galley(Pos2::new(lx, y - lg.size().y / 2.0), lg, TEXT);
            x = lx - 16.0;
        }
        let g = elided(ui, &status, FontId::proportional(12.5), color, (x - left_x - 8.0).max(40.0));
        p.galley(Pos2::new(left_x, y - g.size().y / 2.0), g, color);
    }

    /// Sem aviso pendente: diz o que o Enter faz no item selecionado (ou o resumo do Herdr).
    fn idle_status(&self) -> String {
        match &self.mode {
            Mode::List => {
                if let Some(a) = self.selected_item().and_then(|it| it.actions.first()) {
                    return tr!("Enter: {}", a.help_text());
                }
            }
            Mode::Actions { sel, filter } => {
                let acts = filtered_actions(self.selected_item(), filter);
                if let Some(a) = acts.get(*sel) {
                    return a.help_text();
                }
            }
            Mode::Form { def, .. } => return def.help_text(),
            Mode::Settings(st) => {
                if let Some((m, _)) = &st.msg {
                    return m.clone();
                }
                return if st.draft == st.original { i18n::t("Nada mudou ainda").into() } else { i18n::t("Há mudanças não salvas").into() };
            }
            Mode::Preview(p) => {
                let md = if p.is_markdown() { if p.raw { tr!(" · {} formata", crate::model::key("M")) } else { tr!(" · {} mostra cru", crate::model::key("M")) } } else { String::new() };
                return match &p.item.preview {
                    Preview::Terminal { .. } => i18n::t("Ao vivo, atualiza sozinho · escreva embaixo para mandar à sessão · ↑↓ trocam de item").into(),
                    Preview::Hibernated { .. } => tr!("Últimas mensagens antes de hibernar{}", md),
                    Preview::Conversation(c) if c.at.is_some() => tr!("A partir da mensagem encontrada{}", md),
                    Preview::Conversation(_) => tr!("Últimas mensagens da conversa{}", md),
                    Preview::Text(_) => tr!("Prévia{} · ↑↓ trocam de item · esc fecha", md),
                };
            }
        }
        self.default_status()
    }

    fn default_status(&self) -> String {
        if self.loading {
            return i18n::t("Lendo o Herdr…").into();
        }
        if let Some(p) = self.snap.problems.first() {
            return p.clone();
        }
        let ag = self.snap.terminals.len();
        let hib = self.snap.hibernated.len();
        let mb: f64 = self.snap.hibernated.iter().map(|h| h.rss_mb).sum();
        let demo = if self.demo { i18n::t("Demonstração · ") } else { "" };
        format!("{demo}{}", tr!("{} spaces · {} terminais vivos · {} hibernadas ({} GB liberados)", self.snap.spaces.len(), ag, hib, { let gb = format!("{:.1}", mb / 1024.0); if i18n::lang() == i18n::Lang::Pt { gb.replace('.', ",") } else { gb } }))
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        shot.frames += 1;
        if shot.done.load(Ordering::SeqCst) {
            if let Some(e) = shot.error.lock().unwrap().clone() {
                eprintln!("screenshot: {e}");
                std::process::exit(1);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if shot.frames == 120 && !shot.requested {
            shot.requested = true;
            let path = shot.path.clone();
            let done = shot.done.clone();
            let err = shot.error.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.resolution();
                let res = image::save_buffer(&path, img.as_raw(), w as u32, h as u32, image::ColorType::Rgba8);
                if let Err(e) = res {
                    *err.lock().unwrap() = Some(e.to_string());
                }
                done.store(true, Ordering::SeqCst);
            });
        }
        if shot.frames > 900 {
            eprintln!("screenshot: a imagem não chegou");
            std::process::exit(1);
        }
    }
}

fn draw_gear(p: &egui::Painter, c: Pos2, color: Color32) {
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let d = Vec2::new(a.cos(), a.sin());
        p.line_segment([c + d * 5.5, c + d * 8.5], Stroke::new(2.4, color));
    }
    p.circle_stroke(c, 5.5, Stroke::new(2.0, color));
    p.circle_filled(c, 1.8, color);
}

fn field_hint(name: &str) -> Option<&'static str> {
    Some(match name {
        "direction" => i18n::t("right, down, left ou up"),
        "argv" => i18n::t("lista JSON, ex. [\"claude\"]"),
        "index" => i18n::t("número (1 = primeiro)"),
        "focus" | "pinned" | "confirmed" => i18n::t("true ou false"),
        "folder" => i18n::t("caminho da pasta"),
        "args" | "props" | "layout" => i18n::t("objeto JSON"),
        "place" => i18n::t("tab, right ou down"),
        "keys" => i18n::t("ex. ctrl-b"),
        _ => return None,
    })
}

fn draw_row(ui: &egui::Ui, r: Rect, it: &Item, selected: bool) {
    let p = ui.painter();
    let inner = r.shrink2(Vec2::new(2.0, 2.0));
    if selected {
        p.rect_filled(inner, CornerRadius::same(9), OVERLAY);
    }
    // ícone
    let (bg, fg, glyph) = badge_style(it.badge);
    let br = Rect::from_center_size(Pos2::new(inner.min.x + 22.0, inner.center().y), Vec2::splat(28.0));
    p.rect_filled(br, CornerRadius::same(8), bg);
    draw_glyph(p, br, glyph, fg);

    // etiqueta à direita
    let mut right = inner.max.x - 12.0;
    if let Some((text, accent)) = &it.accessory {
        let col = accent_color(*accent);
        let g = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), col);
        let pr = Rect::from_min_size(Pos2::new(right - g.size().x - 16.0, inner.center().y - 11.0), Vec2::new(g.size().x + 16.0, 22.0));
        p.rect_filled(pr, CornerRadius::same(11), col.gamma_multiply(0.14));
        p.galley(Pos2::new(pr.min.x + 8.0, inner.center().y - g.size().y / 2.0), g, col);
        right = pr.min.x - 10.0;
    }

    let tx = br.max.x + 12.0;
    let max_w = (right - tx).max(40.0);
    let tg = elided(ui, &it.title, FontId::proportional(14.5), TEXT, max_w);
    let sub_color = if selected { SUBTLE } else { MUTED };
    let sg = match &it.preview {
        Preview::Conversation(c) if !c.excerpt.is_empty() => {
            let mut parts = vec![(format!("{} · ", it.subtitle), sub_color)];
            let near = orca::near_hit(&c.excerpt, if max_w < 320.0 { 10 } else { 60 });
            parts.extend(near.iter().map(|(text, hit)| (text.clone(), if *hit { GOLD } else { sub_color })));
            elided_parts(ui, &parts, FontId::proportional(12.0), max_w)
        }
        _ => elided(ui, &it.subtitle, FontId::proportional(12.0), sub_color, max_w),
    };
    let total = tg.size().y + 2.0 + sg.size().y;
    let top = inner.center().y - total / 2.0;
    let th = tg.size().y;
    p.galley(Pos2::new(tx, top), tg, TEXT);
    p.galley(Pos2::new(tx, top + th + 2.0), sg, MUTED);
}

#[derive(Clone, Copy)]
enum Glyph {
    Moon,
    Agent,
    Space,
    Tab,
    Clock,
    Command,
    Plus,
    Chat,
}

fn badge_style(b: Badge) -> (Color32, Color32, Glyph) {
    match b {
        Badge::Moon => (IRIS.gamma_multiply(0.22), IRIS, Glyph::Moon),
        Badge::Agent => (FOAM.gamma_multiply(0.18), FOAM, Glyph::Agent),
        Badge::Space => (PINE.gamma_multiply(0.30), FOAM, Glyph::Space),
        Badge::Tab => (ROSE.gamma_multiply(0.18), ROSE, Glyph::Tab),
        Badge::Recent => (GOLD.gamma_multiply(0.16), GOLD, Glyph::Clock),
        Badge::Command => (HL_HIGH.gamma_multiply(0.7), SUBTLE, Glyph::Command),
        Badge::Plus => (LOVE.gamma_multiply(0.18), LOVE, Glyph::Plus),
        Badge::Chat => (GOLD.gamma_multiply(0.16), GOLD, Glyph::Chat),
    }
}

/// Ícones desenhados à mão (não dependem de fonte de emoji).
fn draw_glyph(p: &egui::Painter, r: Rect, g: Glyph, c: Color32) {
    let ct = r.center();
    let st = Stroke::new(1.8, c);
    match g {
        Glyph::Moon => {
            p.circle_filled(ct, 7.5, c);
            p.circle_filled(ct + Vec2::new(3.6, -2.6), 6.6, badge_bg_behind(r, p));
            // "z" pequeno
            let z0 = ct + Vec2::new(3.0, -8.0);
            p.line_segment([z0, z0 + Vec2::new(4.0, 0.0)], Stroke::new(1.2, c));
            p.line_segment([z0 + Vec2::new(4.0, 0.0), z0 + Vec2::new(0.0, 3.5)], Stroke::new(1.2, c));
            p.line_segment([z0 + Vec2::new(0.0, 3.5), z0 + Vec2::new(4.0, 3.5)], Stroke::new(1.2, c));
        }
        Glyph::Agent => {
            let b = Rect::from_center_size(ct + Vec2::new(0.0, 1.5), Vec2::new(14.0, 11.0));
            p.rect_stroke(b, CornerRadius::same(3), st, egui::StrokeKind::Middle);
            p.circle_filled(b.center() + Vec2::new(-3.0, 0.0), 1.6, c);
            p.circle_filled(b.center() + Vec2::new(3.0, 0.0), 1.6, c);
            p.line_segment([ct + Vec2::new(0.0, -4.0), ct + Vec2::new(0.0, -7.5)], st);
            p.circle_filled(ct + Vec2::new(0.0, -8.0), 1.5, c);
        }
        Glyph::Space => {
            for (dx, dy) in [(-3.5, -3.5), (3.5, -3.5), (-3.5, 3.5), (3.5, 3.5)] {
                p.rect_filled(Rect::from_center_size(ct + Vec2::new(dx, dy), Vec2::splat(5.5)), CornerRadius::same(2), c);
            }
        }
        Glyph::Tab => {
            let b = Rect::from_center_size(ct + Vec2::new(0.0, 1.0), Vec2::new(15.0, 11.0));
            p.rect_stroke(b, CornerRadius::same(2), st, egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_min_size(b.min - Vec2::new(0.0, 3.0), Vec2::new(7.0, 4.0)), CornerRadius::same(1), c);
        }
        Glyph::Clock => {
            p.circle_stroke(ct, 7.0, st);
            p.line_segment([ct, ct + Vec2::new(0.0, -4.5)], st);
            p.line_segment([ct, ct + Vec2::new(3.5, 1.5)], st);
        }
        Glyph::Command => {
            // ">_"
            p.line_segment([ct + Vec2::new(-6.0, -4.0), ct + Vec2::new(-1.5, 0.0)], st);
            p.line_segment([ct + Vec2::new(-1.5, 0.0), ct + Vec2::new(-6.0, 4.0)], st);
            p.line_segment([ct + Vec2::new(1.0, 5.0), ct + Vec2::new(6.5, 5.0)], st);
        }
        Glyph::Plus => {
            p.line_segment([ct + Vec2::new(-5.5, 0.0), ct + Vec2::new(5.5, 0.0)], Stroke::new(2.0, c));
            p.line_segment([ct + Vec2::new(0.0, -5.5), ct + Vec2::new(0.0, 5.5)], Stroke::new(2.0, c));
        }
        Glyph::Chat => {
            // balão de fala com duas linhas de texto
            let b = Rect::from_center_size(ct + Vec2::new(0.0, -1.5), Vec2::new(16.0, 11.5));
            p.rect_stroke(b, CornerRadius::same(4), st, egui::StrokeKind::Middle);
            p.line_segment([b.left_bottom() + Vec2::new(4.0, 0.0), b.left_bottom() + Vec2::new(4.0, 4.0)], st);
            p.line_segment([b.left_bottom() + Vec2::new(4.0, 4.0), b.left_bottom() + Vec2::new(8.0, 0.0)], st);
            p.line_segment([b.center() + Vec2::new(-4.0, -1.8), b.center() + Vec2::new(4.0, -1.8)], Stroke::new(1.3, c));
            p.line_segment([b.center() + Vec2::new(-4.0, 1.8), b.center() + Vec2::new(1.5, 1.8)], Stroke::new(1.3, c));
        }
    }
}

/// Cor opaca do fundo do ícone da lua (para "recortar" o crescente).
fn badge_bg_behind(_r: Rect, _p: &egui::Painter) -> Color32 {
    // IRIS a 22% sobre o fundo (OVERLAY quando selecionado, BASE quando não); usar a média
    // dá um recorte limpo nos dois casos sem saber o estado.
    blend(blend(BASE, OVERLAY, 0.5), IRIS, 0.22)
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn accent_color(a: Accent) -> Color32 {
    match a {
        Accent::Muted => SUBTLE,
        Accent::Gold => GOLD,
        Accent::Love => LOVE,
        Accent::Foam => FOAM,
        Accent::Iris => IRIS,
        Accent::Pine => FOAM,
    }
}

fn elided(ui: &egui::Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    elided_parts(ui, &[(text.to_string(), color)], font, max_w)
}

/// Uma linha só, em pedaços de cores diferentes, com reticências no fim quando não cabe.
fn elided_parts(ui: &egui::Ui, parts: &[(String, Color32)], font: FontId, max_w: f32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    for (text, color) in parts {
        job.append(text, 0.0, TextFormat { font_id: font.clone(), color: *color, ..Default::default() });
    }
    job.wrap.max_width = max_w;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.painter().layout_job(job)
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // Fonte do sistema no macOS, quando existir; senão ficam as do egui.
    let try_font = |path: &str, index: u32| -> Option<egui::FontData> {
        let bytes = std::fs::read(path).ok()?;
        let mut fd = egui::FontData::from_owned(bytes);
        fd.index = index;
        Some(fd)
    };
    // Mac: Helvetica Neue e Apple Symbols. Omarchy/Linux: Adwaita Sans, Noto, Liberation.
    let first = |cands: &[(&str, u32)]| cands.iter().find_map(|(p, i)| try_font(p, *i));
    let regular = first(&[
        ("/System/Library/Fonts/HelveticaNeue.ttc", 0),
        ("/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf", 0),
        ("/usr/share/fonts/noto/NotoSans-Regular.ttf", 0),
        ("/usr/share/fonts/liberation/LiberationSans-Regular.ttf", 0),
    ]);
    let bold_font = first(&[
        ("/System/Library/Fonts/HelveticaNeue.ttc", 1),
        ("/usr/share/fonts/noto/NotoSans-Bold.ttf", 0),
        ("/usr/share/fonts/liberation/LiberationSans-Bold.ttf", 0),
    ]);
    let symbols = first(&[
        ("/System/Library/Fonts/Apple Symbols.ttf", 0),
        ("/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf", 0),
    ]);
    let mut prop_front: Vec<String> = Vec::new();
    if let Some(fd) = regular {
        fonts.font_data.insert("helvetica".into(), Arc::new(fd));
        prop_front.push("helvetica".into());
    }
    if let Some(fd) = bold_font {
        fonts.font_data.insert("helvetica-bold".into(), Arc::new(fd));
        fonts.families.insert(FontFamily::Name("bold".into()), vec!["helvetica-bold".into()]);
    }
    if let Some(fd) = symbols {
        fonts.font_data.insert("symbols".into(), Arc::new(fd));
        for fam in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(fam).or_default().push("symbols".into());
        }
    }
    {
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        for (i, n) in prop_front.iter().enumerate() {
            prop.insert(i, n.clone());
        }
    }
    let prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let bold = fonts.families.entry(FontFamily::Name("bold".into())).or_default();
    for n in prop {
        if !bold.contains(&n) {
            bold.push(n);
        }
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BASE;
    v.window_fill = SURFACE;
    v.extreme_bg_color = SURFACE;
    v.override_text_color = None;
    v.selection.bg_fill = IRIS.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.text_cursor.stroke = Stroke::new(2.0, IRIS);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.scroll = egui::style::ScrollStyle::floating();
    });
}

fn demo_screen(id: &str) -> String {
    tr!("> Revise o módulo de busca e proponha melhorias\n\n\
⏺ Vou ler os arquivos do módulo primeiro.\n\n\
⏺ Read(src/search.rs)\n  ⎿  Read 92 lines\n\n\
⏺ Três melhorias possíveis:\n  1. ignorar acentos na comparação\n  2. pesar mais o começo das palavras\n  3. limitar letras salteadas ao título\n\n\
  Quer que eu aplique as três?\n\n\
──────────────────────────────────────────────\n> \n──────────────────────────────────────────────\n  {} · demonstração", id)
}

fn demo_transcript() -> String {
    i18n::t("── Você ──\nMigre as notas antigas para o banco novo, mantendo as datas.\n\n\
── Claude ──\nMigrei **1.284 notas**. As datas foram preservadas.\n\n\
## O que ficou para revisar\n\
- 3 notas *sem data* (marcadas com `revisar`)\n\
- [x] índice refeito\n\
- [ ] conferir anexos\n\n\
| Origem | Notas | Situação |\n|---|---|---|\n| Antigo | 1.284 | migradas |\n| Sem data | 3 | revisar |\n\n\
> Nada foi apagado do banco antigo.\n\n\
── Você ──\nÓtimo, amanhã eu reviso as três.").into()
}

fn demo_conversation() -> String {
    i18n::t("── Claude ──\nPronto: deixei a luz da sala mais quente depois das 20h e as cenas passaram a trocar sozinhas.\n\n\
| Horário | Cena | Brilho |\n|---|---|---|\n| 7h | Manhã | 80% |\n| 18h | Fim de tarde | 60% |\n| 20h | Noite | 35% |\n\n\
── Você ──\nFicou ótimo. E se alguém acender na mão?\n\n\
── Claude ──\nA cena espera **30 minutos** antes de voltar ao horário.").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(app: &mut LauncherApp, key: Key) {
        let ctx = egui::Context::default();
        let ev = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        ctx.begin_pass(egui::RawInput { events: vec![ev], ..Default::default() });
        app.keys(&ctx);
        ctx.end_pass().textures_delta.clear();
    }

    fn search_for(app: &mut LauncherApp, q: &str) {
        app.query = q.into();
        app.refresh_visible();
    }

    fn hibernated_titles(app: &LauncherApp) -> Vec<String> {
        app.visible.iter().filter(|i| i.kind == Kind::Hibernated).map(|i| i.title.clone()).collect()
    }

    fn with_hibernated(titles: &[&str]) -> LauncherApp {
        let mut snap = model::load_demo();
        let base = snap.hibernated[0].clone();
        snap.hibernated = titles.iter().map(|t| model::Hibernated { title: (*t).into(), ..base.clone() }).collect();
        let mut app = LauncherApp::blank(true, None);
        app.set_snapshot(snap);
        app
    }

    fn form(value: &str) -> Mode {
        let def = ActionDef::plain("x", Action::Seq(vec![]));
        let fields = vec![FormField { name: "task".into(), required: true, value: value.into() }];
        Mode::Form { def, cmd: "tab.new".into(), about: String::new(), fields, focus: 0, first: false }
    }

    fn form_text(app: &LauncherApp) -> Option<&str> {
        match &app.mode {
            Mode::Form { fields, .. } => Some(&fields[0].value),
            _ => None,
        }
    }

    fn finish(app: &mut LauncherApp, result: Result<String, String>) {
        let mut def = ActionDef::plain("x", Action::Seq(vec![]));
        def.close_after = false;
        app.tx.send(Msg::Done { def, result }).unwrap();
        app.poll(&egui::Context::default());
    }

    #[test]
    fn enter_antes_de_a_lista_chegar_nao_roda_nada() {
        let mut app = LauncherApp::blank(true, None);
        search_for(&mut app, "orq");
        press(&mut app, Key::Enter);
        assert!(app.toast.is_none(), "rodou: {:?}", app.toast.map(|t| t.0));

        app.set_snapshot(model::load_demo());
        app.refresh_visible();
        assert_eq!(app.visible[0].title, "Orquestrador", "com a lista, o primeiro é o que existe no Herdr");
    }

    #[test]
    fn letras_salteadas_nao_aparecem_quando_ha_a_palavra() {
        let mut app = with_hibernated(&["Lista de leituras azuis", "Luz da sala"]);
        search_for(&mut app, "luz");
        assert_eq!(hibernated_titles(&app), ["Luz da sala"]);
    }

    #[test]
    fn letras_salteadas_valem_quando_nada_tem_a_palavra() {
        let mut app = with_hibernated(&["Acordar cedo"]);
        search_for(&mut app, "acdr");
        assert_eq!(hibernated_titles(&app), ["Acordar cedo"]);
    }

    #[test]
    fn formulario_guarda_o_texto_se_o_comando_falhar() {
        let mut app = LauncherApp::blank(false, None);
        app.mode = form("pedido longo");
        app.trigger(&egui::Context::default(), ActionDef::plain("x", Action::Seq(vec![])), String::new());
        assert_eq!(form_text(&app), Some("pedido longo"), "enquanto roda");

        // O resultado de verdade (Seq vazia dá certo) é trocado pelo que o teste manda.
        (app.tx, app.rx) = channel();
        app.demo = true;
        finish(&mut app, Err("o Herdr recusou".into()));
        assert_eq!(form_text(&app), Some("pedido longo"), "depois do erro");
        finish(&mut app, Ok(String::new()));
        assert_eq!(form_text(&app), None, "deu certo: volta à lista");
    }

    #[test]
    fn acordar_e_mandar_guarda_o_texto_ate_dar_certo() {
        let app = LauncherApp::blank(true, None);
        assert!(app.stays_open(&Action::WakeAndSend { session: "s".into(), text: "oi".into() }));
    }

    #[test]
    fn erro_com_a_janela_sem_foco_fica_na_tela() {
        let mut app = LauncherApp::blank(true, None);
        app.on_focus(Some(true));
        app.busy = Some(("…".into(), Instant::now()));
        assert!(!app.on_focus(Some(false)), "ocupado: espera");
        finish(&mut app, Err("falhou".into()));
        assert!(!app.on_focus(Some(false)), "o erro ainda não foi visto");
        assert!(!app.on_focus(Some(true)));
        assert!(app.on_focus(Some(false)), "visto: volta a fechar ao perder o foco");
    }

    fn hit(session: &str, title: &str) -> orca::Hit {
        orca::Hit {
            agent: "claude".into(),
            session: session.into(),
            title: title.into(),
            cwd: "/Users/demo/Projetos".into(),
            cwd_exists: true,
            updated: 0,
            excerpt: vec![("sala".into(), true)],
            at: None,
            resume: None,
            file: None,
            chat: None,
            place: orca::Place::Closed,
        }
    }

    /// Digita, espera a pausa e recebe a resposta do Orca, como na janela.
    fn search_conversations(app: &mut LauncherApp, q: &str, hits: Vec<orca::Hit>) {
        search_for(app, q);
        let t0 = Instant::now();
        app.conv.tick(q, t0);
        assert_eq!(app.conv.tick(q, t0 + orca::WAIT).as_deref(), Some(q));
        app.tx.send(Msg::Conversations { query: q.into(), result: Ok(hits) }).unwrap();
        app.poll(&egui::Context::default());
        app.refresh_visible();
    }

    fn keys_of(app: &LauncherApp) -> Vec<String> {
        app.visible.iter().map(LauncherApp::item_key).collect()
    }

    fn conversation_titles(app: &LauncherApp) -> Vec<&str> {
        app.visible.iter().filter(|i| i.kind == Kind::Conversation).map(|i| i.title.as_str()).collect()
    }

    #[test]
    fn conversas_chegam_no_fim_sem_mexer_no_que_ja_estava_na_tela() {
        // Sem o subtítulo: ele cita o modo do Claude, que o teste da configuração troca em paralelo.
        let rows = |app: &LauncherApp| app.visible.iter().map(|i| (i.kind, i.title.clone())).collect::<Vec<_>>();
        let mut app = with_hibernated(&["Luz da sala"]);
        for q in ["sala", "nada no herdr tem isto"] {
            search_for(&mut app, q);
            let before = rows(&app);
            search_conversations(&mut app, q, vec![hit("x1", "Uma"), hit("x2", "Outra")]);
            assert_eq!(rows(&app)[..before.len()], before[..], "o Enter não pode mudar de alvo sozinho");
            assert_eq!(conversation_titles(&app), ["Uma", "Outra"], "na ordem do Orca");
        }
    }

    #[test]
    fn conversa_que_ja_aparece_como_hibernada_nao_se_repete() {
        let mut app = with_hibernated(&["Luz da sala"]);
        let same = app.snap.hibernated[0].session.clone();
        search_conversations(&mut app, "sala", vec![hit(&same, "Luz da sala"), hit("x2", "Outra")]);
        assert_eq!(conversation_titles(&app), ["Outra"]);
        app.scope = Scope::Conversations;
        app.refresh_visible();
        assert_eq!(conversation_titles(&app), ["Luz da sala", "Outra"], "no filtro próprio, aparecem todas");
    }

    #[test]
    fn conversas_esperam_a_lista_do_herdr() {
        let mut app = LauncherApp::blank(true, None);
        search_conversations(&mut app, "sala", vec![hit("x1", "Uma")]);
        assert!(app.visible.is_empty(), "sem a lista não dá para saber se a sessão está hibernada");
        app.set_snapshot(model::load_demo());
        app.refresh_visible();
        assert_eq!(conversation_titles(&app), ["Uma"]);
    }

    #[test]
    fn filtro_de_conversas_so_existe_com_o_orca() {
        let mut app = with_hibernated(&["x"]);
        app.cycle_scope(-1);
        assert_eq!(app.scope, Scope::Conversations);
        app.scope = Scope::All;
        app.has_orca = false;
        app.cycle_scope(-1);
        assert_eq!(app.scope, Scope::Commands);
    }

    #[test]
    fn mensagem_escrita_na_previa_fica_ate_dar_certo() {
        let mut app = with_hibernated(&["x"]);
        app.refresh_visible();
        let mut p = PreviewState::new(app.visible[0].clone());
        p.compose = "continue".into();
        app.mode = Mode::Preview(p);
        assert!(app.stays_open(&Action::Do { cmd: "tab.new".into(), args: serde_json::json!({}) }));
    }

    #[test]
    fn conversas_reservadas_nao_se_confundem_na_previa() {
        let mut app = with_hibernated(&["x"]);
        search_conversations(&mut app, "sala", vec![hit("x1", "Mesmo título"), hit("x2", "Mesmo título")]);
        let keys = keys_of(&app);
        assert_ne!(keys[keys.len() - 1], keys[keys.len() - 2]);
    }

    #[test]
    fn pastas_reservadas_separadas_por_virgula() {
        assert_eq!(split_folders(" Clientes, ,Contas a pagar ,"), ["Clientes", "Contas a pagar"]);
        assert!(split_folders("  ").is_empty());
    }

    #[test]
    fn enter_vale_para_o_texto_que_esta_no_campo() {
        let mut app = with_hibernated(&["Luz da sala"]);
        search_for(&mut app, "orq");
        app.query = "luz da sala".into(); // digitado neste quadro, com a lista ainda da busca anterior
        press(&mut app, Key::Enter);
        let toast = app.toast.map(|t| t.0).unwrap();
        assert!(toast.contains(i18n::t("Acordar aqui e mostrar")), "{toast}");
    }

    #[test]
    fn conversa_recem_retomada_nao_abre_de_novo() {
        let mut app = with_hibernated(&["x"]);
        search_conversations(&mut app, "sala", vec![with_history("x1"), with_history("x2")]);
        app.scope = Scope::Conversations;
        app.refresh_visible();
        let resume = app.visible[0].actions.iter().find(|a| !a.close_after && matches!(a.action, Action::Do { .. })).cloned().unwrap();
        app.tx.send(Msg::Done { def: resume, result: Ok(String::new()) }).unwrap();
        app.poll(&egui::Context::default());
        let originals = |app: &LauncherApp| {
            app.visible.iter().filter(|i| matches!(&i.preview, Preview::Conversation(c) if matches!(c.reply, items::Reply::Resume(_)))).map(|i| i.title.clone()).collect::<Vec<_>>()
        };
        app.refresh_visible();
        assert_eq!(originals(&app), ["x2"]);
        search_conversations(&mut app, "sala luz", vec![with_history("x1"), with_history("x2")]);
        assert_eq!(originals(&app), ["x2"], "nem numa busca feita antes de o Claude terminar de abrir");
    }

    fn with_history(session: &str) -> orca::Hit {
        orca::Hit { file: Some("/x.jsonl".into()), ..hit(session, session) }
    }
}
