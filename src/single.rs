//! Uma instância só. Se o Cajado já está aberto, a nova chamada fecha o aberto e sai:
//! assim o mesmo atalho (Hyper+;) abre e fecha, como no Raycast.

use std::path::PathBuf;

pub struct Guard {
    path: PathBuf,
}

impl Drop for Guard {
    fn drop(&mut self) {
        // Só apaga se ainda for o nosso (outra instância pode ter assumido).
        if std::fs::read_to_string(&self.path).ok().and_then(|s| s.trim().parse::<u32>().ok()) == Some(std::process::id()) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Caminho fixo (o TMPDIR do Karabiner e o do terminal podem ser diferentes).
fn pid_file() -> PathBuf {
    cache_dir().join("cajado.pid")
}

/// Pasta de cache do Cajado (pid e log do título).
pub fn cache_dir() -> PathBuf {
    let caches = if cfg!(target_os = "macos") {
        crate::model::home().join("Library/Caches")
    } else {
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| crate::model::home().join(".cache"))
    };
    let _ = std::fs::create_dir_all(&caches);
    caches
}

/// Outras janelas do Cajado abertas (não conta este processo nem os de fundo, como
/// `--titular`, `--check` e `--rodar`).
fn other_windows() -> Vec<u32> {
    let me = std::process::id();
    let out = crate::model::command("ps").args(["-axo", "pid=,args="]).output();
    let Ok(out) = out else { return vec![] };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            let (pid, args) = l.split_once(' ')?;
            let pid: u32 = pid.trim().parse().ok()?;
            let mut words = args.split_whitespace();
            let exe = words.next()?;
            let is_cajado = exe == "cajado" || exe.ends_with("/cajado");
            let background = words.any(|w| w.starts_with("--") && w != "--demo");
            (pid != me && is_cajado && !background).then_some(pid)
        })
        .collect()
}

fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(cache_dir().join("cajado.log")) {
        let _ = writeln!(f, "{} [{}] {msg}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0), std::process::id());
    }
}

/// `Some` quando esta é a janela que fica; `None` quando havia outra (ela foi fechada).
pub fn claim() -> Option<Guard> {
    let path = pid_file();
    let mut open = other_windows();
    if let Some(pid) = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
        if pid != std::process::id() && !open.contains(&pid) && open.is_empty() {
            log(&format!("arquivo apontava {pid}, que já não é uma janela do Cajado"));
        }
    }
    if !open.is_empty() {
        open.sort_unstable();
        for pid in &open {
            let _ = crate::model::command("kill").args(["-TERM", &pid.to_string()]).status();
        }
        let _ = std::fs::remove_file(&path);
        log(&format!("atalho com a janela aberta: fechei {open:?}"));
        return None;
    }
    let _ = std::fs::write(&path, std::process::id().to_string());
    log("abri a janela");
    Some(Guard { path })
}
