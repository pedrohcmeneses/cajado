//! Roda as ações fora da janela (numa thread), para a interface nunca travar.

use crate::items::{Action, FormField};
use crate::i18n::t;
use crate::model::{command, first_line};
use crate::tr;
use serde_json::{Map, Value};

pub fn run(action: &Action) -> Result<String, String> {
    match action {
        Action::Do { cmd, args } => herdr_do(cmd, args),
        Action::Seq(steps) => {
            let mut last = String::new();
            for s in steps {
                last = run(s)?;
            }
            Ok(last)
        }
        Action::Hibernar(args) => hibernar(args),
        Action::Send { terminal, text } => send(terminal, text),
        Action::Interrupt(t) => {
            let out = command("hc").args(["interrupt", t]).output().map_err(|e| format!("hc: {e}"))?;
            if out.status.success() {
                Ok(tr!("Turno de {} interrompido", t))
            } else {
                Err(first_line(&String::from_utf8_lossy(&out.stderr)))
            }
        }
        Action::WakeAndSend { session, text } => wake_and_send(session, text),
        Action::OrcaChat(chat) => crate::orca::open_chat(chat),
        // Copiar, formulário, recarregar e escrever são tratados na própria interface.
        Action::Copy(_) | Action::Form { .. } | Action::Reload | Action::Settings | Action::Compose => Ok(String::new()),
    }
}

