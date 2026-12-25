//! Busca no texto das conversas, feita pelo Orca (`orca search`): ele mantém um índice das sessões
//! de agentes deste computador (Claude, Codex, Hermes…). Aqui o Cajado só pergunta, interpreta a
//! resposta e descobre onde cada conversa está agora (hibernada, aberta, chat do Orca, fechada).

use crate::i18n::t;
use crate::model::{child_path, command, first_line, home, tidy_name, tool};
use crate::tr;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Trecho encontrado, em pedaços: (texto, é a palavra buscada?).
pub type Excerpt = Vec<(String, bool)>;

/// Onde a sessão está rodando agora.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Closed,
    /// Num terminal do Herdr (o endereço dele).
    Terminal(String),
    /// Aberta fora do Herdr: retomar criaria duas janelas escrevendo na mesma conversa.
    Elsewhere,
}

/// Conversa que nasceu como chat do Orca.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: String,
    pub workspace: String,
    /// Nome do bot dono do chat, quando o Orca ainda sabe reabrir exatamente este chat.
    pub bot: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub agent: String,
    pub session: String,
    pub title: String,
    pub cwd: String,
    /// A pasta ainda existe? O `--resume` só acha a conversa na pasta em que ela nasceu.
    pub cwd_exists: bool,
    /// Última atividade (segundos desde 1970).
    pub updated: i64,
    pub excerpt: Excerpt,
    /// Horário da mensagem em que o trecho está, como aparece no histórico.
    pub at: Option<String>,
    /// Comando de terminal que retoma a conversa (o Orca não dá um para os chats dele).
    pub resume: Option<String>,
    /// O histórico em disco. Sem ele (chat que só existe no banco do Orca), não dá para retomar.
    pub file: Option<PathBuf>,
    pub chat: Option<Chat>,
    pub place: Place,
}

// ---------------------------------------------------------------------------------------------
// Quando perguntar
// ---------------------------------------------------------------------------------------------

/// Tempo sem digitar antes de perguntar ao Orca.
pub const WAIT: Duration = Duration::from_millis(200);
const MIN_LETTERS: usize = 3;
const LIMIT: &str = "40";

#[derive(Debug, Default)]
pub enum State {
    /// Texto curto demais: nada a buscar.
    #[default]
    Idle,
    Waiting(Instant),
    Searching,
    Done(Vec<Hit>),
    Failed(String),
}

/// A busca em andamento. O resultado mostrado é sempre o do texto que está no campo.
#[derive(Debug, Default)]
pub struct Search {
    pub query: String,
    pub state: State,
}

impl Search {
    /// Chamada a cada quadro. Devolve o texto quando é hora de perguntar ao Orca.
    pub fn tick(&mut self, typed: &str, now: Instant) -> Option<String> {
        let q = wanted(typed);
        if q != self.query {
            self.state = if q.is_empty() { State::Idle } else { State::Waiting(now) };
            self.query = q;
            return None;
        }
        match self.state {
            State::Waiting(since) if now.duration_since(since) >= WAIT => {
                self.state = State::Searching;
                Some(self.query.clone())
            }
            _ => None,
        }
    }

    /// Recebe uma resposta; `false` = era de um texto que já não está no campo.
    pub fn receive(&mut self, query: &str, result: Result<Vec<Hit>, String>) -> bool {
        if query != self.query || !matches!(self.state, State::Searching) {
            return false;
        }
        self.state = match result {
            Ok(hits) => State::Done(hits),
            Err(e) => State::Failed(e),
        };
        true
    }

    pub fn hits(&self) -> &[Hit] {
        match &self.state {
            State::Done(h) => h,
            _ => &[],
        }
    }

    pub fn hits_mut(&mut self) -> &mut [Hit] {
        match &mut self.state {
            State::Done(h) => h,
            _ => &mut [],
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Waiting(_) | State::Searching)
    }
}

