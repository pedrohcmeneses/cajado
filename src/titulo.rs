//! Título da tab de uma sessão nova: em vez do texto do pedido, uma IA (Claude, Haiku por padrão, sem
//! sessão salva, sem MCP nem hooks) resume o assunto em poucas palavras e a tab é renomeada.
//! Roda num processo à parte (`cajado --titular <tab> <pedido>`), porque a janela fecha logo
//! depois de criar a tab.

use crate::model::command;
use std::io::Read;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Dispara o processo que dá o título, sem esperar por ele.
pub fn spawn(tab: &str, task: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    // O que aconteceu da última vez fica em cajado-titulo.log, na pasta de cache.
    let log = std::fs::File::create(crate::single::cache_dir().join("cajado-titulo.log"));
    let (out, err) = match log.and_then(|f| Ok((f.try_clone()?, f))) {
        Ok((a, b)) => (Stdio::from(a), Stdio::from(b)),
        Err(_) => (Stdio::null(), Stdio::null()),
    };
    c.args(["--titular", tab, task]).stdin(Stdio::null()).stdout(out).stderr(err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0); // segue vivo depois que a janela fecha
    }
    let _ = c.spawn();
}

/// O nome atual da tab (vazio quando ela é chamada pelo número).
fn tab_name(tab: &str) -> Option<String> {
    let v = crate::model::run_json("herdr-app", &["ls"]).ok()?;
    for s in v.get("spaces")?.as_array()? {
        for t in s.get("tabs").and_then(|x| x.as_array()).into_iter().flatten() {
            if t.get("id").and_then(|x| x.as_str()) == Some(tab) {
                return Some(t.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string());
            }
        }
    }
    None
}

/// Limpa a resposta da IA: primeira linha, sem aspas, rótulos nem pontuação no fim.
pub fn tidy(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut t = line.trim_start_matches(|c| c == '#' || c == '*' || c == '-' || c == ' ').to_string();
    for p in ["Título:", "Titulo:", "título:", "titulo:", "Title:", "title:"] {
        if let Some(r) = t.strip_prefix(p) {
            t = r.to_string();
        }
    }
    let t = t.trim().trim_matches(|c: char| "\"'“”‘’*`.".contains(c)).trim();
    let t = crate::model::tidy_name(t);
    if t.is_empty() || t.chars().count() > 60 {
        return None;
    }
    Some(t)
}

/// Pergunta o título à IA (até 40 s).
fn ask(task: &str) -> Option<String> {
    let text: String = task.chars().take(2000).collect();
    let mut child = command("claude")
        .args(["-p", "--model", &crate::config::get().title_model, "--no-session-persistence", "--strict-mcp-config", "--setting-sources", ""])
        .arg(format!("{}{text}", crate::i18n::t("Dê um título curto para uma aba de terminal: de 2 a 5 palavras, em português, que diga o assunto deste pedido de forma fácil de entender. Sem aspas, sem emoji, sem ponto final. Responda só o título.\n\nPedido:\n")))
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() > deadline => {
                let _ = child.kill();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    tidy(&out)
}

/// `cajado --titular <tab> <pedido>`: renomeia a tab, se ninguém tiver dado nome a ela antes.
pub fn run(tab: &str, task: &str) -> i32 {
    let before = tab_name(tab).unwrap_or_default();
    eprintln!("tab {tab}, nome antes: {before:?}");
    let Some(title) = ask(task) else {
        eprintln!("sem título da IA; a tab fica como está");
        return 1;
    };
    // Sem nome, a tab é chamada pela posição ("2" pode virar "1"): número não conta como nome.
    let unnamed = |n: &str| n.is_empty() || n.chars().all(|c| c.is_ascii_digit());
    if tab_name(tab).map(|n| n != before && !(unnamed(&n) && unnamed(&before))).unwrap_or(true) {
        eprintln!("a tab sumiu ou já ganhou outro nome ({:?}); título “{title}” não usado", tab_name(tab));
        return 1;
    }
    let args = serde_json::json!({"id": tab, "name": title}).to_string();
    match command("herdr-app").args(["do", "tab.rename", &args]).output() {
        Ok(o) if o.status.success() => {
            println!("{title}");
            0
        }
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn limpa_resposta() {
        assert_eq!(super::tidy("**Título: \"Erro 502 no nginx\".**\n").as_deref(), Some("Erro 502 no nginx"));
        assert_eq!(super::tidy("Diagnóstico de erro 502 no nginx").as_deref(), Some("Diagnóstico de erro 502 no nginx"));
        assert_eq!(super::tidy("  \n").as_deref(), None);
    }
}
