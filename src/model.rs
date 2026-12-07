//! O que o launcher sabe sobre o Herdr-app: spaces, tabs, terminais, sessões hibernadas,
//! spaces recentes e a lista completa de comandos. Tudo vem das CLIs (`herdr-app`, `hc`,
//! `herdr-app-hibernar`) e do estado da hibernação em disco, só leitura.

use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Space {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub machine: Option<String>,
    pub active: bool,
    pub tab_count: usize,
}

#[derive(Clone, Debug)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub space_id: String,
    pub space_name: String,
    pub active: bool,
    pub settled: bool,
    pub terminal_count: usize,
    pub position: usize,
}

#[derive(Clone, Debug)]
pub struct Terminal {
    pub id: String,
    pub pane: Option<String>,
    pub status: Option<String>,
    pub app: Option<String>,
    pub name: Option<String>,
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    pub tab_id: Option<String>,
    pub tab_name: Option<String>,
    pub cwd: Option<String>,
    pub agent: Option<String>,
    pub where_: Option<String>,
    pub is_sub_agent: bool,
}

impl Terminal {
    pub fn is_claude(&self) -> bool {
        self.app.as_deref().map(|a| a.contains("claude")).unwrap_or(false)
            || self.agent.as_deref().map(|a| a.contains("claude")).unwrap_or(false)
    }
    pub fn has_pane(&self) -> bool {
        self.pane.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Hibernated {
    pub session: String,
    pub title: String,
    pub cwd: String,
    pub desde: String,
    pub ultima: String,
    pub hibernated_at: i64,
    pub rss_mb: f64,
    pub space_id: Option<String>,
    pub space_name: Option<String>,
    pub tab_id: Option<String>,
    pub tab_name: Option<String>,
    pub card: Option<String>,
    pub card_exists: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct Recent {
    pub name: String,
    pub folder: String,
}

#[derive(Clone, Debug)]
pub struct CmdArg {
    pub name: String,
    pub required: bool,
}

#[derive(Clone, Debug)]
pub struct HerdrCommand {
    pub name: String,
    pub args: Vec<CmdArg>,
    pub about: String,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub spaces: Vec<Space>,
    pub tabs: Vec<Tab>,
    pub terminals: Vec<Terminal>,
    pub hibernated: Vec<Hibernated>,
    pub recents: Vec<Recent>,
    pub commands: Vec<HerdrCommand>,
    pub focused_space: Option<String>,
    pub focused_tab: Option<String>,
    pub focused_agent: Option<String>,
    /// Problemas ao ler alguma fonte; mostrados no rodapé, nunca escondidos.
    pub problems: Vec<String>,
    pub demo: bool,
}

// ---------------------------------------------------------------------------------------------
// Onde ficam os programas (o launcher pode ser aberto pelo Finder/Karabiner, sem o PATH do shell)
// ---------------------------------------------------------------------------------------------

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn child_path() -> String {
    let h = home();
    let mut parts = vec![
        h.join(".local/bin").display().to_string(),
        "/opt/homebrew/bin".to_string(),
        "/usr/local/bin".to_string(),
        "/usr/bin".to_string(),
        "/bin".to_string(),
        "/usr/sbin".to_string(),
        "/sbin".to_string(),
    ];
    if let Ok(p) = std::env::var("PATH") {
        for x in p.split(':') {
            if !x.is_empty() && !parts.iter().any(|y| y == x) {
                parts.push(x.to_string());
            }
        }
    }
    parts.join(":")
}

/// Existe este programa (na PATH que os filhos recebem)?
pub fn has_tool(name: &str) -> bool {
    tool(name) != name
}

/// Como se escreve o atalho de comando neste sistema: ⌘K no Mac, ctrl K no Linux.
pub fn key(k: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{k}")
    } else {
        format!("ctrl {k}")
    }
}

pub fn tool(name: &str) -> String {
    for dir in child_path().split(':') {
        let p = PathBuf::from(dir).join(name);
        if p.is_file() {
            return p.display().to_string();
        }
    }
    name.to_string()
}

pub fn command(name: &str) -> Command {
    let mut c = Command::new(tool(name));
    c.env("PATH", child_path());
    c
}

pub fn run_json(name: &str, args: &[&str]) -> Result<Value, String> {
    let out = command(name)
        .args(args)
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() { text.trim().to_string() } else { err.trim().to_string() };
        return Err(format!("{name} {}: {}", args.join(" "), first_line(&msg)));
    }
    serde_json::from_str(&text).map_err(|e| crate::tr!("{} {}: JSON inválido ({})", name, args.join(" "), e))
}

pub fn first_line(s: &str) -> String {
    let l = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if l.chars().count() > 160 {
        format!("{}…", l.chars().take(160).collect::<String>())
    } else {
        l.to_string()
    }
}

fn s(v: &Value, k: &str) -> Option<String> {
    let raw = v.get(k).and_then(|x| x.as_str())?;
    let out = if k == "name" || k == "title" { tidy_name(raw) } else { raw.to_string() };
    Some(out).filter(|x| !x.is_empty())
}

/// Tira os emojis coloridos dos nomes (a fonte da janela não tem como desenhá-los e
/// eles viravam um retângulo vazio).
pub fn tidy_name(s: &str) -> String {
    let kept: String = s
        .chars()
        .filter(|c| {
            let u = *c as u32;
            !((0x1F000..=0x1FAFF).contains(&u) || u == 0xFE0F || u == 0x200D || u == 0x20E3)
        })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------------------------
// Carregar tudo
// ---------------------------------------------------------------------------------------------

pub fn load_live() -> Snapshot {
    let mut snap = Snapshot::default();

    // As quatro leituras rodam ao mesmo tempo (cada CLI leva ~0,3 s).
    let (commands, ls, status, hc) = std::thread::scope(|sc| {
        let a = sc.spawn(|| run_json("herdr-app", &["commands"]));
        let b = sc.spawn(|| run_json("herdr-app", &["ls"]));
        let c = sc.spawn(|| run_json("herdr-app", &["status"]));
        let d = sc.spawn(|| run_json("hc", &["ls"]));
        let j = |h: std::thread::ScopedJoinHandle<'_, Result<Value, String>>| h.join().unwrap_or_else(|_| Err(crate::i18n::t("leitura falhou").into()));
        (j(a), j(b), j(c), j(d))
    });

    // A lista de comandos funciona mesmo sem a janela aberta.
    match commands {
        Ok(v) => snap.commands = parse_commands(&v),
        Err(e) => snap.problems.push(e),
    }
    match ls {
        Ok(v) => parse_ls(&v, &mut snap),
        Err(e) => snap.problems.push(crate::tr!("Janela do Herdr não respondeu ({})", e)),
    }
    if let Ok(v) = status {
        snap.focused_space = s(&v, "space");
        snap.focused_tab = s(&v, "tab");
        snap.focused_agent = s(&v, "agent");
    }
    match hc {
        Ok(v) => merge_hc(&v, &mut snap),
        Err(e) => snap.problems.push(e),
    }

    load_hibernated(&mut snap);
    snap
}

pub fn parse_commands(v: &Value) -> Vec<HerdrCommand> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    let name = s(c, "name")?;
                    let args = c
                        .get("args")
                        .and_then(|a| a.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| {
                                    Some(CmdArg {
                                        name: s(x, "name")?,
                                        required: x.get("required").and_then(|r| r.as_bool()).unwrap_or(false),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(HerdrCommand { name, args, about: s(c, "about").unwrap_or_default() })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_ls(v: &Value, snap: &mut Snapshot) {
    let spaces = v.get("spaces").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    for sp in &spaces {
        let Some(id) = s(sp, "id") else { continue };
        let folder = s(sp, "folder").unwrap_or_default();
        let name = s(sp, "name").unwrap_or_else(|| folder_name(&folder));
        let tabs = sp.get("tabs").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        snap.spaces.push(Space {
            id: id.clone(),
            name: name.clone(),
            folder,
            machine: s(sp, "machine"),
            active: sp.get("active").and_then(|x| x.as_bool()).unwrap_or(false),
            tab_count: tabs.len(),
        });
        for (i, tb) in tabs.iter().enumerate() {
            let Some(tid) = s(tb, "id") else { continue };
            let tname = s(tb, "name").unwrap_or_else(|| format!("{}", i + 1));
            let terms = tb.get("terminals").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            snap.tabs.push(Tab {
                id: tid.clone(),
                name: tname.clone(),
                space_id: id.clone(),
                space_name: name.clone(),
                active: tb.get("active").and_then(|x| x.as_bool()).unwrap_or(false),
                settled: tb.get("settled").and_then(|x| x.as_bool()).unwrap_or(false),
                terminal_count: terms.len(),
                position: i + 1,
            });
            for t in &terms {
                push_terminal(t, &id, &name, &tid, &tname, false, snap);
            }
        }
    }
    if let Some(rec) = v.get("recent").and_then(|x| x.as_array()) {
        for r in rec {
            let folder = s(r, "folder").unwrap_or_default();
            if folder.is_empty() {
                continue;
            }
            let name = s(r, "name").unwrap_or_else(|| folder_name(&folder));
            snap.recents.push(Recent { name, folder });
        }
    }
}

fn push_terminal(t: &Value, sid: &str, sname: &str, tid: &str, tname: &str, sub: bool, snap: &mut Snapshot) {
    let Some(id) = s(t, "terminal") else { return };
    let pane = s(t, "pane").filter(|p| !p.starts_with("adopt:"));
    snap.terminals.push(Terminal {
        id,
        pane,
        status: s(t, "status"),
        app: s(t, "app"),
        name: s(t, "name"),
        space_id: Some(sid.to_string()),
        space_name: Some(sname.to_string()),
        tab_id: Some(tid.to_string()),
        tab_name: Some(tname.to_string()),
        cwd: None,
        agent: None,
        where_: None,
        is_sub_agent: sub,
    });
    if let Some(subs) = t.get("sub_agents").and_then(|x| x.as_array()) {
        for st in subs {
            push_terminal(st, sid, sname, tid, tname, true, snap);
        }
    }
}

fn merge_hc(v: &Value, snap: &mut Snapshot) {
    let terms = v.get("terminals").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (i, t) in snap.terminals.iter().enumerate() {
        index.insert(t.id.clone(), i);
    }
    for t in &terms {
        let Some(addr) = s(t, "address") else { continue };
        if s(t, "state").as_deref().map(|x| x != "live").unwrap_or(false) {
            continue;
        }
        if let Some(&i) = index.get(&addr) {
            let e = &mut snap.terminals[i];
            e.cwd = s(t, "cwd");
            e.agent = s(t, "agent");
            e.where_ = s(t, "where");
        } else {
            // Terminal vivo sem pane na janela (trabalho em segundo plano, sub-agente).
            snap.terminals.push(Terminal {
                id: addr,
                pane: None,
                status: s(t, "status"),
                app: None,
                name: s(t, "name"),
                space_id: None,
                space_name: None,
                tab_id: None,
                tab_name: None,
                cwd: s(t, "cwd"),
                agent: s(t, "agent"),
                where_: s(t, "where"),
                is_sub_agent: false,
            });
        }
    }
}

fn load_hibernated(snap: &mut Snapshot) {
    let path = home().join(".local/state/herdr-app-hibernacao/hibernadas.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return; // sem hibernação instalada: nada a mostrar
    };
    let v: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            snap.problems.push(crate::tr!("hibernadas.json ilegível: {}", e));
            return;
        }
    };
    let entries = v.get("entradas").cloned().unwrap_or(v);
    let spaces: HashMap<String, String> = snap.spaces.iter().map(|x| (x.id.clone(), x.name.clone())).collect();
    let tabs: HashMap<String, String> = snap.tabs.iter().map(|x| (x.id.clone(), x.name.clone())).collect();
    let iter: Vec<Value> = match &entries {
        Value::Object(m) => m.values().cloned().collect(),
        Value::Array(a) => a.clone(),
        _ => vec![],
    };
    for e in iter {
        let Some(session) = s(&e, "session") else { continue };
        let space_id = s(&e, "space");
        let tab_id = s(&e, "tab");
        snap.hibernated.push(Hibernated {
            title: s(&e, "title").unwrap_or_else(|| crate::i18n::t("Sessão sem título").into()),
            cwd: s(&e, "cwd").unwrap_or_default(),
            desde: s(&e, "desde").unwrap_or_default(),
            ultima: s(&e, "ultima").unwrap_or_default(),
            hibernated_at: e.get("hibernated_at").and_then(|x| x.as_i64()).unwrap_or(0),
            rss_mb: e.get("rss_mb").and_then(|x| x.as_f64()).unwrap_or(0.0),
            space_name: space_id.as_ref().and_then(|i| spaces.get(i).cloned()),
            tab_name: tab_id.as_ref().and_then(|i| tabs.get(i).cloned()),
            space_id,
            tab_id,
            card: s(&e, "card"),
            card_exists: None,
            session,
        });
    }
    snap.hibernated.sort_by(|a, b| b.hibernated_at.cmp(&a.hibernated_at));
}

/// Pergunta ao próprio script quais cards ainda existem (mais lento: roda depois do resto).
pub fn card_existence() -> Option<HashMap<String, bool>> {
    let v = run_json("herdr-app-hibernar", &["--listar"]).ok()?;
    let mut m = HashMap::new();
    for e in v.as_array()? {
        if let (Some(sess), Some(ex)) = (s(e, "session"), e.get("card_existe").and_then(|x| x.as_bool())) {
            m.insert(sess, ex);
        }
    }
    Some(m)
}

pub fn folder_name(f: &str) -> String {
    f.trim_end_matches('/').rsplit('/').next().unwrap_or(f).to_string()
}

pub fn short_path(p: &str) -> String {
    let h = home().display().to_string();
    if !h.is_empty() && p.starts_with(&h) {
        format!("~{}", &p[h.len()..])
    } else {
        p.to_string()
    }
}

// ---------------------------------------------------------------------------------------------
// Dados de exemplo: usados no --screenshot (a foto nunca mostra nomes reais de tabs ou sessões)
// e quando o launcher roda com --demo.
// ---------------------------------------------------------------------------------------------

pub fn load_demo() -> Snapshot {
    let mut snap = Snapshot { demo: true, ..Default::default() };
    let sp = |id: &str, name: &str, folder: &str, tabs: usize, active: bool| Space {
        id: id.into(),
        name: name.into(),
        folder: folder.into(),
        machine: None,
        active,
        tab_count: tabs,
    };
    snap.spaces = vec![
        sp("sp1", "Orquestrador", "/Users/demo/Projetos/Orquestrador", 6, true),
        sp("sp2", crate::i18n::t("Site pessoal"), "/Users/demo/Projetos/site", 3, false),
        sp("sp3", crate::i18n::t("Casa inteligente"), "/Users/demo/Projetos/casa", 4, false),
        sp("sp4", crate::i18n::t("Servidor"), "/Users/demo/Projetos/servidor", 2, false),
        sp("sp5", crate::i18n::t("Notas"), "/Users/demo/Notas", 2, false),
    ];
    let tabs = [
        ("tb1", crate::i18n::t("Planejamento da semana"), "sp1", 1),
        ("tb2", crate::i18n::t("Revisão de código"), "sp1", 1),
        ("tb3", crate::i18n::t("Página inicial"), "sp2", 1),
        ("tb4", crate::i18n::t("Automações da sala"), "sp3", 0),
        ("tb5", crate::i18n::t("Backups"), "sp4", 1),
        ("tb6", crate::i18n::t("Leituras"), "sp5", 0),
    ];
    for (i, (id, name, sid, n)) in tabs.iter().enumerate() {
        let sname = snap.spaces.iter().find(|s| s.id == *sid).unwrap().name.clone();
        snap.tabs.push(Tab {
            id: (*id).into(),
            name: (*name).into(),
            space_id: (*sid).into(),
            space_name: sname,
            active: i == 0,
            settled: false,
            terminal_count: *n,
            position: i + 1,
        });
    }
    let term = |id: &str, status: &str, app: &str, sid: &str, sname: &str, tid: &str, tname: &str| Terminal {
        id: id.into(),
        pane: Some(format!("p{id}")),
        status: Some(status.into()),
        app: Some(app.into()),
        name: None,
        space_id: Some(sid.into()),
        space_name: Some(sname.into()),
        tab_id: Some(tid.into()),
        tab_name: Some(tname.into()),
        cwd: Some("/Users/demo/Projetos".into()),
        agent: Some(if app == "claude-code" { "claude".into() } else { "zsh".into() }),
        where_: None,
        is_sub_agent: false,
    };
    snap.terminals = vec![
        term("t12", "working", "claude-code", "sp1", "Orquestrador", "tb1", crate::i18n::t("Planejamento da semana")),
        term("t15", "blocked", "claude-code", "sp1", "Orquestrador", "tb2", crate::i18n::t("Revisão de código")),
        term("t21", "done", "claude-code", "sp2", crate::i18n::t("Site pessoal"), "tb3", crate::i18n::t("Página inicial")),
        term("t30", "idle", "zsh", "sp4", crate::i18n::t("Servidor"), "tb5", crate::i18n::t("Backups")),
    ];
    let hib = |sess: &str, title: &str, sid: &str, sname: &str, tname: &str, desde: &str, at: i64, mb: f64| Hibernated {
        session: sess.into(),
        title: title.into(),
        cwd: "/Users/demo/Projetos".into(),
        desde: desde.into(),
        ultima: desde.into(),
        hibernated_at: at,
        rss_mb: mb,
        space_id: Some(sid.into()),
        space_name: Some(sname.into()),
        tab_id: None,
        tab_name: Some(tname.into()),
        card: Some("pcard".into()),
        card_exists: Some(true),
    };
    snap.hibernated = vec![
        hib("a1", crate::i18n::t("Migração do banco de notas"), "sp1", "Orquestrador", crate::i18n::t("Planejamento da semana"), "04/12 09:12", 9, 212.4),
        hib("a2", crate::i18n::t("Ajuste das luzes da sala"), "sp3", crate::i18n::t("Casa inteligente"), crate::i18n::t("Automações da sala"), "03/12 22:40", 8, 167.8),
        hib("a3", crate::i18n::t("Lista de leituras de dezembro"), "sp5", crate::i18n::t("Notas"), crate::i18n::t("Leituras"), "02/12 18:05", 7, 98.1),
        hib("a4", crate::i18n::t("Rotina de backup noturno"), "sp4", crate::i18n::t("Servidor"), crate::i18n::t("Backups"), "01/12 07:30", 6, 143.0),
    ];
    snap.recents = vec![Recent { name: crate::i18n::t("Rascunhos").into(), folder: "/Users/demo/Rascunhos".into() }];
    let cmds = [
        ("space.new", vec![("name", false), ("folder", false), ("argv", false), ("focus", false)], "Make a space."),
        ("tab.new", vec![("name", false), ("space", false), ("argv", false), ("task", false)], "Make a tab in a space."),
        ("pane.split", vec![("direction", true), ("pane", false)], "Split a pane right or down."),
        ("agent.next", vec![], "Show the next agent."),
        ("app.palette", vec![], "Toggle the command palette."),
        ("app.theme", vec![("name", true)], "Use a theme."),
    ];
    snap.commands = cmds
        .iter()
        .map(|(n, a, about)| HerdrCommand {
            name: (*n).into(),
            args: a.iter().map(|(x, r)| CmdArg { name: (*x).into(), required: *r }).collect(),
            about: (*about).into(),
        })
        .collect();
    snap.focused_space = Some("sp1".into());
    snap.focused_tab = Some("tb1".into());
    snap
}