/// O texto a buscar, com os espaços arrumados; vazio quando ainda é curto demais.
pub fn wanted(typed: &str) -> String {
    let q = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    let q = q.trim_start_matches('-');
    if q.chars().filter(|c| c.is_alphanumeric()).count() < MIN_LETTERS {
        return String::new();
    }
    q.to_string()
}

// ---------------------------------------------------------------------------------------------
// Falar com o Orca
// ---------------------------------------------------------------------------------------------

/// O programa do Orca. No Linux só vale `orca-ide`: lá `orca` costuma ser o leitor de tela do GNOME.
fn program() -> Option<String> {
    let name = if cfg!(target_os = "macos") { "orca" } else { "orca-ide" };
    let found = tool(name);
    if found != name {
        return Some(found);
    }
    let bundled = "/Applications/Orca.app/Contents/Resources/bin/orca";
    (cfg!(target_os = "macos") && std::path::Path::new(bundled).is_file()).then(|| bundled.to_string())
}

pub fn installed() -> bool {
    program().is_some()
}

/// Roda o Orca deste computador e devolve o JSON (que também descreve o erro, quando há).
fn ask(args: &[&str]) -> Result<Value, String> {
    let program = program().ok_or(t("O Orca não está instalado"))?;
    let mut c = Command::new(program);
    c.args(args).arg("--json").env("PATH", child_path()).env_remove("ORCA_ENVIRONMENT").env_remove("ORCA_PAIRING_CODE");
    let (out, err) = run(c, Duration::from_secs(10))?;
    serde_json::from_str(&out).map_err(|_| format!("orca: {}", first_line(if err.trim().is_empty() { &out } else { &err })))
}

/// Roda com prazo e devolve (saída, erros). Um Orca travado não pode prender a busca.
fn run(mut c: Command, limit: Duration) -> Result<(String, String), String> {
    use std::io::Read;
    use std::process::Stdio;
    fn drain(mut from: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = from.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    }
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("orca: {e}"))?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { return Err("orca".into()) };
    let (out, err) = (drain(out), drain(err));
    let deadline = Instant::now() + limit;
    while child.try_wait().map_err(|e| format!("orca: {e}"))?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(t("O Orca demorou demais para responder").into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok((out.join().unwrap_or_default(), err.join().unwrap_or_default()))
}

/// O `result` da resposta, ou o erro em palavras.
fn result(v: &Value) -> Result<&Value, String> {
    if v.get("ok").and_then(Value::as_bool) == Some(true) {
        if let Some(r) = v.get("result") {
            return Ok(r);
        }
    }
    let e = v.get("error");
    if e.and_then(|e| text(e, "code")).as_deref() == Some("runtime_unavailable") {
        return Err(t("O Orca está fechado. Abra o Orca para buscar nas conversas.").into());
    }
    let msg = e.and_then(|e| text(e, "message")).unwrap_or_else(|| t("resposta que o Cajado não entende").into());
    Err(format!("orca: {}", first_line(&msg)))
}

pub fn search(query: &str) -> Result<Vec<Hit>, String> {
    let mut hits = parse(&ask(&["search", "--query", query, "--limit", LIMIT])?)?;
    locate(&mut hits);
    name_bots(&mut hits);
    Ok(hits)
}

/// As mensagens de um chat, lidas pelo Orca: (quem falou, texto), a partir da que tem o trecho.
pub fn chat_messages(v: &Value, excerpt: &Excerpt) -> Result<Vec<(String, String)>, String> {
    let entries = result(v)?.get("entries").and_then(Value::as_array).ok_or(t("resposta que o Cajado não entende"))?;
    let msgs: Vec<(String, String)> = entries
        .iter()
        .filter(|e| text(e, "kind").as_deref() == Some("message"))
        .filter_map(|e| Some((if text(e, "role")? == "user" { t("Você").to_string() } else { "Orca".into() }, text(e, "text")?)))
        .collect();
    let word = excerpt.iter().find(|p| p.1).map(|p| p.0.as_str());
    let start = word.and_then(|w| msgs.iter().position(|m| m.1.contains(w))).unwrap_or(0);
    Ok(msgs[start..].to_vec())
}