/// Acordar leva até 45 s, e a janela pode fechar antes. Por isso roda num processo à parte
/// (`cajado --acordar-e-mandar <sessão>`, com o texto na entrada padrão), que segue sozinho.
fn wake_and_send(session: &str, text: &str) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut c = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    c.args(["--acordar-e-mandar", session]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(first_line(&String::from_utf8_lossy(&out.stdout)))
    } else {
        Err(first_line(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// O processo à parte: conta o resultado à janela ou, se ela já fechou e deu erro, avisa pelo sistema.
pub fn wake_and_send_process(session: &str) -> i32 {
    use std::io::{Read, Write};
    let mut text = String::new();
    let result = std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string()).and_then(|_| wake_then_send(session, &text));
    match result {
        Ok(m) => {
            let _ = writeln!(std::io::stdout(), "{m}");
            0
        }
        Err(e) => {
            if writeln!(std::io::stderr(), "{e}").is_err() {
                notify(&e);
            }
            1
        }
    }
}

fn wake_then_send(session: &str, text: &str) -> Result<String, String> {
    let out = command("herdr-app-hibernar")
        .args(["--acordar", session])
        .output()
        .map_err(|e| tr!("Não consegui rodar herdr-app-hibernar: {}", e))?;
    if !out.status.success() {
        return Err(first_line(&String::from_utf8_lossy(&out.stderr)));
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| t("Acordou, mas não soube em qual terminal").to_string())?;
    let t = v.get("terminal").and_then(|x| x.as_str()).ok_or(t("Acordou, mas não soube em qual terminal"))?.to_string();
    if !v.get("pronto").and_then(|x| x.as_bool()).unwrap_or(false) {
        wait_idle(&t, 45);
    }
    send(&t, text).map(|_| tr!("Sessão acordada em {} e mensagem enviada", t))
}

/// Aviso do sistema, para quando não há mais janela onde mostrar.
fn notify(msg: &str) {
    if cfg!(target_os = "macos") {
        let script = ["on run argv", "display notification (item 1 of argv) with title \"Cajado\"", "end run"];
        let _ = command("osascript").args(script.iter().flat_map(|l| ["-e", *l])).arg(msg).output();
    } else {
        let _ = command("notify-send").args(["-a", "Cajado", "-u", "critical", "Cajado", msg]).output();
    }
}

fn herdr_do(cmd: &str, args: &Value) -> Result<String, String> {
    let mut c = command("herdr-app");
    c.arg("do").arg(cmd);
    if args.as_object().map(|o| !o.is_empty()).unwrap_or(false) {
        c.arg(args.to_string());
    }
    let out = c.output().map_err(|e| tr!("Não consegui rodar herdr-app: {}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if let Ok(v) = serde_json::from_str::<Value>(&stdout) {
        if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
            return Err(format!("{cmd}: {}", first_line(e)));
        }
    }
    if !out.status.success() {
        let msg = if stderr.trim().is_empty() { stdout } else { stderr };
        return Err(format!("{cmd}: {}", first_line(&msg)));
    }
    // Tab nova com um pedido e sem nome: uma IA dá o título pelo assunto, em segundo plano.
    if cmd == "tab.new" && args.get("name").is_none() && crate::config::get().auto_title {
        if let Some(task) = args.get("task").and_then(|x| x.as_str()).filter(|t| !t.trim().is_empty()) {
            if let Some(tab) = serde_json::from_str::<Value>(&stdout).ok().and_then(|v| v.get("tab")?.as_str().map(String::from)) {
                crate::titulo::spawn(&tab, task);
                return Ok(t("Tab criada; o título pelo assunto chega em alguns segundos").into());
            }
        }
    }
    Ok(first_line(&stdout))
}

fn hibernar(args: &[String]) -> Result<String, String> {
    let out = command("herdr-app-hibernar")
        .args(args)
        .output()
        .map_err(|e| tr!("Não consegui rodar herdr-app-hibernar: {}", e))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if !out.status.success() {
        let msg = if stderr.trim().is_empty() { stdout } else { stderr };
        return Err(first_line(&msg));
    }
    // --acordar imprime {session, terminal, pane, tab, space, pronto}
    let acordar = args.first().map(|a| a == "--acordar").unwrap_or(false);
    if !acordar {
        let line = first_line(&stdout);
        return Ok(if line.is_empty() || line.starts_with('{') { t("Hibernada: o card guarda a sessão").into() } else { line });
    }
    if let Ok(v) = serde_json::from_str::<Value>(&stdout) {
        if let Some(t) = v.get("terminal").and_then(|x| x.as_str()) {
            let pronto = v.get("pronto").and_then(|x| x.as_bool()).unwrap_or(false);
            return Ok(if pronto {
                tr!("Sessão acordada no terminal {}, já respondendo", t)
            } else {
                tr!("Sessão acordada no terminal {}", t)
            });
        }
    }
    Ok(first_line(&stdout))
}

/// Traz a janela do Herdr para a frente (o app que já está aberto).
#[cfg(target_os = "macos")]
pub fn raise_herdr() {
    let ok = command("open").args(["-b", "dev.herdr.app"]).status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        let _ = command("open").args(["-a", "Herdr"]).status();
    }
}

/// Traz a janela do Orca para a frente.
pub fn raise_orca() {
    if cfg!(target_os = "macos") {
        let _ = command("open").args(["-b", "com.stablyai.orca"]).status();
    } else {
        let _ = command("hyprctl").args(["dispatch", r#"hl.dsp.focus({ window = "class:^(orca|orca-ide)$" })"#]).output();
    }
}

/// No Omarchy (Hyprland): foca a janela do Herdr-App (class `herdr-app`). O Hyprland em Lua
/// (0.57+) pede `hl.dsp.focus`; o formato antigo fica de reserva.
#[cfg(not(target_os = "macos"))]
pub fn raise_herdr() {
    let ok = command("hyprctl")
        .args(["dispatch", r#"hl.dsp.focus({ window = "class:^herdr-app$" })"#])
        .output()
        .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).contains("error"))
        .unwrap_or(false);
    if !ok {
        let _ = command("hyprctl").args(["dispatch", "focuswindow", "class:^herdr-app$"]).status();
    }
}

/// Monta os argumentos de um formulário. IDs ficam texto; números, listas, objetos e
/// true/false viram JSON; campos vazios ficam de fora (valem o padrão do Herdr).
pub fn form_args(fields: &[FormField]) -> Result<Value, String> {
    let mut m = Map::new();
    for f in fields {
        let v = f.value.trim();
        if v.is_empty() {
            if f.required {
                return Err(tr!("Preencha “{}”", f.name));
            }
            continue;
        }
        let is_id = matches!(f.name.as_str(), "id" | "pane" | "space" | "target" | "terminal" | "name" | "folder" | "task" | "machine" | "tab" | "message");
        let val = if is_id {
            Value::String(v.to_string())
        } else {
            serde_json::from_str::<Value>(v).unwrap_or_else(|_| Value::String(v.to_string()))
        };
        m.insert(f.name.clone(), val);
    }
    Ok(Value::Object(m))
}

/// Espera o terminal ficar parado (o Claude acabou de abrir e já aceita mensagem).
fn wait_idle(terminal: &str, secs: u64) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    while std::time::Instant::now() < deadline {
        if let Ok(v) = crate::model::run_json("herdr-app", &["ls"]) {
            if find_status(&v, terminal).as_deref() == Some("idle") {
                std::thread::sleep(std::time::Duration::from_millis(800));
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
}

fn find_status(v: &Value, terminal: &str) -> Option<String> {
    match v {
        Value::Object(o) => {
            if o.get("terminal").and_then(|x| x.as_str()) == Some(terminal) {
                return o.get("status").and_then(|x| x.as_str()).map(String::from);
            }
            o.values().find_map(|x| find_status(x, terminal))
        }
        Value::Array(a) => a.iter().find_map(|x| find_status(x, terminal)),
        _ => None,
    }
}

fn send(terminal: &str, text: &str) -> Result<String, String> {
    let out = command("hc").args(["send", terminal, text]).output().map_err(|e| format!("hc: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if !out.status.success() {
        let msg = if stderr.trim().is_empty() { stdout } else { stderr };
        return Err(tr!("Não enviei: {}", first_line(&msg)));
    }
    if let Ok(v) = serde_json::from_str::<Value>(&stdout) {
        if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
            return Err(tr!("Não enviei: {}", first_line(e)));
        }
    }
    Ok(tr!("Mensagem enviada a {}", terminal))
}

/// Tela e histórico recente de um terminal vivo, limpos para mostrar.
pub fn read_terminal(t: &str) -> Result<String, String> {
    let out = command("hc").args(["read", t, "--lines", "120"]).output().map_err(|e| format!("hc: {e}"))?;
    if !out.status.success() {
        return Err(first_line(&String::from_utf8_lossy(&out.stderr)));
    }
    Ok(clean_screen(&String::from_utf8_lossy(&out.stdout)))
}

/// Tira sequências de controle e os ícones de fonte especial (Nerd Font), apara as sobras.
pub fn clean_screen(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // ESC [ ... letra
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(&n) = chars.peek() {
                    chars.next();
                    if n.is_ascii_alphabetic() || n == '~' {
                        break;
                    }
                }
            }
            continue;
        }
        let code = c as u32;
        if (0xE000..=0xF8FF).contains(&code) || (0xF0000..=0x10FFFF).contains(&code) {
            out.push(' ');
            continue;
        }
        if c.is_control() && c != '\n' && c != '\t' {
            continue;
        }
        // Símbolos do Claude Code que a fonte fixa não tem.
        let c = match c {
            '⏺' | '⏵' | '⏸' => '●',
            '⎿' => '└',
            '✻' | '✶' | '✳' | '✢' | '✽' => '*',
            '❯' | '›' => '>',
            other => other,
        };
        out.push(c);
    }
    let lines: Vec<&str> = out.lines().map(|l| l.trim_end()).collect();
    let mut end = lines.len();
    while end > 0 && lines[end - 1].is_empty() {
        end -= 1;
    }
    lines[..end].join("\n")
}

/// Últimas mensagens de uma sessão hibernada, do histórico que o Claude guarda em disco.
pub fn read_transcript(session: &str) -> Result<String, String> {
    let root = crate::model::home().join(".claude/projects");
    let name = format!("{session}.jsonl");
    let found = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|d| d.path().join(&name)).find(|p| p.is_file());
    read_tail(&found.ok_or(t("O histórico desta sessão não foi encontrado no disco"))?)
}

/// As últimas mensagens de um histórico (lê só o fim do arquivo, que pode ter dezenas de MB).
fn read_tail(path: &std::path::Path) -> Result<String, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    f.seek(SeekFrom::Start(len.saturating_sub(1_500_000))).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let msgs: Vec<(String, String)> = String::from_utf8_lossy(&buf).lines().filter_map(message).collect();
    if msgs.is_empty() {
        return Ok(t("Nenhuma mensagem de texto no fim do histórico.").into());
    }
    Ok(render(&msgs[msgs.len().saturating_sub(10)..]))
}

