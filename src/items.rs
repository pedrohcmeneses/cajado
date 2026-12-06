//! Transforma o estado do Herdr em linhas pesquisáveis, cada uma com a ação principal (Enter)
//! e as ações extras (⌘K).

use crate::model::*;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Create,
    Hibernated,
    Agent,
    Space,
    Tab,
    Recent,
    Command,
}

impl Kind {
    pub fn section(self) -> &'static str {
        match self {
            Kind::Create => "Criar",
            Kind::Hibernated => "Sessões hibernadas",
            Kind::Agent => "Agentes e terminais",
            Kind::Space => "Spaces",
            Kind::Tab => "Tabs",
            Kind::Recent => "Spaces recentes",
            Kind::Command => "Comandos do Herdr",
        }
    }
    pub fn order(self) -> usize {
        match self {
            // Ordem escolhida nas configurações (group_order); "Criar" sempre primeiro.
            Kind::Create => 0,
            Kind::Agent => crate::config::get().group_pos("agents"),
            Kind::Hibernated => crate::config::get().group_pos("hibernated"),
            Kind::Space => crate::config::get().group_pos("spaces"),
            Kind::Tab => crate::config::get().group_pos("tabs"),
            Kind::Recent => crate::config::get().group_pos("recent"),
            Kind::Command => crate::config::get().group_pos("commands"),
        }
    }
}

/// Filtros que o Tab percorre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Hibernated,
    Agents,
    Spaces,
    Tabs,
    Commands,
}