pub fn read_chat(id: &str, excerpt: &Excerpt) -> Result<Vec<(String, String)>, String> {
    chat_messages(&ask(&["agent", "read", &format!("orca_session_id:{id}")])?, excerpt)
}

/// Quantas sessões o índice do Orca tem (para o `--check`).
pub fn indexed() -> Result<u64, String> {
    let v = ask(&["search", "--index-status"])?;
    Ok(result(&v)?.get("filesIndexed").and_then(Value::as_u64).unwrap_or(0))
}

/// Mostra um chat no Orca: o próprio chat, se for de um bot que ainda o guarda; senão, o workspace.
pub fn open_chat(chat: &Chat) -> Result<String, String> {
    match &chat.bot {
        Some(bot) => {
            result(&ask(&["bot", "chats", "open", &chat.id, "--bot", bot, "--focus"])?)?;
            Ok(t("Chat aberto no Orca").into())
        }
        None => {
            result(&ask(&["worktree", "activate", "--worktree", &format!("id:{}", chat.workspace)])?)?;
            Ok(t("Workspace aberto no Orca").into())
        }
    }
}

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from)
}

pub fn parse(v: &Value) -> Result<Vec<Hit>, String> {
    let hits = result(v)?.get("hits").and_then(Value::as_array).ok_or(t("resposta que o Cajado não entende"))?;
    let mut hits: Vec<Hit> = hits.iter().filter_map(parse_hit).collect();
    // Sem histórico em disco nem comando de retomada só dá para ler (quase sempre são tarefas automáticas dos bots).
    hits.sort_by_key(|h| h.file.is_none() && h.resume.is_none());
    Ok(hits)
}

fn parse_hit(h: &Value) -> Option<Hit> {
    let cwd = text(h, "cwd").unwrap_or_default();
    let evidence = h.get("evidence");
    let source = h.get("source");
    let chat = h.get("structuredSession").and_then(|c| Some(Chat { id: text(c, "sessionId")?, workspace: text(c, "workspaceId")?, bot: None }));
    Some(Hit {
        agent: text(h, "agent").unwrap_or_default(),
        session: text(h, "sessionId")?,
        title: text(h, "title").map(|x| tidy_name(&x)).filter(|x| !x.is_empty()).unwrap_or_else(|| t("Sessão sem título").into()),
        cwd_exists: !cwd.is_empty() && std::path::Path::new(&cwd).is_dir(),
        cwd,
        updated: text(h, "updatedAt").and_then(|d| epoch(&d)).unwrap_or(0),
        excerpt: evidence.and_then(|e| text(e, "snippet")).map(|s| excerpt(&s)).unwrap_or_default(),
        at: evidence.and_then(|e| text(e, "timestamp")),
        resume: text(h, "resumeCommand"),
        file: source.and_then(|s| text(s, "filePath")).map(PathBuf::from).filter(|f| f.is_file()),
        chat,
        place: Place::Closed,
    })
}

/// Separa o trecho nos pedaços que o Orca marcou com `[[…]]`, numa linha só.
pub fn excerpt(s: &str) -> Excerpt {
    let line = tidy_name(s);
    let mut out: Excerpt = vec![];
    let mut push = |text: &str, hit: bool| {
        if !text.is_empty() {
            out.push((text.to_string(), hit));
        }
    };
    let mut rest = line.as_str();
    while let Some(a) = rest.find("[[") {
        let Some(len) = rest[a + 2..].find("]]") else { break };
        push(&rest[..a], false);
        push(&rest[a + 2..a + 2 + len], true);
        rest = &rest[a + 4 + len..];
    }
    push(rest, false);
    out
}

