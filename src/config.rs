//! Preferências de cada pessoa, em `~/.config/cajado/config.json` (ou `$CAJADO_CONFIG`).
//! Sem o arquivo, valem os padrões abaixo. Exemplo: `config.exemplo.json`. A tela de
//! configurações (engrenagem, ⌘,) edita este arquivo; chaves desconhecidas (como `ssh_host`,
//! que só o `atualizar.sh` lê) são preservadas.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::RwLock;

use crate::i18n::t;
use crate::tr;

/// Grupos da lista, na ordem padrão (o "Criar" fica sempre em primeiro).
pub const GROUPS: [&str; 6] = ["agents", "hibernated", "spaces", "tabs", "recent", "commands"];

/// Teclas oferecidas para o atalho Hyper+tecla (nome do Karabiner, rótulo).
pub const KEYS: [(&str, &str); 5] = [
    ("quote", "'"),
    ("return_or_enter", "Enter"),
    ("open_bracket", "["),
    ("close_bracket", "]"),
    ("grave_accent_and_tilde", "`"),
];

/// Modos de abrir o Claude: (valor, rótulo curto, descrição).
pub const MODES: [(&str, &str, &str); 4] = [
    ("yolo", "YOLO", "sem pedir permissões"),
    ("accept_edits", "aceita edições", "aceita edições sozinho"),
    ("plan", "plano", "em modo plano"),
    ("ask", "pede permissões", "pedindo permissões"),
];

#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Space onde um Claude novo abre (nome ou pasta que contenha esta palavra).
    /// Vazio: o space que está na tela.
    pub default_space: String,
    /// Como o Claude novo abre: yolo, accept_edits, plan ou ask.
    pub claude_mode: String,
    /// Ordem dos grupos da lista (ver `GROUPS`).
    pub group_order: Vec<String>,
    /// Tecla do atalho Hyper+tecla (ver `KEYS`).
    pub shortcut_key: String,
    /// Dar à tab nova com tarefa um título pelo assunto, perguntado a uma IA.
    pub auto_title: bool,
    /// Modelo do Claude que escreve esse título.
    pub title_model: String,
    /// Idioma da interface: "auto" (o do sistema), "en" ou "pt".
    pub language: String,
    /// Pastas reservadas (basta parte do caminho): na busca em conversas, o que veio delas aparece
    /// sem título, sem trecho e sem o nome da subpasta.
    pub private_folders: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            default_space: String::new(),
            claude_mode: "ask".into(),
            group_order: GROUPS.iter().map(|s| s.to_string()).collect(),
            shortcut_key: "quote".into(),
            auto_title: true,
            title_model: "haiku".into(),
            language: "auto".into(),
            private_folders: vec![],
        }
    }
}

impl Config {
    /// Posição do grupo na lista (0 é o "Criar").
    pub fn group_pos(&self, group: &str) -> usize {
        let mut order: Vec<&str> = self.group_order.iter().map(String::as_str).filter(|g| GROUPS.contains(g)).collect();
        for g in GROUPS {
            if !order.contains(&g) {
                order.push(g);
            }
        }
        order.iter().position(|g| *g == group).map(|p| p + 1).unwrap_or(99)
    }

    fn mode(&self) -> (&'static str, &'static str, &'static str) {
        MODES.iter().copied().find(|m| m.0 == self.claude_mode).unwrap_or(MODES[3])
    }
    pub fn is_yolo(&self) -> bool {
        self.mode().0 == "yolo"
    }
    /// Rótulo curto do modo ("YOLO", "plano"...).
    pub fn mode_tag(&self) -> &'static str {
        t(self.mode().1)
    }
    /// Descrição do modo para frases ("sem pedir permissões"...).
    pub fn mode_desc(&self) -> &'static str {
        t(self.mode().2)
    }
    /// O comando que abre o Claude no modo escolhido.
    pub fn claude_argv(&self) -> Vec<String> {
        argv_for(self.mode().0)
    }
    /// A outra opção oferecida no menu: pedir permissões, ou YOLO se o modo já pede.
    pub fn alt_mode(&self) -> (&'static str, &'static str) {
        if self.mode().0 == "ask" { (MODES[0].0, t(MODES[0].2)) } else { (MODES[3].0, t(MODES[3].2)) }
    }
    /// A pasta reservada (como está na configuração) em que este caminho cai, se cair em alguma.
    pub fn private_folder(&self, path: &str) -> Option<&str> {
        use crate::search::fold;
        let path = fold(path);
        self.private_folders.iter().map(|f| f.trim()).find(|f| !f.is_empty() && path.contains(&fold(f)))
    }
    pub fn key_label(&self) -> &'static str {
        KEYS.iter().find(|k| k.0 == self.shortcut_key).map(|k| k.1).unwrap_or("'")
    }
}