impl Scope {
    pub const ALL: [Scope; 6] = [Scope::All, Scope::Agents, Scope::Hibernated, Scope::Spaces, Scope::Tabs, Scope::Commands];
    pub fn label(self) -> &'static str {
        match self {
            Scope::All => "Tudo",
            Scope::Hibernated => "Hibernadas",
            Scope::Agents => "Agentes",
            Scope::Spaces => "Spaces",
            Scope::Tabs => "Tabs",
            Scope::Commands => "Comandos",
        }
    }
    pub fn admits(self, k: Kind) -> bool {
        match self {
            Scope::All => true,
            Scope::Hibernated => k == Kind::Hibernated,
            Scope::Agents => k == Kind::Agent,
            Scope::Spaces => matches!(k, Kind::Space | Kind::Recent),
            Scope::Tabs => k == Kind::Tab,
            Scope::Commands => k == Kind::Command,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FormField {
    pub name: String,
    pub required: bool,
    pub value: String,
}

#[derive(Clone, Debug)]
pub enum Action {
    /// `herdr-app do <cmd> '<json>'`
    Do { cmd: String, args: Value },
    /// Vários passos, em ordem; para no primeiro erro.
    Seq(Vec<Action>),
    /// `herdr-app-hibernar <args>`
    Hibernar(Vec<String>),
    /// Copia para a área de transferência.
    Copy(String),
    /// Abre o formulário de argumentos de um comando.
    Form { cmd: String, about: String, fields: Vec<FormField> },
    /// Relê o estado do Herdr.
    Reload,
    /// Abre a tela de configurações.
    Settings,
    /// Abre a prévia já com a caixa de mensagem (terminal vivo ou hibernada).
    Compose,
    /// `hc send <t> <texto>`: cola o texto na sessão e dá Enter.
    Send { terminal: String, text: String },
    /// Acorda a hibernada sem trocar de tela e manda o texto quando ela estiver pronta.
    WakeAndSend { session: String, text: String },
    /// `hc interrupt <t>`: aperta a tecla de parar do agente.
    Interrupt(String),
}

/// O que a prévia (Espaço) mostra.
#[derive(Clone, Debug)]
pub enum Preview {
    /// Tela ao vivo de um terminal (`hc read`), com caixa para mandar mensagem.
    Terminal { id: String },
    /// Últimas mensagens do histórico de uma sessão hibernada.
    Hibernated { session: String },
    /// Texto pronto (spaces, tabs, comandos).
    Text(String),
}

/// O space padrão para Claude novo (`default_space` na configuração, por pasta ou nome);
/// sem ele, o space que está na tela.
pub fn claude_space(snap: &Snapshot) -> Option<&crate::model::Space> {
    let want = crate::search::fold(&crate::config::get().default_space);
    let chosen = if want.is_empty() {
        None
    } else {
        snap.spaces
            .iter()
            .find(|s| crate::search::fold(&folder_name(&s.folder)) == want)
            .or_else(|| snap.spaces.iter().find(|s| crate::search::fold(&s.name).contains(&want)))
    };
    chosen.or_else(|| snap.spaces.iter().find(|s| snap.focused_space.as_deref() == Some(&s.id)))
}

/// Argumentos de `tab.new` para o space padrão.
fn in_claude_space(snap: &Snapshot, mut v: Value) -> Value {
    if let Some(sp) = claude_space(snap) {
        v["space"] = json!(sp.id);
        v["folder"] = json!(sp.folder);
    }
    v
}

/// Cor da etiqueta do modo de abrir o Claude (YOLO em destaque).
fn mode_accent(cfg: &crate::config::Config) -> Accent {
    if cfg.is_yolo() { Accent::Love } else { Accent::Foam }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Danger,
}

#[derive(Clone, Debug)]
pub struct ActionDef {
    pub label: String,
    pub action: Action,
    /// Fecha o launcher quando dá certo (o jeito Raycast).
    pub close_after: bool,
    /// Traz a janela do Herdr para a frente quando dá certo.
    pub raise: bool,
    /// Pede um segundo Enter antes de rodar.
    pub confirm: bool,
    pub tone: Tone,
    /// O que o rodapé mostra enquanto roda.
    pub busy: String,
    /// Explicação em uma frase (rodapé e menu ⌘K); vazia = gerada pelas opções.
    pub help: String,
}

impl ActionDef {
    pub fn plain(label: impl Into<String>, action: Action) -> Self {
        Self::new(label, action)
    }
    fn new(label: impl Into<String>, action: Action) -> Self {
        let label = label.into();
        Self { busy: format!("{label}…"), label, action, close_after: true, raise: false, confirm: false, tone: Tone::Normal, help: String::new() }
    }
    fn help(mut self, h: impl AsRef<str>) -> Self {
        self.help = h.as_ref().to_string();
        self
    }
    /// A frase que explica a ação.
    pub fn help_text(&self) -> String {
        if !self.help.is_empty() {
            return self.help.clone();
        }
        match &self.action {
            Action::Copy(_) => "Copia para a área de transferência; o launcher fica aberto.".into(),
            Action::Form { .. } => "Abre um formulário para preencher antes de rodar.".into(),
            Action::Reload => "Lê de novo o estado do Herdr.".into(),
            Action::Settings => "Abre as configurações do Cajado.".into(),
            Action::Compose => "Abre a prévia da sessão com a caixa de mensagem; Enter envia.".into(),
            _ => {
                let mut h = String::new();
                if self.confirm {
                    h.push_str("Pede um segundo Enter para confirmar. ");
                }
                h.push_str(match (self.raise, self.close_after) {
                    (true, true) => "Executa no Herdr, mostra a janela dele e fecha o launcher.",
                    (false, true) => "Executa no Herdr e fecha o launcher.",
                    (_, false) => "Executa no Herdr e o launcher fica aberto.",
                });
                h
            }
        }
    }
    fn raise(mut self) -> Self {
        self.raise = true;
        self
    }
    fn stay(mut self) -> Self {
        self.close_after = false;
        self
    }
    fn danger(mut self) -> Self {
        self.confirm = true;
        self.tone = Tone::Danger;
        self
    }
    fn busy(mut self, b: &str) -> Self {
        self.busy = b.to_string();
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Moon,
    Agent,
    Space,
    Tab,
    Recent,
    Command,
    Plus,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub badge: Badge,
    pub title: String,
    pub subtitle: String,
    pub keywords: String,
    /// Etiqueta à direita (status, memória, atalho).
    pub accessory: Option<(String, Accent)>,
    pub actions: Vec<ActionDef>,
    /// Peso extra quando a busca está vazia (o que mais importa aparece primeiro).
    pub boost: i32,
    /// O que o Espaço mostra.
    pub preview: Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Muted,
    Gold,
    Love,
    Foam,
    Iris,
    Pine,
}

const ESPIAR: &str = "Mostra o terminal ao vivo numa janelinha por cima da tela, sem sair de onde você está; dela dá para virar tab ou fechar.";

fn do_(cmd: &str, args: Value) -> Action {
    Action::Do { cmd: cmd.into(), args }
}

fn form(c: &HerdrCommand, preset: &[(&str, String)]) -> Action {
    Action::Form {
        cmd: c.name.clone(),
        about: c.about.clone(),
        fields: c
            .args
            .iter()
            .map(|a| FormField {
                name: a.name.clone(),
                required: a.required,
                value: preset.iter().find(|(k, _)| *k == a.name).map(|(_, v)| v.clone()).unwrap_or_default(),
            })
            .collect(),
    }
}

fn form_simple(cmd: &str, about: &str, fields: &[(&str, bool, String)]) -> Action {
    Action::Form {
        cmd: cmd.into(),
        about: about.into(),
        fields: fields.iter().map(|(n, r, v)| FormField { name: (*n).into(), required: *r, value: v.clone() }).collect(),
    }
}

fn go_tab(space: &str, tab: &str) -> Action {
    Action::Seq(vec![do_("space.select", json!({"id": space})), do_("tab.select", json!({"id": tab}))])
}

pub fn build(snap: &Snapshot) -> Vec<Item> {
    let cfg = crate::config::get();
    let alt = cfg.alt_mode();
    let argv_text = serde_json::to_string(&cfg.claude_argv()).unwrap_or_default();
    let mut items = Vec::new();

    // ---- Sessões hibernadas ------------------------------------------------------------------
    for h in &snap.hibernated {
        let place = match (&h.space_name, &h.tab_name) {
            (Some(s), Some(t)) => format!("{s} › {t}"),
            (Some(s), None) => s.clone(),
            _ => short_path(&h.cwd),
        };
        let mut sub = format!("{place} · desde {}", h.desde);
        if h.card_exists == Some(false) {
            sub.push_str(" · card não encontrado");
        }
        let mut actions = vec![
            ActionDef::new("Acordar aqui e mostrar", Action::Hibernar(vec!["--acordar".into(), h.session.clone(), "--focar".into()]))
                .help("Religa o Claude no mesmo lugar do card, com o histórico, e leva você até ele.")
                .raise()
                .busy("Acordando a sessão… (o Claude leva alguns segundos para voltar)"),
            ActionDef::new("Acordar sem trocar de tela", Action::Hibernar(vec!["--acordar".into(), h.session.clone()]))
                .help("Religa o Claude no lugar do card, mas você continua onde está.")
                .stay()
                .busy("Acordando em segundo plano…"),
        ];
        if let (Some(sp), Some(tb)) = (&h.space_id, &h.tab_id) {
            let mut steps = vec![do_("space.select", json!({"id": sp})), do_("tab.select", json!({"id": tb}))];
            if let Some(card) = &h.card {
                steps.push(do_("pane.focus", json!({"pane": card})));
            }
            actions.push(ActionDef::new("Ir até o card (sem acordar)", Action::Seq(steps)).raise().help("Mostra o card da sessão no Herdr; ela continua dormindo."));
        }
        actions.insert(
            2,
            ActionDef::new("Acordar e mandar mensagem…", Action::Compose)
                .help("Escreva na prévia; ao enviar, a sessão acorda em segundo plano e recebe o texto."),
        );
        actions.push(ActionDef::new("Copiar ID da sessão", Action::Copy(h.session.clone())).stay());
        actions.push(ActionDef::new("Copiar comando de retomada", Action::Copy(format!("cd {:?} && claude --resume {}", h.cwd, h.session))).stay());
        items.push(Item {
            kind: Kind::Hibernated,
            badge: Badge::Moon,
            title: h.title.clone(),
            subtitle: sub,
            keywords: format!("hibernada dormindo acordar retomar resume {} {}", h.session, short_path(&h.cwd)),
            accessory: Some((if h.rss_mb > 0.0 { format!("{:.0} MB", h.rss_mb) } else { "hibernada".into() }, Accent::Iris)),
            actions,
            boost: 40,
            preview: Preview::Hibernated { session: h.session.clone() },
        });
    }

    // ---- Agentes e terminais -----------------------------------------------------------------
    for t in &snap.terminals {
        let what = t
            .name
            .clone()
            .or_else(|| t.app.as_ref().map(|a| pretty_app(a)))
            .or_else(|| t.agent.clone())
            .unwrap_or_else(|| "Terminal".into());
        let title = match &t.tab_name {
            Some(tab) => format!("{tab} - {what}"),
            None => match &t.where_ {
                Some(w) => format!("{w} - {what}"),
                None => what.clone(),
            },
        };
        let mut sub = match &t.space_name {
            Some(s) => s.clone(),
            None => "Sem pane (segundo plano)".into(),
        };
        if let Some(c) = &t.cwd {
            sub.push_str(&format!(" · {}", short_path(c)));
        }
        sub.push_str(&format!(" · {}", t.id));
        let (acc, accent, boost) = match t.status.as_deref() {
            Some("blocked") => ("precisa de você", Accent::Love, 60),
            Some("working") => ("trabalhando", Accent::Gold, 20),
            Some("done") => ("concluiu", Accent::Foam, 35),
            Some("idle") => ("parado", Accent::Muted, 10),
            Some("error") => ("erro", Accent::Love, 50),
            Some(_) | None => ("vivo", Accent::Muted, 0),
        };
        let mut actions = Vec::new();
        if t.has_pane() {
            actions.push(ActionDef::new("Ir até este terminal", do_("agent.focus", json!({"terminal": t.id}))).raise().help("Leva o Herdr até a tab deste terminal e fecha o launcher."));
        } else {
            actions.push(ActionDef::new("Espiar por cima (sem trocar de tab)", do_("terminal.peek", json!({"terminal": t.id}))).raise().help(ESPIAR));
            actions.push(ActionDef::new("Dar uma tab a ele", do_("terminal.keep", json!({"terminal": t.id, "place": "tab"}))).raise().help("Este terminal roda sem lugar na tela; ganha uma tab própria."));
        }
        actions.push(
            ActionDef::new("Mandar mensagem…", Action::Compose)
                .help("Abre a prévia ao vivo com uma caixa de texto; Enter cola o texto na sessão e aperta Enter."),
        );
        if t.status.as_deref() == Some("working") {
            actions.push(
                ActionDef::new("Interromper o turno", Action::Interrupt(t.id.clone()))
                    .stay()
                    .help("Aperta a tecla de parar do agente; o processo continua vivo."),
            );
        }
        if t.has_pane() {
            actions.push(ActionDef::new("Espiar por cima (sem trocar de tab)", do_("terminal.peek", json!({"terminal": t.id}))).raise().help(ESPIAR));
        }
        if t.is_claude() {
            actions.push(
                ActionDef::new("Hibernar (libera a memória)", Action::Hibernar(vec!["--terminal".into(), t.id.clone()]))
                    .help("Fecha o Claude com calma e deixa um card no lugar; acorda depois com o histórico.")
                    .stay()
                    .busy("Hibernando… (espera o Claude sair com calma)"),
            );
        }
        if let Some(p) = &t.pane {
            actions.push(ActionDef::new("Dividir à direita", do_("pane.split", json!({"direction": "right", "pane": p}))).raise());
            actions.push(ActionDef::new("Dividir abaixo", do_("pane.split", json!({"direction": "down", "pane": p}))).raise());
            actions.push(ActionDef::new("Zoom neste pane", do_("pane.zoom", json!({"pane": p}))).raise());
            actions.push(ActionDef::new("Renomear pane…", form_simple("pane.rename", "Dá um nome ao pane.", &[("pane", false, p.clone()), ("name", true, String::new())])));
        }
        actions.push(ActionDef::new("Fixar no topo da lista", do_("terminal.pin", json!({"terminal": t.id, "pinned": true}))).stay());
        actions.push(ActionDef::new("Desafixar", do_("terminal.pin", json!({"terminal": t.id, "pinned": false}))).stay());
        actions.push(ActionDef::new("Copiar endereço", Action::Copy(t.id.clone())).stay());
        actions.push(ActionDef::new("Encerrar terminal", do_("terminal.kill", json!({"terminal": t.id}))).stay().danger());
        items.push(Item {
            kind: Kind::Agent,
            badge: Badge::Agent,
            title,
            subtitle: sub,
            keywords: format!(
                "agente terminal {} {} {} {}",
                t.app.clone().unwrap_or_default(),
                t.agent.clone().unwrap_or_default(),
                t.status.clone().unwrap_or_default(),
                acc
            ),
            accessory: Some((acc.into(), accent)),
            actions,
            boost: boost + if snap.focused_agent.as_deref() == Some(&t.id) { -5 } else { 0 },
            preview: Preview::Terminal { id: t.id.clone() },
        });
    }

    // ---- Spaces --------------------------------------------------------------------------------
    for s in &snap.spaces {
        let mut sub = format!("{} tabs · {}", s.tab_count, short_path(&s.folder));
        if let Some(m) = &s.machine {
            sub.push_str(&format!(" · em {m}"));
        }
        let hib_here = snap.hibernated.iter().filter(|h| h.space_id.as_deref() == Some(&s.id)).count();
        let shown = snap.focused_space.as_deref() == Some(&s.id);
        items.push(Item {
            kind: Kind::Space,
            badge: Badge::Space,
            title: s.name.clone(),
            subtitle: sub,
            keywords: format!("space espaço {}", s.folder),
            accessory: if shown {
                Some(("na tela".into(), Accent::Pine))
            } else if hib_here > 0 {
                Some((format!("{hib_here} hibernadas"), Accent::Iris))
            } else {
                None
            },
            actions: vec![
                ActionDef::new("Abrir este space no Herdr", do_("space.select", json!({"id": s.id}))).raise().help("Leva o Herdr até este space e fecha o launcher."),
                ActionDef::new("Nova tab aqui", do_("tab.new", json!({"space": s.id, "folder": s.folder}))).raise(),
                ActionDef::new(format!("Nova tab com Claude ({})", cfg.mode_desc()), do_("tab.new", json!({"space": s.id, "folder": s.folder, "argv": cfg.claude_argv()}))).raise()
                    .help(format!("Abre `{}` na pasta deste space.", cfg.claude_argv().join(" "))),
                ActionDef::new(format!("Nova tab com Claude ({})", alt.1), do_("tab.new", json!({"space": s.id, "folder": s.folder, "argv": crate::config::argv_for(alt.0)}))).raise(),
                ActionDef::new("Nova tab com Claude e tarefa…", form_simple(
                    "tab.new",
                    "Abre uma tab com o Claude já recebendo a primeira mensagem.",
                    &[("space", false, s.id.clone()), ("name", false, String::new()), ("folder", false, s.folder.clone()), ("argv", false, argv_text.clone()), ("task", true, String::new())],
                )),
                ActionDef::new("Renomear space…", form_simple("space.rename", "Novo nome do space.", &[("id", false, s.id.clone()), ("name", true, s.name.clone())])),
                ActionDef::new("Mover para a posição…", form_simple("space.move", "Posição na lista (1 = primeiro).", &[("id", true, s.id.clone()), ("index", true, String::new())])),
                ActionDef::new("Hibernar todos os Claude deste space", Action::Hibernar(vec!["--space".into(), s.id.clone()]))
                    .stay()
                    .danger()
                    .busy("Hibernando o space inteiro…"),
                ActionDef::new("Copiar pasta", Action::Copy(s.folder.clone())).stay(),
                ActionDef::new("Fechar space (o Herdr pergunta antes)", do_("space.close", json!({"id": s.id}))).raise().danger(),
            ],
            boost: 5,
            preview: Preview::Text(space_preview(s, snap)),
        });
    }

    // ---- Tabs ----------------------------------------------------------------------------------
    for t in &snap.tabs {
        let hib_here = snap.hibernated.iter().filter(|h| h.tab_id.as_deref() == Some(&t.id)).count();
        let mut sub = t.space_name.clone();
        if t.terminal_count > 0 {
            sub.push_str(&if t.terminal_count == 1 { " · 1 terminal".to_string() } else { format!(" · {} terminais", t.terminal_count) });
        }
        let accessory = if t.settled {
            Some(("guardada".into(), Accent::Muted))
        } else if hib_here > 0 {
            Some((if hib_here == 1 { "1 hibernada".into() } else { format!("{hib_here} hibernadas") }, Accent::Iris))
        } else if snap.focused_tab.as_deref() == Some(&t.id) {
            Some(("na tela".into(), Accent::Pine))
        } else {
            None
        };
        let mut actions = vec![ActionDef::new("Abrir esta tab no Herdr", go_tab(&t.space_id, &t.id)).raise().help("Leva o Herdr até esta tab e fecha o launcher.")];
        if t.settled {
            actions.push(ActionDef::new("Trazer de volta às listas", do_("tab.unsettle", json!({"id": t.id}))).stay());
        } else {
            actions.push(ActionDef::new("Guardar (some das listas, segue rodando)", do_("tab.settle", json!({"id": t.id}))).stay().help("Tira a tab das listas sem fechar nada; ela volta quando é mostrada ou quando um agente nela precisa de você."));
        }
        actions.push(ActionDef::new("Renomear tab…", form_simple("tab.rename", "Novo nome da tab.", &[("id", false, t.id.clone()), ("name", true, t.name.clone())])));
        actions.push(ActionDef::new("Mover para a posição…", form_simple("tab.move", "Posição no space (1 = primeira).", &[("id", false, t.id.clone()), ("index", true, String::new())])));
        actions.push(ActionDef::new("Fechar tab e seus terminais", do_("tab.close", json!({"id": t.id}))).stay().danger());
        items.push(Item {
            kind: Kind::Tab,
            badge: Badge::Tab,
            title: t.name.clone(),
            subtitle: sub,
            keywords: format!("tab aba {}", if t.settled { "guardada" } else { "" }),
            accessory,
            actions,
            boost: 0,
            preview: Preview::Text(tab_preview(t, snap)),
        });
    }

    // ---- Spaces recentes -----------------------------------------------------------------------
    for r in &snap.recents {
        let name = if r.name.is_empty() { folder_name(&r.folder) } else { r.name.clone() };
        items.push(Item {
            kind: Kind::Recent,
            badge: Badge::Recent,
            title: format!("Reabrir {name}"),
            subtitle: short_path(&r.folder),
            keywords: "recente reabrir space".into(),
            accessory: None,
            actions: vec![ActionDef::new("Reabrir space", do_("space.new", json!({"name": r.name, "folder": r.folder}))).raise()],
            boost: 0,
            preview: Preview::Text(String::new()),
        });
    }

    // ---- Todos os comandos do Herdr ------------------------------------------------------------
    for c in &snap.commands {
        let label = pt_label(&c.name);
        let needs = c.args.iter().any(|a| a.required);
        let mut actions = Vec::new();
        let danger = matches!(c.name.as_str(), "app.quit" | "app.reset" | "pane.close" | "tab.close" | "space.close" | "terminal.kill" | "window.close");
        if needs {
            actions.push(ActionDef::new("Preencher e rodar…", form(c, &[])));
        } else {
            let mut a = ActionDef::new("Rodar", do_(&c.name, json!({}))).raise();
            if danger {
                a = a.danger();
            }
            actions.push(a);
            if !c.args.is_empty() {
                actions.push(ActionDef::new("Rodar com argumentos…", form(c, &[])));
            }
        }
        actions.push(ActionDef::new("Copiar comando de terminal", Action::Copy(format!("herdr-app do {}", c.name))).stay());
        let args_hint = if c.args.is_empty() {
            String::new()
        } else {
            format!(
                " ({})",
                c.args.iter().map(|a| if a.required { format!("{}*", a.name) } else { a.name.clone() }).collect::<Vec<_>>().join(", ")
            )
        };
        items.push(Item {
            kind: Kind::Command,
            badge: Badge::Command,
            title: label.unwrap_or_else(|| c.name.clone()),
            subtitle: format!("{}{} · {}", c.name, args_hint, first_sentence(&c.about)),
            keywords: format!("comando {} {}", c.name.replace('.', " "), c.about),
            accessory: Some((c.name.clone(), Accent::Muted)),
            actions,
            boost: 0,
            preview: Preview::Text(String::new()),
        });
    }

    // Novo Claude sem permissões, por padrão no space da configuração (default_space)
    let target = claude_space(snap);
    let target_name = target.map(|x| x.name.clone()).unwrap_or_else(|| "da tela".into());
    let target_folder = target.map(|x| x.folder.clone()).unwrap_or_default();
    let focused = snap.spaces.iter().find(|x| snap.focused_space.as_deref() == Some(&x.id));
    let mut new_actions = vec![
        ActionDef::new(format!("Abrir Claude em {target_name}"), do_("tab.new", in_claude_space(snap, json!({"argv": cfg.claude_argv()}))))
            .raise()
            .help(format!("Abre `{}` numa tab nova deste space.", cfg.claude_argv().join(" "))),
    ];
    if let Some(f) = focused.filter(|f| target.map(|t| t.id != f.id).unwrap_or(false)) {
        new_actions.push(
            ActionDef::new(format!("Abrir Claude no space da tela ({})", f.name), do_("tab.new", json!({"space": f.id, "folder": f.folder, "argv": cfg.claude_argv()})))
                .raise()
                .help("Abre no space que está na tela, em vez do padrão."),
        );
    }
    new_actions.push(ActionDef::new("Abrir com tarefa e pasta…", form_simple(
        "tab.new",
        "Abre o Claude Code já com a primeira mensagem.",
        &[("name", false, String::new()), ("space", false, target.map(|x| x.id.clone()).unwrap_or_default()), ("folder", false, target_folder.clone()), ("argv", false, argv_text.clone()), ("task", true, String::new())],
    )));
    items.push(Item {
        kind: Kind::Create,
        badge: Badge::Plus,
        title: format!("Novo Claude ({})", cfg.mode_desc()),
        subtitle: format!("Nova tab em {target_name} com {} (digite a tarefa na busca para já mandá-la)", cfg.claude_argv().join(" ")),
        keywords: "claude code dangerously skip permissions bypass yolo plano novo abrir iniciar sessao orquestrador".into(),
        accessory: Some((cfg.mode_tag().into(), mode_accent(&cfg))),
        actions: new_actions,
        boost: 30,
        preview: Preview::Text(format!("Abre uma tab nova em {target_name}\n{}\nrodando:\n\n  {}\n\nO outro space (o da tela) fica em {}.\nDica: digite a tarefa na busca e escolha “Claude com a tarefa …” para ela já chegar como primeira mensagem.\nO modo de abrir muda na engrenagem ({}).", short_path(&target_folder), cfg.claude_argv().join(" "), key("K"), key(","))),
    });

    // Recarregar
    items.push(Item {
        kind: Kind::Command,
        badge: Badge::Command,
        title: "Recarregar a lista".into(),
        subtitle: "Lê de novo spaces, tabs, agentes e hibernadas".into(),
        keywords: "atualizar recarregar refresh".into(),
        accessory: Some((key("R"), Accent::Muted)),
        actions: vec![ActionDef::new("Recarregar", Action::Reload).stay()],
        boost: 0,
        preview: Preview::Text(String::new()),
    });

    // Configurações
    items.push(Item {
        kind: Kind::Command,
        badge: Badge::Command,
        title: "Configurações do Cajado".into(),
        subtitle: format!("Atalho Hyper+{}, modo de abrir o Claude ({}), ordem da lista, space padrão", cfg.key_label(), cfg.mode_tag()),
        keywords: "configuracoes ajustes preferencias opcoes settings atalho tecla modo yolo plano permissoes ordem space padrao titulo".into(),
        accessory: Some((key(","), Accent::Muted)),
        actions: vec![ActionDef::new("Abrir configurações", Action::Settings).stay()],
        boost: 0,
        preview: Preview::Text(String::new()),
    });

    // Sem o herdr-app-hibernar (no Omarchy ele não existe), as ações de hibernar somem.
    if !has_tool("herdr-app-hibernar") {
        for it in &mut items {
            it.actions.retain(|a| !matches!(a.action, Action::Hibernar(_)));
        }
    }
    items
}

/// Linhas que dependem do que foi digitado ("Novo space “x”").
pub fn create_items(query: &str, snap: &Snapshot) -> Vec<Item> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let cfg = crate::config::get();
    let alt = cfg.alt_mode();
    let folder = snap
        .spaces
        .iter()
        .find(|s| snap.focused_space.as_deref() == Some(&s.id))
        .map(|s| s.folder.clone());
    let with_folder = |mut v: Value| {
        if let Some(f) = &folder {
            v["folder"] = json!(f);
        }
        v
    };
    let in_default = |v: Value| in_claude_space(snap, v);
    let target_name = claude_space(snap).map(|x| x.name.clone()).unwrap_or_else(|| "o space da tela".into());
    vec![
        Item {
            kind: Kind::Create,
            badge: Badge::Plus,
            title: format!("Claude com a tarefa “{q}”"),
            subtitle: format!("Nova tab em {target_name}, {}, já recebendo o texto", cfg.mode_desc()),
            keywords: String::new(),
            accessory: Some((cfg.mode_tag().into(), mode_accent(&cfg))),
            actions: vec![
                ActionDef::new("Abrir Claude com a tarefa", do_("tab.new", in_default(json!({"argv": cfg.claude_argv(), "task": q})))).raise()
                    .help(format!("Abre `{}` e manda o texto como primeira mensagem.", cfg.claude_argv().join(" "))),
                ActionDef::new("Abrir em segundo plano (sem trocar de tela)", do_("tab.new", in_default(json!({"argv": cfg.claude_argv(), "task": q, "focus": false})))).stay()
                    .help("Cria a tab no fim do space e você continua onde está."),
                ActionDef::new("Abrir no space da tela", do_("tab.new", with_folder(json!({"argv": cfg.claude_argv(), "task": q})))).raise()
                    .help("Abre no space que está na tela, em vez do padrão."),
                ActionDef::new(format!("Abrir {}", alt.1), do_("tab.new", in_default(json!({"argv": crate::config::argv_for(alt.0), "task": q})))).raise(),
            ],
            boost: 0,
            preview: Preview::Text(String::new()),
        },
        Item {
            kind: Kind::Create,
            badge: Badge::Plus,
            title: format!("Nova tab “{q}” com Claude"),
            subtitle: format!("No space da tela, {} ({} para as outras opções)", cfg.mode_desc(), key("K")),
            keywords: String::new(),
            accessory: None,
            actions: vec![
                ActionDef::new(format!("Criar tab com Claude ({})", cfg.mode_desc()), do_("tab.new", with_folder(json!({"name": q, "argv": cfg.claude_argv()})))).raise()
                    .help(format!("Abre `{}` numa tab com esse nome.", cfg.claude_argv().join(" "))),
                ActionDef::new(format!("Criar tab com Claude ({})", alt.1), do_("tab.new", with_folder(json!({"name": q, "argv": crate::config::argv_for(alt.0)})))).raise(),
                ActionDef::new("Criar tab vazia", do_("tab.new", with_folder(json!({"name": q})))).raise(),
            ],
            boost: 0,
            preview: Preview::Text(String::new()),
        },
        Item {
            kind: Kind::Create,
            badge: Badge::Plus,
            title: format!("Novo space “{q}”"),
            subtitle: format!("Pasta: a do terminal focado ({} para escolher outra)", key("K")),
            keywords: String::new(),
            accessory: None,
            actions: vec![
                ActionDef::new("Criar space", do_("space.new", json!({"name": q}))).raise(),
                ActionDef::new(format!("Criar space com Claude ({})", cfg.mode_desc()), do_("space.new", json!({"name": q, "argv": cfg.claude_argv()}))).raise(),
                ActionDef::new("Criar space escolhendo a pasta…", form_simple(
                    "space.new",
                    "Cria um space novo.",
                    &[("name", false, q.to_string()), ("folder", true, String::new()), ("argv", false, String::new()), ("task", false, String::new())],
                )),
            ],
            boost: 0,
            preview: Preview::Text(String::new()),
        },
    ]
}

fn pretty_app(a: &str) -> String {
    match a {
        "claude-code" => "Claude".into(),
        "codex" => "Codex".into(),
        other => other.to_string(),
    }
}

fn first_sentence(s: &str) -> String {
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len());
    s[..end].to_string()
}

pub fn pt_label(cmd: &str) -> Option<String> {
    let l = match cmd {
        "space.new" => "Novo space",
        "space.close" => "Fechar space",
        "space.rename" => "Renomear space",
        "space.move" => "Mover space",
        "space.select" => "Mostrar space",
        "space.next" => "Próximo space",
        "space.prev" => "Space anterior",
        "tab.new" => "Nova tab",
        "tab.close" => "Fechar tab",
        "tab.rename" => "Renomear tab",
        "tab.move" => "Mover tab",
        "tab.select" => "Mostrar tab",
        "tab.settle" => "Guardar tab",
        "tab.unsettle" => "Trazer tab de volta",
        "tab.next" => "Próxima tab",
        "tab.prev" => "Tab anterior",
        "pane.split" => "Dividir pane",
        "pane.close" => "Fechar pane",
        "pane.zoom" => "Zoom no pane",
        "pane.rename" => "Renomear pane",
        "pane.focus" => "Focar pane",
        "pane.go" => "Ir para o pane vizinho",
        "pane.resize" => "Redimensionar pane",
        "pane.swap" => "Trocar panes de lugar",
        "terminal.open" => "Abrir terminal",
        "terminal.keep" => "Dar um pane a um terminal",
        "terminal.park" => "Estacionar terminal",
        "terminal.right_click" => "Clique direito do terminal",
        "terminal.pin" => "Fixar agente no topo",
        "terminal.kill" => "Encerrar terminal",
        "terminal.peek" => "Espiar terminal",
        "terminal.show" => "Mostrar terminal no pane",
        "terminal.select_all" => "Selecionar tudo no terminal",
        "terminal.select" => "Selecionar no terminal",
        "terminal.adjust_selection" => "Ajustar seleção",
        "terminal.clear_selection" => "Limpar seleção",
        "terminal.copy" => "Copiar seleção",
        "terminal.scroll" => "Rolar terminal",
        "terminal.send_key" => "Mandar tecla ao terminal",
        "terminal.paste" => "Colar no terminal",
        "terminal.paste_image" => "Colar imagem",
        "terminal.search" => "Buscar no terminal",
        "agent.focus" => "Mostrar agente",
        "agent.next" => "Próximo agente",
        "agent.prev" => "Agente anterior",
        "agent.select" => "Mostrar agente pela posição",
        "layout.switch" => "Trocar layout",
        "layout.clone" => "Duplicar layout",
        "mod.clone" => "Duplicar mod",
        "layout.set" => "Substituir layout",
        "layout.toggle" => "Mostrar/esconder parte do layout",
        "layout.show" => "Mostrar parte do layout",
        "layout.hide" => "Esconder parte do layout",
        "layout.resize" => "Redimensionar parte do layout",
        "layout.select" => "Escolher filho de pilha",
        "layout.reset" => "Restaurar layout",
        "mod.open" => "Abrir mod",
        "overlay.close" => "Fechar sobreposição",
        "app.help" => "Teclas do Herdr",
        "app.welcome" => "Boas-vindas",
        "app.whats_new" => "Novidades da versão",
        "app.feedback" => "Rascunhar feedback",
        "app.palette" => "Paleta de comandos do Herdr",
        "app.settings" => "Ajustes",
        "app.check_updates" => "Procurar atualizações",
        "app.update_core" => "Atualizar o herdr-core",
        "app.reset" => "Voltar à tela padrão",
        "app.theme" => "Trocar tema",
        "app.zoom_in" => "Aumentar tudo",
        "app.zoom_out" => "Diminuir tudo",
        "app.zoom_reset" => "Tamanho normal",
        "app.update" => "Reiniciar na atualização",
        "app.restart" => "Reiniciar o Herdr",
        "app.quit" => "Sair do Herdr",
        "app.hide" => "Esconder o Herdr",
        "app.hide_others" => "Esconder outros apps",
        "app.show_all" => "Mostrar todos os apps",
        "window.close" => "Fechar janela",
        "window.minimize" => "Minimizar janela",
        "window.maximize" => "Maximizar janela",
        _ => return None,
    };
    Some(l.to_string())
}

fn space_preview(s: &Space, snap: &Snapshot) -> String {
    let mut out = format!("{}\n{}\n\n", s.name, short_path(&s.folder));
    for t in snap.tabs.iter().filter(|t| t.space_id == s.id).take(60) {
        let terms: Vec<String> = snap
            .terminals
            .iter()
            .filter(|x| x.tab_id.as_deref() == Some(&t.id))
            .map(|x| format!("{} {}", x.id, x.status.clone().unwrap_or_else(|| "vivo".into())))
            .collect();
        let hib = snap.hibernated.iter().filter(|h| h.tab_id.as_deref() == Some(&t.id)).count();
        let mut line = format!("• {}", t.name);
        if !terms.is_empty() {
            line.push_str(&format!("   [{}]", terms.join(", ")));
        }
        if hib > 0 {
            line.push_str(&format!("   ({hib} hibernada{})", if hib == 1 { "" } else { "s" }));
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn tab_preview(t: &Tab, snap: &Snapshot) -> String {
    let mut out = format!("{} › {}\n\n", t.space_name, t.name);
    let terms: Vec<&Terminal> = snap.terminals.iter().filter(|x| x.tab_id.as_deref() == Some(&t.id)).collect();
    let hibs: Vec<&Hibernated> = snap.hibernated.iter().filter(|h| h.tab_id.as_deref() == Some(&t.id)).collect();
    if terms.is_empty() && hibs.is_empty() {
        out.push_str("Nenhum terminal rodando nesta tab.\n");
    }
    for x in terms {
        out.push_str(&format!("• {} {}   {}\n", x.id, x.app.clone().or(x.agent.clone()).unwrap_or_default(), x.status.clone().unwrap_or_else(|| "vivo".into())));
    }
    for h in hibs {
        out.push_str(&format!("☾ {}   hibernada desde {}\n", h.title, h.desde));
    }
    out
}