/// Mensagens de uma conversa a partir da que contém o trecho achado (ou as últimas, sem trecho).
pub fn read_conversation(c: &crate::items::Conversation) -> Result<String, String> {
    use std::io::BufRead;
    if let (None, Some(chat)) = (&c.file, &c.chat) {
        let mut msgs = crate::orca::read_chat(chat, &c.excerpt)?;
        if let Some(first) = msgs.first_mut() {
            first.1 = around(&first.1, &c.excerpt);
        }
        return Ok(render(&msgs));
    }
    let Some(path) = c.file.as_deref() else {
        let text: String = c.excerpt.iter().map(|p| p.0.as_str()).collect();
        return Ok(tr!("Daqui só dá para ver o trecho encontrado:\n\n{}", text));
    };
    if let Some(at) = &c.at {
        let mut reader = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?);
        let stamp = format!("\"timestamp\":\"{at}\"");
        let (mut line, mut msgs, mut reached) = (Vec::new(), Vec::new(), false);
        while msgs.len() < 12 && reader.read_until(b'\n', &mut line).map_err(|e| e.to_string())? > 0 {
            let text = String::from_utf8_lossy(&line);
            reached = reached || text.contains(&stamp);
            if reached {
                msgs.extend(message(&text));
            }
            line.clear();
        }
        if let Some(first) = msgs.first_mut() {
            first.1 = around(&first.1, &c.excerpt);
            return Ok(render(&msgs));
        }
    }
    read_tail(path)
}

