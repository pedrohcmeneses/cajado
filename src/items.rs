//! Transforma o estado do Herdr em linhas pesquisáveis, cada uma com a ação principal (Enter)
//! e as ações extras (⌘K).

use crate::i18n;
use crate::tr;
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
    /// Conversa achada pelo texto (busca do Orca).
    Conversation,
}

impl Kind {
    pub fn section(self) -> &'static str {
        match self {
            Kind::Create => i18n::t("Criar"),
            Kind::Hibernated => i18n::t("Sessões hibernadas"),
            Kind::Agent => i18n::t("Agentes e terminais"),
            Kind::Space => i18n::t("Spaces"),
            Kind::Tab => i18n::t("Tabs"),
            Kind::Recent => i18n::t("Spaces recentes"),
            Kind::Command => i18n::t("Comandos do Herdr"),
            Kind::Conversation => i18n::t("Conversas (Orca)"),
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
            // Chegam depois das outras linhas: sempre no fim, para nada mudar de lugar na tela.
            Kind::Conversation => usize::MAX,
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
    Conversations,
}

impl Scope {
    pub const ALL: [Scope; 7] = [Scope::All, Scope::Agents, Scope::Hibernated, Scope::Spaces, Scope::Tabs, Scope::Commands, Scope::Conversations];
    pub fn label(self) -> &'static str {
        match self {
            Scope::All => i18n::t("Tudo"),
            Scope::Hibernated => i18n::t("Hibernadas"),
            Scope::Agents => i18n::t("Agentes"),
            Scope::Spaces => i18n::t("Spaces"),
            Scope::Tabs => i18n::t("Tabs"),
            Scope::Commands => i18n::t("Comandos"),
            Scope::Conversations => i18n::t("Conversas"),
        }
    }
    /// Nome fixo do filtro (igual em qualquer idioma), aceito por `--filtro`.
    pub fn id(self) -> &'static str {
        match self {
            Scope::All => "all",
            Scope::Hibernated => "hibernated",
            Scope::Agents => "agents",
            Scope::Spaces => "spaces",
            Scope::Tabs => "tabs",
            Scope::Commands => "commands",
            Scope::Conversations => "conversations",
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
            Scope::Conversations => k == Kind::Conversation,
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
    /// Mostra um chat do Orca, no Orca.
    OrcaChat(crate::orca::Chat),
}

/// O que a prévia (Espaço) mostra.
#[derive(Clone, Debug)]
pub enum Preview {
    /// Tela ao vivo de um terminal (`hc read`), com caixa para mandar mensagem.
    Terminal { id: String },
    /// Últimas mensagens do histórico de uma sessão hibernada.
    Hibernated { session: String },
    /// Conversa achada pelo texto: as mensagens a partir do trecho.
    Conversation(Conversation),
    /// Texto pronto (spaces, tabs, comandos).
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Conversation {
    pub session: String,
    /// O id do chat no Orca, para ler por ele quando não há histórico em disco.
    pub chat: Option<String>,
    pub file: Option<std::path::PathBuf>,
    pub at: Option<String>,
    pub excerpt: crate::orca::Excerpt,
    pub reply: Reply,
}

/// O que acontece com uma mensagem escrita na prévia de uma conversa.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Não dá para continuar daqui (só ler).
    No,
    Terminal(String),
    Wake(String),
    /// Retoma numa tab nova (os argumentos de `tab.new`), já com a mensagem.
    Resume(Value),
    /// O mesmo, numa cópia: a original segue intacta.
    Copy(Value),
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
            Action::Copy(_) => i18n::t("Copia para a área de transferência; o launcher fica aberto.").into(),
            Action::Form { .. } => i18n::t("Abre um formulário para preencher antes de rodar.").into(),
            Action::Reload => i18n::t("Lê de novo o estado do Herdr.").into(),
            Action::Settings => i18n::t("Abre as configurações do Cajado.").into(),
            Action::Compose => i18n::t("Abre a prévia da sessão com a caixa de mensagem; Enter envia.").into(),
            _ => {
                let mut h = String::new();
                if self.confirm {
                    h.push_str(i18n::t("Pede um segundo Enter para confirmar. "));
                }
                h.push_str(match (self.raise, self.close_after) {
                    (true, true) => i18n::t("Executa no Herdr, mostra a janela dele e fecha o launcher."),
                    (false, true) => i18n::t("Executa no Herdr e fecha o launcher."),
                    (_, false) => i18n::t("Executa no Herdr e o launcher fica aberto."),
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
    Chat,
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
        let mut sub = tr!("{} · desde {}", place, h.desde);
        if h.card_exists == Some(false) {
            sub.push_str(i18n::t(" · card não encontrado"));
        }
        let mut actions = vec![
            ActionDef::new(i18n::t("Acordar aqui e mostrar"), Action::Hibernar(vec!["--acordar".into(), h.session.clone(), "--focar".into()]))
                .help(i18n::t("Religa o Claude no mesmo lugar do card, com o histórico, e leva você até ele."))
                .raise()
                .busy(i18n::t("Acordando a sessão… (o Claude leva alguns segundos para voltar)")),
            ActionDef::new(i18n::t("Acordar sem trocar de tela"), Action::Hibernar(vec!["--acordar".into(), h.session.clone()]))
                .help(i18n::t("Religa o Claude no lugar do card, mas você continua onde está."))
                .stay()
                .busy(i18n::t("Acordando em segundo plano…")),
        ];
        if let (Some(sp), Some(tb)) = (&h.space_id, &h.tab_id) {
            let mut steps = vec![do_("space.select", json!({"id": sp})), do_("tab.select", json!({"id": tb}))];
            if let Some(card) = &h.card {
                steps.push(do_("pane.focus", json!({"pane": card})));
            }
            actions.push(ActionDef::new(i18n::t("Ir até o card (sem acordar)"), Action::Seq(steps)).raise().help(i18n::t("Mostra o card da sessão no Herdr; ela continua dormindo.")));
        }
        actions.insert(
            2,
            ActionDef::new(i18n::t("Acordar e mandar mensagem…"), Action::Compose)
                .help(i18n::t("Escreva na prévia; ao enviar, a sessão acorda em segundo plano e recebe o texto.")),
        );
        actions.push(ActionDef::new(i18n::t("Copiar ID da sessão"), Action::Copy(h.session.clone())).stay());
        actions.push(ActionDef::new(i18n::t("Copiar comando de retomada"), Action::Copy(format!("cd {:?} && claude --resume {}", h.cwd, h.session))).stay());
        items.push(Item {
            kind: Kind::Hibernated,
            badge: Badge::Moon,
            title: h.title.clone(),
            subtitle: sub,
            keywords: format!("hibernada dormindo acordar retomar resume hibernated sleeping wake {} {}", h.session, short_path(&h.cwd)),
            accessory: Some((if h.rss_mb > 0.0 { format!("{:.0} MB", h.rss_mb) } else { i18n::t("hibernada").into() }, Accent::Iris)),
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
            .unwrap_or_else(|| i18n::t("Terminal").into());
        let title = match &t.tab_name {
            Some(tab) => format!("{tab} - {what}"),
            None => match &t.where_ {
                Some(w) => format!("{w} - {what}"),
                None => what.clone(),
            },
        };
        let mut sub = match &t.space_name {
            Some(s) => s.clone(),
            None => i18n::t("Sem pane (segundo plano)").into(),
        };
        if let Some(c) = &t.cwd {
            sub.push_str(&format!(" · {}", short_path(c)));
        }
        sub.push_str(&format!(" · {}", t.id));
        let (acc, accent, boost) = match t.status.as_deref() {
            Some("blocked") => (i18n::t("precisa de você"), Accent::Love, 60),
            Some("working") => (i18n::t("trabalhando"), Accent::Gold, 20),
            Some("done") => (i18n::t("concluiu"), Accent::Foam, 35),
            Some("idle") => (i18n::t("parado"), Accent::Muted, 10),
            Some("error") => (i18n::t("erro"), Accent::Love, 50),
            Some(_) | None => (i18n::t("vivo"), Accent::Muted, 0),
        };
        let mut actions = Vec::new();
        if t.has_pane() {
            actions.push(ActionDef::new(i18n::t("Ir até este terminal"), do_("agent.focus", json!({"terminal": t.id}))).raise().help(i18n::t("Leva o Herdr até a tab deste terminal e fecha o launcher.")));
        } else {
            actions.push(ActionDef::new(i18n::t("Espiar por cima (sem trocar de tab)"), do_("terminal.peek", json!({"terminal": t.id}))).raise().help(i18n::t("Mostra o terminal ao vivo numa janelinha por cima da tela, sem sair de onde você está; dela dá para virar tab ou fechar.")));
            actions.push(ActionDef::new(i18n::t("Dar uma tab a ele"), do_("terminal.keep", json!({"terminal": t.id, "place": "tab"}))).raise().help(i18n::t("Este terminal roda sem lugar na tela; ganha uma tab própria.")));
        }
        actions.push(
            ActionDef::new(i18n::t("Mandar mensagem…"), Action::Compose)
                .help(i18n::t("Abre a prévia ao vivo com uma caixa de texto; Enter cola o texto na sessão e aperta Enter.")),
        );
        if t.status.as_deref() == Some("working") {
            actions.push(
                ActionDef::new(i18n::t("Interromper o turno"), Action::Interrupt(t.id.clone()))
                    .stay()
                    .help(i18n::t("Aperta a tecla de parar do agente; o processo continua vivo.")),
            );
        }
        if t.has_pane() {
            actions.push(ActionDef::new(i18n::t("Espiar por cima (sem trocar de tab)"), do_("terminal.peek", json!({"terminal": t.id}))).raise().help(i18n::t("Mostra o terminal ao vivo numa janelinha por cima da tela, sem sair de onde você está; dela dá para virar tab ou fechar.")));
        }
        if t.is_claude() {
            actions.push(
                ActionDef::new(i18n::t("Hibernar (libera a memória)"), Action::Hibernar(vec!["--terminal".into(), t.id.clone()]))
                    .help(i18n::t("Fecha o Claude com calma e deixa um card no lugar; acorda depois com o histórico."))
                    .stay()
                    .busy(i18n::t("Hibernando… (espera o Claude sair com calma)")),
            );
        }
        if let Some(p) = &t.pane {
            actions.push(ActionDef::new(i18n::t("Dividir à direita"), do_("pane.split", json!({"direction": "right", "pane": p}))).raise());
            actions.push(ActionDef::new(i18n::t("Dividir abaixo"), do_("pane.split", json!({"direction": "down", "pane": p}))).raise());
            actions.push(ActionDef::new(i18n::t("Zoom neste pane"), do_("pane.zoom", json!({"pane": p}))).raise());
            actions.push(ActionDef::new(i18n::t("Renomear pane…"), form_simple("pane.rename", i18n::t("Dá um nome ao pane."), &[("pane", false, p.clone()), ("name", true, String::new())])));
        }
        actions.push(ActionDef::new(i18n::t("Fixar no topo da lista"), do_("terminal.pin", json!({"terminal": t.id, "pinned": true}))).stay());
        actions.push(ActionDef::new(i18n::t("Desafixar"), do_("terminal.pin", json!({"terminal": t.id, "pinned": false}))).stay());
        actions.push(ActionDef::new(i18n::t("Copiar endereço"), Action::Copy(t.id.clone())).stay());
        actions.push(ActionDef::new(i18n::t("Encerrar terminal"), do_("terminal.kill", json!({"terminal": t.id}))).stay().danger());
        items.push(Item {
            kind: Kind::Agent,
            badge: Badge::Agent,
            title,
            subtitle: sub,
            keywords: format!(
                "agente terminal agent {} {} {} {}",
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
        let mut sub = tr!("{} tabs · {}", s.tab_count, short_path(&s.folder));
        if let Some(m) = &s.machine {
            sub.push_str(&tr!(" · em {}", m));
        }
        let hib_here = snap.hibernated.iter().filter(|h| h.space_id.as_deref() == Some(&s.id)).count();
        let shown = snap.focused_space.as_deref() == Some(&s.id);
        items.push(Item {
            kind: Kind::Space,
            badge: Badge::Space,
            title: s.name.clone(),
            subtitle: sub,
            keywords: format!("space espaço workspace {}", s.folder),
            accessory: if shown {
                Some((i18n::t("na tela").into(), Accent::Pine))
            } else if hib_here > 0 {
                Some((tr!("{} hibernadas", hib_here), Accent::Iris))
            } else {
                None
            },
            actions: vec![
                ActionDef::new(i18n::t("Abrir este space no Herdr"), do_("space.select", json!({"id": s.id}))).raise().help(i18n::t("Leva o Herdr até este space e fecha o launcher.")),
                ActionDef::new(i18n::t("Nova tab aqui"), do_("tab.new", json!({"space": s.id, "folder": s.folder}))).raise(),
                ActionDef::new(tr!("Nova tab com Claude ({})", cfg.mode_desc()), do_("tab.new", json!({"space": s.id, "folder": s.folder, "argv": cfg.claude_argv()}))).raise()
                    .help(tr!("Abre `{}` na pasta deste space.", cfg.claude_argv().join(" "))),
                ActionDef::new(tr!("Nova tab com Claude ({})", alt.1), do_("tab.new", json!({"space": s.id, "folder": s.folder, "argv": crate::config::argv_for(alt.0)}))).raise(),
                ActionDef::new(i18n::t("Nova tab com Claude e tarefa…"), form_simple(
                    "tab.new",
                    i18n::t("Abre uma tab com o Claude já recebendo a primeira mensagem."),
                    &[("space", false, s.id.clone()), ("name", false, String::new()), ("folder", false, s.folder.clone()), ("argv", false, argv_text.clone()), ("task", true, String::new())],
                )),
                ActionDef::new(i18n::t("Renomear space…"), form_simple("space.rename", i18n::t("Novo nome do space."), &[("id", false, s.id.clone()), ("name", true, s.name.clone())])),
                ActionDef::new(i18n::t("Mover para a posição…"), form_simple("space.move", i18n::t("Posição na lista (1 = primeiro)."), &[("id", true, s.id.clone()), ("index", true, String::new())])),
                ActionDef::new(i18n::t("Hibernar todos os Claude deste space"), Action::Hibernar(vec!["--space".into(), s.id.clone()]))
                    .stay()
                    .danger()
                    .busy(i18n::t("Hibernando o space inteiro…")),
                ActionDef::new(i18n::t("Copiar pasta"), Action::Copy(s.folder.clone())).stay(),
                ActionDef::new(i18n::t("Fechar space (o Herdr pergunta antes)"), do_("space.close", json!({"id": s.id}))).raise().danger(),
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
            sub.push_str(&if t.terminal_count == 1 { i18n::t(" · 1 terminal").to_string() } else { tr!(" · {} terminais", t.terminal_count) });
        }
        let accessory = if t.settled {
            Some((i18n::t("guardada").into(), Accent::Muted))
        } else if hib_here > 0 {
            Some((if hib_here == 1 { i18n::t("1 hibernada").into() } else { tr!("{} hibernadas", hib_here) }, Accent::Iris))
        } else if snap.focused_tab.as_deref() == Some(&t.id) {
            Some((i18n::t("na tela").into(), Accent::Pine))
        } else {
            None
        };
        let mut actions = vec![ActionDef::new(i18n::t("Abrir esta tab no Herdr"), go_tab(&t.space_id, &t.id)).raise().help(i18n::t("Leva o Herdr até esta tab e fecha o launcher."))];
        if t.settled {
            actions.push(ActionDef::new(i18n::t("Trazer de volta às listas"), do_("tab.unsettle", json!({"id": t.id}))).stay());
        } else {
            actions.push(ActionDef::new(i18n::t("Guardar (some das listas, segue rodando)"), do_("tab.settle", json!({"id": t.id}))).stay().help(i18n::t("Tira a tab das listas sem fechar nada; ela volta quando é mostrada ou quando um agente nela precisa de você.")));
        }
        actions.push(ActionDef::new(i18n::t("Renomear tab…"), form_simple("tab.rename", i18n::t("Novo nome da tab."), &[("id", false, t.id.clone()), ("name", true, t.name.clone())])));
        actions.push(ActionDef::new(i18n::t("Mover para a posição…"), form_simple("tab.move", i18n::t("Posição no space (1 = primeira)."), &[("id", false, t.id.clone()), ("index", true, String::new())])));
        actions.push(ActionDef::new(i18n::t("Fechar tab e seus terminais"), do_("tab.close", json!({"id": t.id}))).stay().danger());
        items.push(Item {
            kind: Kind::Tab,
            badge: Badge::Tab,
            title: t.name.clone(),
            subtitle: sub,
            keywords: format!("tab aba {}", if t.settled { "guardada settled" } else { "" }),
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
            title: tr!("Reabrir {}", name),
            subtitle: short_path(&r.folder),
            keywords: "recente reabrir space recent reopen".into(),
            accessory: None,
            actions: vec![ActionDef::new(i18n::t("Reabrir space"), do_("space.new", json!({"name": r.name, "folder": r.folder}))).raise()],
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
            actions.push(ActionDef::new(i18n::t("Preencher e rodar…"), form(c, &[])));
        } else {
            let mut a = ActionDef::new(i18n::t("Rodar"), do_(&c.name, json!({}))).raise();
            if danger {
                a = a.danger();
            }
            actions.push(a);
            if !c.args.is_empty() {
                actions.push(ActionDef::new(i18n::t("Rodar com argumentos…"), form(c, &[])));
            }
        }
        actions.push(ActionDef::new(i18n::t("Copiar comando de terminal"), Action::Copy(format!("herdr-app do {}", c.name))).stay());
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
            keywords: format!("comando command {} {}", c.name.replace('.', " "), c.about),
            accessory: Some((c.name.clone(), Accent::Muted)),
            actions,
            boost: 0,
            preview: Preview::Text(String::new()),
        });
    }

    // Novo Claude sem permissões, por padrão no space da configuração (default_space)
    let target = claude_space(snap);
    let target_name = target.map(|x| x.name.clone()).unwrap_or_else(|| i18n::t("da tela").into());
    let target_folder = target.map(|x| x.folder.clone()).unwrap_or_default();
    let focused = snap.spaces.iter().find(|x| snap.focused_space.as_deref() == Some(&x.id));
    let mut new_actions = vec![
        ActionDef::new(tr!("Abrir Claude em {}", target_name), do_("tab.new", in_claude_space(snap, json!({"argv": cfg.claude_argv()}))))
            .raise()
            .help(tr!("Abre `{}` numa tab nova deste space.", cfg.claude_argv().join(" "))),
    ];
    if let Some(f) = focused.filter(|f| target.map(|t| t.id != f.id).unwrap_or(false)) {
        new_actions.push(
            ActionDef::new(tr!("Abrir Claude no space da tela ({})", f.name), do_("tab.new", json!({"space": f.id, "folder": f.folder, "argv": cfg.claude_argv()})))
                .raise()
                .help(i18n::t("Abre no space que está na tela, em vez do padrão.")),
        );
    }
    new_actions.push(ActionDef::new(i18n::t("Abrir com tarefa e pasta…"), form_simple(
        "tab.new",
        i18n::t("Abre o Claude Code já com a primeira mensagem."),
        &[("name", false, String::new()), ("space", false, target.map(|x| x.id.clone()).unwrap_or_default()), ("folder", false, target_folder.clone()), ("argv", false, argv_text.clone()), ("task", true, String::new())],
    )));
    items.push(Item {
        kind: Kind::Create,
        badge: Badge::Plus,
        title: tr!("Novo Claude ({})", cfg.mode_desc()),
        subtitle: tr!("Nova tab em {} com {} (digite a tarefa na busca para já mandá-la)", target_name, cfg.claude_argv().join(" ")),
        keywords: "claude code dangerously skip permissions bypass yolo plano plan novo new abrir open iniciar start sessao session orquestrador".into(),
        accessory: Some((cfg.mode_tag().into(), mode_accent(&cfg))),
        actions: new_actions,
        boost: 30,
        preview: Preview::Text(tr!("Abre uma tab nova em {}\n{}\nrodando:\n\n  {}\n\nO outro space (o da tela) fica em {}.\nDica: digite a tarefa na busca e escolha “Claude com a tarefa …” para ela já chegar como primeira mensagem.\nO modo de abrir muda na engrenagem ({}).", target_name, short_path(&target_folder), cfg.claude_argv().join(" "), key("K"), key(","))),
    });

    // Recarregar
    items.push(Item {
        kind: Kind::Command,
        badge: Badge::Command,
        title: i18n::t("Recarregar a lista").into(),
        subtitle: i18n::t("Lê de novo spaces, tabs, agentes e hibernadas").into(),
        keywords: "atualizar recarregar refresh reload update".into(),
        accessory: Some((key("R"), Accent::Muted)),
        actions: vec![ActionDef::new(i18n::t("Recarregar"), Action::Reload).stay()],
        boost: 0,
        preview: Preview::Text(String::new()),
    });

    // Configurações
    items.push(Item {
        kind: Kind::Command,
        badge: Badge::Command,
        title: i18n::t("Configurações do Cajado").into(),
        subtitle: tr!("Atalho Hyper+{}, modo de abrir o Claude ({}), ordem da lista, space padrão", cfg.key_label(), cfg.mode_tag()),
        keywords: "configuracoes ajustes preferencias opcoes settings preferences options atalho shortcut tecla key modo mode yolo plano plan permissoes permissions ordem order space padrao default titulo title idioma language".into(),
        accessory: Some((key(","), Accent::Muted)),
        actions: vec![ActionDef::new(i18n::t("Abrir configurações"), Action::Settings).stay()],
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

/// O space local cuja pasta é a desta conversa, ou a mais próxima acima dela.
fn space_of<'a>(snap: &'a Snapshot, cwd: &str) -> Option<&'a crate::model::Space> {
    snap.spaces
        .iter()
        .filter(|s| s.machine.is_none() && !s.id.contains('/') && !s.folder.is_empty())
        .filter(|s| std::path::Path::new(cwd).starts_with(&s.folder))
        .max_by_key(|s| s.folder.len())
}

/// Uma conversa achada pelo Orca vira linha. `items` são as linhas do Herdr: se a conversa já está
/// lá (hibernada ou num terminal), as ações são as mesmas de lá.
pub fn conversation(h: &crate::orca::Hit, items: &[Item], snap: &Snapshot, cfg: &crate::config::Config, now: i64) -> Item {
    use crate::orca::Place;
    let private = cfg.private_folder(&h.cwd);
    let title = if private.is_some() { i18n::t("Conversa reservada").to_string() } else { h.title.clone() };
    let folder = match private {
        Some(p) => p.to_string(),
        None if h.cwd.is_empty() => i18n::t("pasta desconhecida").into(),
        None => folder_name(&h.cwd),
    };

    let read = ActionDef::new(i18n::t("Ler a conversa"), Action::Compose).help(i18n::t("Mostra as mensagens a partir do trecho encontrado."));
    let hibernated = items.iter().find(|it| matches!(&it.preview, Preview::Hibernated { session } if *session == h.session));
    let (actions, reply, state, accent) = if let Place::Terminal(term) = &h.place {
        let row = items.iter().find(|it| matches!(&it.preview, Preview::Terminal { id } if id == term));
        let actions = row.map(|it| it.actions.clone()).unwrap_or_else(|| {
            vec![ActionDef::new(i18n::t("Ir até este terminal"), do_("agent.focus", json!({"terminal": term}))).raise()]
        });
        (actions, Reply::Terminal(term.clone()), i18n::t("aberta"), Accent::Foam)
    } else if let Some(row) = hibernated {
        (row.actions.clone(), Reply::Wake(h.session.clone()), i18n::t("hibernada"), Accent::Iris)
    } else {
        let mut actions = Vec::new();
        if let Some(chat) = &h.chat {
            let folder_there = chat.workspace.split_once("::").is_some_and(|(_, p)| std::path::Path::new(p).is_dir());
            if chat.bot.is_some() {
                actions.push(ActionDef::new(i18n::t("Abrir este chat no Orca"), Action::OrcaChat(chat.clone())).raise().help(i18n::t("Leva o Orca até este chat e fecha o launcher.")));
            } else if folder_there {
                actions.push(
                    ActionDef::new(i18n::t("Abrir o workspace no Orca"), Action::OrcaChat(chat.clone()))
                        .raise()
                        .help(i18n::t("Leva o Orca até o workspace em que este chat aconteceu e fecha o launcher.")),
                );
            }
        }
        let open = |argv: Vec<String>| {
            let name: String = if private.is_some() { folder.clone() } else { title.chars().take(48).collect() };
            let mut v = json!({"name": name, "folder": h.cwd, "argv": argv});
            if let Some(sp) = space_of(snap, &h.cwd).or_else(|| claude_space(snap)) {
                v["space"] = json!(sp.id);
            }
            v
        };
        let claude = |extra: &[&str]| {
            let mut argv = cfg.claude_argv();
            argv.extend(["--resume", h.session.as_str()].iter().chain(extra).map(|x| x.to_string()));
            open(argv)
        };
        let mut reply = Reply::No;
        // Duas janelas na mesma conversa embaralham o histórico: aberta em outro lugar ou chat do
        // Orca, só em cópia.
        let claude_history = h.agent == "claude" && h.file.is_some();
        if h.cwd_exists && h.chat.is_none() && h.place == Place::Closed {
            let args = if h.agent == "claude" && !claude_history {
                None
            } else if claude_history {
                let args = claude(&[]);
                reply = Reply::Resume(args.clone());
                Some(args)
            } else {
                h.resume.clone().map(|cmd| open(vec![std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()), "-lc".into(), cmd]))
            };
            if let Some(args) = args {
                let mut quiet = args.clone();
                quiet["focus"] = json!(false);
                actions.push(ActionDef::new(i18n::t("Retomar no Herdr"), do_("tab.new", args)).raise().help(i18n::t("Abre uma tab com a conversa, na pasta em que ela nasceu, com todo o histórico.")));
                actions.push(ActionDef::new(i18n::t("Retomar sem trocar de tela"), do_("tab.new", quiet)).stay().help(i18n::t("Abre a tab no fim do space e você continua onde está.")));
            }
        }
        if h.cwd_exists && claude_history {
            let args = claude(&["--fork-session"]);
            if reply == Reply::No {
                reply = Reply::Copy(args.clone());
            }
            actions.push(ActionDef::new(i18n::t("Continuar numa cópia no Herdr"), do_("tab.new", args)).raise().help(i18n::t("Abre uma conversa nova com o mesmo histórico; a original fica como está.")));
        }
        let (state, accent) = match (&h.chat, &h.place) {
            (Some(_), _) => ("chat", Accent::Gold),
            (_, Place::Elsewhere) => (i18n::t("aberta"), Accent::Foam),
            _ => ("", Accent::Muted),
        };
        actions.push(read);
        actions.push(ActionDef::new(i18n::t("Copiar ID da sessão"), Action::Copy(h.session.clone())).stay());
        if let Some(cmd) = &h.resume {
            actions.push(ActionDef::new(i18n::t("Copiar comando de retomada"), Action::Copy(cmd.clone())).stay());
        }
        (actions, reply, state, accent)
    };
    let agent = match h.agent.as_str() {
        "claude" | "" => String::new(),
        other => {
            let mut c = pretty_app(other).chars().collect::<Vec<_>>();
            c[0] = c[0].to_ascii_uppercase();
            c.into_iter().collect()
        }
    };
    let label = [agent.as_str(), state, &crate::orca::age(now - h.updated)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
    Item {
        kind: Kind::Conversation,
        badge: Badge::Chat,
        title,
        subtitle: folder,
        keywords: String::new(),
        accessory: Some((label, accent)),
        actions,
        boost: 0,
        preview: Preview::Conversation(Conversation {
            session: h.session.clone(),
            chat: h.chat.as_ref().map(|c| c.id.clone()),
            file: h.file.clone(),
            at: h.at.clone(),
            excerpt: if private.is_some() { vec![] } else { h.excerpt.clone() },
            reply,
        }),
    }
}

/// Esta ação abre a própria conversa (não uma cópia) numa tab?
pub fn resumes(action: &Action, h: &crate::orca::Hit) -> bool {
    let Action::Do { args, .. } = action else { return false };
    let argv: Vec<&str> = args["argv"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let its_own = argv.windows(2).any(|w| w == ["--resume", h.session.as_str()]) || h.resume.as_deref().is_some_and(|r| argv.contains(&r));
    its_own && !argv.contains(&"--fork-session")
}

/// A ação de mandar um texto pela prévia: (ação, rótulo, o que o rodapé mostra enquanto roda).
pub fn reply(preview: &Preview, text: &str) -> Option<(Action, String, String)> {
    let to = match preview {
        Preview::Terminal { id } => Reply::Terminal(id.clone()),
        Preview::Hibernated { session } => Reply::Wake(session.clone()),
        Preview::Conversation(c) => c.reply.clone(),
        Preview::Text(_) => Reply::No,
    };
    let text = text.to_string();
    let with_task = |mut args: Value, text: String| {
        args["task"] = json!(text);
        do_("tab.new", args)
    };
    Some(match to {
        Reply::No => return None,
        Reply::Terminal(id) => (Action::Send { terminal: id.clone(), text }, tr!("Mensagem para {}", id), i18n::t("Enviando…").into()),
        Reply::Wake(session) => (
            Action::WakeAndSend { session, text },
            i18n::t("Acordar e mandar").into(),
            i18n::t("Acordando e enviando… (pode fechar a janela)").into(),
        ),
        Reply::Resume(args) => (with_task(args, text), i18n::t("Retomar e mandar").into(), i18n::t("Retomando a conversa…").into()),
        Reply::Copy(args) => (with_task(args, text), i18n::t("Copiar a conversa e mandar").into(), i18n::t("Abrindo a cópia…").into()),
    })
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
    let target_name = claude_space(snap).map(|x| x.name.clone()).unwrap_or_else(|| i18n::t("o space da tela").into());
    vec![
        Item {
            kind: Kind::Create,
            badge: Badge::Plus,
            title: tr!("Claude com a tarefa “{}”", q),
            subtitle: tr!("Nova tab em {}, {}, já recebendo o texto", target_name, cfg.mode_desc()),
            keywords: String::new(),
            accessory: Some((cfg.mode_tag().into(), mode_accent(&cfg))),
            actions: vec![
                ActionDef::new(i18n::t("Abrir Claude com a tarefa"), do_("tab.new", in_default(json!({"argv": cfg.claude_argv(), "task": q})))).raise()
                    .help(tr!("Abre `{}` e manda o texto como primeira mensagem.", cfg.claude_argv().join(" "))),
                ActionDef::new(i18n::t("Abrir em segundo plano (sem trocar de tela)"), do_("tab.new", in_default(json!({"argv": cfg.claude_argv(), "task": q, "focus": false})))).stay()
                    .help(i18n::t("Cria a tab no fim do space e você continua onde está.")),
                ActionDef::new(i18n::t("Abrir no space da tela"), do_("tab.new", with_folder(json!({"argv": cfg.claude_argv(), "task": q})))).raise()
                    .help(i18n::t("Abre no space que está na tela, em vez do padrão.")),
                ActionDef::new(tr!("Abrir {}", alt.1), do_("tab.new", in_default(json!({"argv": crate::config::argv_for(alt.0), "task": q})))).raise(),
            ],
            boost: 0,
            preview: Preview::Text(String::new()),
        },
        Item {
            kind: Kind::Create,
            badge: Badge::Plus,
            title: tr!("Nova tab “{}” com Claude", q),
            subtitle: tr!("No space da tela, {} ({} para as outras opções)", cfg.mode_desc(), key("K")),
            keywords: String::new(),
            accessory: None,
            actions: vec![
                ActionDef::new(tr!("Criar tab com Claude ({})", cfg.mode_desc()), do_("tab.new", with_folder(json!({"name": q, "argv": cfg.claude_argv()})))).raise()
                    .help(tr!("Abre `{}` numa tab com esse nome.", cfg.claude_argv().join(" "))),
                ActionDef::new(tr!("Criar tab com Claude ({})", alt.1), do_("tab.new", with_folder(json!({"name": q, "argv": crate::config::argv_for(alt.0)})))).raise(),
                ActionDef::new(i18n::t("Criar tab vazia"), do_("tab.new", with_folder(json!({"name": q})))).raise(),
            ],
            boost: 0,
            preview: Preview::Text(String::new()),
        },
        Item {
            kind: Kind::Create,
            badge: Badge::Plus,
            title: tr!("Novo space “{}”", q),
            subtitle: tr!("Pasta: a do terminal focado ({} para escolher outra)", key("K")),
            keywords: String::new(),
            accessory: None,
            actions: vec![
                ActionDef::new(i18n::t("Criar space"), do_("space.new", json!({"name": q}))).raise(),
                ActionDef::new(tr!("Criar space com Claude ({})", cfg.mode_desc()), do_("space.new", json!({"name": q, "argv": cfg.claude_argv()}))).raise(),
                ActionDef::new(i18n::t("Criar space escolhendo a pasta…"), form_simple(
                    "space.new",
                    i18n::t("Cria um space novo."),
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
        "space.new" => i18n::t("Novo space"),
        "space.close" => i18n::t("Fechar space"),
        "space.rename" => i18n::t("Renomear space"),
        "space.move" => i18n::t("Mover space"),
        "space.select" => i18n::t("Mostrar space"),
        "space.next" => i18n::t("Próximo space"),
        "space.prev" => i18n::t("Space anterior"),
        "tab.new" => i18n::t("Nova tab"),
        "tab.close" => i18n::t("Fechar tab"),
        "tab.rename" => i18n::t("Renomear tab"),
        "tab.move" => i18n::t("Mover tab"),
        "tab.select" => i18n::t("Mostrar tab"),
        "tab.settle" => i18n::t("Guardar tab"),
        "tab.unsettle" => i18n::t("Trazer tab de volta"),
        "tab.next" => i18n::t("Próxima tab"),
        "tab.prev" => i18n::t("Tab anterior"),
        "pane.split" => i18n::t("Dividir pane"),
        "pane.close" => i18n::t("Fechar pane"),
        "pane.zoom" => i18n::t("Zoom no pane"),
        "pane.rename" => i18n::t("Renomear pane"),
        "pane.focus" => i18n::t("Focar pane"),
        "pane.go" => i18n::t("Ir para o pane vizinho"),
        "pane.resize" => i18n::t("Redimensionar pane"),
        "pane.swap" => i18n::t("Trocar panes de lugar"),
        "terminal.open" => i18n::t("Abrir terminal"),
        "terminal.keep" => i18n::t("Dar um pane a um terminal"),
        "terminal.park" => i18n::t("Estacionar terminal"),
        "terminal.right_click" => i18n::t("Clique direito do terminal"),
        "terminal.pin" => i18n::t("Fixar agente no topo"),
        "terminal.kill" => i18n::t("Encerrar terminal"),
        "terminal.peek" => i18n::t("Espiar terminal"),
        "terminal.show" => i18n::t("Mostrar terminal no pane"),
        "terminal.select_all" => i18n::t("Selecionar tudo no terminal"),
        "terminal.select" => i18n::t("Selecionar no terminal"),
        "terminal.adjust_selection" => i18n::t("Ajustar seleção"),
        "terminal.clear_selection" => i18n::t("Limpar seleção"),
        "terminal.copy" => i18n::t("Copiar seleção"),
        "terminal.scroll" => i18n::t("Rolar terminal"),
        "terminal.send_key" => i18n::t("Mandar tecla ao terminal"),
        "terminal.paste" => i18n::t("Colar no terminal"),
        "terminal.paste_image" => i18n::t("Colar imagem"),
        "terminal.search" => i18n::t("Buscar no terminal"),
        "agent.focus" => i18n::t("Mostrar agente"),
        "agent.next" => i18n::t("Próximo agente"),
        "agent.prev" => i18n::t("Agente anterior"),
        "agent.select" => i18n::t("Mostrar agente pela posição"),
        "layout.switch" => i18n::t("Trocar layout"),
        "layout.clone" => i18n::t("Duplicar layout"),
        "mod.clone" => i18n::t("Duplicar mod"),
        "layout.set" => i18n::t("Substituir layout"),
        "layout.toggle" => i18n::t("Mostrar/esconder parte do layout"),
        "layout.show" => i18n::t("Mostrar parte do layout"),
        "layout.hide" => i18n::t("Esconder parte do layout"),
        "layout.resize" => i18n::t("Redimensionar parte do layout"),
        "layout.select" => i18n::t("Escolher filho de pilha"),
        "layout.reset" => i18n::t("Restaurar layout"),
        "mod.open" => i18n::t("Abrir mod"),
        "overlay.close" => i18n::t("Fechar sobreposição"),
        "app.help" => i18n::t("Teclas do Herdr"),
        "app.welcome" => i18n::t("Boas-vindas"),
        "app.whats_new" => i18n::t("Novidades da versão"),
        "app.feedback" => i18n::t("Rascunhar feedback"),
        "app.palette" => i18n::t("Paleta de comandos do Herdr"),
        "app.settings" => i18n::t("Ajustes"),
        "app.check_updates" => i18n::t("Procurar atualizações"),
        "app.update_core" => i18n::t("Atualizar o herdr-core"),
        "app.reset" => i18n::t("Voltar à tela padrão"),
        "app.theme" => i18n::t("Trocar tema"),
        "app.zoom_in" => i18n::t("Aumentar tudo"),
        "app.zoom_out" => i18n::t("Diminuir tudo"),
        "app.zoom_reset" => i18n::t("Tamanho normal"),
        "app.update" => i18n::t("Reiniciar na atualização"),
        "app.restart" => i18n::t("Reiniciar o Herdr"),
        "app.quit" => i18n::t("Sair do Herdr"),
        "app.hide" => i18n::t("Esconder o Herdr"),
        "app.hide_others" => i18n::t("Esconder outros apps"),
        "app.show_all" => i18n::t("Mostrar todos os apps"),
        "window.close" => i18n::t("Fechar janela"),
        "window.minimize" => i18n::t("Minimizar janela"),
        "window.maximize" => i18n::t("Maximizar janela"),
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
            .map(|x| format!("{} {}", x.id, x.status.clone().unwrap_or_else(|| i18n::t("vivo").into())))
            .collect();
        let hib = snap.hibernated.iter().filter(|h| h.tab_id.as_deref() == Some(&t.id)).count();
        let mut line = format!("• {}", t.name);
        if !terms.is_empty() {
            line.push_str(&format!("   [{}]", terms.join(", ")));
        }
        if hib > 0 {
            line.push_str(&format!("   ({})", if hib == 1 { i18n::t("1 hibernada").to_string() } else { tr!("{} hibernadas", hib) }));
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
        out.push_str(&format!("{}\n", i18n::t("Nenhum terminal rodando nesta tab.")));
    }
    for x in terms {
        out.push_str(&format!("• {} {}   {}\n", x.id, x.app.clone().or(x.agent.clone()).unwrap_or_default(), x.status.clone().unwrap_or_else(|| i18n::t("vivo").into())));
    }
    for h in hibs {
        out.push_str(&format!("{}\n", tr!("☾ {}   hibernada desde {}", h.title, h.desde)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::orca::{Chat, Hit, Place};

    fn hit() -> Hit {
        Hit {
            agent: "claude".into(),
            session: "s1".into(),
            title: "Atalho do teclado".into(),
            cwd: "/Users/demo/Projetos/site/src".into(),
            cwd_exists: true,
            updated: 0,
            excerpt: vec![("o ".into(), false), ("Karabiner".into(), true)],
            at: Some("2026-12-01T10:00:00.000Z".into()),
            resume: Some("cd '/x' && claude --resume 's1'".into()),
            file: Some("/tmp/s1.jsonl".into()),
            chat: None,
            place: Place::Closed,
        }
    }
    fn cfg() -> Config {
        Config { claude_mode: "plan".into(), private_folders: vec!["Clínica".into()], ..Default::default() }
    }
    fn row(h: &Hit) -> Item {
        let snap = load_demo();
        conversation(h, &build(&snap), &snap, &cfg(), 7200)
    }
    fn tab_new(a: &Action) -> &Value {
        match a {
            Action::Do { cmd, args } if cmd == "tab.new" => args,
            other => panic!("esperava tab.new, veio {other:?}"),
        }
    }
    fn reply_of(it: &Item) -> &Reply {
        match &it.preview {
            Preview::Conversation(c) => &c.reply,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn conversa_fechada_retoma_no_space_da_pasta() {
        let it = row(&hit());
        let args = tab_new(&it.actions[0].action);
        assert_eq!(args["argv"], json!(["claude", "--permission-mode", "plan", "--resume", "s1"]));
        assert_eq!(args["folder"], "/Users/demo/Projetos/site/src", "o --resume só acha a conversa na pasta dela");
        assert_eq!(args["space"], "sp2", "o space “site” contém a pasta");
        assert_eq!(args["name"], "Atalho do teclado");
        assert!(it.actions[0].raise && it.actions[0].close_after);
        assert_eq!(reply_of(&it), &Reply::Resume(args.clone()));
        assert_eq!(it.accessory.as_ref().unwrap().0, crate::orca::age(7200));
    }

    #[test]
    fn conversa_hibernada_acorda_em_vez_de_abrir_outra() {
        let it = row(&Hit { session: "a1".into(), ..hit() });
        assert!(matches!(&it.actions[0].action, Action::Hibernar(a) if a[..2] == ["--acordar", "a1"]), "{:?}", it.actions[0]);
        assert_eq!(reply_of(&it), &Reply::Wake("a1".into()));
    }

    #[test]
    fn conversa_aberta_no_herdr_leva_ao_terminal() {
        let it = row(&Hit { place: Place::Terminal("t12".into()), ..hit() });
        assert!(matches!(&it.actions[0].action, Action::Do { cmd, args } if cmd == "agent.focus" && args["terminal"] == "t12"), "{:?}", it.actions[0]);
        assert_eq!(reply_of(&it), &Reply::Terminal("t12".into()));
    }

    #[test]
    fn conversa_aberta_fora_do_herdr_so_continua_em_copia() {
        let it = row(&Hit { place: Place::Elsewhere, ..hit() });
        let args = tab_new(&it.actions[0].action);
        assert_eq!(args["argv"], json!(["claude", "--permission-mode", "plan", "--resume", "s1", "--fork-session"]));
        assert_eq!(reply_of(&it), &Reply::Copy(args.clone()));
        let resumes_original = |a: &ActionDef| matches!(&a.action, Action::Do { args, .. } if !args["argv"].as_array().unwrap().contains(&json!("--fork-session")));
        assert!(!it.actions.iter().any(resumes_original), "duas janelas na mesma conversa");
    }

    #[test]
    fn chat_do_orca_abre_no_orca_e_a_copia_fica_de_segunda_opcao() {
        let dir = std::env::temp_dir().display().to_string();
        let chat = |workspace: String, bot: Option<&str>| Hit { chat: Some(Chat { id: "c1".into(), workspace, bot: bot.map(String::from) }), resume: None, ..hit() };
        for h in [chat(format!("repo::{dir}"), None), chat("folder:1".into(), Some("Inácio"))] {
            let it = row(&h);
            assert!(matches!(&it.actions[0].action, Action::OrcaChat(c) if Some(c) == h.chat.as_ref()), "{:?}", it.actions[0]);
            assert!(tab_new(&it.actions[1].action)["argv"].as_array().unwrap().contains(&json!("--fork-session")));
        }
        for h in [chat("repo::/nao/existe/mais".into(), None), chat("folder:1".into(), None)] {
            assert!(tab_new(&row(&h).actions[0].action)["argv"].as_array().unwrap().contains(&json!("--fork-session")), "sem onde abrir no Orca, o Enter continua na cópia");
        }
    }

    #[test]
    fn pasta_apagada_so_deixa_ler() {
        let it = row(&Hit { cwd_exists: false, ..hit() });
        assert!(matches!(it.actions[0].action, Action::Compose));
        assert_eq!(reply_of(&it), &Reply::No);
        assert!(!it.actions.iter().any(|a| matches!(a.action, Action::Do { .. })));
    }

    #[test]
    fn sem_historico_em_disco_nao_oferece_retomar_nem_copiar() {
        let chat = Some(Chat { id: "c1".into(), workspace: "folder:1".into(), bot: None });
        for h in [Hit { file: None, ..hit() }, Hit { file: None, chat, resume: None, ..hit() }] {
            let it = row(&h);
            assert!(matches!(it.actions[0].action, Action::Compose), "o Claude responderia “No conversation found”: {:?}", it.actions[0]);
            assert_eq!(reply_of(&it), &Reply::No);
        }
    }

    #[test]
    fn outro_agente_retoma_com_o_comando_do_orca() {
        let it = row(&Hit { agent: "codex".into(), resume: Some("cd '/x' && codex resume 'c1'".into()), ..hit() });
        let argv = tab_new(&it.actions[0].action)["argv"].as_array().unwrap().clone();
        assert_eq!(argv[1..], [json!("-lc"), json!("cd '/x' && codex resume 'c1'")]);
        assert!(it.accessory.as_ref().unwrap().0.contains("Codex"));
        assert_eq!(reply_of(&it), &Reply::No);
    }

    #[test]
    fn pasta_reservada_nao_mostra_titulo_trecho_nem_subpasta() {
        let h = Hit { title: "Consulta de Maria".into(), cwd: "/Users/demo/Clinica/Adultos/Maria da Silva".into(), excerpt: vec![("Maria".into(), true)], ..hit() };
        let it = row(&h);
        let Preview::Conversation(c) = &it.preview else { panic!() };
        assert!(c.excerpt.is_empty());
        for text in [&it.title, &it.subtitle, &tab_new(&it.actions[0].action)["name"].to_string()] {
            assert!(!text.contains("Maria"), "{text}");
        }
        assert!(it.subtitle.contains("Clínica"));
    }

    #[test]
    fn mensagem_na_previa_retoma_ja_com_o_texto() {
        let (action, ..) = reply(&row(&hit()).preview, "continue").unwrap();
        assert_eq!(tab_new(&action)["task"], "continue");
        let (action, ..) = reply(&row(&Hit { session: "a1".into(), ..hit() }).preview, "oi").unwrap();
        assert!(matches!(action, Action::WakeAndSend { session, text } if session == "a1" && text == "oi"));
        assert!(reply(&row(&Hit { cwd_exists: false, ..hit() }).preview, "oi").is_none());
        assert!(reply(&Preview::Text("x".into()), "oi").is_none());
    }
}