/// O trecho começando perto da palavra achada, para ela não sumir numa coluna estreita.
pub fn near_hit(e: &Excerpt, lead: usize) -> Excerpt {
    let mut out = e.clone();
    if let [(before, false), (_, true), ..] = out.as_mut_slice() {
        let extra = before.chars().count().saturating_sub(lead);
        if extra > 0 {
            let tail: String = before.chars().skip(extra).collect();
            // Recomeça numa palavra inteira, se houver uma.
            *before = format!("…{}", tail.split_once(' ').map(|(_, rest)| rest).unwrap_or(&tail));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Onde a conversa está agora
// ---------------------------------------------------------------------------------------------

/// Marca as conversas que estão abertas neste momento. O Claude mantém um
/// `~/.claude/sessions/<processo>.json` por sessão viva; o Codex, o próprio histórico aberto.
fn locate(hits: &mut [Hit]) {
    let mut pids: HashMap<String, u32> = HashMap::new();
    for f in std::fs::read_dir(home().join(".claude/sessions")).into_iter().flatten().flatten() {
        let Some(v) = std::fs::read(f.path()).ok().filter(|_| f.path().extension().is_some_and(|x| x == "json")).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        if let (Some(s), Some(p)) = (text(&v, "sessionId"), v.get("pid").and_then(Value::as_u64)) {
            pids.insert(s, p as u32);
        }
    }
    let codex: Vec<PathBuf> = hits.iter().filter(|h| h.agent == "codex" && h.chat.is_none()).filter_map(|h| h.file.clone()).collect();
    let open = holders(&codex);
    for h in hits.iter() {
        if let Some(pid) = h.file.as_ref().and_then(|f| open.get(f)) {
            pids.insert(h.session.clone(), *pid);
        }
    }
    let wanted: Vec<String> = hits.iter().filter_map(|h| pids.get(&h.session)).map(u32::to_string).collect();
    if wanted.is_empty() {
        return;
    }
    let Ok(out) = command("ps").args(["eww", "-o", "pid=,command=", "-p", &wanted.join(",")]).output() else { return };
    let alive = terminals_by_pid(&String::from_utf8_lossy(&out.stdout));
    for h in hits {
        h.place = match pids.get(&h.session).and_then(|p| alive.get(p)) {
            Some(Some(term)) => Place::Terminal(term.clone()),
            Some(None) => Place::Elsewhere,
            None => Place::Closed,
        };
    }
}

/// Quais destes arquivos estão abertos agora, e por qual processo.
fn holders(files: &[PathBuf]) -> HashMap<PathBuf, u32> {
    let mut found = HashMap::new();
    if files.is_empty() {
        return found;
    }
    if cfg!(target_os = "macos") {
        // `-F pn`: uma linha "p<processo>" seguida de uma "n<arquivo>" para cada arquivo aberto.
        let Ok(out) = command("lsof").args(["-F", "pn", "--"]).args(files).output() else { return found };
        let mut pid = 0;
        for l in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some(p) = l.strip_prefix('p') {
                pid = p.parse().unwrap_or(0);
            } else if let Some(f) = l.strip_prefix('n').map(PathBuf::from).filter(|f| files.contains(f)) {
                found.insert(f, pid);
            }
        }
        return found;
    }
    for p in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = p.file_name().to_str().and_then(|n| n.parse().ok()) else { continue };
        for fd in std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten() {
            if let Some(f) = std::fs::read_link(fd.path()).ok().filter(|f| files.contains(f)) {
                found.insert(f, pid);
            }
        }
    }
    found
}

/// Lê `ps eww` (comando seguido do ambiente): processo do Claude ou do Codex → terminal do Herdr em que ele está.
pub fn terminals_by_pid(ps: &str) -> HashMap<u32, Option<String>> {
    ps.lines()
        .filter(|l| l.contains("claude") || l.contains("codex"))
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            Some((pid, words.filter_map(|w| w.strip_prefix("HC_TERMINAL_ID=")).next_back().map(String::from)))
        })
        .collect()
}