const MAX_BODY: usize = 1800;

/// Uma linha do histórico (Claude ou Codex) → (quem falou, texto), se for mensagem de texto.
fn message(line: &str) -> Option<(String, String)> {
    let v = serde_json::from_str::<Value>(line).ok()?;
    let codex = v.get("payload").filter(|p| p.get("type").and_then(Value::as_str) == Some("message"));
    let (msg, kind, name) = match codex {
        Some(p) => (p, p.get("role"), "Codex"),
        None => (v.get("message")?, v.get("type"), "Claude"),
    };
    let user = match kind.and_then(Value::as_str) {
        Some("user") => true,
        Some("assistant") => false,
        _ => return None,
    };
    let body = match msg.get("content")? {
        Value::String(t) => t.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| matches!(p.get("type").and_then(Value::as_str), Some("text" | "input_text" | "output_text")))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let body = body.trim();
    if body.is_empty() || body.starts_with('<') || body.starts_with("Caveat:") {
        return None;
    }
    Some((if user { t("Você").into() } else { name.into() }, body.to_string()))
}

fn render(msgs: &[(String, String)]) -> String {
    let mut out = String::new();
    for (who, body) in msgs {
        let cut: String = body.chars().take(MAX_BODY).collect();
        let more = if cut.len() < body.len() { "…" } else { "" };
        out.push_str(&format!("── {who} ──\n{cut}{more}\n\n"));
    }
    out.trim_end().to_string()
}