pub fn argv_for(mode: &str) -> Vec<String> {
    let extra: &[&str] = match mode {
        "yolo" => &["--dangerously-skip-permissions"],
        "accept_edits" => &["--permission-mode", "acceptEdits"],
        "plan" => &["--permission-mode", "plan"],
        _ => &[],
    };
    std::iter::once("claude").chain(extra.iter().copied()).map(String::from).collect()
}

pub fn path() -> PathBuf {
    if let Some(p) = std::env::var_os("CAJADO_CONFIG") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| crate::model::home().join(".config"));
    base.join("cajado").join("config.json")
}

static CFG: RwLock<Option<Config>> = RwLock::new(None);

fn load() -> Config {
    match std::fs::read_to_string(path()) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
            eprintln!("cajado: {} com erro ({e}); usando os padrões", path().display());
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

/// A configuração atual (lida do arquivo na primeira vez).
pub fn get() -> Config {
    if let Some(c) = CFG.read().ok().and_then(|g| g.clone()) {
        return c;
    }
    let c = load();
    // Se outra thread leu ou salvou nesse meio-tempo, vale o que ela deixou.
    match CFG.write() {
        Ok(mut g) => g.get_or_insert(c).clone(),
        Err(_) => c,
    }
}

/// Grava a configuração (mantendo chaves que o Cajado não conhece) e passa a usá-la.
pub fn save(c: &Config) -> Result<(), String> {
    let p = path();
    let mut doc: Value = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| Value::Object(Default::default()));
    if !doc.is_object() {
        doc = Value::Object(Default::default());
    }
    if let (Some(o), Value::Object(new)) = (doc.as_object_mut(), serde_json::to_value(c).map_err(|e| e.to_string())?) {
        for (k, v) in new {
            o.insert(k, v);
        }
    }
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())? + "\n";
    std::fs::write(&p, text).map_err(|e| tr!("não consegui gravar {}: {}", p.display(), e))?;
    if let Ok(mut g) = CFG.write() {
        *g = Some(c.clone());
    }
    crate::i18n::set(&c.language);
    Ok(())
}

/// Troca a tecla do atalho no sistema: Karabiner no Mac (atalho/instalar.sh), Hyprland no
/// Linux (omarchy/cajado.lua lê `shortcut_key` deste arquivo; basta recarregar).
pub fn apply_shortcut(key: &str) -> Result<String, String> {
    if cfg!(target_os = "macos") {
        let script = source_dir().map(|d| d.join("atalho/instalar.sh")).filter(|p| p.exists()).ok_or_else(|| t("não achei atalho/instalar.sh ao lado do código").to_string())?;
        let out = crate::model::command("bash")
            .arg(&script)
            .args(["--tecla", key])
            .env("CAJADO_SO_REGRA", "1")
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        if out.status.success() {
            Ok(tr!("atalho agora é Hyper+{}", label_of(key)))
        } else {
            Err(crate::model::first_line(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(t("o instalador falhou"))))
        }
    } else {
        let out = crate::model::command("hyprctl").arg("reload").output().map_err(|e| format!("hyprctl: {e}"))?;
        if out.status.success() {
            Ok(tr!("atalho agora é Hyper+{} (Hyprland recarregado)", label_of(key)))
        } else {
            Err(t("o Hyprland não recarregou").into())
        }
    }
}

fn label_of(key: &str) -> &'static str {
    KEYS.iter().find(|k| k.0 == key).map(|k| k.1).unwrap_or("?")
}

/// Pasta do código (onde estão atalho/ e omarchy/): o binário mora em target/release/.
fn source_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let dir = exe.parent()?.parent()?.parent()?.to_path_buf();
    dir.join("Cargo.toml").exists().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grava_preservando_chaves_alheias_e_ordem() {
        let dir = std::env::temp_dir().join(format!("cajado-cfg-{}", std::process::id()));
        let p = dir.join("config.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&p, r#"{"ssh_host":"omarchy","default_space":"X"}"#).unwrap();
        std::env::set_var("CAJADO_CONFIG", &p);
        let mut c = load(); // não get(): outro teste pode já ter lido a configuração
        assert_eq!(c.default_space, "X");
        c.group_order = vec!["commands".into(), "agents".into()];
        c.claude_mode = "plan".into();
        save(&c).unwrap();
        let doc: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(doc["ssh_host"], "omarchy");
        assert_eq!(get().group_pos("commands"), 1);
        assert_eq!(get().group_pos("agents"), 2);
        assert_eq!(get().group_pos("hibernated"), 3);
        assert_eq!(get().claude_argv(), vec!["claude", "--permission-mode", "plan"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pasta_reservada_casa_por_parte_do_caminho() {
        let c = Config { private_folders: vec![" ".into(), "Clínica".into()], ..Default::default() };
        assert_eq!(c.private_folder("/Users/x/Documents/CLINICA/Maria da Silva"), Some("Clínica"));
        assert_eq!(c.private_folder("/Users/x/orca/clinica-v3/eel"), Some("Clínica"));
        assert_eq!(c.private_folder("/Users/x/Projetos/site"), None, "linha em branco na lista não reserva tudo");
    }
}