/// Descobre quais chats de bot o Orca reabre pelo id. Pergunta uma vez por bot enquanto a janela
/// vive; pergunta que falhou não fica guardada.
fn name_bots(hits: &mut [Hit]) {
    static KNOWN: Mutex<Vec<(String, (String, HashSet<String>))>> = Mutex::new(Vec::new());
    let mut known = KNOWN.lock().map(|k| k.clone()).unwrap_or_default();
    let mut failed = HashSet::new();
    for h in hits {
        let Some(chat) = h.chat.as_mut().filter(|c| c.workspace.starts_with("folder:")) else { continue };
        if !known.iter().any(|(w, _)| *w == chat.workspace) && !failed.contains(&chat.workspace) {
            // Sem segurar a trava enquanto o Orca responde: outra busca não pode esperar por esta.
            match bot_chats(&chat.workspace) {
                Some(bot) => {
                    known.push((chat.workspace.clone(), bot));
                    if let Ok(mut k) = KNOWN.lock() {
                        *k = known.clone();
                    }
                }
                None => {
                    failed.insert(chat.workspace.clone());
                }
            }
        }
        let bot = known.iter().find(|(w, _)| *w == chat.workspace).map(|(_, b)| b);
        chat.bot = bot.filter(|(_, ids)| ids.contains(&chat.id)).map(|(name, _)| name.clone());
    }
}

/// (nome do bot, chats que o Orca ainda sabe reabrir).
fn bot_chats(workspace: &str) -> Option<(String, HashSet<String>)> {
    let v = ask(&["worktree", "show", "--worktree", workspace]).ok()?;
    let name = text(result(&v).ok()?.get("worktree")?, "displayName")?;
    let v = ask(&["bot", "chats", "--bot", &name, "--all"]).ok()?;
    let ids = result(&v).ok()?.get("chats")?.as_array()?.iter().filter_map(|c| text(c, "id")).collect();
    Some((name, ids))
}

/// Conversas de exemplo (`--demo` e capturas), filtradas pelas palavras digitadas.
pub fn demo(query: &str) -> Vec<Hit> {
    use crate::search::fold;
    let hit = |agent: &str, session: &str, title: &str, cwd: &str, hours: i64, text: &str, place: Place| Hit {
        agent: agent.into(),
        session: session.into(),
        title: title.into(),
        cwd: format!("/Users/demo/{cwd}"),
        cwd_exists: true,
        updated: now() - hours * 3600,
        excerpt: vec![(text.into(), false)],
        at: Some(String::new()),
        resume: Some("cd …".into()),
        file: Some(session.into()),
        chat: None,
        place,
    };
    let mut all = vec![
        hit("claude", "d1", t("Cenas de luz por horário"), "Projetos/casa", 5, t("…deixei a luz da sala mais quente depois das 20h e…"), Place::Closed),
        hit("claude", "a2", t("Ajuste das luzes da sala"), "Projetos/casa", 30, t("…o sensor apagava a luz da sala cedo demais; subi o tempo…"), Place::Closed),
        hit("codex", "d2", t("Medidor de consumo"), "Projetos/casa", 75, t("…a luz da sala gasta 9 W no brilho máximo…"), Place::Closed),
        hit("claude", "d3", t("Compras da reforma"), "Notas", 24 * 9, t("…falta escolher a luz da sala de jantar e o espelho…"), Place::Closed),
        hit("claude", "d4", t("Página inicial"), "Projetos/site", 24 * 40, t("…a foto da sala ficou escura; usei a que tem luz natural…"), Place::Terminal("t21".into())),
    ];
    let words = crate::search::words(query);
    all.retain_mut(|h| {
        let text = h.excerpt[0].0.clone();
        let body = fold(&text);
        let found = words.iter().all(|w| body.contains(w.as_str()) || fold(&h.title).contains(w.as_str()));
        // Marca as palavras buscadas, como o Orca faz (o texto de exemplo só tem letras simples).
        h.excerpt.clear();
        for w in text.split_inclusive(' ') {
            let marked = words.iter().any(|q| fold(w.trim()) == *q);
            match h.excerpt.last_mut() {
                Some(last) if last.1 == marked => last.0.push_str(w),
                _ => h.excerpt.push((w.to_string(), marked)),
            }
        }
        found
    });
    all
}