/// Mensagem longa: começa pouco antes da palavra achada, para ela não ficar de fora do corte.
fn around(body: &str, excerpt: &crate::orca::Excerpt) -> String {
    let Some(i) = excerpt.iter().position(|(_, hit)| *hit) else { return body.to_string() };
    let word = excerpt[i].0.as_str();
    // Com as letras que vêm antes no trecho, para achar a ocorrência certa; sem elas, a primeira.
    let before = i.checked_sub(1).map(|j| excerpt[j].0.trim_start_matches('…')).unwrap_or("");
    let tail: String = before.chars().skip(before.chars().count().saturating_sub(15)).collect();
    let pos = body.find(&format!("{tail}{word}")).map(|p| p + tail.len()).or_else(|| body.find(word));
    let Some(pos) = pos.filter(|p| body[..*p].chars().count() > MAX_BODY / 2) else { return body.to_string() };
    let back = body[..pos].char_indices().rev().nth(400).map(|(p, _)| p).unwrap_or(0);
    let start = body[back..pos].find('\n').map(|n| back + n + 1).unwrap_or(back);
    format!("…{}", &body[start..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn history(name: &str, lines: &[Value]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("cajado-{}-{name}.jsonl", std::process::id()));
        std::fs::write(&p, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        p
    }
    fn said(kind: &str, at: &str, text: &str) -> Value {
        json!({"type": kind, "timestamp": at, "message": {"content": [{"type": "text", "text": text}]}})
    }
    fn read(name: &str, lines: &[Value], at: Option<&str>, word: &str) -> String {
        let p = history(name, lines);
        let excerpt = vec![("…".into(), false), (word.into(), true)];
        let r = read_conversation(&crate::items::Conversation { session: "s".into(), chat: None, file: Some(p.clone()), at: at.map(String::from), excerpt, reply: crate::items::Reply::No });
        let _ = std::fs::remove_file(p);
        r.unwrap()
    }

    #[test]
    fn previa_comeca_na_mensagem_do_trecho() {
        let lines = [
            said("user", "2026-12-01T10:00:00.000Z", "antes"),
            json!({"type": "assistant", "timestamp": "2026-12-01T10:01:00.000Z", "message": {"content": [{"type": "thinking", "thinking": "hum"}]}}),
            said("assistant", "2026-12-01T10:02:00.000Z", "aqui está o cajado"),
            said("user", "2026-12-01T10:03:00.000Z", "depois"),
        ];
        let out = read("trecho", &lines, Some("2026-12-01T10:01:00.000Z"), "cajado");
        assert!(out.starts_with("── Claude ──\naqui está o cajado"), "{out}");
        assert!(out.contains("depois") && !out.contains("antes"), "{out}");
    }

    #[test]
    fn previa_sem_trecho_mostra_o_fim() {
        let lines: Vec<Value> = (0..30).map(|i| said("user", "2026-12-01T10:00:00.000Z", &format!("mensagem {i}."))).collect();
        let out = read("fim", &lines, None, "");
        assert!(out.contains("mensagem 29.") && !out.contains("mensagem 5."), "{out}");
    }

    #[test]
    fn mensagem_longa_e_cortada_em_volta_da_palavra() {
        let long = format!("{} agulha {}", "palha ".repeat(2000), "feno ".repeat(2000));
        let out = read("longa", &[said("assistant", "2026-12-01T10:00:00.000Z", &long)], Some("2026-12-01T10:00:00.000Z"), "agulha");
        assert!(out.contains("agulha"), "a palavra buscada tem de aparecer");
        assert!(out.chars().count() < 2500, "{} letras", out.chars().count());
    }

    #[test]
    fn previa_entende_o_historico_do_codex() {
        let lines = [json!({"type": "response_item", "timestamp": "2026-12-01T10:00:00.000Z",
            "payload": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "feito pelo codex"}]}})];
        let out = read("codex", &lines, None, "");
        assert!(out.starts_with("── Codex ──\nfeito pelo codex"), "{out}");
    }

    #[test]
    fn horario_citado_numa_mensagem_anterior_nao_engana_a_previa() {
        let at = "2026-12-01T12:00:00.000Z";
        let mut lines = vec![said("user", "2026-12-01T10:00:00.000Z", &format!("erro em {at}"))];
        lines.extend((0..20).map(|i| said("assistant", "2026-12-01T11:00:00.000Z", &format!("passo {i}"))));
        lines.push(said("assistant", at, "aqui está o cajado"));
        let out = read("citado", &lines, Some(at), "cajado");
        assert!(out.starts_with("── Claude ──\naqui está o cajado"), "{out}");
    }

    #[test]
    fn sem_historico_nem_chat_mostra_ao_menos_o_trecho() {
        let excerpt = vec![("o ".into(), false), ("cajado".into(), true), (" abre".into(), false)];
        let c = crate::items::Conversation { session: "s".into(), chat: None, file: None, at: None, excerpt, reply: crate::items::Reply::No };
        assert!(read_conversation(&c).unwrap().contains("o cajado abre"));
    }
}
