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

fn is_cajado(pid: u32) -> bool {
    crate::model::command("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().ends_with("cajado"))
        .unwrap_or(false)
}

/// `Some` quando esta é a janela que fica; `None` quando havia outra (ela foi fechada).
pub fn claim() -> Option<Guard> {
    let path = pid_file();
    if let Some(pid) = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
        if pid != std::process::id() && is_cajado(pid) {
            let _ = crate::model::command("kill").args(["-TERM", &pid.to_string()]).status();
            let _ = std::fs::remove_file(&path);
            return None;
        }
    }
    let _ = std::fs::write(&path, std::process::id().to_string());
    Some(Guard { path })
}