// ---------------------------------------------------------------------------------------------
// Datas
// ---------------------------------------------------------------------------------------------

/// "2026-12-07T01:19:29.057Z" → segundos desde 1970 (o Orca responde sempre em UTC).
pub fn epoch(iso: &str) -> Option<i64> {
    let n = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, min, s) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // Dias desde 1970 no calendário gregoriano, com o ano começando em março.
    let y = if m <= 2 { y - 1 } else { y };
    let year_day = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + year_day - 719_468;
    Some(days * 86_400 + h * 3600 + min * 60 + s)
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Há quanto tempo, em poucas letras ("3 h", "17 d").
pub fn age(secs: i64) -> String {
    let (min, h, d) = (secs / 60, secs / 3600, secs / 86_400);
    if min < 1 {
        t("agora").into()
    } else if h < 1 {
        tr!("{} min", min)
    } else if d < 1 {
        tr!("{} h", h)
    } else if d < 14 {
        tr!("{} d", d)
    } else if d < 60 {
        tr!("{} sem", d / 7)
    } else if d < 730 {
        tr!("{} meses", d / 30)
    } else {
        tr!("{} anos", d / 365)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn answer(hits: Value) -> Value {
        json!({"id": "1", "ok": true, "result": {"kind": "results", "hits": hits}})
    }

    pub fn claude_hit() -> Value {
        json!({
            "agent": "claude", "sessionId": "s1", "title": "🤖 Atalho do teclado", "cwd": "/",
            "updatedAt": "2026-12-07T01:19:29.057Z", "messageCount": 12,
            "evidence": {"snippet": "…o [[Karabiner]] recarrega\nsozinho…", "role": "assistant", "timestamp": "2026-12-07T01:00:55.756Z"},
            "structuredSession": null, "resumeCommand": "cd '/' && claude --resume 's1'",
            "source": {"presence": "present", "filePath": concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")}
        })
    }

    #[test]
    fn le_a_resposta_da_busca() {
        let h = &parse(&answer(json!([claude_hit()]))).unwrap()[0];
        assert_eq!((h.agent.as_str(), h.session.as_str(), h.title.as_str()), ("claude", "s1", "Atalho do teclado"));
        assert_eq!(h.excerpt, [("…o ".to_string(), false), ("Karabiner".into(), true), (" recarrega sozinho…".into(), false)]);
        assert_eq!(h.at.as_deref(), Some("2026-12-07T01:00:55.756Z"));
        assert_eq!(h.updated, 1_796_606_369);
        assert!(h.cwd_exists && h.chat.is_none());
        assert!(h.file.as_ref().unwrap().ends_with("Cargo.toml"));
    }

    #[test]
    fn campo_vazio_nao_derruba_o_resultado() {
        let bare = json!({"agent": "codex", "sessionId": "c1", "title": null, "cwd": null, "updatedAt": null, "evidence": null, "structuredSession": null, "source": null});
        let hits = parse(&answer(json!([bare, {"agent": "claude"}, claude_hit()]))).unwrap();
        assert_eq!(hits.iter().map(|h| h.session.as_str()).collect::<Vec<_>>(), ["s1", "c1"], "só cai fora quem não tem sessão");
        assert!(!hits[1].cwd_exists);
    }

    #[test]
    fn conversa_sem_historico_em_disco_vai_para_o_fim() {
        let mut journal = claude_hit();
        journal["sessionId"] = json!("j1");
        journal["resumeCommand"] = Value::Null;
        journal["source"]["filePath"] = json!("/x/agent-session-domain.db#orca-journal:j1");
        let hits = parse(&answer(json!([journal, claude_hit()]))).unwrap();
        assert_eq!(hits.iter().map(|h| h.session.as_str()).collect::<Vec<_>>(), ["s1", "j1"]);
        assert!(hits[1].file.is_none(), "o banco do Orca não é um histórico que o Cajado lê");
    }

    #[test]
    fn chat_lido_pelo_orca_comeca_na_mensagem_do_trecho() {
        let v = json!({"ok": true, "result": {"entries": [
            {"kind": "message", "role": "user", "text": "antes"},
            {"kind": "tool", "text": "cajado"},
            {"kind": "message", "role": "assistant", "text": "o cajado abre"},
            {"kind": "message", "role": "user", "text": "depois"}]}});
        let msgs = chat_messages(&v, &excerpt("o [[cajado]]")).unwrap();
        assert_eq!(msgs.iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["o cajado abre", "depois"]);
        assert_eq!(chat_messages(&v, &vec![]).unwrap().len(), 3, "sem trecho, tudo");
    }

    #[test]
    fn chat_do_orca_guarda_o_id_e_o_workspace() {
        let mut v = claude_hit();
        v["structuredSession"] = json!({"sessionId": "chat1", "workspaceId": "repo::/tmp/w"});
        v["resumeCommand"] = Value::Null;
        let h = &parse(&answer(json!([v]))).unwrap()[0];
        assert_eq!(h.chat, Some(Chat { id: "chat1".into(), workspace: "repo::/tmp/w".into(), bot: None }));
    }

    #[test]
    fn orca_fechado_vira_aviso_que_diz_o_que_fazer() {
        let closed = json!({"ok": false, "error": {"code": "runtime_unavailable", "message": "Orca is not running: …"}});
        assert_eq!(parse(&closed).unwrap_err(), crate::i18n::t("O Orca está fechado. Abra o Orca para buscar nas conversas."));
        let other = json!({"ok": false, "error": {"code": "x", "message": "index broken"}});
        assert!(parse(&other).unwrap_err().contains("index broken"));
        assert!(parse(&json!({"nada": 1})).is_err(), "resposta estranha não pode passar por “nada encontrado”");
    }

    #[test]
    fn trecho_sem_marca_ou_com_marca_aberta() {
        assert_eq!(excerpt("só texto"), [("só texto".to_string(), false)]);
        assert_eq!(excerpt("a [[b"), [("a [[b".to_string(), false)]);
        assert_eq!(excerpt("[[a]][[b]]"), [("a".to_string(), true), ("b".into(), true)]);
    }

    #[test]
    fn coluna_estreita_comeca_perto_da_palavra() {
        let e = excerpt("…um começo bem comprido antes do [[cajado]] e o resto");
        assert_eq!(near_hit(&e, 12)[0].0, "…antes do ");
        assert_eq!(near_hit(&e, 12)[1..], e[1..]);
        assert_eq!(near_hit(&e, 200), e);
        assert_eq!(near_hit(&excerpt("sem marca nenhuma aqui"), 3), excerpt("sem marca nenhuma aqui"));
    }

    #[test]
    fn so_busca_com_tres_letras_ou_mais() {
        assert_eq!(wanted("  ka "), "");
        assert_eq!(wanted("a -"), "");
        assert_eq!(wanted("  luz   da sala "), "luz da sala");
        assert_eq!(wanted("--help"), "help", "não pode virar opção do comando");
    }

    #[test]
    fn datas_e_idades() {
        assert_eq!(epoch("1970-01-02T00:00:01Z"), Some(86_401));
        assert_eq!(epoch("2024-02-29T12:00:00.5Z"), Some(1_709_208_000));
        assert_eq!(epoch("ontem"), None);
        let d = 86_400;
        let ages: Vec<String> = [30, 600, 7200, 3 * d, 20 * d, 90 * d, 800 * d].iter().map(|s| age(*s)).collect();
        let num = |s: &String| s.chars().filter(|c| c.is_ascii_digit()).collect::<String>();
        assert_eq!(ages.iter().map(num).collect::<Vec<_>>(), ["", "10", "2", "3", "2", "3", "2"]);
        assert_eq!(age(-50), age(0), "relógio adiantado não vira número negativo");
    }

    #[test]
    fn terminal_do_herdr_sai_do_ambiente_do_processo() {
        let ps = "  498 claude --resume x TERM=xterm HC_TERMINAL_ID=t2m3 HOME=/Users/a\n35304 /bin/claude -p oi HOME=/Users/a\n  77 vim HC_TERMINAL_ID=t9\n 88 codex resume HC_TERMINAL_ID=t5\n";
        let m = terminals_by_pid(ps);
        assert_eq!(m.get(&498), Some(&Some("t2m3".to_string())));
        assert_eq!(m.get(&35304), Some(&None), "Claude aberto fora do Herdr");
        assert_eq!(m.get(&88), Some(&Some("t5".to_string())));
        assert_eq!(m.get(&77), None, "o número do processo foi reaproveitado por outro programa");
    }

    fn hit() -> Hit {
        parse(&answer(json!([claude_hit()]))).unwrap().remove(0)
    }

    #[test]
    fn so_pergunta_ao_orca_quando_a_digitacao_para() {
        let t0 = Instant::now();
        let mut s = Search::default();
        assert_eq!(s.tick("kar", t0), None);
        assert_eq!(s.tick("kara", t0 + WAIT), None, "mudou: conta de novo");
        assert_eq!(s.tick("kara", t0 + WAIT * 2), Some("kara".into()));
        assert_eq!(s.tick("kara", t0 + WAIT * 3), None, "uma vez por texto");
        assert_eq!(s.tick("kara ", t0 + WAIT * 9), None, "espaço no fim não é outra busca");
    }

    #[test]
    fn resposta_de_busca_antiga_e_ignorada() {
        let t0 = Instant::now();
        let mut s = Search::default();
        s.tick("kara", t0);
        s.tick("kara", t0 + WAIT);
        s.tick("karab", t0 + WAIT);
        assert!(!s.receive("kara", Ok(vec![hit()])));
        assert!(s.hits().is_empty());
        s.tick("karab", t0 + WAIT * 2);
        assert!(s.receive("karab", Ok(vec![hit()])));
        assert_eq!(s.hits().len(), 1);
        s.tick("karabi", t0 + WAIT * 3);
        assert!(s.hits().is_empty(), "texto novo não mostra resultado do texto velho");
        s.tick("", t0 + WAIT * 4);
        assert!(matches!(s.state, State::Idle));
    }

    #[test]
    fn comando_que_trava_nao_prende_a_busca() {
        let t0 = Instant::now();
        let mut c = Command::new("sleep");
        c.arg("20");
        assert!(run(c, Duration::from_millis(200)).is_err());
        assert!(t0.elapsed() < Duration::from_secs(5));
        let mut c = Command::new("head");
        c.args(["-c", "300000", "/dev/zero"]);
        assert_eq!(run(c, Duration::from_secs(10)).unwrap().0.len(), 300_000, "resposta grande chega inteira");
    }

    #[test]
    fn sabe_qual_processo_esta_com_o_historico_aberto() {
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let (a, b) = (dir.join(format!("cajado-aberto-{}", std::process::id())), dir.join(format!("cajado-fechado-{}", std::process::id())));
        let open = std::fs::File::create(&a).unwrap();
        std::fs::write(&b, "").unwrap();
        let found = holders(&[a.clone(), b.clone()]);
        drop(open);
        let _ = (std::fs::remove_file(&a), std::fs::remove_file(&b));
        assert_eq!(found, HashMap::from([(a, std::process::id())]));
    }

    #[test]
    fn sem_historico_mas_com_comando_de_retomada_nao_vai_para_o_fim() {
        let mut hermes = claude_hit();
        hermes["agent"] = json!("hermes");
        hermes["sessionId"] = json!("h1");
        hermes["source"]["filePath"] = json!("/x/state.db#h1");
        let hits = parse(&answer(json!([hermes, claude_hit()]))).unwrap();
        assert_eq!(hits[0].session, "h1");
    }
}
