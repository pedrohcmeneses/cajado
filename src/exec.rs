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
    use std::io::{Read, Seek, SeekFrom};
    let root = crate::model::home().join(".claude/projects");
    let name = format!("{session}.jsonl");
    let mut found = None;
    if let Ok(dirs) = std::fs::read_dir(&root) {
        for d in dirs.flatten() {
            let p = d.path().join(&name);
            if p.is_file() {
                found = Some(p);
                break;
            }
        }
    }
    let path = found.ok_or(t("O histórico desta sessão não foi encontrado no disco"))?;
    let mut f = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(1_500_000);
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&buf);
    let mut msgs: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let kind = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let content = v.get("message").and_then(|m| m.get("content"));
        let body = match content {
            Some(Value::String(t)) => t.clone(),
            Some(Value::Array(parts)) => parts
                .iter()
                .filter(|p| p.get("type").and_then(|x| x.as_str()) == Some("text"))
                .filter_map(|p| p.get("text").and_then(|x| x.as_str()))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        };
        let body = body.trim();
        if body.is_empty() || body.starts_with('<') || body.starts_with("Caveat:") {
            continue;
        }
        msgs.push((if kind == "user" { t("Você").into() } else { "Claude".into() }, body.to_string()));
    }
    if msgs.is_empty() {
        return Ok(t("Nenhuma mensagem de texto no fim do histórico.").into());
    }
    let tail = &msgs[msgs.len().saturating_sub(10)..];
    let mut out = String::new();
    for (who, body) in tail {
        let body: String = if body.chars().count() > 1800 { format!("{}…", body.chars().take(1800).collect::<String>()) } else { body.clone() };
        out.push_str(&format!("── {who} ──\n{body}\n\n"));
    }
    Ok(out.trim_end().to_string())
}
